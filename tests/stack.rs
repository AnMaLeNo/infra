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
