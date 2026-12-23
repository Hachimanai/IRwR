//! Préférences de l'écran : dernière pièce affichée, dépli « +6 vues », hauteur et repli du
//! terminal, lots dépliés et disposition 3D des lots, dans le dossier de configuration de
//! l'appli, hors du dépôt. Absentes ou illisibles, elles valent les défauts.

use crate::inventaire::{Entree, FICHIERS, Inventaire};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::SystemTime;

/// Nom du fichier dans le dossier de configuration de l'appli.
pub const FICHIER: &str = "preferences.json";

/// Taille au-delà de laquelle le fichier est tenu pour illisible, en octets.
const TAILLE_MAXIMALE: u64 = 64 * 1024;

/// Hauteur du terminal par défaut, en lignes.
const HAUTEUR_TERMINAL: u16 = 15;

/// Disposition 3D globale des lots : côte à côte sur le plateau, ou coordonnées d'origine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModeLot3d {
    #[default]
    Plateau,
    Origine,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub derniere_piece: Option<String>,
    pub vues_depliees: bool,
    /// Hauteur choisie du terminal en lignes, commune à toutes les pièces.
    pub hauteur_terminal: u16,
    /// Repli choisi du terminal, commun à toutes les pièces ; jamais le repli imposé par la fenêtre.
    pub terminal_replie: bool,
    /// Noms racines des lots dépliés dans la liste.
    pub lots_deplies: Vec<String>,
    /// Disposition 3D choisie pour les lots, commune à tous les lots.
    pub mode_lot_3d: ModeLot3d,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            derniere_piece: None,
            vues_depliees: false,
            hauteur_terminal: HAUTEUR_TERMINAL,
            terminal_replie: false,
            lots_deplies: Vec::new(),
            mode_lot_3d: ModeLot3d::Plateau,
        }
    }
}

/// Les préférences de `fichier` ; absent, les défauts ; illisible (pas un fichier régulier, trop
/// gros, JSON faux), les défauts tracés. Ouvert sans attente.
pub fn lire(fichier: &Path) -> Preferences {
    match lire_le_texte(fichier).and_then(|texte| {
        serde_json::from_slice(&texte).map_err(|e| io::Error::new(ErrorKind::InvalidData, e))
    }) {
        Ok(preferences) => preferences,
        Err(e) => {
            crate::tracer_sauf_absent(fichier, &e);
            Preferences::default()
        }
    }
}

fn lire_le_texte(fichier: &Path) -> io::Result<Vec<u8>> {
    let ouvert = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(fichier)?;
    let meta = ouvert.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "pas un fichier régulier",
        ));
    }
    if meta.len() > TAILLE_MAXIMALE {
        return Err(io::Error::new(ErrorKind::FileTooLarge, "trop gros"));
    }
    let mut texte = Vec::new();
    ouvert.take(TAILLE_MAXIMALE + 1).read_to_end(&mut texte)?;
    if texte.len() as u64 > TAILLE_MAXIMALE {
        return Err(io::Error::new(ErrorKind::FileTooLarge, "trop gros"));
    }
    Ok(texte)
}

/// Écrit les préférences par un temporaire neuf du même dossier, puis un renommage ; crée le
/// dossier s'il manque. Un temporaire laissé (lien, tube) est remplacé, jamais suivi.
pub fn ecrire(fichier: &Path, preferences: &Preferences) -> io::Result<()> {
    let dossier = fichier
        .parent()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "fichier sans dossier"))?;
    fs::create_dir_all(dossier)?;
    let temporaire = dossier.join(format!(".{FICHIER}.tmp"));
    let texte = serde_json::to_string_pretty(preferences)
        .map_err(|e| io::Error::new(ErrorKind::InvalidData, e))?
        + "\n";
    match fs::remove_file(&temporaire) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let ecrit = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporaire)
        .and_then(|mut neuf| {
            neuf.write_all(texte.as_bytes())?;
            neuf.sync_all()
        })
        .and_then(|()| fs::rename(&temporaire, fichier));
    if ecrit.is_err() {
        let _ = fs::remove_file(&temporaire);
    }
    ecrit
}

/// Ne garde de `lots` que les noms de `Entree::Lot` présents dans l'inventaire, sans doublon.
pub fn filtrer_lots(lots: &[String], inventaire: &Inventaire) -> Vec<String> {
    let presents: BTreeSet<&str> = inventaire
        .entrees
        .iter()
        .filter_map(|e| match e {
            Entree::Lot { nom, .. } => Some(nom.as_str()),
            _ => None,
        })
        .collect();
    let mut vus = BTreeSet::new();
    lots.iter()
        .filter(|nom| presents.contains(nom.as_str()) && vus.insert(nom.as_str()))
        .cloned()
        .collect()
}

/// Ce que l'écran rouvre : `lots_deplies` assaini sur l'inventaire, dernière sélection si encore
/// présente, sinon l'entrée saine (`Piece`, `Lot`, `Ebauche`) la plus récemment modifiée (repli
/// `Hybride` en dernier recours).
pub fn a_ouvrir(mut lues: Preferences, racine: &Path, inventaire: &Inventaire) -> Preferences {
    lues.lots_deplies = filtrer_lots(&lues.lots_deplies, inventaire);
    let presente = lues
        .derniere_piece
        .as_deref()
        .is_some_and(|cible| inventaire.est_cible_selection(cible));
    if presente {
        return lues;
    }
    let plus_recente = inventaire
        .entrees
        .iter()
        .filter(|e| !matches!(e, Entree::Hybride { .. }))
        .max_by_key(|e| (modifiee_entree(racine, e), Reverse(e.nom())))
        .map(|e| e.nom().to_owned())
        .or_else(|| {
            inventaire
                .entrees
                .iter()
                .find(|e| matches!(e, Entree::Hybride { .. }))
                .map(|e| e.nom().to_owned())
        });
    Preferences {
        derniere_piece: plus_recente,
        ..lues
    }
}

fn modifiee_entree(racine: &Path, entree: &Entree) -> Option<SystemTime> {
    match entree {
        Entree::Piece { nom, .. } => modifiee(racine, nom),
        Entree::Lot { pieces, .. } => pieces.iter().filter_map(|p| modifiee(racine, &p.nom)).max(),
        Entree::Ebauche { nom } => fs::metadata(racine.join("pieces").join(nom).join("NOTES.md"))
            .ok()
            .filter(fs::Metadata::is_file)
            .and_then(|meta| meta.modified().ok()),
        Entree::Hybride { .. } => None,
    }
}

/// Date de modification la plus récente des sources de la pièce, `None` si aucune ne se lit.
fn modifiee(racine: &Path, nom: &str) -> Option<SystemTime> {
    FICHIERS
        .iter()
        .filter_map(|(fichier, _)| {
            fs::metadata(racine.join("pieces").join(nom).join(fichier))
                .ok()
                .filter(fs::Metadata::is_file)
                .and_then(|meta| meta.modified().ok())
        })
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventaire::inventaire;
    use crate::tests::{comparer_a_la_reference, dossier_jetable, fixtures};
    use std::fs::FileTimes;
    use std::time::Duration;

    fn piece(racine: &Path, nom: &str, fichier: &str, il_y_a: u64) {
        let dossier = racine.join("pieces").join(nom);
        fs::create_dir_all(&dossier).unwrap();
        let source = fs::File::create(dossier.join(fichier)).unwrap();
        let date = SystemTime::now() - Duration::from_secs(il_y_a);
        source
            .set_times(FileTimes::new().set_modified(date))
            .unwrap();
    }

    fn depot(nom: &str) -> std::path::PathBuf {
        let racine = dossier_jetable(nom);
        piece(&racine, "ancienne", "piece.py", 3000);
        piece(&racine, "recente", "scene.py", 10);
        piece(&racine, "moyenne", "piece.py", 2000);
        racine
    }

    fn ouvrir(racine: &Path, fichier: &Path) -> Preferences {
        a_ouvrir(lire(fichier), racine, &inventaire(racine))
    }

    #[test]
    fn un_fichier_absent_rouvre_la_piece_la_plus_recente() {
        let racine = depot("prefs-absent");
        let fichier = racine.join("config/preferences.json");
        assert_eq!(lire(&fichier), Preferences::default());
        assert_eq!(
            ouvrir(&racine, &fichier),
            Preferences {
                derniere_piece: Some("recente".to_owned()),
                vues_depliees: false,
                ..Preferences::default()
            }
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_fichier_illisible_vaut_les_defauts() {
        let racine = depot("prefs-illisible");
        let fichier = racine.join(FICHIER);
        let defaut = Preferences {
            derniere_piece: Some("recente".to_owned()),
            vues_depliees: false,
            ..Preferences::default()
        };
        for texte in [
            "",
            "{",
            "null",
            "[]",
            "{\"derniere_piece\": 3}",
            "{\"vues_depliees\": \"oui\"}",
            "{\"mode_lot_3d\": \"autre\"}",
            "{\"inconnue\": true}",
        ] {
            fs::write(&fichier, texte).unwrap();
            assert_eq!(lire(&fichier), Preferences::default(), "{texte}");
            assert_eq!(ouvrir(&racine, &fichier), defaut, "{texte}");
        }
        fs::write(&fichier, b"\xff\xfe").unwrap();
        assert_eq!(lire(&fichier), Preferences::default());
        let gros = format!(
            "{{\"derniere_piece\": \"ancienne\"{}}}",
            " ".repeat(TAILLE_MAXIMALE as usize)
        );
        fs::write(&fichier, gros).unwrap();
        assert_eq!(lire(&fichier), Preferences::default(), "trop gros");
        fs::remove_file(&fichier).unwrap();
        fs::create_dir(&fichier).unwrap();
        assert_eq!(ouvrir(&racine, &fichier), defaut, "dossier");
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_fichier_sans_nouveaux_champs_prend_leurs_defauts() {
        let racine = dossier_jetable("prefs-ancien");
        let fichier = racine.join(FICHIER);
        fs::write(
            &fichier,
            "{\"derniere_piece\": \"a\", \"vues_depliees\": true}",
        )
        .unwrap();
        let lues = lire(&fichier);
        assert_eq!(lues.derniere_piece.as_deref(), Some("a"));
        assert!(lues.vues_depliees);
        assert_eq!((lues.hauteur_terminal, lues.terminal_replie), (15, false));
        assert!(lues.lots_deplies.is_empty());
        assert_eq!(lues.mode_lot_3d, ModeLot3d::Plateau);
        fs::write(
            &fichier,
            "{\"hauteur_terminal\": 9, \"terminal_replie\": true, \"mode_lot_3d\": \"origine\"}",
        )
        .unwrap();
        let lues = lire(&fichier);
        assert_eq!((lues.hauteur_terminal, lues.terminal_replie), (9, true));
        assert_eq!(lues.mode_lot_3d, ModeLot3d::Origine);
        assert_eq!(lues.derniere_piece, None);
        for faux in [
            "{\"hauteur_terminal\": -1}",
            "{\"hauteur_terminal\": 1.5}",
            "{\"terminal_replie\": 1}",
        ] {
            fs::write(&fichier, faux).unwrap();
            assert_eq!(lire(&fichier), Preferences::default(), "{faux}");
        }
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_tube_nomme_a_la_place_du_fichier_ne_fige_pas_la_lecture() {
        let racine = dossier_jetable("prefs-tube");
        let fichier = racine.join(FICHIER);
        let chemin = std::ffi::CString::new(fichier.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY : chemin terminé par un zéro, valable le temps de l'appel.
        assert_eq!(unsafe { libc::mkfifo(chemin.as_ptr(), 0o600) }, 0);
        assert_eq!(lire(&fichier), Preferences::default());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn une_piece_disparue_rouvre_la_plus_recente_et_garde_le_depli() {
        let racine = depot("prefs-disparue");
        let fichier = racine.join(FICHIER);
        for citee in ["supprimee", "../recente", "Recente", ""] {
            ecrire(
                &fichier,
                &Preferences {
                    derniere_piece: Some(citee.to_owned()),
                    vues_depliees: true,
                    ..Preferences::default()
                },
            )
            .unwrap();
            assert_eq!(
                ouvrir(&racine, &fichier),
                Preferences {
                    derniere_piece: Some("recente".to_owned()),
                    vues_depliees: true,
                    ..Preferences::default()
                },
                "{citee}"
            );
        }
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn une_piece_presente_se_rouvre() {
        let racine = depot("prefs-presente");
        let fichier = racine.join("config/sous/preferences.json");
        let ecrites = Preferences {
            derniere_piece: Some("ancienne".to_owned()),
            vues_depliees: true,
            ..Preferences::default()
        };
        ecrire(&fichier, &ecrites).unwrap();
        assert_eq!(lire(&fichier), ecrites);
        assert_eq!(ouvrir(&racine, &fichier), ecrites);
        let restes: Vec<_> = fs::read_dir(fichier.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(restes, [FICHIER], "aucun temporaire ne reste");
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn a_ouvrir_assainit_lots_deplies_gere_lots_ebauches_et_hybride_en_dernier_recours() {
        let racine = dossier_jetable("prefs-lots-hybride");
        piece(&racine, "cadeau/socle", "piece.py", 100);
        piece(&racine, "cadeau/boulon", "piece.py", 5);
        piece(&racine, "solo", "piece.py", 50);
        // Hybride encore plus récente que cadeau/boulon : ignorée tant qu'une entrée saine existe.
        piece(&racine, "hybride", "piece.py", 1);
        piece(&racine, "hybride/sous", "piece.py", 1);
        let inv = inventaire(&racine);
        let lues = Preferences {
            derniere_piece: None,
            lots_deplies: vec![
                "cadeau".into(),
                "disparu".into(),
                "../x".into(),
                "cadeau".into(),
                "solo".into(),
            ],
            mode_lot_3d: ModeLot3d::Origine,
            ..Preferences::default()
        };
        let ouverte = a_ouvrir(lues, &racine, &inv);
        assert_eq!(ouverte.derniere_piece.as_deref(), Some("cadeau"));
        assert_eq!(ouverte.lots_deplies, vec!["cadeau"]);
        assert_eq!(ouverte.mode_lot_3d, ModeLot3d::Origine);

        // Une sous-pièce notée reste ouverte telle quelle.
        let sous = a_ouvrir(
            Preferences {
                derniere_piece: Some("cadeau/socle".into()),
                ..Preferences::default()
            },
            &racine,
            &inv,
        );
        assert_eq!(sous.derniere_piece.as_deref(), Some("cadeau/socle"));

        // Hybride seule : repli en dernier recours par ordre alphabétique.
        let seul = dossier_jetable("prefs-hybride-seule");
        piece(&seul, "hyb_b", "piece.py", 1);
        piece(&seul, "hyb_b/sous", "piece.py", 1);
        piece(&seul, "hyb_a", "piece.py", 500);
        piece(&seul, "hyb_a/sous", "piece.py", 500);
        assert_eq!(
            a_ouvrir(Preferences::default(), &seul, &inventaire(&seul)).derniere_piece,
            Some("hyb_a".into())
        );

        // Ébauche la plus récente choisie par mtime de NOTES.md.
        let eb = dossier_jetable("prefs-ebauche");
        piece(&eb, "ancienne", "piece.py", 500);
        piece(&eb, "brouillon", "NOTES.md", 2);
        assert_eq!(
            a_ouvrir(Preferences::default(), &eb, &inventaire(&eb)).derniere_piece,
            Some("brouillon".into())
        );
        fs::remove_dir_all(racine).unwrap();
        fs::remove_dir_all(seul).unwrap();
        fs::remove_dir_all(eb).unwrap();
    }

    #[test]
    fn la_plus_recente_se_departage_par_le_nom_et_un_depot_vide_ne_rouvre_rien() {
        let racine = dossier_jetable("prefs-egalite");
        let date = SystemTime::now() - Duration::from_secs(60);
        for nom in ["b", "a", "c"] {
            let dossier = racine.join("pieces").join(nom);
            fs::create_dir_all(&dossier).unwrap();
            fs::File::create(dossier.join("piece.py"))
                .unwrap()
                .set_times(FileTimes::new().set_modified(date))
                .unwrap();
        }
        let lues = Preferences::default();
        let inv = inventaire(&racine);
        assert_eq!(
            a_ouvrir(lues.clone(), &racine, &inv).derniere_piece,
            Some("a".to_owned())
        );
        assert_eq!(
            a_ouvrir(lues.clone(), &racine, &Inventaire::default()),
            lues
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn une_piece_a_deux_sources_prend_la_plus_recente_des_deux() {
        let racine = depot("prefs-deux");
        piece(&racine, "double", "piece.py", 5000);
        piece(&racine, "double", "scene.py", 1);
        let ouverte = ouvrir(&racine, &racine.join(FICHIER));
        assert_eq!(ouverte.derniere_piece.as_deref(), Some("double"));
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_temporaire_laisse_est_remplace_sans_etre_suivi() {
        let racine = dossier_jetable("prefs-temporaire");
        let fichier = racine.join(FICHIER);
        let cible = racine.join("cible");
        fs::write(&cible, "intacte").unwrap();
        let temporaire = racine.join(format!(".{FICHIER}.tmp"));
        std::os::unix::fs::symlink(&cible, &temporaire).unwrap();
        let ecrites = Preferences {
            derniere_piece: Some("a".to_owned()),
            vues_depliees: true,
            ..Preferences::default()
        };
        ecrire(&fichier, &ecrites).unwrap();
        assert_eq!(fs::read_to_string(&cible).unwrap(), "intacte");
        assert_eq!(lire(&fichier), ecrites);
        let chemin = std::ffi::CString::new(temporaire.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY : chemin terminé par un zéro, valable le temps de l'appel.
        assert_eq!(unsafe { libc::mkfifo(chemin.as_ptr(), 0o600) }, 0);
        ecrire(&fichier, &Preferences::default()).unwrap();
        assert_eq!(lire(&fichier), Preferences::default());
        assert!(!temporaire.exists());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_dossier_nomme_comme_une_source_ne_compte_pas() {
        let racine = dossier_jetable("prefs-dossier-source");
        piece(&racine, "a", "piece.py", 3000);
        piece(&racine, "b", "piece.py", 2000);
        fs::create_dir_all(racine.join("pieces/a/scene.py")).unwrap();
        assert_eq!(
            a_ouvrir(Preferences::default(), &racine, &inventaire(&racine)).derniere_piece,
            Some("b".to_owned())
        );
        fs::remove_dir_all(racine).unwrap();
    }

    /// Réponses de référence de `preferences`, par `lire` et `a_ouvrir`, sur un dépôt aux pièces
    /// nommées comme les cas du banc ; `ok` est la plus récente.
    #[test]
    fn les_sorties_de_reference_des_preferences() {
        let racine = dossier_jetable("prefs-reference");
        piece(&racine, "ok", "piece.py", 10);
        piece(&racine, "en_cours", "piece.py", 2000);
        piece(&racine, "echec", "scene.py", 3000);
        let fichier = racine.join(FICHIER);
        let notee = |nom: &str| Preferences {
            derniere_piece: Some(nom.to_owned()),
            vues_depliees: true,
            ..Preferences::default()
        };
        let cas = [
            ("fichier_absent", None),
            ("piece_notee", Some(notee("echec"))),
            ("piece_disparue", Some(notee("supprimee"))),
            (
                "terminal_note",
                Some(Preferences {
                    hauteur_terminal: 20,
                    terminal_replie: true,
                    ..notee("ok")
                }),
            ),
        ];
        let dossier = fixtures().join("preferences");
        fs::create_dir_all(&dossier).unwrap();
        for (nom, notees) in &cas {
            let _ = fs::remove_file(&fichier);
            if let Some(notees) = notees {
                ecrire(&fichier, notees).unwrap();
            }
            let reponse = ouvrir(&racine, &fichier);
            let texte = serde_json::to_string_pretty(&reponse).unwrap() + "\n";
            comparer_a_la_reference(&dossier.join(format!("{nom}.json")), &texte);
        }
        for entree in fs::read_dir(&dossier).unwrap() {
            let nom = entree.unwrap().file_name().to_string_lossy().into_owned();
            let sans = nom.strip_suffix(".json").unwrap_or(&nom);
            assert!(
                cas.iter().any(|(c, _)| *c == sans),
                "{nom} ne correspond à aucun cas"
            );
        }
        fs::remove_dir_all(racine).unwrap();
    }
}
