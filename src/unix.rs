//! Une requête HTTP sur un socket Unix : c'est par là que lookout et portier répondent aux outils de la machine.

use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper_util::rt::TokioIo;
use std::path::Path;
use std::time::Duration;

/// Rend le code et le corps. Une erreur dit pourquoi le socket n'a pas répondu.
pub async fn requete(socket: &Path, methode: &str, chemin: &str, corps: Option<&serde_json::Value>, delai: Duration) -> Result<(u16, Vec<u8>), String> {
    let travail = async {
        let flux = tokio::net::UnixStream::connect(socket).await.map_err(|e| e.to_string())?;
        let (mut envoi, connexion) = hyper::client::conn::http1::handshake(TokioIo::new(flux)).await.map_err(|e| e.to_string())?;
        tokio::spawn(connexion);
        let octets = corps.map(|c| serde_json::to_vec(c).unwrap_or_default()).unwrap_or_default();
        let mut q = hyper::Request::builder().method(methode).uri(chemin).header("host", "localhost").header("connection", "close");
        if corps.is_some() {
            q = q.header("content-type", "application/json");
        }
        let reponse = envoi.send_request(q.body(Full::new(Bytes::from(octets))).map_err(|e| e.to_string())?).await.map_err(|e| e.to_string())?;
        let code = reponse.status().as_u16();
        let corps = reponse.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes().to_vec();
        Ok((code, corps))
    };
    tokio::time::timeout(delai, travail).await.map_err(|_| format!("pas de réponse en {} s", delai.as_secs()))?
}
