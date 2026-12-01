//! Le front : une page, et l'API qu'elle appelle.
//!
//! - Ce qui tourne vient de lookout, tel quel : infra ne recoupe rien et ne note rien.
//! - Les accès sont tenus par portier. Les ordres lui sont passés **au nom de la personne connectée**, et c'est
//!   lui qui décide si elle a le droit (seul un de ses propriétaires est obéi).
//! - La personne connectée est celle que portier reconnaît au cookie de la requête, pour le nom sous lequel ce
//!   front est servi. Aucun en-tête n'est cru : voir le README, « Qui est connecté ».

use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

use crate::reglages::Reglages;
use crate::unix;

type Etat = Arc<Reglages>;

/// Une erreur, dite à la personne : un code et une phrase.
pub struct Erreur(StatusCode, String);

impl Erreur {
    fn refus(texte: impl Into<String>) -> Self {
        Erreur(StatusCode::BAD_REQUEST, texte.into())
    }
    fn interdit(texte: impl Into<String>) -> Self {
        Erreur(StatusCode::FORBIDDEN, texte.into())
    }
    fn panne(texte: impl Into<String>) -> Self {
        Erreur(StatusCode::BAD_GATEWAY, texte.into())
    }
}

impl IntoResponse for Erreur {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "erreur": self.1 }))).into_response()
    }
}

type Resultat<T> = Result<T, Erreur>;

pub fn routeur(reglages: Reglages) -> Router {
    Router::new()
        .route("/", get(|| async { fichier("text/html; charset=utf-8", include_str!("../front/index.html")) }))
        .route("/app.js", get(|| async { fichier("text/javascript; charset=utf-8", include_str!("../front/app.js")) }))
        .route("/style.css", get(|| async { fichier("text/css; charset=utf-8", include_str!("../front/style.css")) }))
        .route("/sante", get(|| async { "ok" }))
        .route("/api/page", get(page))
        .route("/api/acces", get(acces))
        .route("/api/acces/proteger", post(proteger))
        .route("/api/acces/ajouter", post(ajouter))
        .route("/api/acces/retirer", post(retirer))
        .route("/api/invitations", post(inviter))
        .route("/api/invitations/retirer", post(retirer_invitation))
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
    /// Elle est propriétaire chez portier : elle voit et règle les accès.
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

/// Une requête qui change quelque chose doit venir de la page elle-même : son en-tête `Origin` nomme le nom
/// sous lequel ce front est servi. Une autre page, ouverte dans le même navigateur, ne peut pas donner d'ordre.
fn meme_origine(r: &Reglages, entetes: &HeaderMap) -> bool {
    let Some(p) = r.portier.as_ref() else { return false };
    let Some(origine) = entetes.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else { return false };
    origine.split_once("://").is_some_and(|(_, reste)| reste.eq_ignore_ascii_case(&p.hote))
}

/// Un nom d'hôte, tel qu'on accepte de le passer à portier.
pub fn hote_valide(hote: &str) -> bool {
    !hote.is_empty() && hote.len() <= 253 && hote.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') && !hote.starts_with(['.', '-'])
}

fn hote(h: &str) -> Resultat<String> {
    let h = h.trim().to_lowercase();
    if hote_valide(&h) { Ok(h) } else { Err(Erreur::refus("Ce n'est pas un nom d'hôte.")) }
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

/// Un appel à l'API locale de portier. Ses refus deviennent des phrases pour la personne.
async fn appeler(r: &Reglages, chemin: &str, corps: Value) -> Resultat<Value> {
    let Some(p) = r.portier.as_ref().filter(|p| p.socket.exists()) else {
        return Err(Erreur(StatusCode::NOT_FOUND, "portier n'est pas installé sur cette machine.".into()));
    };
    let (code, reponse) = unix::requete(&p.socket, "POST", chemin, Some(&corps), Duration::from_secs(5)).await.map_err(|e| Erreur::panne(format!("portier ne répond pas ({e}).")))?;
    let v: Value = serde_json::from_slice(&reponse).unwrap_or_default();
    let pourquoi = v["error"].as_str().unwrap_or_default();
    match code {
        200 => Ok(v),
        403 => Err(Erreur::interdit("Seul le propriétaire de portier règle les accès : ton compte ne l'est pas.")),
        400 => Err(Erreur::refus(if pourquoi.is_empty() { "portier refuse cet ordre.".to_string() } else { format!("portier refuse : {pourquoi}") })),
        autre => Err(Erreur::panne(format!("portier répond {autre} à {chemin}{}", if pourquoi.is_empty() { String::new() } else { format!(" : {pourquoi}") }))),
    }
}

/// Un ordre : venu de la page, au nom de la personne connectée.
async fn ordonner(r: &Reglages, entetes: &HeaderMap, chemin: &str, mut corps: Value) -> Resultat<Value> {
    if !meme_origine(r, entetes) {
        return Err(Erreur::interdit("Cet ordre ne vient pas de la page d'infra."));
    }
    let Some(session) = connecte(r, entetes).await else {
        return Err(Erreur::interdit("Les accès se règlent au nom d'une personne connectée par portier : personne ne l'est ici."));
    };
    corps["au_nom_de"] = Value::String(session.email);
    appeler(r, chemin, corps).await
}

// --- Les appels de la page ---------------------------------------------------------------------

async fn page(State(r): State<Etat>, entetes: HeaderMap) -> Json<Value> {
    let ((etat, raison, rapport), portail, session) = tokio::join!(lire_lookout(&r), portail(&r), connecte(&r, &entetes));
    Json(json!({
        "infra": crate::VERSION,
        "lookout": { "etat": etat, "raison": raison },
        "rapport": rapport,
        "portier": portail.is_some(),
        "portail": portail.unwrap_or_default(),
        "moi": session.as_ref().map(|s| s.email.clone()),
        "peut_regler": session.is_some_and(|s| s.proprietaire),
    }))
}

#[derive(Deserialize)]
struct Cible {
    hote: String,
}

/// Le détail des accès d'une adresse. Les comptes invités sont des données personnelles : on ne les montre
/// qu'à qui peut les régler.
async fn acces(State(r): State<Etat>, entetes: HeaderMap, Query(q): Query<Cible>) -> Resultat<Json<Value>> {
    if !connecte(&r, &entetes).await.is_some_and(|s| s.proprietaire) {
        return Err(Erreur::interdit("Seul le propriétaire de portier voit et règle les accès."));
    }
    let v = appeler(&r, "/lire", json!({ "hotes": [hote(&q.hote)?] })).await?;
    match v["apps"].as_array().and_then(|a| a.first()) {
        Some(app) if app.is_object() => Ok(Json(app.clone())),
        _ => Err(Erreur::panne("portier : réponse inattendue à /lire.")),
    }
}

#[derive(Deserialize)]
struct Reglage {
    hote: String,
    protegee: bool,
}

async fn proteger(State(r): State<Etat>, entetes: HeaderMap, Json(q): Json<Reglage>) -> Resultat<Json<Value>> {
    let h = hote(&q.hote)?;
    ordonner(&r, &entetes, "/apps/proteger", json!({ "hote": h, "protegee": q.protegee })).await?;
    Ok(Json(json!({ "message": if q.protegee { format!("{h} est protégée : il faut être invité pour y entrer.") } else { format!("{h} est ouverte à tous.") } })))
}

#[derive(Deserialize)]
struct Compte {
    hote: String,
    email: String,
}

fn email(e: &str) -> Resultat<String> {
    let e = e.trim().to_lowercase();
    let plausible = e.len() <= 254 && e.split_once('@').is_some_and(|(avant, apres)| !avant.is_empty() && apres.contains('.')) && e.chars().all(|c| c.is_ascii_graphic());
    if plausible { Ok(e) } else { Err(Erreur::refus("Ce n'est pas une adresse e-mail.")) }
}

async fn ajouter(State(r): State<Etat>, entetes: HeaderMap, Json(q): Json<Compte>) -> Resultat<Json<Value>> {
    let (h, e) = (hote(&q.hote)?, email(&q.email)?);
    ordonner(&r, &entetes, "/acces/ajouter", json!({ "hote": h, "email": e })).await?;
    Ok(Json(json!({ "message": format!("{e} peut entrer sur {h}.") })))
}

async fn retirer(State(r): State<Etat>, entetes: HeaderMap, Json(q): Json<Compte>) -> Resultat<Json<Value>> {
    let (h, e) = (hote(&q.hote)?, email(&q.email)?);
    ordonner(&r, &entetes, "/acces/retirer", json!({ "hote": h, "email": e })).await?;
    Ok(Json(json!({ "message": format!("{e} ne peut plus entrer sur {h}.") })))
}

#[derive(Deserialize)]
struct Invitation {
    hote: String,
    #[serde(default)]
    note: String,
}

async fn inviter(State(r): State<Etat>, entetes: HeaderMap, Json(q): Json<Invitation>) -> Resultat<Json<Value>> {
    let h = hote(&q.hote)?;
    let note: String = q.note.trim().chars().take(80).collect();
    let v = ordonner(&r, &entetes, "/invitations", json!({ "hote": h, "note": note })).await?;
    let Some(lien) = v["lien"].as_str() else { return Err(Erreur::panne("portier : pas de lien dans la réponse à /invitations.")) };
    Ok(Json(json!({ "message": format!("Lien d'invitation créé pour {h}. Il n'est montré que cette fois."), "lien": lien })))
}

#[derive(Deserialize)]
struct Retrait {
    hote: String,
    id: String,
}

async fn retirer_invitation(State(r): State<Etat>, entetes: HeaderMap, Json(q): Json<Retrait>) -> Resultat<Json<Value>> {
    let h = hote(&q.hote)?;
    ordonner(&r, &entetes, "/invitations/retirer", json!({ "hote": h, "id": q.id })).await?;
    Ok(Json(json!({ "message": "Invitation retirée." })))
}
