//! Les pièces du dépôt et leur filière, selon la même règle que `generer`
//! (`NOM` et `FICHIERS` dans `atelier/generer.py`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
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

/// Longueur maximale d'un nom de pièce créé depuis l'IDE (évite `ENAMETOOLONG` sur `out/<nom>.json.tmp`).
pub const NOM_MAX: usize = 64;

/// Filière acceptée à la création d'une pièce : jamais `Filiere::Deux`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FiliereCreation {
    Build123d,
    Blender,
}

/// Pourquoi la création du dossier de la pièce est refusée.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefusDeCreation {
    NomInvalide(String),
    NomTropLong(usize),
    DejaExistante(String),
    PiecesInvalide(String),
    Ecriture(String),
}

impl fmt::Display for RefusDeCreation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RefusDeCreation::NomInvalide(nom) => {
                let apercu: String = nom.chars().take(NOM_MAX).collect();
                write!(f, "nom de pièce invalide : {apercu:?}")
            }
            RefusDeCreation::NomTropLong(max) => write!(f, "nom trop long ({max} caractères max)"),
            RefusDeCreation::DejaExistante(nom) => write!(f, "pièce déjà existante : {nom}"),
            RefusDeCreation::PiecesInvalide(raison) => {
                write!(f, "dossier pieces/ indisponible : {raison}")
            }
            RefusDeCreation::Ecriture(raison) => write!(f, "écriture impossible : {raison}"),
        }
    }
}

fn ecrire_nouveau(chemin: &Path, contenu: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(chemin)?
        .write_all(contenu)
}

/// Crée atomiquement `pieces/<nom>/` avec son fichier source minimal et `NOTES.md`, sans suivre
/// de lien symbolique ni écraser un dossier existant.
pub fn creer_piece(
    racine: &Path,
    nom: &str,
    filiere: FiliereCreation,
) -> Result<(), RefusDeCreation> {
    creer_piece_avec(racine, nom, filiere, ecrire_nouveau)
}

fn creer_piece_avec(
    racine: &Path,
    nom: &str,
    filiere: FiliereCreation,
    ecrire: impl Fn(&Path, &[u8]) -> io::Result<()>,
) -> Result<(), RefusDeCreation> {
    if !nom_valide(nom) {
        return Err(RefusDeCreation::NomInvalide(nom.to_owned()));
    }
    if nom.len() > NOM_MAX {
        return Err(RefusDeCreation::NomTropLong(NOM_MAX));
    }
    let pieces = racine.join("pieces");
    let meta = fs::symlink_metadata(&pieces)
        .map_err(|erreur| RefusDeCreation::PiecesInvalide(erreur.to_string()))?;
    if !meta.file_type().is_dir() {
        return Err(RefusDeCreation::PiecesInvalide(
            "n'est pas un dossier réel".to_owned(),
        ));
    }
    let dossier = pieces.join(nom);
    if let Err(erreur) = fs::create_dir(&dossier) {
        return Err(if erreur.kind() == io::ErrorKind::AlreadyExists {
            RefusDeCreation::DejaExistante(nom.to_owned())
        } else {
            RefusDeCreation::Ecriture(erreur.to_string())
        });
    }
    let (fichier, entete) = match filiere {
        FiliereCreation::Build123d => (
            "piece.py",
            format!("\"\"\"Pièce {nom} (build123d).\"\"\"\n"),
        ),
        FiliereCreation::Blender => ("scene.py", format!("\"\"\"Pièce {nom} (Blender).\"\"\"\n")),
    };
    let notes = format!("# {nom}\n");
    let resultat = ecrire(&dossier.join(fichier), entete.as_bytes())
        .and_then(|()| ecrire(&dossier.join("NOTES.md"), notes.as_bytes()));
    if let Err(erreur) = resultat {
        let _ = fs::remove_dir_all(&dossier);
        return Err(RefusDeCreation::Ecriture(erreur.to_string()));
    }
    Ok(())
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
            crate::tracer_sauf_absent(&pieces, &e);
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

    #[test]
    fn creer_piece_ecrit_le_squelette_minimal_des_deux_filieres() {
        let racine = dossier_jetable("creer-piece");
        fs::create_dir_all(racine.join("pieces")).unwrap();
        creer_piece(&racine, "support", FiliereCreation::Build123d).unwrap();
        creer_piece(&racine, "vase", FiliereCreation::Blender).unwrap();
        assert_eq!(
            fs::read_to_string(racine.join("pieces/support/piece.py")).unwrap(),
            "\"\"\"Pièce support (build123d).\"\"\"\n"
        );
        assert!(!racine.join("pieces/support/scene.py").exists());
        assert_eq!(
            fs::read_to_string(racine.join("pieces/support/NOTES.md")).unwrap(),
            "# support\n"
        );
        assert_eq!(
            fs::read_to_string(racine.join("pieces/vase/scene.py")).unwrap(),
            "\"\"\"Pièce vase (Blender).\"\"\"\n"
        );
        assert!(!racine.join("pieces/vase/piece.py").exists());
        assert_eq!(
            fs::read_to_string(racine.join("pieces/vase/NOTES.md")).unwrap(),
            "# vase\n"
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn creer_piece_refuse_nom_invalide_existant_et_liens_symboliques() {
        use std::os::unix::fs::symlink;
        let racine = dossier_jetable("creer-refus");
        // Sans pieces/ : refusé.
        assert!(matches!(
            creer_piece(&racine, "neuve", FiliereCreation::Build123d),
            Err(RefusDeCreation::PiecesInvalide(_))
        ));
        // pieces/ lien symbolique : refusé.
        let cible = racine.join("cible_pieces");
        fs::create_dir_all(&cible).unwrap();
        symlink(&cible, racine.join("pieces")).unwrap();
        assert!(matches!(
            creer_piece(&racine, "neuve", FiliereCreation::Build123d),
            Err(RefusDeCreation::PiecesInvalide(_))
        ));
        fs::remove_file(racine.join("pieces")).unwrap();
        fs::create_dir_all(racine.join("pieces")).unwrap();

        for mauvais in ["Test", "1a", "a-b", "../x", ""] {
            assert_eq!(
                creer_piece(&racine, mauvais, FiliereCreation::Build123d),
                Err(RefusDeCreation::NomInvalide(mauvais.to_owned())),
                "{mauvais:?}"
            );
        }
        // Dossier vide existant, fichier existant, symlink vers dossier ou cassé.
        fs::create_dir_all(racine.join("pieces/vide")).unwrap();
        fs::write(racine.join("pieces/fichier"), "").unwrap();
        symlink(&cible, racine.join("pieces/lien")).unwrap();
        symlink(racine.join("absent"), racine.join("pieces/casse")).unwrap();
        for pris in ["vide", "fichier", "lien", "casse"] {
            assert_eq!(
                creer_piece(&racine, pris, FiliereCreation::Build123d),
                Err(RefusDeCreation::DejaExistante(pris.to_owned())),
                "{pris}"
            );
        }
        assert!(racine.join("pieces/vide").is_dir());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn creer_piece_supprime_le_dossier_si_une_ecriture_echoue() {
        let racine = dossier_jetable("creer-rollback");
        fs::create_dir_all(racine.join("pieces")).unwrap();
        let echec_source = creer_piece_avec(
            &racine,
            "rate_source",
            FiliereCreation::Build123d,
            |_, _| Err(io::Error::other("disque plein")),
        );
        assert!(matches!(echec_source, Err(RefusDeCreation::Ecriture(_))));
        assert!(!racine.join("pieces/rate_source").exists());

        let echec_notes = creer_piece_avec(
            &racine,
            "rate_notes",
            FiliereCreation::Build123d,
            |chemin, contenu| {
                if chemin.file_name().is_some_and(|n| n == "NOTES.md") {
                    return Err(io::Error::other("notes refusées"));
                }
                ecrire_nouveau(chemin, contenu)
            },
        );
        assert!(matches!(echec_notes, Err(RefusDeCreation::Ecriture(_))));
        assert!(!racine.join("pieces/rate_notes").exists());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn filiere_creation_refuse_deux_en_json_et_creer_piece_borne_la_longueur() {
        assert_eq!(
            serde_json::from_str::<FiliereCreation>(r#""build123d""#).unwrap(),
            FiliereCreation::Build123d
        );
        assert_eq!(
            serde_json::from_str::<FiliereCreation>(r#""blender""#).unwrap(),
            FiliereCreation::Blender
        );
        assert!(serde_json::from_str::<FiliereCreation>(r#""deux""#).is_err());
        assert!(serde_json::from_str::<FiliereCreation>(r#""autre""#).is_err());

        let racine = dossier_jetable("creer-trop-long");
        fs::create_dir_all(racine.join("pieces")).unwrap();
        let trop_long = "a".repeat(NOM_MAX + 1);
        assert_eq!(
            creer_piece(&racine, &trop_long, FiliereCreation::Build123d),
            Err(RefusDeCreation::NomTropLong(NOM_MAX))
        );
        assert!(!racine.join("pieces").join(&trop_long).exists());
        fs::remove_dir_all(racine).unwrap();
    }
}
