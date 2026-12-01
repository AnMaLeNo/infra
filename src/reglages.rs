//! Les réglages : ce qui se règle une fois par machine. Rien n'y est par app.

use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Reglages {
    /// Où le front écoute (`127.0.0.1:3160`). Seul le proxy de la machine doit pouvoir joindre cette adresse.
    pub ecoute: String,
    pub lookout: Lookout,
    /// portier, s'il est installé : sans lui, la page montre ce qui tourne, sans les accès.
    pub portier: Option<Portier>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Lookout {
    /// Le socket Unix de l'API de lookout.
    pub socket: PathBuf,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Portier {
    /// Le socket Unix de l'API locale de portier.
    pub socket: PathBuf,
    /// Le nom sous lequel ce front est servi (`infra.exemple.com`). C'est pour ce nom-là, et pour lui seul, que
    /// portier reconnaît la session de la personne : un cookie pris sur une autre app ne vaut rien ici.
    pub hote: String,
}

/// Un nom d'hôte, avec un port s'il y en a un (`infra.exemple.com`, `127.0.0.1:3962` pour un essai).
pub fn hote_valide(hote: &str) -> bool {
    let (nom, port) = hote.rsplit_once(':').map_or((hote, None), |(n, p)| (n, Some(p)));
    !nom.is_empty()
        && nom.len() <= 253
        && nom.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && !nom.starts_with(['.', '-'])
        && port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.chars().all(|c| c.is_ascii_digit()))
}

impl Reglages {
    /// Où chercher les réglages : `INFRA_REGLAGES`, puis `~/.config/infra/infra.toml`, puis `/etc/infra/infra.toml`.
    pub fn fichier() -> Option<PathBuf> {
        if let Some(f) = std::env::var_os("INFRA_REGLAGES") {
            return Some(PathBuf::from(f));
        }
        let mut candidats = Vec::new();
        if let Some(h) = std::env::var_os("HOME") {
            candidats.push(PathBuf::from(h).join(".config/infra/infra.toml"));
        }
        candidats.push(PathBuf::from("/etc/infra/infra.toml"));
        candidats.into_iter().find(|c| c.is_file())
    }

    pub fn lire(fichier: &Path) -> Result<Reglages, String> {
        let texte = std::fs::read_to_string(fichier).map_err(|e| format!("{} : {e}", fichier.display()))?;
        Reglages::analyser(&texte).map_err(|e| format!("{} : {e}", fichier.display()))
    }

    pub fn analyser(texte: &str) -> Result<Reglages, String> {
        let r: Reglages = toml::from_str(texte).map_err(|e| e.to_string())?;
        if r.ecoute.parse::<std::net::SocketAddr>().is_err() {
            return Err(format!("ecoute = \"{}\" n'est pas une adresse ip:port", r.ecoute));
        }
        if let Some(p) = &r.portier
            && !hote_valide(&p.hote)
        {
            return Err(format!("[portier] hote = \"{}\" n'est pas un nom d'hôte", p.hote));
        }
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::Reglages;

    #[test]
    fn reglages() {
        let r = Reglages::analyser("ecoute = \"127.0.0.1:3160\"\n[lookout]\nsocket = \"/x/lookout.sock\"\n").unwrap();
        assert!(r.portier.is_none());
        let r = Reglages::analyser("ecoute = \"127.0.0.1:3160\"\n[lookout]\nsocket = \"/x/l.sock\"\n[portier]\nsocket = \"/x/p.sock\"\nhote = \"infra.exemple.com\"\n").unwrap();
        assert_eq!(r.portier.unwrap().hote, "infra.exemple.com");
        // Une clé inconnue, une écoute qui n'en est pas une, un portier sans nom d'hôte ou avec un nom impossible : refusés.
        assert!(Reglages::analyser("ecoute = \"127.0.0.1:3160\"\nbonus = 1\n[lookout]\nsocket = \"/x\"\n").is_err());
        assert!(Reglages::analyser("ecoute = \"ici\"\n[lookout]\nsocket = \"/x\"\n").is_err());
        assert!(Reglages::analyser("ecoute = \"127.0.0.1:1\"\n[lookout]\nsocket = \"/x\"\n[portier]\nsocket = \"/p\"\nhote = \"a b\"\n").is_err());
        assert!(Reglages::analyser("ecoute = \"127.0.0.1:1\"\n[lookout]\nsocket = \"/x\"\n[portier]\nsocket = \"/p\"\n").is_err());
    }
}
