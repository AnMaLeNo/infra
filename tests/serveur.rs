//! Le front, de bout en bout, contre un faux lookout et un faux portier qui répondent chacun sur un socket Unix.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use http_body_util::BodyExt;
use infra::reglages::Reglages;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

const CHEF: &str = "chef@exemple.com";
const ICI_HOTE: &str = "infra.exemple.com";
/// Les cookies de deux personnes connectées chez portier : le propriétaire, et une invitée.
const COOKIE_CHEF: &str = "autre=1; portier_app=chef";
const COOKIE_SAM: &str = "portier_app=sam";

type Journal = Arc<Mutex<Vec<(String, Value)>>>;

/// Un faux lookout : un rapport d'une app.
async fn faux_lookout(dossier: &Path) -> PathBuf {
    let socket = dossier.join("lookout.sock");
    let app = Router::new().route("/", get(|| async { Json(json!({"machine": "essai", "lu_le": "2026-12-01T21:00:00+01:00", "apps": [{"nom": "demo", "adresses": [{"hote": "demo.exemple.com"}, {"regle": "PathPrefix(`/x`)"}]}], "hors_racine": [{"adresses": [{"hote": "auth.exemple.com"}]}], "routes_orphelines": [{"hote": "vieux.exemple.com"}], "ecarts": []})) }));
    let ecoute = tokio::net::UnixListener::bind(&socket).unwrap();
    tokio::spawn(async move { axum::serve(ecoute, app).await.unwrap() });
    socket
}

/// Un faux portier : il note ce qu'on lui demande, et refuse tout ordre, comme la prise d'infra.
async fn faux_portier(dossier: &Path, journal: Journal) -> PathBuf {
    let socket = dossier.join("portier.sock");
    let (vus, lus, ordres) = (journal.clone(), journal.clone(), journal);
    let app = Router::new()
        .route("/sante", get(|| async { Json(json!({"front": "https://auth.exemple.com", "proprietaires": [CHEF]})) }))
        .route(
            "/session",
            post(move |Json(q): Json<Value>| {
                let vus = vus.clone();
                async move {
                    vus.lock().unwrap().push(("/session".to_string(), q.clone()));
                    // Une session ne vaut que pour le nom sous lequel le front est servi.
                    let cookie = q["cookie"].as_str().unwrap_or_default();
                    match (q["hote"].as_str(), cookie) {
                        (Some(ICI_HOTE), c) if c.contains("portier_app=chef") => (StatusCode::OK, Json(json!({"email": "Chef@Exemple.com", "proprietaire": true}))),
                        (Some(ICI_HOTE), c) if c.contains("portier_app=sam") => (StatusCode::OK, Json(json!({"email": "sam@exemple.com", "proprietaire": false}))),
                        _ => (StatusCode::UNAUTHORIZED, Json(json!({"error": "pas de session"}))),
                    }
                }
            }),
        )
        .route(
            "/lire",
            post(move |Json(q): Json<Value>| async move {
                lus.lock().unwrap().push(("/lire".to_string(), q.clone()));
                // Le portail n'a pas de page de réglage.
                let app = |h: &Value| {
                    let hote = h.as_str().unwrap();
                    let reglages = if hote == "auth.exemple.com" { String::new() } else { format!("https://auth.exemple.com/#/app/essai/{hote}") };
                    json!({"hote": hote, "reglages": reglages, "membres": [{"email": "sam@exemple.com"}]})
                };
                Json(json!({"apps": q["hotes"].as_array().unwrap().iter().map(app).collect::<Vec<_>>()}))
            }),
        )
        .fallback(move |uri: axum::http::Uri| async move {
            ordres.lock().unwrap().push((uri.path().to_string(), Value::Null));
            StatusCode::METHOD_NOT_ALLOWED
        });
    let ecoute = tokio::net::UnixListener::bind(&socket).unwrap();
    tokio::spawn(async move { axum::serve(ecoute, app).await.unwrap() });
    socket
}

struct Banc {
    _dossier: tempfile::TempDir,
    routeur: Router,
    journal: Journal,
}

async fn banc(avec_portier: bool) -> Banc {
    let dossier = tempfile::tempdir().unwrap();
    let journal: Journal = Arc::default();
    let lookout = faux_lookout(dossier.path()).await;
    let mut texte = format!("ecoute = \"127.0.0.1:0\"\n[lookout]\nsocket = \"{}\"\n", lookout.display());
    if avec_portier {
        let portier = faux_portier(dossier.path(), journal.clone()).await;
        texte.push_str(&format!("[portier]\nsocket = \"{}\"\nhote = \"{ICI_HOTE}\"\n", portier.display()));
    }
    Banc { routeur: infra::serveur::routeur(Reglages::analyser(&texte).unwrap()), journal, _dossier: dossier }
}

/// Une requête au front. `qui` : le cookie de la personne.
async fn appel(b: &Banc, methode: &str, chemin: &str, qui: Option<&str>) -> (StatusCode, Value) {
    let mut q = Request::builder().method(methode).uri(chemin).header("host", ICI_HOTE);
    if let Some(qui) = qui {
        q = q.header("cookie", qui);
    }
    let q = q.body(Body::empty()).unwrap();
    let r = b.routeur.clone().oneshot(q).await.unwrap();
    let code = r.status();
    let octets = r.into_body().collect().await.unwrap().to_bytes();
    (code, serde_json::from_slice(&octets).unwrap_or(Value::Null))
}

#[tokio::test]
async fn la_page_rend_le_rapport_de_lookout_tel_quel() {
    let b = banc(true).await;
    let (code, v) = appel(&b, "GET", "/api/page", Some(COOKIE_CHEF)).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(v["lookout"]["etat"], "ok");
    assert_eq!(v["rapport"]["machine"], "essai");
    assert_eq!(v["rapport"]["apps"][0]["nom"], "demo");
    // Le compte que portier reconnaît au cookie, en minuscules ; propriétaire.
    assert_eq!(v["moi"], CHEF);
    assert_eq!(v["proprietaire"], true);
    assert_eq!(v["portier"], true);
    assert_eq!(v["portail"], "https://auth.exemple.com");

    // Une personne invitée voit la page, sans être propriétaire. Sans cookie, ou avec un cookie inconnu : personne.
    let (_, v) = appel(&b, "GET", "/api/page", Some(COOKIE_SAM)).await;
    assert_eq!((&v["moi"], &v["proprietaire"]), (&json!("sam@exemple.com"), &json!(false)));
    let (_, v) = appel(&b, "GET", "/api/page", None).await;
    assert_eq!((&v["moi"], &v["proprietaire"]), (&Value::Null, &json!(false)));
    let (_, v) = appel(&b, "GET", "/api/page", Some("portier_app=inconnu")).await;
    assert_eq!(v["moi"], Value::Null);
    // Un en-tête qui prétend dire qui est là n'est pas cru.
    let q = Request::builder().uri("/api/page").header("x-portier-email", CHEF).body(Body::empty()).unwrap();
    let r = b.routeur.clone().oneshot(q).await.unwrap();
    let v: Value = serde_json::from_slice(&r.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!((&v["moi"], &v["proprietaire"]), (&Value::Null, &json!(false)));
    // portier est interrogé pour le nom des réglages, pas pour celui que la requête prétend viser.
    let q = Request::builder().uri("/api/page").header("host", "autre.exemple.com").header("cookie", COOKIE_CHEF).body(Body::empty()).unwrap();
    b.routeur.clone().oneshot(q).await.unwrap();
    assert!(b.journal.lock().unwrap().iter().all(|(chemin, corps)| chemin != "/session" || corps["hote"] == ICI_HOTE));
}

#[tokio::test]
async fn sans_lookout_ni_portier_la_page_le_dit() {
    let dossier = tempfile::tempdir().unwrap();
    let texte = format!("ecoute = \"127.0.0.1:0\"\n[lookout]\nsocket = \"{}\"\n", dossier.path().join("absent.sock").display());
    let b = Banc { routeur: infra::serveur::routeur(Reglages::analyser(&texte).unwrap()), journal: Arc::default(), _dossier: dossier };
    let (code, v) = appel(&b, "GET", "/api/page", Some(COOKIE_CHEF)).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(v["lookout"]["etat"], "absent");
    assert_eq!(v["rapport"], Value::Null);
    // Sans portier réglé, personne n'est connecté, et aucun réglage n'est proposé.
    assert_eq!((&v["portier"], &v["moi"], &v["proprietaire"]), (&json!(false), &Value::Null, &json!(false)));
    assert_eq!(v["reglages"], Value::Null);
}

#[tokio::test]
async fn chaque_adresse_mene_a_sa_page_dans_portier_pour_le_proprietaire_seul() {
    let b = banc(true).await;
    let (_, v) = appel(&b, "GET", "/api/page", Some(COOKIE_CHEF)).await;
    // Les apps, ce qui est hors racine et les routes orphelines ; pas le portail, ni une route sans nom d'hôte.
    assert_eq!(
        v["reglages"],
        json!({
            "demo.exemple.com": "https://auth.exemple.com/#/app/essai/demo.exemple.com",
            "vieux.exemple.com": "https://auth.exemple.com/#/app/essai/vieux.exemple.com",
        })
    );
    // Les comptes invités ne passent pas par infra.
    assert!(!v.to_string().contains("sam@exemple.com"));

    let lectures = |b: &Banc| b.journal.lock().unwrap().iter().filter(|(chemin, _)| chemin == "/lire").count();
    assert_eq!(lectures(&b), 1);
    for qui in [Some(COOKIE_SAM), None] {
        let (_, v) = appel(&b, "GET", "/api/page", qui).await;
        assert_eq!(v["reglages"], Value::Null);
    }
    assert_eq!(lectures(&b), 1);
}

#[tokio::test]
async fn aucun_acces_ne_se_regle_par_infra() {
    let b = banc(true).await;
    for chemin in ["/api/acces", "/api/acces/proteger", "/api/acces/ajouter", "/api/acces/retirer", "/api/invitations", "/api/invitations/retirer"] {
        for methode in ["GET", "POST"] {
            let (code, _) = appel(&b, methode, chemin, Some(COOKIE_CHEF)).await;
            assert_eq!(code, StatusCode::NOT_FOUND, "{methode} {chemin}");
        }
    }
    assert!(b.journal.lock().unwrap().is_empty());
}

#[tokio::test]
async fn la_page_ne_charge_rien_d_ailleurs() {
    let b = banc(false).await;
    for (chemin, genre) in [("/", "text/html"), ("/app.js", "text/javascript"), ("/style.css", "text/css")] {
        let r = b.routeur.clone().oneshot(Request::builder().uri(chemin).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        assert!(r.headers()["content-type"].to_str().unwrap().starts_with(genre));
        assert!(r.headers()["content-security-policy"].to_str().unwrap().contains("default-src 'self'"));
    }
}
