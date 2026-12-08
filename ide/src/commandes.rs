//! Colle Tauri de la lecture : la commande `atelier`, l'événement `affichage` poussé à chaque
//! changement, et la portée du protocole asset, limitée à `<racine>/out/`.

use ide::affichage::{Affichage, EtatAffiche, FileDesRuns, affichage};
use ide::etat;
use ide::inventaire::{Filiere, inventaire};
use ide::surveillance::{Cible, Surveillance};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

/// Relecture tant qu'un run est en vue : un verrou relâché sans événement se voit quand même.
const RELECTURE: Duration = Duration::from_secs(2);

/// Événement qui porte l'`Atelier` entier à l'écran.
pub const EVENEMENT: &str = "affichage";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PieceAffichee {
    pub nom: String,
    pub filiere: Filiere,
    pub affichage: Affichage,
}

/// Tout ce que l'écran montre ; `sortie` est le chemin absolu de `out/`, base des fichiers
/// servis par le protocole asset.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Atelier {
    pub sortie: String,
    pub pieces: Vec<PieceAffichee>,
    pub ecartes: Vec<String>,
}

impl Atelier {
    fn run_en_vue(&self) -> bool {
        self.pieces.iter().any(|p| {
            matches!(
                p.affichage.etat,
                EtatAffiche::EnCours | EtatAffiche::EnAttente
            )
        })
    }
}

/// Lit l'inventaire, l'état et le verrou de chaque pièce, et en déduit l'affichage.
pub fn photographier(racine: &Path, file: &FileDesRuns) -> Atelier {
    let sortie = racine.join("out");
    let trouve = inventaire(racine);
    let pieces = trouve
        .pieces
        .into_iter()
        .map(|piece| {
            let (lu, verrou) = etat::lire_avec_verrou(racine, &sortie, &piece.nom);
            PieceAffichee {
                affichage: affichage(&lu, verrou, file.demande(&piece.nom)),
                nom: piece.nom,
                filiere: piece.filiere,
            }
        })
        .collect();
    Atelier {
        sortie: sortie.to_string_lossy().into_owned(),
        pieces,
        ecartes: trouve.ecartes,
    }
}

/// État de l'écran gardé par l'appli : la file des runs (remplie par `runs`) et le dernier
/// `Atelier` envoyé.
pub struct Ecran {
    racine: PathBuf,
    file: FileDesRuns,
    atelier: Atelier,
}

/// L'atelier tel qu'affiché : l'écran l'appelle à son chargement, puis suit l'événement.
#[tauri::command]
pub fn atelier(ecran: State<'_, Mutex<Ecran>>) -> Atelier {
    ecran
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .atelier
        .clone()
}

/// Ouvre `out/` au protocole asset, lance la surveillance du dépôt puis pose l'écran : un
/// changement survenu pendant la première lecture reste vu.
pub fn preparer<R: Runtime>(app: &AppHandle<R>, racine: &Path) -> tauri::Result<()> {
    app.asset_protocol_scope()
        .allow_directory(racine.join("out"), true)?;
    let surveillance = Surveillance::demarrer(racine);
    let file = FileDesRuns::default();
    app.manage(Mutex::new(Ecran {
        racine: racine.to_path_buf(),
        atelier: photographier(racine, &file),
        file,
    }));
    let app = app.clone();
    let veille = surveillance
        .inspect_err(|erreur| {
            eprintln!("ide : surveillance impossible, relecture toutes les 2 s : {erreur}")
        })
        .ok();
    std::thread::Builder::new()
        .name("surveillance".to_owned())
        .spawn(move || veiller(&app, veille))?;
    Ok(())
}

/// Relit l'atelier après chaque lot d'événements, et toutes les 2 s tant qu'un run est en vue ;
/// sans surveillance, toutes les 2 s.
fn veiller<R: Runtime>(
    app: &AppHandle<R>,
    mut veille: Option<(Surveillance, Receiver<BTreeSet<Cible>>)>,
) {
    loop {
        let en_vue = app
            .state::<Mutex<Ecran>>()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .atelier
            .run_en_vue();
        let cibles = match &veille {
            None => {
                std::thread::sleep(RELECTURE);
                BTreeSet::new()
            }
            Some((_, reception)) if en_vue => match reception.recv_timeout(RELECTURE) {
                Ok(cibles) => cibles,
                Err(RecvTimeoutError::Timeout) => BTreeSet::new(),
                Err(RecvTimeoutError::Disconnected) => return,
            },
            Some((_, reception)) => match reception.recv() {
                Ok(cibles) => cibles,
                Err(_) => return,
            },
        };
        if (cibles.contains(&Cible::Dossiers) || cibles.contains(&Cible::Tout))
            && let Some((surveillance, _)) = &mut veille
        {
            surveillance.suivre_les_dossiers();
        }
        rafraichir(app);
    }
}

/// Relit l'atelier et pousse l'événement s'il a changé.
pub fn rafraichir<R: Runtime>(app: &AppHandle<R>) {
    let etat = app.state::<Mutex<Ecran>>();
    let mut ecran = etat.lock().unwrap_or_else(PoisonError::into_inner);
    let nouveau = photographier(&ecran.racine, &ecran.file);
    if nouveau == ecran.atelier {
        return;
    }
    ecran.atelier = nouveau.clone();
    drop(ecran);
    if let Err(erreur) = app.emit(EVENEMENT, nouveau) {
        eprintln!("ide : événement {EVENEMENT} non envoyé : {erreur}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use tauri::Listener;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/contrat/etats")
    }

    fn depot(nom: &str) -> PathBuf {
        let racine = std::env::temp_dir().join(format!("ide-{}-{nom}", std::process::id()));
        let _ = fs::remove_dir_all(&racine);
        fs::create_dir_all(racine.join("out")).unwrap();
        for (piece, fichier) in [("exemple", "piece.py"), ("neuve", "scene.py")] {
            fs::create_dir_all(racine.join("pieces").join(piece)).unwrap();
            fs::write(racine.join("pieces").join(piece).join(fichier), "").unwrap();
        }
        fs::create_dir_all(racine.join("pieces/Mauvais")).unwrap();
        fs::write(racine.join("pieces/Mauvais/piece.py"), "").unwrap();
        racine
    }

    fn etats(atelier: &Atelier) -> Vec<(&str, EtatAffiche)> {
        atelier
            .pieces
            .iter()
            .map(|p| (p.nom.as_str(), p.affichage.etat))
            .collect()
    }

    #[test]
    fn photographier_lit_chaque_piece_de_l_inventaire() {
        let racine = depot("photo");
        fs::copy(
            fixtures().join("echec.json"),
            racine.join("out/exemple.json"),
        )
        .unwrap();
        let atelier = photographier(&racine, &FileDesRuns::default());
        assert_eq!(
            etats(&atelier),
            [
                ("exemple", EtatAffiche::Echec),
                ("neuve", EtatAffiche::Jamais)
            ]
        );
        assert_eq!(atelier.ecartes, ["Mauvais"]);
        assert_eq!(atelier.sortie, racine.join("out").to_string_lossy());
        assert!(!atelier.run_en_vue());

        let file = FileDesRuns([("neuve".to_owned(), ide::affichage::Demande::Lance)].into());
        let atelier = photographier(&racine, &file);
        assert_eq!(atelier.pieces[1].affichage.etat, EtatAffiche::EnCours);
        assert!(atelier.run_en_vue());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn la_portee_asset_s_arrete_a_out() {
        let racine = depot("portee");
        fs::create_dir_all(racine.join("out/exemple")).unwrap();
        fs::write(racine.join("out/exemple/face.png"), "png").unwrap();
        fs::write(racine.join("out/exemple.json"), "{}").unwrap();
        fs::write(racine.join("out/.cache"), "").unwrap();
        symlink(
            racine.join("pieces/exemple/piece.py"),
            racine.join("out/exemple/lien.png"),
        )
        .unwrap();
        symlink(racine.join("pieces"), racine.join("out/pieces")).unwrap();
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine).unwrap();
        let portee = app.asset_protocol_scope();
        for permis in ["out/exemple/face.png", "out/exemple.json"] {
            assert!(portee.is_allowed(racine.join(permis)), "{permis}");
        }
        for refuse in [
            "pieces/exemple/piece.py",
            "out/exemple/lien.png",
            "out/pieces/exemple/piece.py",
            "out/../pieces/exemple/piece.py",
            "out/.cache",
        ] {
            assert!(!portee.is_allowed(racine.join(refuse)), "{refuse}");
        }
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_verrou_relache_sans_evenement_se_voit_a_la_relecture() {
        let racine = depot("relecture");
        fs::copy(
            fixtures().join("en_cours.json"),
            racine.join("out/exemple.json"),
        )
        .unwrap();
        fs::write(racine.join("out/exemple.lock"), "").unwrap();
        // Ouvert en lecture : sa fermeture ne produit aucun événement retenu par la surveillance.
        let verrou = fs::File::open(racine.join("out/exemple.lock")).unwrap();
        verrou.lock().unwrap();
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine).unwrap();
        assert_eq!(
            atelier(app.state()).pieces[0].affichage.etat,
            EtatAffiche::EnCours
        );
        let (envoi, reception) = std::sync::mpsc::channel();
        app.listen_any(EVENEMENT, move |evenement| {
            let _ = envoi.send(evenement.payload().to_owned());
        });
        drop(verrou);
        let recu = reception.recv_timeout(RELECTURE * 3).unwrap();
        let recu: serde_json::Value = serde_json::from_str(&recu).unwrap();
        assert_eq!(recu["pieces"][0]["affichage"]["etat"], "interrompu");
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_etat_ecrit_pousse_l_evenement() {
        let racine = depot("evenement");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine).unwrap();
        let (envoi, reception) = std::sync::mpsc::channel();
        app.listen_any(EVENEMENT, move |evenement| {
            let _ = envoi.send(evenement.payload().to_owned());
        });
        assert_eq!(
            etats(&atelier(app.state())),
            [
                ("exemple", EtatAffiche::Jamais),
                ("neuve", EtatAffiche::Jamais)
            ]
        );
        // Écrit comme generer : fichier temporaire puis renommage.
        let temporaire = racine.join("out/exemple.json.tmp");
        fs::copy(fixtures().join("ok.json"), &temporaire).unwrap();
        fs::rename(&temporaire, racine.join("out/exemple.json")).unwrap();
        let recu = reception.recv_timeout(Duration::from_secs(10)).unwrap();
        let recu: serde_json::Value = serde_json::from_str(&recu).unwrap();
        // La source a changé depuis l'exemple : l'état se lit « périmé ».
        assert_eq!(recu["pieces"][0]["affichage"]["etat"], "périmé");
        assert_eq!(
            atelier(app.state()).pieces[0].affichage.etat,
            EtatAffiche::Perime
        );
        fs::remove_dir_all(racine).unwrap();
    }
}
