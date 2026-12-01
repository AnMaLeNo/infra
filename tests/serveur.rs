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
    let app = Router::new().route("/", get(|| async { Json(json!({"machine": "essai", "lu_le": "2026-12-01T21:00:00+01:00", "apps": [{"nom": "demo"}], "ecarts": []})) }));
    let ecoute = tokio::net::UnixListener::bind(&socket).unwrap();
    tokio::spawn(async move { axum::serve(ecoute, app).await.unwrap() });
    socket
}

/// Un faux portier : il note les ordres reçus, et n'obéit qu'à son propriétaire.
async fn faux_portier(dossier: &Path, journal: Journal) -> PathBuf {
    let socket = dossier.join("portier.sock");
    let ordre = |chemin: &'static str, journal: Journal| {
        post(move |Json(corps): Json<Value>| {
            let journal = journal.clone();
            async move {
                if corps["au_nom_de"] != CHEF {
                    return (StatusCode::FORBIDDEN, Json(json!({"error": "pas un propriétaire"})));
                }
                journal.lock().unwrap().push((chemin.to_string(), corps));
                (StatusCode::OK, Json(if chemin == "/invitations" { json!({"lien": "https://auth.exemple.com/i/abc"}) } else { json!({"ok": true}) }))
            }
        })
    };
    let vus = journal.clone();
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
            post(|Json(q): Json<Value>| async move {
                let hote = q["hotes"][0].as_str().unwrap_or_default().to_string();
                Json(json!({"apps": [{"hote": hote, "connue": true, "protegee": true, "portail": false, "membres": [{"email": "sam@exemple.com", "depuis": 1}], "invitations": []}]}))
            }),
        )
        .route("/apps/proteger", ordre("/apps/proteger", journal.clone()))
        .route("/acces/ajouter", ordre("/acces/ajouter", journal.clone()))
        .route("/acces/retirer", ordre("/acces/retirer", journal.clone()))
        .route("/invitations", ordre("/invitations", journal.clone()))
        .route("/invitations/retirer", ordre("/invitations/retirer", journal.clone()));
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

/// Une requête au front. `qui` : le cookie de la personne ; `origine` : l'en-tête Origin.
async fn appel(b: &Banc, methode: &str, chemin: &str, qui: Option<&str>, origine: Option<&str>, corps: Option<Value>) -> (StatusCode, Value) {
    let mut q = Request::builder().method(methode).uri(chemin).header("host", "infra.exemple.com");
    if let Some(qui) = qui {
        q = q.header("cookie", qui);
    }
    if let Some(origine) = origine {
        q = q.header("origin", origine);
    }
    let q = match corps {
        Some(c) => q.header("content-type", "application/json").body(Body::from(serde_json::to_vec(&c).unwrap())),
        None => q.body(Body::empty()),
    }
    .unwrap();
    let r = b.routeur.clone().oneshot(q).await.unwrap();
    let code = r.status();
    let octets = r.into_body().collect().await.unwrap().to_bytes();
    (code, serde_json::from_slice(&octets).unwrap_or(Value::Null))
}

const ICI: Option<&str> = Some("https://infra.exemple.com");

#[tokio::test]
async fn la_page_rend_le_rapport_de_lookout_tel_quel() {
    let b = banc(true).await;
    let (code, v) = appel(&b, "GET", "/api/page", Some(COOKIE_CHEF), None, None).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(v["lookout"]["etat"], "ok");
    assert_eq!(v["rapport"]["machine"], "essai");
    assert_eq!(v["rapport"]["apps"][0]["nom"], "demo");
    // Le compte que portier reconnaît au cookie, en minuscules ; propriétaire, il peut régler.
    assert_eq!(v["moi"], CHEF);
    assert_eq!(v["peut_regler"], true);
    assert_eq!(v["portier"], true);
    assert_eq!(v["portail"], "https://auth.exemple.com");

    // Une personne invitée voit la page, sans pouvoir régler. Sans cookie, ou avec un cookie inconnu : personne.
    let (_, v) = appel(&b, "GET", "/api/page", Some(COOKIE_SAM), None, None).await;
    assert_eq!((&v["moi"], &v["peut_regler"]), (&json!("sam@exemple.com"), &json!(false)));
    let (_, v) = appel(&b, "GET", "/api/page", None, None, None).await;
    assert_eq!((&v["moi"], &v["peut_regler"]), (&Value::Null, &json!(false)));
    let (_, v) = appel(&b, "GET", "/api/page", Some("portier_app=inconnu"), None, None).await;
    assert_eq!(v["moi"], Value::Null);
    // Un en-tête qui prétend dire qui est là n'est pas cru.
    let q = Request::builder().uri("/api/page").header("x-portier-email", CHEF).body(Body::empty()).unwrap();
    let r = b.routeur.clone().oneshot(q).await.unwrap();
    let v: Value = serde_json::from_slice(&r.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!((&v["moi"], &v["peut_regler"]), (&Value::Null, &json!(false)));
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
    let (code, v) = appel(&b, "GET", "/api/page", Some(COOKIE_CHEF), None, None).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(v["lookout"]["etat"], "absent");
    assert_eq!(v["rapport"], Value::Null);
    // Sans portier réglé, personne n'est connecté, et aucun ordre ne part.
    assert_eq!((&v["portier"], &v["moi"], &v["peut_regler"]), (&json!(false), &Value::Null, &json!(false)));
    let (code, _) = appel(&b, "POST", "/api/acces/proteger", Some(COOKIE_CHEF), ICI, Some(json!({"hote": "demo.exemple.com", "protegee": false}))).await;
    assert_eq!(code, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn un_ordre_part_au_nom_de_la_personne_connectee() {
    let b = banc(true).await;
    let (code, v) = appel(&b, "POST", "/api/acces/proteger", Some(COOKIE_CHEF), ICI, Some(json!({"hote": " Demo.Exemple.com ", "protegee": false}))).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert!(v["message"].as_str().unwrap().contains("ouverte à tous"));
    let (code, v) = appel(&b, "POST", "/api/invitations", Some(COOKIE_CHEF), ICI, Some(json!({"hote": "demo.exemple.com", "note": "Sam"}))).await;
    assert_eq!((code, &v["lien"]), (StatusCode::OK, &json!("https://auth.exemple.com/i/abc")));
    let (code, _) = appel(&b, "POST", "/api/acces/ajouter", Some(COOKIE_CHEF), ICI, Some(json!({"hote": "demo.exemple.com", "email": "Sam@Exemple.com"}))).await;
    assert_eq!(code, StatusCode::OK);
    let (code, _) = appel(&b, "POST", "/api/acces/retirer", Some(COOKIE_CHEF), ICI, Some(json!({"hote": "demo.exemple.com", "email": "sam@exemple.com"}))).await;
    assert_eq!(code, StatusCode::OK);
    let (code, _) = appel(&b, "POST", "/api/invitations/retirer", Some(COOKIE_CHEF), ICI, Some(json!({"hote": "demo.exemple.com", "id": "abc"}))).await;
    assert_eq!(code, StatusCode::OK);

    let journal: Vec<(String, Value)> = b.journal.lock().unwrap().iter().filter(|(chemin, _)| chemin != "/session").cloned().collect();
    assert_eq!(journal.len(), 5);
    assert_eq!(journal[0], ("/apps/proteger".to_string(), json!({"hote": "demo.exemple.com", "protegee": false, "au_nom_de": CHEF})));
    assert_eq!(journal[2].1, json!({"hote": "demo.exemple.com", "email": "sam@exemple.com", "au_nom_de": CHEF}));
    // Le compte vient toujours de la session que portier reconnaît, jamais du corps de la requête.
    assert!(journal.iter().all(|(_, corps)| corps["au_nom_de"] == CHEF));
}

#[tokio::test]
async fn ce_qui_ne_vient_pas_de_la_page_ou_d_une_personne_est_refuse() {
    let b = banc(true).await;
    let corps = || Some(json!({"hote": "demo.exemple.com", "protegee": false, "au_nom_de": CHEF}));
    // Sans origine, ou depuis une autre page : refusé, même pour le propriétaire.
    for origine in [None, Some("https://autre.exemple.com"), Some("https://infra.exemple.com.pirate.net")] {
        let (code, _) = appel(&b, "POST", "/api/acces/proteger", Some(COOKIE_CHEF), origine, corps()).await;
        assert_eq!(code, StatusCode::FORBIDDEN, "{origine:?}");
    }
    // Sans session : refusé, même si le corps prétend parler au nom du propriétaire.
    let (code, _) = appel(&b, "POST", "/api/acces/proteger", None, ICI, corps()).await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    // Un compte qui n'est pas propriétaire : c'est portier qui refuse.
    let (code, v) = appel(&b, "POST", "/api/acces/proteger", Some(COOKIE_SAM), ICI, corps()).await;
    assert_eq!(code, StatusCode::FORBIDDEN);
    assert!(v["erreur"].as_str().unwrap().contains("propriétaire"));
    // Ce qui n'est pas un nom d'hôte ou une adresse e-mail ne part pas chez portier.
    let (code, _) = appel(&b, "POST", "/api/acces/proteger", Some(COOKIE_CHEF), ICI, Some(json!({"hote": "demo/../x", "protegee": true}))).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let (code, _) = appel(&b, "POST", "/api/acces/ajouter", Some(COOKIE_CHEF), ICI, Some(json!({"hote": "demo.exemple.com", "email": "sam"}))).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert!(b.journal.lock().unwrap().iter().all(|(chemin, _)| chemin == "/session"));
}

#[tokio::test]
async fn le_detail_des_acces_n_est_montre_qu_au_proprietaire() {
    let b = banc(true).await;
    let (code, v) = appel(&b, "GET", "/api/acces?hote=demo.exemple.com", Some(COOKIE_CHEF), None, None).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(v["membres"][0]["email"], "sam@exemple.com");
    for qui in [Some(COOKIE_SAM), None] {
        let (code, v) = appel(&b, "GET", "/api/acces?hote=demo.exemple.com", qui, None, None).await;
        assert_eq!(code, StatusCode::FORBIDDEN);
        assert!(v.get("membres").is_none());
    }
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
