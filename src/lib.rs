//! infra : le front de lookout (ce qui tourne en production, par observation) et de portier (qui peut entrer).
//! Il ne déploie rien et ne note rien : il montre ce que lookout lit, et passe à portier les ordres d'accès de
//! la personne connectée.

pub mod reglages;
pub mod serveur;
pub mod unix;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
