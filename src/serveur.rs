//! Le front : une page, et l'API qu'elle appelle.
//!
//! - Ce qui tourne vient de lookout, tel quel : infra ne recoupe rien et ne note rien.
//! - Les accès se règlent dans portier, et nulle part ailleurs : infra y envoie, à la page de l'app. Il ne passe
//!   aucun ordre.
//! - La personne connectée est celle que portier reconnaît au cookie de la requête, pour le nom sous lequel ce
//!   front est servi. Aucun en-tête n'est cru : voir le README, « Qui est connecté ».

use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use crate::reglages::Reglages;
use crate::unix;

type Etat = Arc<Reglages>;

pub fn routeur(reglages: Reglages) -> Router {
    Router::new()
        .route("/", get(|| async { fichier("text/html; charset=utf-8", include_str!("../front/index.html")) }))
        .route("/app.js", get(|| async { fichier("text/javascript; charset=utf-8", include_str!("../front/app.js")) }))
        .route("/style.css", get(|| async { fichier("text/css; charset=utf-8", include_str!("../front/style.css")) }))
        .route("/sante", get(|| async { "ok" }))
        .route("/api/page", get(page))
        .with_state(Arc::new(reglages))
}

pub async fn servir(reglages: Reglages) -> Result<(), String> {
    let ecoute = tokio::net::TcpListener::bind(&reglages.ecoute).await.map_err(|e| format!("{} : {e}", reglages.ecoute))?;
    eprintln!("infra {} : à l'écoute sur {}", crate::VERSION, reglages.ecoute);
    axum::serve(ecoute, routeur(reglages)).await.map_err(|e| e.to_string())
}

/// Un fichier du front, embarqué dans le binaire. Rien ne vient d'ailleurs que d'ici : la page ne charge ni
/// script ni style d'un autre site.
fn fichier(genre: &'static str, contenu: &'static str) -> Response {
    let mut r = contenu.into_response();
    let e = r.headers_mut();
    e.insert(header::CONTENT_TYPE, HeaderValue::from_static(genre));
    e.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    e.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"));
    e.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    e.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    r
}

// --- Qui est connecté --------------------------------------------------------------------------

/// La personne connectée, telle que portier la reconnaît.
struct Session {
    email: String,
    /// Elle est propriétaire chez portier : c'est à elle qu'on montre où se règlent les accès.
    proprietaire: bool,
}

/// Qui est là ? infra présente à portier le cookie reçu, pour le nom sous lequel ce front est servi (celui des
/// réglages, jamais celui que la requête prétend viser). `None` : personne (pas de portier, pas de cookie, ou
/// une session que portier ne reconnaît pas pour ce nom).
async fn connecte(r: &Reglages, entetes: &HeaderMap) -> Option<Session> {
    let p = r.portier.as_ref().filter(|p| p.socket.exists())?;
    let cookies: Vec<&str> = entetes.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).collect();
    if cookies.is_empty() {
        return None;
    }
    let corps = json!({ "hote": p.hote, "cookie": cookies.join("; ") });
    let (code, reponse) = unix::requete(&p.socket, "POST", "/session", Some(&corps), Duration::from_secs(3)).await.ok()?;
    let v: Value = serde_json::from_slice(&reponse).ok().filter(|_| code == 200)?;
    let email = v["email"].as_str()?.trim().to_lowercase();
    (!email.is_empty()).then(|| Session { email, proprietaire: v["proprietaire"].as_bool().unwrap_or(false) })
}

/// Un nom d'hôte, tel qu'on accepte de le passer à portier.
pub fn hote_valide(hote: &str) -> bool {
    !hote.is_empty() && hote.len() <= 253 && hote.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') && !hote.starts_with(['.', '-'])
}

// --- lookout -----------------------------------------------------------------------------------

/// Le rapport de lookout, tel quel, ou pourquoi il manque.
async fn lire_lookout(r: &Reglages) -> (&'static str, String, Option<Value>) {
    let socket = &r.lookout.socket;
    if !socket.exists() {
        return ("absent", format!("lookout ne répond pas sur {} : est-il installé et lancé ?", socket.display()), None);
    }
    // lookout lit la machine au moment de la demande : ses lecteurs ont 5 secondes chacun.
    match unix::requete(socket, "GET", "/", None, Duration::from_secs(20)).await {
        Err(e) => ("muet", format!("lookout ne répond pas ({e})."), None),
        Ok((200, corps)) => match serde_json::from_slice::<Value>(&corps) {
            Ok(v) if v.get("apps").is_some_and(Value::is_array) => ("ok", String::new(), Some(v)),
            _ => ("muet", "La réponse de lookout n'est pas un rapport : lookout et infra sont-ils à jour l'un et l'autre ?".to_string(), None),
        },
        Ok((code, _)) => ("muet", format!("lookout répond par une erreur ({code})."), None),
    }
}

// --- portier -----------------------------------------------------------------------------------

/// L'adresse du portail commun, si portier est réglé, installé et qu'il répond.
async fn portail(r: &Reglages) -> Option<String> {
    let socket = &r.portier.as_ref()?.socket;
    if !socket.exists() {
        return None;
    }
    let (code, corps) = unix::requete(socket, "GET", "/sante", None, Duration::from_secs(3)).await.ok()?;
    let v: Value = serde_json::from_slice(&corps).ok().filter(|_| code == 200)?;
    Some(v["front"].as_str().unwrap_or_default().to_string())
}

/// Les noms d'hôte du rapport, partout où il range une adresse. Une route sans nom d'hôte n'a rien à régler.
fn hotes(rapport: &Value) -> BTreeSet<&str> {
    let liste = |v: &'static str| rapport[v].as_array().into_iter().flatten();
    let rangees = liste("apps").chain(liste("hors_racine")).flat_map(|a| a["adresses"].as_array().into_iter().flatten());
    rangees.chain(liste("routes_orphelines")).filter_map(|a| a["hote"].as_str()).filter(|h| hote_valide(h)).collect()
}

/// La page de portier où se règlent les accès de chaque adresse du rapport, telle que portier la donne : infra ne
/// la fabrique pas. `None` : portier n'a pas répondu.
async fn pages_de_reglage(r: &Reglages, rapport: &Value) -> Option<BTreeMap<String, String>> {
    let p = r.portier.as_ref()?;
    let corps = json!({ "hotes": hotes(rapport) });
    let (code, reponse) = unix::requete(&p.socket, "POST", "/lire", Some(&corps), Duration::from_secs(5)).await.ok()?;
    let v: Value = serde_json::from_slice(&reponse).ok().filter(|_| code == 200)?;
    let page = |a: &Value| {
        let adresse = a["reglages"].as_str().filter(|x| x.starts_with("https://"))?;
        Some((a["hote"].as_str()?.to_string(), adresse.to_string()))
    };
    Some(v["apps"].as_array()?.iter().filter_map(page).collect())
}

// --- L'appel de la page ------------------------------------------------------------------------

async fn page(State(r): State<Etat>, entetes: HeaderMap) -> Json<Value> {
    let ((etat, raison, rapport), portail, session) = tokio::join!(lire_lookout(&r), portail(&r), connecte(&r, &entetes));
    let proprietaire = session.as_ref().is_some_and(|s| s.proprietaire);
    let reglages = match &rapport {
        Some(rapport) if proprietaire => pages_de_reglage(&r, rapport).await,
        _ => None,
    };
    Json(json!({
        "infra": crate::VERSION,
        "lookout": { "etat": etat, "raison": raison },
        "rapport": rapport,
        "portier": portail.is_some(),
        "portail": portail.unwrap_or_default(),
        "moi": session.map(|s| s.email),
        "proprietaire": proprietaire,
        "reglages": reglages,
    }))
}
