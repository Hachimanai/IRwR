//! Runs de l'appli sur un faux `generer` (D10, D15, D21) : il prend le verrou, écrit l'état
//! « en cours » avec son groupe, lance un petit-fils qui ignore SIGTERM, puis attend
//! `synchro/<nom>.suite`. Un dernier test arrête un vrai run Blender, sauté si Blender manque.

use ide::affichage::{EtatAffiche, affichage};
use ide::etat::{self, EtatLu, NomEtat, Verrou};
use ide::runs::{Commande, Declencheur, Demande, ESCALADE, Fin, Issue, RefusDArret, Runs};
use std::fs;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Le faux `generer` : `python3 -I faux.py [--avale] <nom>`, lancé depuis la racine du dépôt.
/// `--avale` : ignore SIGTERM, comme une pièce qui avale KeyboardInterrupt, et note chacun dans
/// `synchro/<nom>.signaux`.
const FAUX: &str = r#"
import fcntl, hashlib, json, os, select, signal, subprocess, sys, time
from datetime import datetime, timezone
from pathlib import Path

nom = sys.argv[-1]
racine = Path.cwd()
sortie = racine / "out"
synchro = racine / "synchro"
source = f"pieces/{nom}/piece.py"

def maintenant():
    return datetime.now(timezone.utc).isoformat()

def ecrire(etat, code, fin):
    contenu = {"version": 1, "etat": etat, "code": code, "debut": debut, "fin": fin,
               "groupe": os.getpgid(0), "empreintes": empreintes, "log": f"{nom}.log",
               "message": None, "ecarts": [], "dimensions": None, "volume": None,
               "fichiers": [], "vues": None}
    temporaire = sortie / f"{nom}.json.tmp"
    temporaire.write_text(json.dumps(contenu))
    temporaire.replace(sortie / f"{nom}.json")

def arret(*_):
    ecrire("interrompu", 130, maintenant())
    sys.exit(130)

def avaler(*_):
    with open(synchro / f"{nom}.signaux", "a") as signaux:
        signaux.write("TERM\n")

verrou = open(sortie / f"{nom}.lock", "a")
fcntl.flock(verrou, fcntl.LOCK_EX)
empreintes = {source: hashlib.sha256((racine / source).read_bytes()).hexdigest()}
debut = maintenant()
signal.signal(signal.SIGTERM, avaler if "--avale" in sys.argv else arret)
# Le petit-fils annonce son trap posé : un SIGTERM reçu avant le tuerait.
petit_fils = subprocess.Popen(["sh", "-c", "trap '' TERM; echo pret; exec sleep 300"], stdout=subprocess.PIPE)
if not select.select([petit_fils.stdout], [], [], 10)[0] or not petit_fils.stdout.readline():
    sys.exit("faux generer : petit-fils muet après 10 s")
ecrire("en cours", None, None)
with open(synchro / f"{nom}.runs", "a") as runs:
    runs.write(f"{os.getpid()} {petit_fils.pid}\n")
limite = time.monotonic() + 120
while not (synchro / f"{nom}.suite").exists() and time.monotonic() < limite:
    time.sleep(0.02)
petit_fils.kill()
petit_fils.wait()
ecrire("OK", 0, maintenant())
"#;

const DELAI: Duration = Duration::from_secs(30);

/// Dépôt jetable : pièces `exemple` et `autre`, le faux `generer` à la racine.
fn depot(nom: &str) -> PathBuf {
    let racine = std::env::temp_dir().join(format!("ide-runs-{}-{nom}", std::process::id()));
    let _ = fs::remove_dir_all(&racine);
    for piece in ["exemple", "autre"] {
        fs::create_dir_all(racine.join("pieces").join(piece)).unwrap();
        fs::write(racine.join("pieces").join(piece).join("piece.py"), "v1").unwrap();
    }
    fs::create_dir_all(racine.join("out")).unwrap();
    fs::create_dir_all(racine.join("synchro")).unwrap();
    fs::write(racine.join("faux.py"), FAUX).unwrap();
    racine
}

fn faux(racine: &Path, avale: bool) -> Commande {
    let mut arguments = vec!["-I".into(), racine.join("faux.py").into_os_string()];
    if avale {
        arguments.push("--avale".into());
    }
    Commande {
        programme: "python3".into(),
        arguments,
    }
}

/// `(pid, petit-fils)` de chaque run du faux `generer` sur `nom`, dans l'ordre.
fn lances(racine: &Path, nom: &str) -> Vec<(i32, i32)> {
    fs::read_to_string(racine.join("synchro").join(format!("{nom}.runs")))
        .unwrap_or_default()
        .lines()
        .map(|ligne| {
            let (pid, petit_fils) = ligne.split_once(' ').unwrap();
            (pid.parse().unwrap(), petit_fils.parse().unwrap())
        })
        .collect()
}

/// SIGTERM reçus par les runs du faux `generer --avale` sur `nom`.
fn signaux(racine: &Path, nom: &str) -> usize {
    fs::read_to_string(racine.join("synchro").join(format!("{nom}.signaux")))
        .unwrap_or_default()
        .lines()
        .count()
}

fn suite(racine: &Path, nom: &str) {
    fs::write(racine.join("synchro").join(format!("{nom}.suite")), "").unwrap();
}

/// `(état, groupe)` lus dans `/proc/<pid>/stat`.
fn statut(pid: i32) -> Option<(char, i32)> {
    let texte = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut champs = texte.rsplit_once(')')?.1.split_whitespace();
    let etat = champs.next()?.chars().next()?;
    let groupe = champs.nth(1)?.parse().ok()?;
    Some((etat, groupe))
}

/// Un zombie compte comme mort.
fn vivant(pid: i32) -> bool {
    statut(pid).is_some_and(|(etat, _)| etat != 'Z')
}

/// Processus vivants du groupe, lus dans `/proc`.
fn membres(groupe: i32) -> Vec<i32> {
    fs::read_dir("/proc")
        .unwrap()
        .flatten()
        .filter_map(|entree| entree.file_name().to_str()?.parse().ok())
        .filter(|pid| statut(*pid).is_some_and(|(etat, g)| g == groupe && etat != 'Z'))
        .collect()
}

fn attendre(condition: impl Fn() -> bool, quoi: &str) {
    let fin = Instant::now() + DELAI;
    while !condition() {
        assert!(Instant::now() < fin, "{quoi} : délai dépassé");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Fait avancer les runs jusqu'à `condition`, en appelant `regard` à chaque tour ; rend les fins.
fn tourner(
    runs: &mut Runs,
    condition: impl Fn(&Runs) -> bool,
    mut regard: impl FnMut(&Runs),
    quoi: &str,
) -> Vec<Fin> {
    let fin = Instant::now() + DELAI;
    let mut fins = Vec::new();
    loop {
        fins.extend(runs.avancer(Instant::now()));
        regard(runs);
        if condition(runs) {
            return fins;
        }
        assert!(Instant::now() < fin, "{quoi} : délai dépassé");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn rien(_: &Runs) {}

fn lire(racine: &Path, nom: &str) -> (EtatLu, Verrou) {
    etat::lire_avec_verrou(racine, &racine.join("out"), nom)
}

fn etat_ecrit(racine: &Path, nom: &str) -> etat::Etat {
    match etat::lire(racine, &racine.join("out"), nom) {
        EtatLu::Lu { etat, .. } => *etat,
        autre => panic!("état attendu : {autre:?}"),
    }
}

fn affiche(racine: &Path, runs: &Runs, nom: &str) -> EtatAffiche {
    let (lu, verrou) = lire(racine, nom);
    affichage(&lu, verrou, runs.file().demande(nom)).etat
}

#[test]
fn l_ordre_suit_la_derniere_version_sans_jamais_afficher_interrompu() {
    let racine = depot("ordre");
    let mut runs = Runs::new(&racine, faux(&racine, false));
    let mut vus = Vec::new();
    let mut regard = |runs: &Runs| {
        let vu = affiche(&racine, runs, "exemple");
        assert_ne!(
            vu,
            EtatAffiche::Interrompu,
            "8A : un run remplacé s'affiche en cours"
        );
        if vus.last() != Some(&vu) {
            vus.push(vu);
        }
    };
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    let mut fins = tourner(
        &mut runs,
        |_| lances(&racine, "exemple").len() == 1,
        &mut regard,
        "v1",
    );

    // Enregistrements rapprochés : un seul run de plus, sur la dernière version.
    fs::write(racine.join("pieces/exemple/piece.py"), "v2").unwrap();
    assert_eq!(runs.sources_changees(Instant::now()), ["exemple"]);
    assert_eq!(runs.file().demande("exemple"), Some(Demande::Relance));
    fs::write(racine.join("pieces/exemple/piece.py"), "v3").unwrap();
    assert_eq!(runs.sources_changees(Instant::now()), ["exemple"]);
    fins.extend(tourner(
        &mut runs,
        |_| lances(&racine, "exemple").len() == 2,
        &mut regard,
        "v3",
    ));
    suite(&racine, "exemple");
    fins.extend(tourner(
        &mut runs,
        |runs| !runs.actif() && runs.file().demande("exemple").is_none(),
        &mut regard,
        "v3 fini",
    ));

    assert_eq!(
        lances(&racine, "exemple").len(),
        2,
        "enregistrements regroupés"
    );
    let issues: Vec<_> = fins
        .iter()
        .map(|f| (f.declencheur, f.issue.clone()))
        .collect();
    assert_eq!(
        issues,
        [
            (Declencheur::Bouton, Issue::Code(130)),
            (Declencheur::Enregistrement, Issue::Code(0))
        ]
    );
    assert!(
        runs.file().erreurs.is_empty(),
        "un run annulé ou réussi n'est pas une erreur"
    );
    let fin = etat_ecrit(&racine, "exemple");
    assert_eq!(fin.etat, NomEtat::Ok);
    assert_eq!(
        fin.empreintes["pieces/exemple/piece.py"],
        etat::empreinte(b"v3"),
        "empreinte finale = dernière version"
    );
    assert_eq!(*vus.last().unwrap(), EtatAffiche::Ok);
    for (pid, petit_fils) in lances(&racine, "exemple") {
        assert!(membres(pid).is_empty() && !vivant(petit_fils), "run {pid}");
    }
    fs::remove_dir_all(racine).unwrap();
}

#[test]
fn generer_pendant_un_run_l_annule_et_le_relance_une_seule_fois() {
    let racine = depot("relance");
    let mut runs = Runs::new(&racine, faux(&racine, true));
    let mut regard = |runs: &Runs| {
        assert_ne!(
            affiche(&racine, runs, "exemple"),
            EtatAffiche::Interrompu,
            "8A : un run relancé s'affiche en cours"
        );
    };
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    let mut fins = tourner(
        &mut runs,
        |_| lances(&racine, "exemple").len() == 1,
        &mut regard,
        "lancé",
    );
    let (pid, _) = lances(&racine, "exemple")[0];

    let annulation = Instant::now();
    runs.demander("exemple", Declencheur::Bouton, annulation);
    assert_eq!(runs.file().demande("exemple"), Some(Demande::Relance));
    attendre(|| signaux(&racine, "exemple") == 1, "SIGTERM reçu");
    fins.extend(tourner(
        &mut runs,
        |_| annulation.elapsed() >= ESCALADE / 2,
        &mut regard,
        "pendant l'annulation",
    ));
    // Second clic pendant l'annulation : ni signal, ni délai repoussé avant le SIGKILL.
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    assert_eq!(runs.file().demande("exemple"), Some(Demande::Relance));
    fins.extend(tourner(&mut runs, |_| !vivant(pid), &mut regard, "SIGKILL"));
    let tue = annulation.elapsed();
    // Une échéance repoussée par le second clic tomberait après 1,5 × ESCALADE.
    assert!(
        tue >= ESCALADE && tue < ESCALADE + ESCALADE / 2,
        "SIGKILL à l'échéance du premier SIGTERM : {tue:?}"
    );
    assert_eq!(signaux(&racine, "exemple"), 1, "un seul SIGTERM");

    fins.extend(tourner(
        &mut runs,
        |_| lances(&racine, "exemple").len() == 2,
        &mut regard,
        "relancé",
    ));
    suite(&racine, "exemple");
    fins.extend(tourner(
        &mut runs,
        |runs| !runs.actif() && runs.file().demande("exemple").is_none(),
        &mut regard,
        "relance finie",
    ));
    assert_eq!(lances(&racine, "exemple").len(), 2, "un seul run relancé");
    let issues: Vec<_> = fins
        .iter()
        .map(|f| (f.declencheur, f.issue.clone()))
        .collect();
    assert_eq!(
        issues,
        [
            (Declencheur::Bouton, Issue::Signal(libc::SIGKILL)),
            (Declencheur::Bouton, Issue::Code(0))
        ]
    );
    assert_eq!(affiche(&racine, &runs, "exemple"), EtatAffiche::Ok);
    fs::remove_dir_all(racine).unwrap();
}

#[test]
fn une_annulation_ne_laisse_aucun_petit_fils() {
    let racine = depot("annulation");
    let mut runs = Runs::new(&racine, faux(&racine, false));
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    tourner(
        &mut runs,
        |_| lances(&racine, "exemple").len() == 1,
        rien,
        "lancé",
    );
    let (pid, petit_fils) = lances(&racine, "exemple")[0];
    assert!(vivant(petit_fils));
    assert_eq!(runs.arreter("exemple", Instant::now()), Ok(()));
    assert_eq!(runs.file().demande("exemple"), Some(Demande::Arrete));
    let fins = tourner(&mut runs, |runs| !runs.actif(), rien, "arrêté");
    // Sorti sur SIGTERM, pas tué par l'escalade : le groupe se vide dès la fin du chef.
    assert_eq!(fins.len(), 1);
    assert_eq!(fins[0].issue, Issue::Code(130));
    // Le petit-fils ignore SIGTERM : seul le SIGKILL au groupe, avant la récolte, l'a tué.
    attendre(
        || membres(pid).is_empty() && !vivant(petit_fils),
        "groupe vidé",
    );
    assert_eq!(etat_ecrit(&racine, "exemple").etat, NomEtat::Interrompu);
    assert_eq!(runs.file().demande("exemple"), None);
    assert_eq!(affiche(&racine, &runs, "exemple"), EtatAffiche::Interrompu);
    assert_eq!(
        runs.arreter("exemple", Instant::now()),
        Err(RefusDArret::RienEnCours)
    );
    fs::remove_dir_all(racine).unwrap();
}

#[test]
fn un_run_sorti_sans_etat_le_dit_a_l_ecran() {
    let racine = depot("sans-etat");
    // Comme une erreur d'usage d'avant le verrou : code 2, aucun état écrit.
    let commande = Commande {
        programme: "python3".into(),
        arguments: vec!["-c".into(), "import sys; sys.exit(2)".into()],
    };
    let mut runs = Runs::new(&racine, commande);
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    let fins = tourner(
        &mut runs,
        |runs| !runs.actif() && runs.file().demande("exemple").is_none(),
        rien,
        "sorti",
    );
    assert_eq!(fins[0].issue, Issue::Code(2));
    assert_eq!(
        runs.file().erreur("exemple"),
        Some("generer s'est arrêté (code 2) sans écrire son état : voir la sortie de l'appli")
    );
    fs::remove_dir_all(racine).unwrap();
}

#[test]
fn une_piece_qui_avale_le_signal_n_est_arretee_que_par_sigkill() {
    let racine = depot("avale");
    let mut runs = Runs::new(&racine, faux(&racine, true));
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    tourner(
        &mut runs,
        |_| lances(&racine, "exemple").len() == 1,
        rien,
        "lancé",
    );
    let (pid, _) = lances(&racine, "exemple")[0];
    let arret = Instant::now();
    runs.arreter("exemple", arret).unwrap();
    tourner(
        &mut runs,
        |_| arret.elapsed() >= ESCALADE / 2,
        rien,
        "avant l'escalade",
    );
    assert!(runs.actif() && vivant(pid), "SIGTERM avalé");
    let fins = tourner(&mut runs, |runs| !runs.actif(), rien, "SIGKILL");
    assert!(arret.elapsed() >= ESCALADE);
    assert_eq!(fins[0].issue, Issue::Signal(libc::SIGKILL));
    attendre(|| membres(pid).is_empty(), "groupe vidé");
    // Tué sans rien écrire : « en cours » au verrou libre, affiché interrompu (D9).
    assert_eq!(etat_ecrit(&racine, "exemple").etat, NomEtat::EnCours);
    assert_eq!(affiche(&racine, &runs, "exemple"), EtatAffiche::Interrompu);
    fs::remove_dir_all(racine).unwrap();
}

#[test]
fn un_seul_run_de_l_appli_a_la_fois() {
    let racine = depot("un-a-la-fois");
    let mut runs = Runs::new(&racine, faux(&racine, false));
    runs.demander("autre", Declencheur::Bouton, Instant::now());
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    tourner(
        &mut runs,
        |_| lances(&racine, "autre").len() == 1,
        rien,
        "autre lancé",
    );
    assert!(lances(&racine, "exemple").is_empty());
    assert_eq!(runs.file().demande("exemple"), Some(Demande::EnAttente));
    assert_eq!(affiche(&racine, &runs, "exemple"), EtatAffiche::EnAttente);
    suite(&racine, "autre");
    // La file repart sans attendre : exemple part au tour même où autre est récolté.
    let fins = tourner(
        &mut runs,
        |runs| runs.file().demande("autre").is_none(),
        rien,
        "autre récolté",
    );
    assert_eq!(fins.len(), 1);
    assert_eq!(fins[0].nom, "autre");
    assert_eq!(runs.file().demande("exemple"), Some(Demande::Lance));
    assert!(runs.actif(), "exemple lancé au même tour");
    attendre(|| lances(&racine, "exemple").len() == 1, "exemple lancé");
    suite(&racine, "exemple");
    let fins = tourner(&mut runs, |runs| !runs.actif(), rien, "fini");
    assert_eq!(fins[0].issue, Issue::Code(0));
    fs::remove_dir_all(racine).unwrap();
}

/// Lance le faux `generer` hors de l'appli, comme un terminal, dans son propre groupe.
fn run_externe(racine: &Path, nom: &str, avale: bool) -> Child {
    let enfant = Command::new("python3")
        .args(["-I", "faux.py"])
        .args(avale.then_some("--avale"))
        .arg(nom)
        .current_dir(racine)
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    attendre(|| lances(racine, nom).len() == 1, "run externe lancé");
    enfant
}

#[test]
fn derriere_un_run_externe_un_seul_run_attend() {
    let racine = depot("derriere");
    let mut externe = run_externe(&racine, "exemple", false);
    let mut runs = Runs::new(&racine, faux(&racine, false));
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    runs.avancer(Instant::now());
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    runs.avancer(Instant::now());
    assert_eq!(runs.file().demande("exemple"), Some(Demande::EnAttente));
    let (lu, verrou) = lire(&racine, "exemple");
    let vu = affichage(&lu, verrou, runs.file().demande("exemple"));
    assert_eq!(
        (vu.etat, vu.detail.as_deref()),
        (EtatAffiche::EnAttente, Some("terminal"))
    );
    assert_eq!(
        lances(&racine, "exemple").len(),
        1,
        "l'appli ne touche pas au run externe"
    );

    suite(&racine, "exemple");
    assert_eq!(externe.wait().unwrap().code(), Some(0));
    tourner(
        &mut runs,
        |_| lances(&racine, "exemple").len() == 2,
        rien,
        "lancé après",
    );
    suite(&racine, "exemple");
    tourner(&mut runs, |runs| !runs.actif(), rien, "fini");
    assert_eq!(
        lances(&racine, "exemple").len(),
        2,
        "un seul run en attente"
    );
    fs::remove_dir_all(racine).unwrap();
}

#[test]
fn une_demande_derriere_un_terminal_s_affiche_en_attente_des_la_demande() {
    let racine = depot("attente-immediate");
    let mut externe = run_externe(&racine, "exemple", false);
    let vu = |runs: &Runs| {
        let (lu, verrou) = lire(&racine, "exemple");
        let vu = affichage(&lu, verrou, runs.file().demande("exemple"));
        (vu.etat, vu.detail)
    };
    let attendu = (EtatAffiche::EnAttente, Some("terminal".to_owned()));
    // Sans aucun tour des runs : la sonde se fait à la demande, quel que soit le déclencheur.
    for declencheur in [
        Declencheur::Bouton,
        Declencheur::Enregistrement,
        Declencheur::Dependance,
    ] {
        let mut runs = Runs::new(&racine, faux(&racine, false));
        runs.demander("exemple", declencheur, Instant::now());
        assert_eq!(vu(&runs), attendu, "{declencheur}");
    }
    let mut runs = Runs::new(&racine, faux(&racine, false));
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    assert_eq!(lances(&racine, "exemple").len(), 1, "rien de lancé");
    suite(&racine, "exemple");
    assert_eq!(externe.wait().unwrap().code(), Some(0));
    tourner(
        &mut runs,
        |_| lances(&racine, "exemple").len() == 2,
        rien,
        "lancé après",
    );
    suite(&racine, "exemple");
    tourner(&mut runs, |runs| !runs.actif(), rien, "fini");
    fs::remove_dir_all(racine).unwrap();
}

#[test]
fn arreter_un_run_externe_signale_son_groupe() {
    let racine = depot("externe");
    let mut externe = run_externe(&racine, "exemple", false);
    let mut runs = Runs::new(&racine, faux(&racine, false));
    assert_eq!(runs.arreter("exemple", Instant::now()), Ok(()));
    assert_eq!(runs.file().demande("exemple"), Some(Demande::Arrete));
    assert_eq!(affiche(&racine, &runs, "exemple"), EtatAffiche::Interrompu);
    assert_eq!(
        externe.wait().unwrap().code(),
        Some(130),
        "arrêté par SIGTERM"
    );
    assert_eq!(etat_ecrit(&racine, "exemple").etat, NomEtat::Interrompu);
    tourner(&mut runs, |runs| !runs.actif(), rien, "fin de l'escalade");
    assert_eq!(
        runs.file().demande("exemple"),
        None,
        "l'arrêt fini, le disque décide"
    );
    // Verrou relâché : la garde relue au bout des 2 s retient le SIGKILL. Le petit-fils du faux
    // `generer`, qui ignore SIGTERM, le prouve en restant en vie.
    let (pid, petit_fils) = lances(&racine, "exemple")[0];
    assert!(vivant(petit_fils), "aucun SIGKILL après le verrou relâché");
    // SAFETY : killpg ne touche aucune mémoire ; `pid` est le groupe du run externe du test.
    unsafe { libc::killpg(pid, libc::SIGKILL) };
    attendre(|| membres(pid).is_empty(), "groupe nettoyé");
    fs::remove_dir_all(racine).unwrap();
}

#[test]
fn un_run_externe_qui_avale_le_signal_est_tue_par_l_escalade() {
    let racine = depot("externe-avale");
    let mut externe = run_externe(&racine, "exemple", true);
    let (pid, _) = lances(&racine, "exemple")[0];
    let mut runs = Runs::new(&racine, faux(&racine, false));
    let arret = Instant::now();
    runs.arreter("exemple", arret).unwrap();
    tourner(
        &mut runs,
        |_| arret.elapsed() >= ESCALADE / 2,
        rien,
        "avant l'escalade",
    );
    assert_eq!(externe.try_wait().unwrap(), None, "SIGTERM avalé");
    // Verrou tenu, état « en cours » de ce groupe : la garde admet le SIGKILL.
    tourner(&mut runs, |runs| !runs.actif(), rien, "escalade");
    assert_eq!(externe.wait().unwrap().signal(), Some(libc::SIGKILL));
    assert!(arret.elapsed() >= ESCALADE);
    attendre(|| membres(pid).is_empty(), "groupe vidé");
    assert_eq!(affiche(&racine, &runs, "exemple"), EtatAffiche::Interrompu);
    fs::remove_dir_all(racine).unwrap();
}

/// Écrit un état `exemple` de l'exemple commun `exemple`, avec ce groupe.
fn poser_l_etat(racine: &Path, exemple: &str, groupe: i64) {
    let chemin = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures/contrat/etats")
        .join(exemple);
    let mut valeur: serde_json::Value = serde_json::from_slice(&fs::read(chemin).unwrap()).unwrap();
    valeur["groupe"] = groupe.into();
    fs::write(racine.join("out/exemple.json"), valeur.to_string()).unwrap();
}

#[test]
fn la_garde_de_d21_n_envoie_aucun_signal_hors_d_un_run_tenu() {
    let racine = depot("garde");
    // Un processus témoin dans son propre groupe : il meurt au moindre SIGTERM.
    let mut temoin = Command::new("sleep")
        .arg("60")
        .process_group(0)
        .spawn()
        .unwrap();
    let groupe = i64::from(temoin.id());
    let mut runs = Runs::new(&racine, faux(&racine, false));

    poser_l_etat(&racine, "en_cours.json", groupe);
    assert_eq!(
        runs.arreter("exemple", Instant::now()),
        Err(RefusDArret::VerrouLibre)
    );

    let verrou = fs::File::create(racine.join("out/exemple.lock")).unwrap();
    verrou.lock().unwrap();
    poser_l_etat(&racine, "ok.json", groupe);
    assert_eq!(
        runs.arreter("exemple", Instant::now()),
        Err(RefusDArret::RienEnCours)
    );
    // SAFETY : getpgrp ne touche aucune mémoire.
    let appli = i64::from(unsafe { libc::getpgrp() });
    for interdit in [appli, 0, 1] {
        poser_l_etat(&racine, "en_cours.json", interdit);
        assert_eq!(
            runs.arreter("exemple", Instant::now()),
            Err(RefusDArret::GroupeInterdit(interdit))
        );
    }
    assert!(!runs.actif());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(temoin.try_wait().unwrap(), None, "aucun signal reçu");
    temoin.kill().unwrap();
    temoin.wait().unwrap();
    fs::remove_dir_all(racine).unwrap();
}

#[test]
fn fermer_l_appli_arrete_ses_runs() {
    let racine = depot("fermer");
    let mut runs = Runs::new(&racine, faux(&racine, false));
    runs.demander("autre", Declencheur::Bouton, Instant::now());
    runs.demander("exemple", Declencheur::Bouton, Instant::now());
    tourner(
        &mut runs,
        |_| lances(&racine, "autre").len() == 1,
        rien,
        "lancé",
    );
    let (pid, _) = lances(&racine, "autre")[0];
    let fins = runs.fermer();
    assert_eq!(fins.len(), 1);
    assert_eq!(
        (fins[0].nom.as_str(), &fins[0].issue),
        ("autre", &Issue::Code(130))
    );
    attendre(|| membres(pid).is_empty(), "groupe vidé");
    assert!(
        lances(&racine, "exemple").is_empty(),
        "le run voulu est retiré"
    );
    assert!(!runs.actif() && runs.file().demandes.is_empty());
    fs::remove_dir_all(racine).unwrap();
}

fn depot_de_l_atelier() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// `uv run` dans l'environnement de l'atelier, depuis n'importe quel dossier.
fn uv_python(code: &str) -> Commande {
    Commande {
        programme: "uv".into(),
        arguments: vec![
            "run".into(),
            "--project".into(),
            depot_de_l_atelier().into_os_string(),
            "--no-sync".into(),
            "python".into(),
            "-c".into(),
            code.into(),
        ],
    }
}

/// Blender tel que `generer` le trouve (`BLENDER` n'est lu que par `atelier/blender.py`).
fn blender_present() -> bool {
    let commande = uv_python("from atelier.blender import executable; executable()");
    Command::new(&commande.programme)
        .args(&commande.arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|statut| statut.success())
}

#[test]
fn arreter_un_vrai_run_blender_ne_laisse_aucun_processus() {
    if !blender_present() {
        eprintln!("sauté : Blender introuvable (atelier.blender.executable)");
        return;
    }
    let racine = depot("blender");
    fs::create_dir_all(racine.join("pieces/sonde")).unwrap();
    let pret = racine.join("synchro/pret");
    fs::write(
        racine.join("pieces/sonde/scene.py"),
        format!(
            "import time\nfrom pathlib import Path\n\ndef construire():\n    \
             Path({:?}).touch()\n    time.sleep(120)\n",
            pret.to_str().unwrap()
        ),
    )
    .unwrap();
    // La racine du run est son dossier courant : la CLI ne prend ni racine ni sortie.
    let commande = uv_python(
        "import sys; from pathlib import Path; from atelier.generer import main; \
         sys.exit(main([sys.argv[1]], racine=Path.cwd()))",
    );
    let mut runs = Runs::new(&racine, commande);
    runs.demander("sonde", Declencheur::Bouton, Instant::now());
    tourner(
        &mut runs,
        |_| pret.exists(),
        rien,
        "Blender dans construire()",
    );
    let groupe = i32::try_from(etat_ecrit(&racine, "sonde").groupe).unwrap();
    let blender: Vec<i32> = membres(groupe)
        .into_iter()
        .filter(|pid| {
            fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|n| n.contains("blender"))
        })
        .collect();
    assert!(!blender.is_empty(), "Blender tourne dans le groupe du run");

    runs.arreter("sonde", Instant::now()).unwrap();
    let fins = tourner(&mut runs, |runs| !runs.actif(), rien, "arrêté");
    assert_eq!(fins[0].issue, Issue::Code(130));
    assert_eq!(etat_ecrit(&racine, "sonde").etat, NomEtat::Interrompu);
    attendre(|| membres(groupe).is_empty(), "groupe vidé");
    assert!(
        blender.iter().all(|pid| !vivant(*pid)),
        "aucun Blender restant"
    );
    fs::remove_dir_all(racine).unwrap();
}
