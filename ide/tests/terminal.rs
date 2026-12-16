//! Terminal d'une pièce : pseudo-terminal, programmes enchaînés, session Claude, environnement et
//! capture du `PATH`.

use ide::terminal::{
    Indisponible, Lancement, PAUSE, Programmes, Raison, Terminal, Vie, arguments_de_claude,
    capter_path, environnement, extraire_path, nom_de, prendre_l_instance, shell_de_passwd,
    signaler_le_groupe, uuid_de_session,
};
use ide::trouver;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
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

/// Les programmes du terminal : `premier` en place de `claude`, puis `ensuite` en shell ; `premier`
/// seul, en shell, sans `ensuite`.
fn programmes(premier: &Lancement, ensuite: Option<Lancement>) -> Programmes {
    match ensuite {
        Some(shell) => Programmes {
            claude: Ok(premier.clone()),
            shell,
        },
        None => Programmes {
            claude: Err(Raison::ClaudeIntrouvable {
                shell: nom_de(&premier.programme),
            }),
            shell: premier.clone(),
        },
    }
}

fn ouvrir(premier: &Lancement, ensuite: Option<Lancement>) -> (Terminal, Receiver<Vec<u8>>) {
    let (envoi, reception) = sortie();
    let terminal = Terminal::ouvrir(
        programmes(premier, ensuite),
        (80, 24),
        envoi,
        Box::new(|| {}),
    )
    .unwrap();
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
    terminal.ecrivain().ecrire(b"bonjour\n".to_vec()).unwrap();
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
        programmes(&lancement("/bin/sh", &["-c", script]), None),
        (100, 30),
        envoi,
        Box::new(|| {}),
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
    terminal.ecrivain().ecrire(b"\n".to_vec()).unwrap();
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
    terminal.rattacher(envoi, (80, 24)).unwrap();
    terminal.ecrivain().ecrire(b"apres\n".to_vec()).unwrap();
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
    // Valeur figée : changer la dérivation orphelinerait les sessions déjà ouvertes.
    assert_eq!(uuid, "00256e7d-bead-8e6c-959c-e7beb82ee67f");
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
fn un_claude_d_une_entree_relative_du_path_n_est_jamais_trouve() {
    let dossier = Path::new(env!("CARGO_TARGET_TMPDIR")).join("path-relatif");
    let _ = fs::remove_dir_all(&dossier);
    fs::create_dir_all(dossier.join("bin")).unwrap();
    faux_shell(&dossier.join("bin"), "exit 0");
    fs::rename(dossier.join("bin/shell"), dossier.join("bin/claude")).unwrap();
    let relatif = dossier
        .join("bin")
        .strip_prefix(std::env::current_dir().unwrap())
        .unwrap()
        .to_owned();
    let shell = faux_shell(
        &dossier,
        &format!(
            "PATH={}:.:/usr/bin; export PATH; eval \"$3\"",
            relatif.display()
        ),
    );
    let path = capter_path(&shell, Duration::from_secs(5)).unwrap();
    assert_eq!(
        trouver(Some(&path), "claude"),
        None,
        "PATH capté : {path:?}"
    );
    fs::remove_dir_all(dossier).unwrap();
}

#[test]
fn un_demon_qui_garde_le_tube_ne_retient_pas_la_capture() {
    let dossier = dossier_jetable("demon");
    let pid = dossier.join("pid");
    let shell = faux_shell(
        &dossier,
        &format!(
            "setsid sleep 30 & echo $! > '{}'; echo sans marques",
            pid.display()
        ),
    );
    assert_eq!(capter_path(&shell, Duration::from_millis(300)), None);
    let demon = fs::read_to_string(&pid).unwrap();
    let tube = fs::read_link(format!("/proc/{}/fd/1", demon.trim())).unwrap();
    // Le délai passé, l'appli ne tient plus le bout de lecture du tube.
    attendre_que(
        || {
            fs::read_dir("/proc/self/fd")
                .unwrap()
                .filter_map(|fd| fs::read_link(fd.unwrap().path()).ok())
                .all(|cible| cible != tube)
        },
        "tube relâché",
    );
    Command::new("kill").arg(demon.trim()).status().unwrap();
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
    assert_eq!(
        trouver(Some(&path), "claude"),
        Some(dossier.join("b/claude"))
    );
    assert_eq!(trouver(Some(OsStr::new("/nulle-part")), "claude"), None);
    assert_eq!(trouver(None, "claude"), None);
    fs::remove_dir_all(dossier).unwrap();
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

/// Le nombre écrit après `cle` dans la sortie.
fn nombre(lu: &str, cle: &str) -> i32 {
    lu.split(cle)
        .nth(1)
        .and_then(|reste| reste.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("« {cle} » absent de {lu:?}"))
}

/// Le chemin `/dev/pts/N` écrit par `tty` dans la sortie.
fn pts(lu: &str) -> String {
    let debut = lu
        .find("/dev/pts/")
        .expect("aucun /dev/pts/ dans la sortie");
    lu[debut..].split_whitespace().next().unwrap().to_owned()
}

/// La sortie reçue jusqu'au lot vide de la fin, `delai` au plus ; `None` sans fin.
fn jusqu_a_la_fin(reception: &Receiver<Vec<u8>>, delai: Duration) -> Option<String> {
    let fin = Instant::now() + delai;
    let mut lu = Vec::new();
    loop {
        let reste = fin.saturating_duration_since(Instant::now());
        match reception.recv_timeout(reste) {
            Ok(lot) if lot.is_empty() => return Some(String::from_utf8_lossy(&lu).into_owned()),
            Ok(lot) => lu.extend(lot),
            Err(_) => return None,
        }
    }
}

fn attendre_que(condition: impl Fn() -> bool, quoi: &str) {
    let fin = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(Instant::now() < fin, "{quoi} : délai dépassé");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn fermer_a_ne_laisse_aucun_processus_de_a_et_b_vit() {
    let (a, sortie_a) = ouvrir(
        &lancement(
            "/bin/sh",
            &["-c", "echo pid $$; tty; sleep 30 & echo pret; wait"],
        ),
        None,
    );
    let lu_a = attendre(&sortie_a, "pret");
    let groupe_a = nombre(&lu_a, "pid ");
    let tty_a = pts(&lu_a);
    let (b, sortie_b) = ouvrir(
        &lancement("/bin/sh", &["-c", "echo pid $$; tty; echo pret; exec cat"]),
        None,
    );
    let lu_b = attendre(&sortie_b, "pret");
    let pid_b = nombre(&lu_b, "pid ");
    let tty_b = pts(&lu_b);
    assert_ne!(tty_a, tty_b);
    assert!(
        !membres(groupe_a).is_empty(),
        "le groupe de A ne tourne pas"
    );

    a.fermer();
    assert!(
        jusqu_a_la_fin(&sortie_a, Duration::from_millis(2500)).is_some(),
        "A ne finit pas en 2,5 s"
    );
    assert!(a.fini());
    attendre_que(|| membres(groupe_a).is_empty(), "groupe de A vidé");

    assert!(!b.fini(), "B fini avec A");
    b.ecrivain().ecrire(b"vivant\n".to_vec()).unwrap();
    attendre(&sortie_b, "vivant");
    let fds: Vec<String> = fs::read_dir(format!("/proc/{pid_b}/fd"))
        .unwrap()
        .flatten()
        .filter_map(|fd| fs::read_link(fd.path()).ok())
        .map(|cible| cible.display().to_string())
        .collect();
    assert!(
        fds.iter().all(|cible| !cible.contains("ptmx")),
        "B tient un maître : {fds:?}"
    );
    assert!(
        fds.iter()
            .filter(|cible| cible.starts_with("/dev/pts/"))
            .all(|cible| *cible == tty_b),
        "B tient un autre esclave que le sien ({tty_b}) : {fds:?}"
    );
    b.fermer();
}

#[test]
fn fermer_tue_en_moins_de_2_5_s_un_groupe_qui_ignore_hup_et_term() {
    let script = "trap '' HUP TERM; sleep 30 & echo pid $$ petit $!; wait";
    let (terminal, sortie) = ouvrir(&lancement("/bin/sh", &["-c", script]), None);
    let lu = attendre(&sortie, "petit ");
    let chef = nombre(&lu, "pid ");
    let petit = nombre(&lu, "petit ");
    let debut = Instant::now();
    terminal.fermer();
    assert!(
        jusqu_a_la_fin(&sortie, Duration::from_secs(5)).is_some(),
        "aucune fin"
    );
    let duree = debut.elapsed();
    assert!(
        duree >= Duration::from_millis(1900),
        "fin avant le SIGKILL : {duree:?}"
    );
    assert!(
        duree < Duration::from_millis(2500),
        "fin en {duree:?}, 2,5 s au plus"
    );
    attendre_que(
        || !vivant(chef) && !vivant(petit) && membres(chef).is_empty(),
        "groupe vidé",
    );
}

#[test]
fn fermer_envoie_sigterm_une_demi_seconde_apres_sighup() {
    let script =
        "trap 'echo hup' HUP; trap 'echo term; exit' TERM; echo pret; while :; do sleep 0.05; done";
    let (terminal, sortie) = ouvrir(&lancement("/bin/sh", &["-c", script]), None);
    attendre(&sortie, "pret");
    terminal.fermer();
    attendre(&sortie, "hup");
    let hup = Instant::now();
    attendre(&sortie, "term");
    let ecart = hup.elapsed();
    assert!(
        ecart >= Duration::from_millis(400) && ecart < Duration::from_millis(1500),
        "SIGTERM {ecart:?} après SIGHUP, 0,5 s attendu"
    );
    jusqu_a_la_fin(&sortie, Duration::from_secs(5)).expect("aucune fin");
}

#[test]
fn fermer_pendant_le_premier_programme_ne_lance_pas_le_suivant() {
    let premier = lancement("/bin/sh", &["-c", "echo premier; sleep 30"]);
    let ensuite = lancement("/bin/sh", &["-c", "echo ensuite"]);
    let (terminal, sortie) = ouvrir(&premier, Some(ensuite));
    let mut lu = attendre(&sortie, "premier");
    terminal.fermer();
    lu += &jusqu_a_la_fin(&sortie, Duration::from_secs(5)).expect("aucune fin");
    assert!(!lu.contains("ensuite"), "le suivant est parti : {lu:?}");
    assert!(terminal.fini());
}

#[test]
fn un_groupe_dont_le_chef_est_recolte_n_est_jamais_signale() {
    let mut recolte = Command::new("/bin/true").process_group(0).spawn().unwrap();
    recolte.wait().unwrap();
    assert!(!signaler_le_groupe(&recolte, libc::SIGKILL), "chef récolté");

    let mut sorti = Command::new("/bin/true").process_group(0).spawn().unwrap();
    let pid = i32::try_from(sorti.id()).unwrap();
    attendre_que(|| !vivant(pid), "chef sorti");
    assert!(
        !signaler_le_groupe(&sorti, libc::SIGKILL),
        "chef sorti, non récolté"
    );
    assert_eq!(sorti.wait().unwrap().code(), Some(0));

    let mut vif = Command::new("/bin/sleep")
        .arg("30")
        .process_group(0)
        .spawn()
        .unwrap();
    assert!(signaler_le_groupe(&vif, libc::SIGKILL), "chef vivant");
    assert_eq!(vif.wait().unwrap().signal(), Some(libc::SIGKILL));

    // Fermer un terminal fini ne fait rien : son fil de vie, seul à signaler, est sorti.
    let (terminal, sortie) = ouvrir(&lancement("/bin/sh", &["-c", "echo seul"]), None);
    jusqu_a_la_fin(&sortie, Duration::from_secs(5)).expect("aucune fin");
    terminal.fermer();
    assert!(terminal.fini());
    assert!(
        terminal.ecrivain().ecrire(b"x".to_vec()).is_err(),
        "écriture dans un terminal fini"
    );
}

#[test]
fn une_ecriture_en_cours_s_arrete_quand_le_programme_sort() {
    let (terminal, sortie) = ouvrir(
        &lancement("/bin/sh", &["-c", "echo lance; sleep 0.3"]),
        None,
    );
    attendre(&sortie, "lance");
    let debut = Instant::now();
    // Personne ne lit : l'écriture attend la place jusqu'à la sortie du programme.
    let ecrit = terminal
        .ecrivain()
        .ecrire("x\n".repeat(400_000).into_bytes());
    let duree = debut.elapsed();
    assert!(ecrit.is_err(), "une écriture non lue a abouti");
    assert!(
        duree < Duration::from_millis(900),
        "écriture rendue en {duree:?}, pas à la sortie du programme"
    );
    jusqu_a_la_fin(&sortie, Duration::from_secs(5)).expect("aucune fin");
}

#[test]
fn une_ecriture_que_le_programme_ne_lit_pas_expire_en_une_seconde() {
    let (terminal, sortie) = ouvrir(
        &lancement("/bin/sh", &["-c", "echo lance; exec sleep 30"]),
        None,
    );
    attendre(&sortie, "lance");
    let debut = Instant::now();
    let ecrit = terminal
        .ecrivain()
        .ecrire("x\n".repeat(400_000).into_bytes());
    let duree = debut.elapsed();
    assert_eq!(
        ecrit.map_err(|erreur| erreur.kind()),
        Err(std::io::ErrorKind::TimedOut)
    );
    assert!(
        (Duration::from_millis(900)..Duration::from_millis(2500)).contains(&duree),
        "écriture rendue en {duree:?}"
    );
    // Le programme vit toujours.
    assert!(!terminal.fini());
    terminal.fermer();
    jusqu_a_la_fin(&sortie, Duration::from_secs(5)).expect("aucune fin");
}

#[test]
fn une_tache_d_une_autre_session_ne_garde_ni_le_pty_ni_la_lecture() {
    let dossier = dossier_jetable("pty-ferme");
    let temoin = dossier.join("pid");
    let eio = dossier.join("eio");
    // La tâche écrit sur l'esclave jusqu'à l'erreur, qui ne vient qu'une fois le maître fermé partout.
    let script = format!(
        "setsid sh -c 'echo $$ > {0}; while printf .; do sleep 0.05; done; echo eio > {1}' & \
         while [ ! -s {0} ]; do :; done; echo lance; sleep 0.3",
        temoin.display(),
        eio.display()
    );
    let (terminal, sortie) = ouvrir(&lancement("/bin/sh", &["-c", &script]), None);
    attendre(&sortie, "lance");
    let ecrit = std::thread::scope(|fil| {
        // Une écriture que personne ne lit, en cours à la fin du chef.
        let ecriture = fil.spawn(|| {
            terminal
                .ecrivain()
                .ecrire("x\n".repeat(400_000).into_bytes())
        });
        assert!(
            jusqu_a_la_fin(&sortie, Duration::from_secs(5)).is_some(),
            "aucune fin tant que la tâche tient l'esclave"
        );
        ecriture.join().unwrap()
    });
    assert!(ecrit.is_err(), "une écriture non lue a abouti");
    attendre_que(|| eio.exists(), "écriture de la tâche en erreur");
    assert!(
        sortie.recv_timeout(Duration::from_millis(300)).is_err(),
        "un lot après la fin"
    );
    let pid = fs::read_to_string(&temoin).unwrap().trim().to_owned();
    let _ = Command::new("kill").arg(&pid).output();
    fs::remove_dir_all(dossier).unwrap();
}

/// Un faux `claude` sur la session d'`exemple` : note son option de session dans `lances`, puis
/// exécute `corps` (sh, `$2` : l'UUID).
fn faux_claude(dossier: &Path, corps: &str) -> Lancement {
    let programme = dossier.join("claude");
    let script = format!(
        "#!/bin/sh\necho \"$1\" >> {}\n{corps}\n",
        dossier.join("lances").display()
    );
    fs::write(&programme, script).unwrap();
    fs::set_permissions(&programme, fs::Permissions::from_mode(0o755)).unwrap();
    Lancement {
        programme,
        arguments: arguments_de_claude("exemple"),
        ..lancement("/bin/sh", &[])
    }
}

#[test]
fn la_table_de_relance_de_claude() {
    let prise = r#"echo "Error: Session ID $2 is already in use."; exit 1"#;
    let absente = r#"echo "No conversation found with session ID: $2"; exit 1"#;
    let cas = [
        (
            "deux refus",
            format!("case \"$1\" in --session-id) {prise};; *) {absente};; esac"),
            "--session-id\n--resume\n",
            Vie::Shell(Some(Raison::SessionIntrouvable)),
        ),
        (
            "reprise acceptée",
            format!("case \"$1\" in --session-id) {prise};; *) echo repris; exec sleep 30;; esac"),
            "--session-id\n--resume\n",
            Vie::Claude,
        ),
        (
            "session neuve, puis sortie",
            "exit 0".to_owned(),
            "--session-id\n",
            Vie::Shell(None),
        ),
        (
            "autre erreur",
            r#"echo "Error: autre"; exit 1"#.to_owned(),
            "--session-id\n",
            Vie::Shell(None),
        ),
        (
            "reprise sortie sans refus",
            format!("case \"$1\" in --session-id) {prise};; *) exit 0;; esac"),
            "--session-id\n--resume\n",
            Vie::Shell(None),
        ),
        (
            "reprise qui ne part pas",
            format!("chmod -x \"$0\"; {prise}"),
            "--session-id\n",
            Vie::Shell(Some(Raison::LancementEnEchec {
                programme: "claude".to_owned(),
                erreur: "Permission denied (os error 13)".to_owned(),
            })),
        ),
        (
            "texte du refus sans le code",
            r#"echo "Session ID $2 is already in use."; exit 0"#.to_owned(),
            "--session-id\n",
            Vie::Shell(None),
        ),
    ];
    for (nom, corps, lances, vie) in cas {
        let dossier = dossier_jetable(&format!("relance-{}", nom.replace(' ', "-")));
        let claude = faux_claude(&dossier, &corps);
        let shell = lancement("/bin/sh", &["-c", "exec sleep 30"]);
        let (terminal, _sortie) = ouvrir(&claude, Some(shell));
        attendre_que(|| terminal.vie() == vie, nom);
        // Aucune relance de plus ne suit.
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(terminal.vie(), vie, "{nom}");
        assert_eq!(
            fs::read_to_string(dossier.join("lances")).unwrap(),
            lances,
            "{nom}"
        );
        terminal.fermer();
        attendre_que(|| terminal.fini(), nom);
        fs::remove_dir_all(dossier).unwrap();
    }
}

#[test]
fn un_claude_qui_ne_part_pas_laisse_le_shell_et_son_erreur() {
    let dossier = dossier_jetable("claude-non-executable");
    let claude = faux_claude(&dossier, "exit 0");
    fs::set_permissions(&claude.programme, fs::Permissions::from_mode(0o644)).unwrap();
    let shell = lancement("/bin/sh", &["-c", "exec sleep 30"]);
    let (terminal, _sortie) = ouvrir(&claude, Some(shell));
    assert_eq!(
        terminal.vie(),
        Vie::Shell(Some(Raison::LancementEnEchec {
            programme: "claude".to_owned(),
            erreur: "Permission denied (os error 13)".to_owned(),
        }))
    );
    terminal.fermer();
    attendre_que(|| terminal.fini(), "fin");
    fs::remove_dir_all(dossier).unwrap();
}

#[test]
fn chaque_changement_de_programme_est_signale() {
    let changes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let compte = std::sync::Arc::clone(&changes);
    let (envoi, sortie) = sortie();
    let terminal = Terminal::ouvrir(
        programmes(
            &lancement("/bin/sh", &["-c", "echo premier"]),
            Some(lancement("/bin/sh", &["-c", "sleep 0.2; echo ensuite"])),
        ),
        (80, 24),
        envoi,
        Box::new(move || {
            compte.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }),
    )
    .unwrap();
    assert_eq!(terminal.vie(), Vie::Claude);
    jusqu_a_la_fin(&sortie, Duration::from_secs(5)).expect("aucune fin");
    attendre_que(
        || changes.load(std::sync::atomic::Ordering::Relaxed) == 2,
        "passage au shell, puis fin",
    );
    assert_eq!(terminal.vie(), Vie::Fini(None));
    assert_eq!(terminal.groupe(), None);
}

#[test]
fn sans_claude_le_shell_dit_claude_introuvable_et_porte_son_groupe() {
    let (terminal, sortie) = ouvrir(
        &lancement("/bin/sh", &["-c", "echo pid $$; exec sleep 30"]),
        None,
    );
    let pid = nombre(&attendre(&sortie, "pid "), "pid ");
    assert_eq!(
        terminal.vie(),
        Vie::Shell(Some(Raison::ClaudeIntrouvable {
            shell: "sh".to_owned()
        }))
    );
    assert_eq!(terminal.groupe(), Some(pid));
    terminal.fermer();
    jusqu_a_la_fin(&sortie, Duration::from_secs(5)).expect("aucune fin");
    assert_eq!(terminal.groupe(), None);
}

#[test]
fn le_shell_de_repli_qui_ne_part_pas_finit_le_terminal_avec_sa_raison() {
    let claude = lancement("/bin/sh", &["-c", "echo claude"]);
    let (terminal, sortie) = ouvrir(&claude, Some(lancement("/nulle-part/fish", &[])));
    jusqu_a_la_fin(&sortie, Duration::from_secs(5)).expect("aucune fin");
    match terminal.vie() {
        Vie::Fini(Some(Raison::LancementEnEchec { programme, erreur })) => {
            assert_eq!(programme, "fish");
            assert!(!erreur.is_empty());
        }
        autre => panic!("fin sans raison : {autre:?}"),
    }
}

#[test]
fn en_pause_la_fin_du_programme_envoie_encore_le_reste() {
    let (_terminal, sortie) = ouvrir(
        &lancement(
            "/bin/sh",
            &[
                "-c",
                "head -c 1048576 /dev/zero; sleep 0.3; printf FIN-DU-RESTE",
            ],
        ),
        None,
    );
    let lu = jusqu_a_la_fin(&sortie, Duration::from_secs(5)).expect("aucune fin");
    assert!(lu.ends_with("FIN-DU-RESTE"), "reste perdu en pause");
}

#[test]
fn la_lecture_s_arrete_au_seuil_sans_acquittement() {
    let (terminal, sortie) = ouvrir(&lancement("/usr/bin/yes", &[]), None);
    let mut recu = 0;
    while let Ok(lot) = sortie.recv_timeout(Duration::from_millis(500)) {
        recu += lot.len();
        assert!(
            recu < 3 * PAUSE,
            "la lecture ne s'arrête pas : {recu} octets"
        );
    }
    assert!(recu >= PAUSE, "arrêt avant le seuil : {recu} octets");
    assert!(
        recu < 2 * PAUSE + 65536,
        "arrêt bien après le seuil : {recu} octets"
    );
    terminal.acquitter(recu);
    let encore = sortie
        .recv_timeout(Duration::from_secs(2))
        .expect("la lecture ne reprend pas après l'acquittement");
    assert!(!encore.is_empty());
    terminal.fermer();
    jusqu_a_la_fin(&sortie, Duration::from_secs(5)).expect("aucune fin");
}

#[test]
fn un_rattachement_remet_le_compte_non_acquitte_a_zero() {
    let (terminal, ancienne) = ouvrir(&lancement("/usr/bin/yes", &[]), None);
    while ancienne.recv_timeout(Duration::from_millis(500)).is_ok() {}
    let (envoi, nouvelle) = sortie();
    terminal.rattacher(envoi, (80, 24)).unwrap();
    assert!(
        nouvelle
            .recv_timeout(Duration::from_secs(2))
            .is_ok_and(|lot| !lot.is_empty()),
        "le nouvel écran ne reçoit rien"
    );
    terminal.fermer();
    jusqu_a_la_fin(&nouvelle, Duration::from_secs(5)).expect("aucune fin");
}

#[test]
fn un_rattachement_apres_la_fin_recoit_le_lot_vide() {
    let (terminal, ancienne) = ouvrir(&lancement("/bin/sh", &["-c", "echo seul"]), None);
    jusqu_a_la_fin(&ancienne, Duration::from_secs(5)).expect("aucune fin");
    let (envoi, nouvelle) = sortie();
    terminal.rattacher(envoi, (80, 24)).unwrap();
    assert_eq!(
        nouvelle.recv_timeout(Duration::from_secs(1)).unwrap(),
        Vec::<u8>::new()
    );
}

#[test]
fn le_rattachement_fait_redessiner_le_programme() {
    // Comme claude (Node), ne redessine que si la taille lue a vraiment changé.
    let script = r#"d=; while :; do s=$(stty size); [ "$s" != "$d" ] && echo "taille $s" && d=$s; sleep 0.01; done"#;
    let (terminal, ancienne) = ouvrir(&lancement("/bin/sh", &["-c", script]), None);
    attendre(&ancienne, "taille 24 80");
    let (envoi, nouvelle) = sortie();
    // Même taille qu'à l'ouverture : le programme voit quand même un changement, puis la taille.
    terminal.rattacher(envoi, (80, 24)).unwrap();
    let lu = attendre(&nouvelle, "taille 24 80");
    assert!(lu.contains("taille 23 80\r\ntaille 24 80"), "{lu:?}");
    terminal.fermer();
}

#[test]
fn le_rattachement_fait_redessiner_un_programme_qui_ecrit_deja() {
    // Une sortie continue, et la taille relue toutes les 50 ms seulement.
    let script = r#"(while :; do echo tic; sleep 0.005; done) & d=; while :; do s=$(stty size); [ "$s" != "$d" ] && echo "taille $s" && d=$s; sleep 0.05; done"#;
    let (terminal, ancienne) = ouvrir(&lancement("/bin/sh", &["-c", script]), None);
    attendre(&ancienne, "taille 24 80");
    let (envoi, nouvelle) = sortie();
    terminal.rattacher(envoi, (80, 24)).unwrap();
    let lu = attendre(&nouvelle, "taille 23 80");
    assert!(!lu.contains("taille 24 80"), "{lu:?}");
    attendre(&nouvelle, "taille 24 80");
    terminal.fermer();
}

#[test]
fn une_taille_posee_pendant_le_rattachement_reste() {
    let script = r#"d=; while :; do s=$(stty size); [ "$s" != "$d" ] && echo "taille $s" && d=$s; sleep 0.01; done"#;
    let (terminal, ancienne) = ouvrir(&lancement("/bin/sh", &["-c", script]), None);
    attendre(&ancienne, "taille 24 80");
    let (envoi, nouvelle) = sortie();
    terminal.rattacher(envoi, (80, 24)).unwrap();
    // L'écran pose aussitôt une taille, même identique à la ligne de moins du rattachement.
    terminal.taille(80, 23).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let lu: Vec<u8> = nouvelle.try_iter().flatten().collect();
    let lu = String::from_utf8_lossy(&lu);
    assert!(
        lu.contains("taille 23 80") && !lu.contains("taille 24 80"),
        "{lu:?}"
    );
    terminal.fermer();
}

#[test]
fn un_second_verrou_des_terminaux_est_refuse() {
    let dossier = dossier_jetable("instance");
    let chemin = dossier.join("config/terminaux.lock");
    let premier = prendre_l_instance(&chemin).unwrap();
    assert_eq!(
        prendre_l_instance(&chemin).unwrap_err(),
        Indisponible::AutreFenetre
    );
    drop(premier);
    // Un enfant d'un autre test, entre fork et exec, peut tenir le descripteur un instant.
    attendre_que(|| prendre_l_instance(&chemin).is_ok(), "verrou relâché");
    fs::write(dossier.join("fichier"), "").unwrap();
    assert!(matches!(
        prendre_l_instance(&dossier.join("fichier/terminaux.lock")),
        Err(Indisponible::VerrouImpossible(_))
    ));
    fs::remove_dir_all(dossier).unwrap();
}

#[test]
fn le_shell_de_passwd_est_celui_de_getent() {
    let uid = Command::new("id").arg("-u").output().unwrap();
    let uid = String::from_utf8(uid.stdout).unwrap();
    let entree = Command::new("getent")
        .args(["passwd", uid.trim()])
        .output()
        .unwrap();
    let entree = String::from_utf8(entree.stdout).unwrap();
    let attendu = entree.trim().rsplit(':').next().unwrap();
    assert_eq!(shell_de_passwd(), Some(PathBuf::from(attendu)));
}
