//! Interopérabilité avec un vrai `generer` Python : son verrou, tenu puis relâché, est vu par
//! la sonde Rust et par la surveillance, et `affichage()` en tire l'état montré (D9).

use ide::affichage::{EtatAffiche, affichage};
use ide::etat::{self, EtatLu, NomEtat, Verrou};
use ide::surveillance::{Cible, Surveillance};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// Un run sur un dépôt jetable : la CLI ne prend ni racine ni sortie (`tests/test_contrat.py`).
const LANCER: &str = "import sys; from pathlib import Path; from atelier.generer import main; \
                      sys.exit(main([sys.argv[1]], racine=Path(sys.argv[2])))";

/// Pièce qui annonce le verrou pris (`pret`), attend `suite`, puis lève : ÉCHEC sans rendu.
const PIECE: &str = r#"
import os, time
from pathlib import Path

def construire():
    synchro = Path(os.environ["SYNCHRO"])
    (synchro / "pret").touch()
    fin = time.monotonic() + 120
    while not (synchro / "suite").exists() and time.monotonic() < fin:
        time.sleep(0.02)
    raise RuntimeError("fin voulue par le test")
"#;

const DELAI: Duration = Duration::from_secs(120);

/// Le run en sous-processus, dans son propre groupe, tué en entier s'il reste à la fin du test.
struct Run {
    enfant: Child,
}

impl Drop for Run {
    fn drop(&mut self) {
        tuer_le_groupe(&self.enfant);
        let _ = self.enfant.wait();
    }
}

fn tuer_le_groupe(enfant: &Child) {
    let groupe = i32::try_from(enfant.id()).unwrap();
    // SAFETY : killpg n'a pas d'effet sur la mémoire ; le groupe est celui de l'enfant.
    unsafe { libc::killpg(groupe, libc::SIGKILL) };
}

fn depot_de_l_atelier() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Dépôt jetable avec la pièce `sonde` et un dossier de synchronisation.
fn depot(nom: &str) -> PathBuf {
    let racine = std::env::temp_dir().join(format!("ide-{}-{nom}", std::process::id()));
    let _ = fs::remove_dir_all(&racine);
    fs::create_dir_all(racine.join("pieces/sonde")).unwrap();
    fs::create_dir_all(racine.join("out")).unwrap();
    fs::create_dir_all(racine.join("synchro")).unwrap();
    fs::write(racine.join("pieces/sonde/piece.py"), PIECE).unwrap();
    racine
}

/// `uv` absent : le test est sauté, et le dit.
fn uv_present() -> bool {
    let present = Command::new("uv")
        .arg("--version")
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !present {
        eprintln!("sauté : uv introuvable, aucun vrai generer à lancer");
    }
    present
}

fn lancer(racine: &Path) -> Run {
    let enfant = Command::new("uv")
        .args(["run", "--no-sync", "python", "-c", LANCER, "sonde"])
        .arg(racine)
        .current_dir(depot_de_l_atelier())
        .env("SYNCHRO", racine.join("synchro"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    Run { enfant }
}

fn attendre(condition: impl Fn() -> bool, quoi: &str) {
    let fin = Instant::now() + DELAI;
    while !condition() {
        assert!(Instant::now() < fin, "{quoi} : délai dépassé");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Attend un lot d'événements qui contient `cible`.
fn attendre_la_cible(reception: &Receiver<BTreeSet<Cible>>, cible: &Cible) {
    let fin = Instant::now() + DELAI;
    loop {
        let reste = fin
            .checked_duration_since(Instant::now())
            .expect("événement attendu : délai dépassé");
        if reception.recv_timeout(reste).unwrap().contains(cible) {
            return;
        }
    }
}

/// Le run démarré : verrou tenu, « en cours » sur disque, affiché en cours depuis un terminal.
fn run_tenu(racine: &Path) -> Run {
    let run = lancer(racine);
    attendre(|| racine.join("synchro/pret").exists(), "verrou pris");
    let sortie = racine.join("out");
    assert_eq!(
        etat::sonder_verrou(&sortie.join("sonde.lock")),
        Verrou::Tenu
    );
    let lu = etat::lire(racine, &sortie, "sonde");
    let EtatLu::Lu { etat, .. } = &lu else {
        panic!("état en cours attendu : {lu:?}");
    };
    assert_eq!(etat.etat, NomEtat::EnCours);
    let vu = affichage(&lu, Verrou::Tenu, None);
    assert_eq!(vu.etat, EtatAffiche::EnCours);
    assert!(vu.externe && vu.arreter);
    run
}

#[test]
fn un_run_qui_finit_relache_son_verrou_et_ecrit_son_etat() {
    if !uv_present() {
        return;
    }
    let racine = depot("generer-fin");
    let (_surveillance, reception) = Surveillance::demarrer(&racine).unwrap();
    let mut run = run_tenu(&racine);
    fs::write(racine.join("synchro/suite"), "").unwrap();
    let statut = run.enfant.wait().unwrap();
    assert_eq!(statut.code(), Some(1), "ÉCHEC voulu par la pièce");
    attendre_la_cible(&reception, &Cible::Verrou("sonde".into()));
    let sortie = racine.join("out");
    let verrou = etat::sonder_verrou(&sortie.join("sonde.lock"));
    assert_eq!(verrou, Verrou::Libre);
    let lu = etat::lire(&racine, &sortie, "sonde");
    assert_eq!(affichage(&lu, verrou, None).etat, EtatAffiche::Echec);
    drop(run);
    fs::remove_dir_all(racine).unwrap();
}

#[test]
fn un_run_tue_relache_son_verrou_et_s_affiche_interrompu() {
    if !uv_present() {
        return;
    }
    let racine = depot("generer-tue");
    let (_surveillance, reception) = Surveillance::demarrer(&racine).unwrap();
    let mut run = run_tenu(&racine);
    tuer_le_groupe(&run.enfant);
    run.enfant.wait().unwrap();
    // La fermeture du verrou, ouvert en écriture par generer, se voit même après un kill -9.
    attendre_la_cible(&reception, &Cible::Verrou("sonde".into()));
    let sortie = racine.join("out");
    let verrou = etat::sonder_verrou(&sortie.join("sonde.lock"));
    assert_eq!(verrou, Verrou::Libre);
    let lu = etat::lire(&racine, &sortie, "sonde");
    let EtatLu::Lu { etat, .. } = &lu else {
        panic!("état attendu : {lu:?}");
    };
    assert_eq!(
        etat.etat,
        NomEtat::EnCours,
        "kill -9 : rien n'a été réécrit"
    );
    assert_eq!(affichage(&lu, verrou, None).etat, EtatAffiche::Interrompu);
    drop(run);
    fs::remove_dir_all(racine).unwrap();
}
