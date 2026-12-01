//! Config statique de Traefik : les middlewares de host.yaml → traefik.middlewares arrivent sur les points d'entrée.
use indexmap::IndexMap;
use infra::config;
use infra::stack::render_static;
use serde_yaml::Value;

mod common;

fn rendu(fichier: &str, middlewares: &[&str]) -> Value {
    let texte = std::fs::read_to_string(format!("{}/stack/traefik/{fichier}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let env = IndexMap::from([
        ("PRIVATE_ZONE".to_string(), "pi.example.com".to_string()),
        ("ACME_EMAIL".to_string(), "a@b.c".to_string()),
        ("TRAEFIK_ENTRYPOINT_MIDDLEWARES".to_string(), serde_json::to_string(middlewares).unwrap()),
    ]);
    serde_yaml::from_str(&render_static(&texte, &env)).unwrap()
}

fn middlewares(v: &Value, entree: &str) -> Vec<String> {
    v["entryPoints"][entree]["http"]["middlewares"].as_sequence().unwrap().iter().map(|m| m.as_str().unwrap().to_string()).collect()
}

#[test]
fn middlewares_sur_les_points_d_entree() {
    let v = rendu("traefik.cloudflare-tunnel.yml", &["portier@file"]);
    assert_eq!(middlewares(&v, "tailnet"), ["portier@file"]);
    assert_eq!(middlewares(&v, "tunnel"), ["portier@file"]);
    // la redirection http → https n'en a pas besoin
    assert!(v["entryPoints"]["tailnet-http"]["http"].get("middlewares").is_none());
    assert_eq!(v["entryPoints"]["tunnel"]["forwardedHeaders"]["trustedIPs"][0], "172.16.0.0/12");

    let v = rendu("traefik.direct.yml", &["portier@file"]);
    assert_eq!(middlewares(&v, "tailnet"), ["portier@file"]);
    assert_eq!(middlewares(&v, "websecure"), ["portier@file"]);
}

#[test]
fn aucun_middleware_par_defaut() {
    for f in ["traefik.cloudflare-tunnel.yml", "traefik.direct.yml"] {
        let v = rendu(f, &[]);
        assert!(middlewares(&v, "tailnet").is_empty());
    }
    let _e = common::env();
    assert!(config::host().unwrap().traefik.middlewares.is_empty());
}

#[test]
fn nom_de_middleware_verifie() {
    let e = common::env();
    let f = e.config().join("host.yaml");
    let texte = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, texte.replace("middlewares: []", "middlewares: [portier@file]")).unwrap();
    assert_eq!(config::host().unwrap().traefik.middlewares, ["portier@file"]);
    std::fs::write(&f, texte.replace("middlewares: []", "middlewares: [\"a, b\"]")).unwrap();
    assert!(config::host().is_err());
}

fn yaml(fichier: &str) -> Value {
    serde_yaml::from_str(&std::fs::read_to_string(format!("{}/stack/traefik/{fichier}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

#[test]
fn api_de_traefik_pour_lookout() {
    // un point d'entrée à part, sans les middlewares d'entrée : portier ne doit pas fermer l'API à lookout
    for f in ["traefik.cloudflare-tunnel.yml", "traefik.direct.yml"] {
        let v = rendu(f, &["portier@file"]);
        assert_eq!(v["entryPoints"]["lookout"]["address"], ":8099");
        assert!(v["entryPoints"]["lookout"].get("http").is_none());
        assert_eq!(v["api"]["dashboard"], true);
    }
    // publié sur l'hôte seulement, avec le fichier des comptes monté
    let c = yaml("docker-compose.yml");
    let liste = |cle: &str| c["services"]["traefik"][cle].as_sequence().unwrap().iter().map(|p| p.as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert!(liste("ports").contains(&"127.0.0.1:8099:8099".to_string()));
    assert!(liste("volumes").iter().any(|m| m.ends_with("/lookout.htpasswd:/etc/traefik/lookout.htpasswd:ro")));
    // le routeur : l'API seulement, sur ce point d'entrée seulement, derrière le mot de passe
    let d = yaml("dynamic/lookout.yml");
    let r = &d["http"]["routers"]["lookout"];
    assert_eq!(r["service"], "api@internal");
    assert_eq!(r["entryPoints"].as_sequence().unwrap().len(), 1);
    assert_eq!(r["entryPoints"][0], "lookout");
    assert_eq!(r["middlewares"][0], "lookout-acces");
    assert_eq!(d["http"]["middlewares"]["lookout-acces"]["basicAuth"]["usersFile"], "/etc/traefik/lookout.htpasswd");
}

#[test]
fn mot_de_passe_de_lookout() {
    use std::os::unix::fs::PermissionsExt;
    // la forme htpasswd {SHA} : vecteur connu
    assert_eq!(infra::stack::htpasswd("lookout", "password"), "lookout:{SHA}W6ph5Mm5Pz8GgiULbPgzG37mj9g=");

    let d = tempfile::tempdir().unwrap();
    assert!(infra::stack::lookout_access(d.path()).unwrap());
    let clair = std::fs::read_to_string(d.path().join("lookout.motdepasse")).unwrap();
    let (compte, secret) = clair.trim().split_once(':').unwrap();
    assert_eq!(compte, "lookout");
    assert_eq!(secret.len(), 64);
    assert_eq!(std::fs::read_to_string(d.path().join("lookout.htpasswd")).unwrap().trim(), infra::stack::htpasswd("lookout", secret));
    for f in ["lookout.motdepasse", "lookout.htpasswd"] {
        assert_eq!(std::fs::metadata(d.path().join(f)).unwrap().permissions().mode() & 0o777, 0o640);
    }
    // tiré une fois, puis conservé : relancer ne change rien (lookout garde son réglage)
    assert!(!infra::stack::lookout_access(d.path()).unwrap());
    assert_eq!(std::fs::read_to_string(d.path().join("lookout.motdepasse")).unwrap(), clair);
    // un fichier des comptes perdu est réécrit avec le même mot de passe
    std::fs::remove_file(d.path().join("lookout.htpasswd")).unwrap();
    assert!(infra::stack::lookout_access(d.path()).unwrap());
    assert_eq!(std::fs::read_to_string(d.path().join("lookout.motdepasse")).unwrap(), clair);
}
