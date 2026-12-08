//! Les pièces du dépôt et leur filière, selon la même règle que `generer`
//! (`NOM` et `FICHIERS` dans `atelier/generer.py`).

use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Fichier source de chaque filière, dans l'ordre de `FICHIERS`.
pub(crate) const FICHIERS: [(&str, Filiere); 2] = [
    ("piece.py", Filiere::Build123d),
    ("scene.py", Filiere::Blender),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Filiere {
    Build123d,
    Blender,
    /// `piece.py` et `scene.py` dans le même dossier : `generer` refuse la pièce (erreur d'usage).
    Deux,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Piece {
    pub nom: String,
    pub filiere: Filiere,
}

/// Les pièces générables, triées par nom, et les dossiers écartés faute d'un nom conforme.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Inventaire {
    pub pieces: Vec<Piece>,
    pub ecartes: Vec<String>,
}

/// Règle de nom de `generer` : `[a-z][a-z0-9_]*`, en entier.
pub fn nom_valide(nom: &str) -> bool {
    let mut lettres = nom.bytes();
    lettres.next().is_some_and(|b| b.is_ascii_lowercase())
        && lettres.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Les dossiers de `pieces/` qui portent `piece.py` ou `scene.py`, comme `inventaire()` de
/// `generer`. Sans dossier `pieces/` lisible, l'inventaire est vide.
pub fn inventaire(racine: &Path) -> Inventaire {
    let mut trouves: BTreeMap<String, Vec<Filiere>> = BTreeMap::new();
    let pieces = racine.join("pieces");
    let dossiers = match fs::read_dir(&pieces) {
        Ok(dossiers) => dossiers,
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                crate::tracer_une_fois(&pieces, &e);
            }
            return Inventaire::default();
        }
    };
    for dossier in dossiers.flatten() {
        let chemin = dossier.path();
        let nom = dossier.file_name().to_string_lossy().into_owned();
        for (fichier, filiere) in FICHIERS {
            if chemin.join(fichier).is_file() {
                trouves.entry(nom.clone()).or_default().push(filiere);
            }
        }
    }
    let mut resultat = Inventaire::default();
    for (nom, filieres) in trouves {
        if !nom_valide(&nom) {
            resultat.ecartes.push(nom);
            continue;
        }
        let filiere = match filieres.as_slice() {
            [une] => *une,
            _ => Filiere::Deux,
        };
        resultat.pieces.push(Piece { nom, filiere });
    }
    resultat
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{dossier_jetable, fixtures};
    use std::path::PathBuf;

    fn noms(cle: &str) -> Vec<String> {
        let texte = fs::read_to_string(fixtures().join("noms.json")).unwrap();
        let cas: serde_json::Value = serde_json::from_str(&texte).unwrap();
        cas[cle]
            .as_array()
            .unwrap()
            .iter()
            .map(|nom| nom.as_str().unwrap().to_owned())
            .collect()
    }

    /// Un nom utilisable comme un seul dossier de `pieces/`.
    fn simple_dossier(nom: &str) -> bool {
        !nom.is_empty() && !nom.contains('/') && nom != "." && nom != ".."
    }

    #[test]
    fn la_regle_de_nom_suit_les_cas_communs() {
        let valides = noms("valides");
        let invalides = noms("invalides");
        assert!(!valides.is_empty() && !invalides.is_empty());
        for nom in valides {
            assert!(nom_valide(&nom), "{nom:?} devrait être valide");
        }
        for nom in invalides {
            assert!(!nom_valide(&nom), "{nom:?} devrait être invalide");
        }
    }

    fn piece(racine: &Path, nom: &str, fichier: &str) {
        let dossier = racine.join("pieces").join(nom);
        fs::create_dir_all(&dossier).unwrap();
        fs::write(dossier.join(fichier), "").unwrap();
    }

    #[test]
    fn l_inventaire_liste_les_noms_conformes_et_ecarte_les_autres() {
        let racine = dossier_jetable("inventaire");
        let valides = noms("valides");
        for nom in &valides {
            piece(&racine, nom, "piece.py");
        }
        let invalides: Vec<String> = noms("invalides")
            .into_iter()
            .filter(|nom| simple_dossier(nom))
            .collect();
        for nom in &invalides {
            piece(&racine, nom, "scene.py");
        }
        let trouve = inventaire(&racine);
        let mut attendus = valides.clone();
        attendus.sort();
        let listes: Vec<&str> = trouve.pieces.iter().map(|p| p.nom.as_str()).collect();
        assert_eq!(listes, attendus);
        assert!(
            trouve
                .pieces
                .iter()
                .all(|p| p.filiere == Filiere::Build123d)
        );
        let mut ecartes = invalides.clone();
        ecartes.sort();
        assert_eq!(trouve.ecartes, ecartes);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn la_filiere_vient_du_fichier_source() {
        let racine = dossier_jetable("filieres");
        piece(&racine, "gachette", "piece.py");
        piece(&racine, "vase", "scene.py");
        piece(&racine, "double", "piece.py");
        piece(&racine, "double", "scene.py");
        fs::create_dir_all(racine.join("pieces/vide")).unwrap();
        fs::create_dir_all(racine.join("pieces/dossier/piece.py")).unwrap();
        fs::write(racine.join("pieces/notes.md"), "").unwrap();
        let trouve = inventaire(&racine);
        let attendu = [
            ("double", Filiere::Deux),
            ("gachette", Filiere::Build123d),
            ("vase", Filiere::Blender),
        ];
        let obtenu: Vec<(&str, Filiere)> = trouve
            .pieces
            .iter()
            .map(|p| (p.nom.as_str(), p.filiere))
            .collect();
        assert_eq!(obtenu, attendu);
        assert!(trouve.ecartes.is_empty());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_dossier_pieces_illisible_donne_un_inventaire_vide_et_se_trace() {
        use std::os::unix::fs::PermissionsExt;
        let racine = dossier_jetable("pieces-illisible");
        piece(&racine, "gachette", "piece.py");
        let pieces = racine.join("pieces");
        fs::set_permissions(&pieces, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read_dir(&pieces).is_ok() {
            eprintln!("sauté : un dossier en 000 reste lisible (super-utilisateur)");
        } else {
            assert_eq!(inventaire(&racine), Inventaire::default());
            let refus = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
            assert!(!crate::tracer_une_fois(&pieces, &refus), "déjà tracée");
        }
        fs::set_permissions(&pieces, fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn sans_dossier_pieces_l_inventaire_est_vide() {
        let racine: PathBuf = dossier_jetable("sans-pieces-inventaire");
        assert_eq!(inventaire(&racine), Inventaire::default());
        fs::remove_dir_all(racine).unwrap();
    }
}
