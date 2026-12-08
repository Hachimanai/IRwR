//! Cœur de l'IDE de l'atelier : modules purs, testés sans le runtime Tauri.

pub mod affichage;
pub mod etat;
pub mod inventaire;
pub mod surveillance;

use std::path::{Path, PathBuf};

/// Racine du dépôt : premier ancêtre de `depart` (lui compris) qui contient `pieces/` et
/// `atelier/generer.py`. `depart` est un chemin absolu, comme le dossier courant.
pub fn racine_du_depot(depart: &Path) -> Option<PathBuf> {
    depart
        .ancestors()
        .find(|dossier| {
            dossier.join("pieces").is_dir() && dossier.join("atelier/generer.py").is_file()
        })
        .map(Path::to_path_buf)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    /// Cas communs à pytest et cargo test.
    pub(crate) fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/contrat")
    }

    /// Dossier jetable propre à un test, vidé à sa création.
    pub(crate) fn dossier_jetable(nom: &str) -> PathBuf {
        let dossier = std::env::temp_dir().join(format!("ide-{}-{nom}", std::process::id()));
        let _ = fs::remove_dir_all(&dossier);
        fs::create_dir_all(&dossier).unwrap();
        dossier
    }

    fn faux_depot(racine: &Path) {
        fs::create_dir_all(racine.join("pieces/gachette")).unwrap();
        fs::create_dir_all(racine.join("atelier")).unwrap();
        fs::write(racine.join("atelier/generer.py"), "").unwrap();
    }

    #[test]
    fn trouve_la_racine_depuis_un_sous_dossier() {
        let racine = dossier_jetable("sous-dossier");
        faux_depot(&racine);
        let ide = racine.join("ide/src");
        fs::create_dir_all(&ide).unwrap();
        assert_eq!(racine_du_depot(&ide), Some(racine.clone()));
        assert_eq!(racine_du_depot(&racine), Some(racine.clone()));
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn prend_le_premier_ancetre_qui_convient() {
        let externe = dossier_jetable("emboite");
        faux_depot(&externe);
        let interne = externe.join("pieces/gachette/copie");
        faux_depot(&interne);
        assert_eq!(racine_du_depot(&interne.join("ide")), Some(interne.clone()));
        fs::remove_dir_all(externe).unwrap();
    }

    #[test]
    fn refuse_un_dossier_sans_generer_ni_pieces() {
        let sans_generer = dossier_jetable("sans-generer");
        fs::create_dir_all(sans_generer.join("pieces")).unwrap();
        fs::create_dir_all(sans_generer.join("atelier/generer.py")).unwrap();
        assert_eq!(racine_du_depot(&sans_generer), None);

        let sans_pieces = dossier_jetable("sans-pieces");
        fs::create_dir_all(sans_pieces.join("atelier")).unwrap();
        fs::write(sans_pieces.join("atelier/generer.py"), "").unwrap();
        fs::write(sans_pieces.join("pieces"), "").unwrap();
        assert_eq!(racine_du_depot(&sans_pieces), None);

        fs::remove_dir_all(sans_generer).unwrap();
        fs::remove_dir_all(sans_pieces).unwrap();
    }
}
