//! Terminal d'une pièce : pseudo-terminal, programmes enchaînés, session Claude, environnement et
//! capture du `PATH`.

use ide::terminal::{
    Lancement, Terminal, arguments_de_claude, capter_path, environnement, extraire_path, trouver,
    uuid_de_session,
};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

fn dossier_jetable(nom: &str) -> PathBuf {
    let dossier = std::env::temp_dir().join(format!("ide-terminal-{}-{nom}", std::process::id()));
    let _ = fs::remove_dir_all(&dossier);
    fs::create_dir_all(&dossier).unwrap();
    dossier
}

fn lancement(programme: &str, arguments: &[&str]) -> Lancement {
    Lancement {
        programme: PathBuf::from(programme),
        arguments: arguments.iter().map(OsString::from).collect(),
        dossier: std::env::temp_dir(),
        environnement: vec![("PATH".into(), "/usr/bin:/bin".into())],
    }
}

fn sortie() -> (ide::terminal::Sortie, Receiver<Vec<u8>>) {
    let (envoi, reception) = mpsc::channel();
    let sortie = Box::new(move |octets| {
        let _ = envoi.send(octets);
    });
    (sortie, reception)
}

fn ouvrir(premier: &Lancement, ensuite: Option<Lancement>) -> (Terminal, Receiver<Vec<u8>>) {
    let (envoi, reception) = sortie();
    let terminal = Terminal::ouvrir(premier, ensuite, (80, 24), envoi).unwrap();
    (terminal, reception)
}

/// La sortie reçue jusqu'à ce qu'elle contienne `attendu`, 5 s au plus.
fn attendre(reception: &Receiver<Vec<u8>>, attendu: &str) -> String {
    let fin = Instant::now() + Duration::from_secs(5);
    let mut lu = Vec::new();
    while !String::from_utf8_lossy(&lu).contains(attendu) {
        let reste = fin.saturating_duration_since(Instant::now());
        match reception.recv_timeout(reste) {
            Ok(octets) => lu.extend(octets),
            Err(_) => panic!(
                "« {attendu} » attendu, reçu {:?}",
                String::from_utf8_lossy(&lu)
            ),
        }
    }
    String::from_utf8_lossy(&lu).into_owned()
}

#[test]
fn une_frappe_revient_en_echo_par_la_sortie() {
    let (terminal, sortie) = ouvrir(&lancement("/bin/cat", &[]), None);
    terminal.ecrire(b"bonjour\n").unwrap();
    attendre(&sortie, "bonjour");
}

#[test]
fn le_programme_suivant_part_quand_le_premier_sort() {
    let premier = lancement("/bin/sh", &["-c", "echo premier"]);
    let ensuite = lancement("/bin/sh", &["-c", "sleep 0.2; echo ensuite"]);
    let (terminal, sortie) = ouvrir(&premier, Some(ensuite));
    attendre(&sortie, "ensuite");
    let fin = Instant::now() + Duration::from_secs(5);
    while !terminal.fini() {
        assert!(Instant::now() < fin, "le terminal ne finit pas");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn le_programme_mene_sa_session_sur_le_pseudo_terminal() {
    let script = "stty size; ps -o sid=,pgid= -p $$; echo pid $$; tty; read _; stty size; echo fin";
    let (envoi, sortie) = sortie();
    let terminal = Terminal::ouvrir(
        &lancement("/bin/sh", &["-c", script]),
        None,
        (100, 30),
        envoi,
    )
    .unwrap();
    let lu = attendre(&sortie, "/dev/pts/");
    assert!(
        lu.contains("30 100"),
        "taille d'ouverture non reçue : {lu:?}"
    );
    let pid = lu
        .split("pid ")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let session = format!("{pid} {pid}");
    assert!(
        lu.lines()
            .any(|ligne| ligne.split_whitespace().collect::<Vec<_>>().join(" ") == session),
        "session et groupe {session} attendus : {lu:?}"
    );
    terminal.taille(120, 40).unwrap();
    terminal.ecrire(b"\n").unwrap();
    assert!(
        attendre(&sortie, "fin").contains("40 120"),
        "nouvelle taille non reçue"
    );
    assert!(terminal.taille(0, 40).is_err(), "taille nulle acceptée");
}

#[test]
fn la_fin_du_dernier_programme_envoie_un_lot_vide() {
    let (terminal, sortie) = ouvrir(&lancement("/bin/sh", &["-c", "echo seul"]), None);
    attendre(&sortie, "seul");
    let fin = Instant::now() + Duration::from_secs(5);
    loop {
        let reste = fin.saturating_duration_since(Instant::now());
        let lot = sortie.recv_timeout(reste).expect("aucun lot vide à la fin");
        if lot.is_empty() {
            break;
        }
    }
    assert!(terminal.fini());
}

#[test]
fn la_fin_se_signale_meme_si_une_tache_d_une_autre_session_tient_le_terminal() {
    let dossier = dossier_jetable("tache");
    let temoin = dossier.join("pid");
    // La tâche n'écrit son PID qu'une fois dans sa propre session : le SIGKILL du groupe la manque.
    let script = format!(
        "setsid sh -c 'echo $$ > {0}; exec sleep 30' & while [ ! -s {0} ]; do :; done; echo lance",
        temoin.display()
    );
    let (terminal, sortie) = ouvrir(&lancement("/bin/sh", &["-c", &script]), None);
    attendre(&sortie, "lance");
    let fin = Instant::now() + Duration::from_secs(5);
    let signalee = loop {
        let reste = fin.saturating_duration_since(Instant::now());
        match sortie.recv_timeout(reste) {
            Ok(lot) if lot.is_empty() => break true,
            Ok(_) => {}
            Err(_) => break false,
        }
    };
    let pid = fs::read_to_string(&temoin).unwrap().trim().to_owned();
    let _ = Command::new("kill").arg(&pid).status();
    fs::remove_dir_all(dossier).unwrap();
    assert!(signalee, "aucun lot vide tant que la tâche tient l'esclave");
    assert!(terminal.fini());
}

#[test]
fn le_groupe_du_programme_sorti_est_tue() {
    let dossier = dossier_jetable("groupe");
    let temoin = dossier.join("pid");
    // Le sleep ignore SIGHUP : seul le SIGKILL du groupe l'arrête.
    let script = format!(
        "trap '' HUP; sleep 30 & echo $! > {}; echo lance",
        temoin.display()
    );
    let (_terminal, sortie) = ouvrir(&lancement("/bin/sh", &["-c", &script]), None);
    attendre(&sortie, "lance");
    let pid = fs::read_to_string(&temoin).unwrap().trim().to_owned();
    let fin = Instant::now() + Duration::from_secs(5);
    while Path::new(&format!("/proc/{pid}")).exists() {
        let etat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        if etat.split_whitespace().nth(2) == Some("Z") {
            break;
        }
        assert!(
            Instant::now() < fin,
            "le sleep {pid} du groupe survit à son chef"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    fs::remove_dir_all(dossier).unwrap();
}

#[test]
fn un_rattachement_envoie_la_sortie_au_nouvel_ecran_seul() {
    let (terminal, ancienne) = ouvrir(&lancement("/bin/cat", &[]), None);
    let (envoi, nouvelle) = sortie();
    terminal.rattacher(envoi);
    terminal.ecrire(b"apres\n").unwrap();
    attendre(&nouvelle, "apres");
    let reste: Vec<u8> = ancienne.try_iter().flatten().collect();
    assert!(
        !String::from_utf8_lossy(&reste).contains("apres"),
        "l'ancien écran reçoit encore"
    );
}

#[test]
fn le_shell_part_si_le_premier_programme_ne_se_lance_pas() {
    let absent = lancement("/nulle-part/claude", &[]);
    let repli = lancement("/bin/sh", &["-c", "echo repli"]);
    let (_terminal, sortie) = ouvrir(&absent, Some(repli));
    attendre(&sortie, "repli");
}

#[test]
fn un_autre_enfant_n_herite_pas_du_pseudo_terminal() {
    let (_terminal, _sortie) = ouvrir(&lancement("/bin/sleep", &["5"]), None);
    let fds = std::process::Command::new("/bin/sh")
        .args(["-c", "ls -l /proc/$$/fd"])
        .output()
        .unwrap();
    let liste = String::from_utf8_lossy(&fds.stdout);
    assert!(!liste.contains("/dev/ptmx"), "maître hérité : {liste}");
    assert!(!liste.contains("/dev/pts/"), "esclave hérité : {liste}");
}

#[test]
fn l_uuid_de_session_est_un_v8_stable_par_nom() {
    let uuid = uuid_de_session("gachette");
    assert_eq!(uuid, uuid_de_session("gachette"));
    assert_ne!(uuid, uuid_de_session("vase_torsade"));
    let groupes: Vec<&str> = uuid.split('-').collect();
    assert_eq!(
        groupes.iter().map(|g| g.len()).collect::<Vec<_>>(),
        [8, 4, 4, 4, 12]
    );
    assert!(
        uuid.chars()
            .all(|c| c == '-' || c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert!(groupes[2].starts_with('8'), "version 8 : {uuid}");
    assert!(
        "89ab".contains(&groupes[3][..1]),
        "variante RFC 9562 : {uuid}"
    );
}

#[test]
fn claude_reprend_la_session_le_nom_et_le_dossier_de_la_piece() {
    let arguments = arguments_de_claude("gachette");
    let uuid = uuid_de_session("gachette");
    let texte: Vec<&str> = arguments.iter().map(|a| a.to_str().unwrap()).collect();
    assert_eq!(&texte[..4], ["--session-id", &uuid, "--name", "gachette"]);
    assert_eq!(texte[4], "--append-system-prompt");
    assert!(texte[5].contains("pieces/gachette/"), "{}", texte[5]);
}

#[test]
fn l_environnement_perd_la_session_claude_et_gagne_la_piece() {
    let herite = [
        ("HOME", "/home/u"),
        ("CLAUDECODE", "1"),
        ("CLAUDE_CODE_ENTRYPOINT", "cli"),
        ("CLAUDE_CONFIG_DIR", "/c"),
        ("TERM", "dumb"),
        ("PATH", "/usr/bin"),
    ]
    .map(|(cle, valeur)| (OsString::from(cle), OsString::from(valeur)));
    let avec = environnement(
        herite.clone().into_iter(),
        Some(OsStr::new("/fnm:/usr/bin")),
        "gachette",
    );
    let valeur = |env: &[(OsString, OsString)], cle: &str| {
        let trouvees: Vec<_> = env.iter().filter(|(c, _)| c == cle).collect();
        assert!(trouvees.len() <= 1, "{cle} en double");
        trouvees
            .first()
            .map(|(_, v)| v.to_str().unwrap().to_owned())
    };
    assert_eq!(valeur(&avec, "HOME").as_deref(), Some("/home/u"));
    assert_eq!(valeur(&avec, "CLAUDE_CONFIG_DIR").as_deref(), Some("/c"));
    assert_eq!(valeur(&avec, "CLAUDECODE"), None);
    assert_eq!(valeur(&avec, "CLAUDE_CODE_ENTRYPOINT"), None);
    assert_eq!(valeur(&avec, "TERM").as_deref(), Some("xterm-256color"));
    assert_eq!(valeur(&avec, "COLORTERM").as_deref(), Some("truecolor"));
    assert_eq!(valeur(&avec, "IRWR_PIECE").as_deref(), Some("gachette"));
    assert_eq!(valeur(&avec, "PATH").as_deref(), Some("/fnm:/usr/bin"));
    let sans = environnement(herite.into_iter(), None, "gachette");
    assert_eq!(valeur(&sans, "PATH").as_deref(), Some("/usr/bin"));
}

#[test]
fn le_path_se_lit_entre_les_marques_seulement() {
    let sortie = b"bienvenue\n--irwr-path--\n/a:/b\n--irwr-path--\nau revoir\n";
    assert_eq!(extraire_path(sortie), Some(OsString::from("/a:/b")));
    assert_eq!(
        extraire_path(b"--irwr-path--\n/a:/b\n"),
        None,
        "seconde marque absente"
    );
    assert_eq!(
        extraire_path(b"--irwr-path--\n\n--irwr-path--\n"),
        None,
        "PATH vide"
    );
}

fn faux_shell(dossier: &Path, corps: &str) -> PathBuf {
    let shell = dossier.join("shell");
    fs::write(&shell, format!("#!/bin/sh\n{corps}\n")).unwrap();
    fs::set_permissions(&shell, fs::Permissions::from_mode(0o755)).unwrap();
    shell
}

#[test]
fn le_path_du_shell_se_capte_rendu_a_ses_chemins_reels() {
    let dossier = dossier_jetable("capte");
    fs::create_dir(dossier.join("vrai")).unwrap();
    std::os::unix::fs::symlink(dossier.join("vrai"), dossier.join("lien")).unwrap();
    let shell = faux_shell(
        &dossier,
        &format!(
            "echo bruit; PATH={}:/usr/bin; export PATH; [ \"$1\" = -i ] && [ \"$2\" = -c ] && eval \"$3\"; echo fin",
            dossier.join("lien").display()
        ),
    );
    let path = capter_path(&shell, Duration::from_secs(5)).unwrap();
    let attendu = format!(
        "{}:/usr/bin",
        fs::canonicalize(dossier.join("vrai")).unwrap().display()
    );
    assert_eq!(path, OsString::from(attendu));
    fs::remove_dir_all(dossier).unwrap();
}

#[test]
fn un_shell_muet_rend_rien_dans_le_delai() {
    let dossier = dossier_jetable("muet");
    let shell = faux_shell(&dossier, "sleep 30");
    let debut = Instant::now();
    assert_eq!(capter_path(&shell, Duration::from_millis(300)), None);
    assert!(
        debut.elapsed() < Duration::from_secs(3),
        "délai dépassé : {:?}",
        debut.elapsed()
    );
    fs::remove_dir_all(dossier).unwrap();
}

#[test]
fn claude_se_cherche_executable_dans_les_dossiers_absolus() {
    let dossier = dossier_jetable("trouver");
    for sous in ["a", "b"] {
        fs::create_dir(dossier.join(sous)).unwrap();
    }
    fs::write(dossier.join("a/claude"), "").unwrap();
    fs::write(dossier.join("b/claude"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(dossier.join("b/claude"), fs::Permissions::from_mode(0o755)).unwrap();
    let path =
        std::env::join_paths(["relatif".into(), dossier.join("a"), dossier.join("b")]).unwrap();
    assert_eq!(trouver(&path, "claude"), Some(dossier.join("b/claude")));
    assert_eq!(trouver(OsStr::new("/nulle-part"), "claude"), None);
    fs::remove_dir_all(dossier).unwrap();
}
