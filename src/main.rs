//! La ligne de commande d'infra.

use infra::reglages::Reglages;
use std::process::ExitCode;

const USAGE: &str = "infra : ce qui tourne en production sur cette machine, et qui peut y entrer

    infra serve       le front web, à l'écoute réglée dans infra.toml
    infra --version

Les réglages : $INFRA_REGLAGES, puis ~/.config/infra/infra.toml, puis /etc/infra/infra.toml.";

#[tokio::main]
async fn main() -> ExitCode {
    let appel: Vec<String> = std::env::args().skip(1).collect();
    match appel.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--version"] | ["-V"] => {
            println!("infra {}", infra::VERSION);
            ExitCode::SUCCESS
        }
        ["serve"] => {
            let Some(fichier) = Reglages::fichier() else {
                eprintln!("aucun réglage trouvé (INFRA_REGLAGES, ~/.config/infra/infra.toml, /etc/infra/infra.toml)");
                return ExitCode::from(2);
            };
            let reglages = match Reglages::lire(&fichier) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
            };
            match infra::serveur::servir(reglages).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
