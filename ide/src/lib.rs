//! Cœur de l'IDE de l'atelier : modules purs, testés sans le runtime Tauri.

pub mod affichage;
pub mod bambu;
pub mod cotes;
pub mod etat;
pub mod inventaire;
pub mod preferences;
pub mod runs;
pub mod surveillance;
pub mod terminal;

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Fichiers et genres d'erreur déjà tracés : une relecture toutes les 2 s ne répète pas la ligne.
static DEJA_TRACEES: Mutex<BTreeSet<(PathBuf, String)>> = Mutex::new(BTreeSet::new());

/// Le contenu du `mutex`, même empoisonné par un fil qui a paniqué.
pub fn verrouiller<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Trace sur stderr une erreur de lecture, une fois par fichier et par genre d'erreur ; vrai si
/// elle vient d'être tracée.
pub fn tracer_une_fois(chemin: &Path, erreur: &io::Error) -> bool {
    let cle = (chemin.to_path_buf(), format!("{:?}", erreur.kind()));
    let nouvelle = verrouiller(&DEJA_TRACEES).insert(cle);
    if nouvelle {
        eprintln!("ide : {} illisible : {erreur}", chemin.display());
    }
    nouvelle
}

/// Trace une erreur de lecture comme `tracer_une_fois`, sauf un fichier absent, cas ordinaire ;
/// vrai si elle vient d'être tracée.
pub fn tracer_sauf_absent(chemin: &Path, erreur: &io::Error) -> bool {
    erreur.kind() != io::ErrorKind::NotFound && tracer_une_fois(chemin, erreur)
}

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

/// Premier fichier exécutable `nom` des seuls dossiers absolus de `path`.
pub fn trouver(path: Option<&OsStr>, nom: &str) -> Option<PathBuf> {
    std::env::split_paths(path?)
        .filter(|dossier| dossier.is_absolute())
        .map(|dossier| dossier.join(nom))
        .find(|chemin| {
            std::fs::metadata(chemin)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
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

    /// Sortie de référence lue par le banc d'écran : écrite si elle manque, comparée sinon. Changée
    /// exprès : supprimer le fichier et relancer.
    pub(crate) fn comparer_a_la_reference(fichier: &Path, texte: &str) {
        match fs::read_to_string(fichier) {
            Ok(ecrit) => assert_eq!(
                ecrit,
                texte,
                "{} diffère : le supprimer pour le réécrire",
                fichier.display()
            ),
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::write(fichier, texte).unwrap(),
            Err(e) => panic!("{} : {e}", fichier.display()),
        }
    }

    fn faux_depot(racine: &Path) {
        fs::create_dir_all(racine.join("pieces/gachette")).unwrap();
        fs::create_dir_all(racine.join("atelier")).unwrap();
        fs::write(racine.join("atelier/generer.py"), "").unwrap();
    }

    #[test]
    fn une_erreur_se_trace_une_fois_par_fichier_et_par_genre() {
        let chemin = Path::new("/nulle-part/tracee.lock");
        let refus = io::Error::from(io::ErrorKind::PermissionDenied);
        assert!(tracer_une_fois(chemin, &refus));
        assert!(!tracer_une_fois(chemin, &refus));
        assert!(tracer_une_fois(
            chemin,
            &io::Error::from(io::ErrorKind::IsADirectory)
        ));
        assert!(tracer_une_fois(Path::new("/nulle-part/autre.lock"), &refus));
    }

    #[test]
    fn un_fichier_absent_ne_se_trace_pas() {
        let chemin = Path::new("/nulle-part/sauf-absent.json");
        let absent = io::Error::from(io::ErrorKind::NotFound);
        assert!(!tracer_sauf_absent(chemin, &absent));
        let refus = io::Error::from(io::ErrorKind::PermissionDenied);
        assert!(tracer_sauf_absent(chemin, &refus));
        assert!(!tracer_sauf_absent(chemin, &refus), "une fois");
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
