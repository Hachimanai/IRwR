//! Terminal d'une pièce : un pseudo-terminal dont le maître reste dans l'appli, `claude` lancé
//! dans sa propre session, puis le shell quand il se termine ; la sortie part par lots.

use crate::runs::{chef_sorti, signaler};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Regroupement de la sortie : un envoi par image environ.
const LOT: Duration = Duration::from_millis(16);
/// Au-delà, le lot part sans attendre la fin des 16 ms.
const LOT_MAXIMAL: usize = 1 << 20;
/// Délai maximal de l'interrogation du shell.
pub const DELAI_DU_SHELL: Duration = Duration::from_secs(5);
/// Fermeture : chaque signal au groupe du programme, à son délai depuis la demande.
const ESCALADE: [(Duration, i32); 3] = [
    (Duration::ZERO, libc::SIGHUP),
    (Duration::from_millis(500), libc::SIGTERM),
    (Duration::from_secs(2), libc::SIGKILL),
];
/// Au-delà, une frappe que le programme ne lit pas est refusée.
const DELAI_D_ECRITURE: Duration = Duration::from_secs(1);
/// Intervalle de la veille du programme du terminal.
const PAS: Duration = Duration::from_millis(20);
/// Bornes du `PATH` dans la sortie du shell interrogé.
const MARQUE: &str = "--irwr-path--";

/// Reçoit chaque lot de sortie du terminal.
pub type Sortie = Box<dyn Fn(Vec<u8>) + Send>;

/// Un programme à lancer dans le terminal : chemin absolu, arguments, dossier et environnement
/// complet (rien n'est hérité de l'appli).
#[derive(Clone, Debug, PartialEq)]
pub struct Lancement {
    pub programme: PathBuf,
    pub arguments: Vec<OsString>,
    pub dossier: PathBuf,
    pub environnement: Vec<(OsString, OsString)>,
}

/// Terminaux ouverts, par nom de pièce ; un terminal fini y reste jusqu'à sa réouverture.
#[derive(Default)]
pub struct Terminaux(pub HashMap<String, Terminal>);

impl Terminaux {
    /// Le terminal de la pièce, s'il n'est pas fini.
    pub fn vivant(&self, nom: &str) -> Option<&Terminal> {
        self.0.get(nom).filter(|terminal| !terminal.fini())
    }
}

pub struct Terminal {
    /// Fermé à la fin du dernier programme.
    maitre: Arc<Mutex<Option<File>>>,
    sortie: Arc<Mutex<Sortie>>,
    fini: Arc<AtomicBool>,
    fermeture: Arc<AtomicBool>,
}

impl Terminal {
    /// Ouvre le pseudo-terminal à la taille donnée, lance `premier`, puis `ensuite` quand il se
    /// termine ; `ensuite` tout de suite si `premier` ne se lance pas. Un lot vide de la sortie
    /// marque la fin du terminal.
    pub fn ouvrir(
        premier: &Lancement,
        ensuite: Option<Lancement>,
        (colonnes, lignes): (u16, u16),
        sortie: Sortie,
    ) -> io::Result<Self> {
        let (maitre, esclave) = ouvrir_pty()?;
        poser_taille(&maitre, colonnes, lignes)?;
        let sortie = Arc::new(Mutex::new(sortie));
        let fini = Arc::new(AtomicBool::new(false));
        let fermeture = Arc::new(AtomicBool::new(false));
        let (arret, signal_d_arret) = tube()?;
        let lecteur = maitre.try_clone()?;
        let pour_lire = Arc::clone(&sortie);
        let lecture = std::thread::Builder::new()
            .name("terminal-lecture".to_owned())
            .spawn(move || lire(lecteur, &arret, &pour_lire))?;
        let (enfant, ensuite) = match (lancer(premier, &esclave), ensuite) {
            (Ok(enfant), ensuite) => (enfant, ensuite),
            (Err(_), Some(repli)) => (lancer(&repli, &esclave)?, None),
            (Err(erreur), None) => return Err(erreur),
        };
        let maitre = Arc::new(Mutex::new(Some(maitre)));
        let pour_fermer = Arc::clone(&maitre);
        let pour_veiller = Arc::clone(&fermeture);
        let pour_finir = Arc::clone(&fini);
        let pour_le_lot_vide = Arc::clone(&sortie);
        std::thread::Builder::new()
            .name("terminal-vie".to_owned())
            .spawn(move || {
                veiller(enfant, ensuite, &esclave, &pour_veiller);
                // Une tâche d'une autre session qui tient l'esclave ne garde ni le pty ni la lecture.
                drop(esclave);
                pour_fermer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take();
                drop(signal_d_arret);
                let _ = lecture.join();
                pour_finir.store(true, Ordering::Relaxed);
                (pour_le_lot_vide
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner))(Vec::new());
            })?;
        Ok(Terminal {
            maitre,
            sortie,
            fini,
            fermeture,
        })
    }

    /// Ferme le terminal : SIGHUP au groupe du programme, SIGTERM 0,5 s après, SIGKILL à 2 s ; le
    /// programme suivant ne part pas. Rend la main tout de suite.
    pub fn fermer(&self) {
        self.fermeture.store(true, Ordering::Relaxed);
    }

    /// Envoie la sortie à un nouvel écran (page rechargée) ; l'ancien ne reçoit plus rien.
    pub fn rattacher(&self, sortie: Sortie) {
        *self.sortie.lock().unwrap_or_else(PoisonError::into_inner) = sortie;
    }

    /// Vrai quand le dernier programme du terminal est sorti.
    pub fn fini(&self) -> bool {
        self.fini.load(Ordering::Relaxed)
    }

    /// Frappes de l'écran, vers le programme du terminal ; refusées si le programme ne les lit
    /// pas en 1 s.
    pub fn ecrire(&self, octets: &[u8]) -> io::Result<()> {
        let mut maitre = self.maitre()?;
        let echeance = Instant::now() + DELAI_D_ECRITURE;
        let mut reste = octets;
        while !reste.is_empty() {
            match maitre.write(reste) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(ecrits) => reste = &reste[ecrits..],
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    attendre_la_place(&maitre, echeance)?;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Nouvelle taille, en cellules ; le programme reçoit SIGWINCH.
    pub fn taille(&self, colonnes: u16, lignes: u16) -> io::Result<()> {
        poser_taille(&self.maitre()?, colonnes, lignes)
    }

    /// Une copie du maître, prise sous le verrou : une écriture bloquée ne retient pas la fin.
    fn maitre(&self) -> io::Result<File> {
        self.maitre
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "terminal fini"))?
            .try_clone()
    }
}

/// Envoie `signal` au groupe d'un chef qui n'est pas sorti ; rend vrai si le signal part. Un
/// chef sorti n'est jamais signalé, récolté ou non.
pub fn signaler_le_groupe(chef: &Child, signal: i32) -> bool {
    if chef_sorti(chef) {
        return false;
    }
    signaler(groupe(chef), signal);
    true
}

fn groupe(chef: &Child) -> i32 {
    i32::try_from(chef.id()).unwrap_or(0)
}

/// Tube dont la fermeture du côté écriture arrête la lecture.
fn tube() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut bouts = [0; 2];
    // SAFETY : pipe2 remplit les deux entiers de `bouts`, vérifiés par le retour.
    if unsafe { libc::pipe2(bouts.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : les deux descripteurs viennent d'être ouverts et n'appartiennent qu'ici.
    Ok(unsafe {
        (
            OwnedFd::from_raw_fd(bouts[0]),
            OwnedFd::from_raw_fd(bouts[1]),
        )
    })
}

/// Attend que le maître accepte une écriture, jusqu'à `echeance` ; refuse si plus personne ne
/// tient l'esclave.
fn attendre_la_place(maitre: &File, echeance: Instant) -> io::Result<()> {
    let reste = echeance.saturating_duration_since(Instant::now());
    let trop_long = || {
        io::Error::new(
            io::ErrorKind::TimedOut,
            "le programme ne lit pas ses frappes",
        )
    };
    if reste.is_zero() {
        return Err(trop_long());
    }
    let mut attendu = libc::pollfd {
        fd: maitre.as_raw_fd(),
        events: libc::POLLOUT,
        revents: 0,
    };
    let attente = i32::try_from(reste.as_millis().max(1)).unwrap_or(i32::MAX);
    // SAFETY : `attendu` est un pollfd valide sur le maître ouvert.
    let pret = unsafe { libc::poll(&raw mut attendu, 1, attente) };
    if pret < 0 {
        let erreur = io::Error::last_os_error();
        return match erreur.kind() {
            io::ErrorKind::Interrupted => Ok(()),
            _ => Err(erreur),
        };
    }
    if pret == 0 {
        return Err(trop_long());
    }
    if attendu.revents & libc::POLLOUT == 0 {
        return Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "le programme du terminal est sorti",
        ));
    }
    Ok(())
}

/// Taille du pseudo-terminal, en cellules ; une taille nulle est refusée.
fn poser_taille(maitre: &File, colonnes: u16, lignes: u16) -> io::Result<()> {
    if colonnes == 0 || lignes == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "taille nulle"));
    }
    let taille = libc::winsize {
        ws_row: lignes,
        ws_col: colonnes,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY : `taille` est une winsize valide, lue par l'ioctl sur le maître ouvert.
    if unsafe { libc::ioctl(maitre.as_raw_fd(), libc::TIOCSWINSZ, &raw const taille) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Maître non bloquant et esclave d'un pseudo-terminal neuf, tous deux fermés à l'exec d'un
/// autre enfant.
fn ouvrir_pty() -> io::Result<(File, OwnedFd)> {
    // SAFETY : posix_openpt ne touche aucune mémoire ; le descripteur rendu est vérifié.
    let brut = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
    if brut < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : `brut` vient d'être ouvert et n'appartient qu'ici.
    let maitre = unsafe { File::from_raw_fd(brut) };
    // SAFETY : fcntl lit puis pose les drapeaux du maître ouvert.
    if unsafe {
        libc::fcntl(
            brut,
            libc::F_SETFL,
            libc::fcntl(brut, libc::F_GETFL) | libc::O_NONBLOCK,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut nom = [0u8; 128];
    // SAFETY : grantpt, unlockpt et ptsname_r lisent le maître ouvert ; `nom` a la place annoncée.
    let pret = unsafe {
        libc::grantpt(brut) == 0
            && libc::unlockpt(brut) == 0
            && libc::ptsname_r(brut, nom.as_mut_ptr().cast(), nom.len()) == 0
    };
    if !pret {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : ptsname_r a écrit une chaîne C terminée par un zéro dans `nom`.
    let chemin = unsafe { std::ffi::CStr::from_ptr(nom.as_ptr().cast()) };
    // SAFETY : `chemin` est une chaîne C valide ; le descripteur rendu est vérifié.
    let esclave = unsafe {
        libc::open(
            chemin.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
        )
    };
    if esclave < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : `esclave` vient d'être ouvert et n'appartient qu'ici.
    Ok((maitre, unsafe { OwnedFd::from_raw_fd(esclave) }))
}

/// Lance le programme sur l'esclave, chef d'une session neuve dont l'esclave est le terminal de
/// contrôle : son numéro de groupe est son PID.
fn lancer(lancement: &Lancement, esclave: &OwnedFd) -> io::Result<Child> {
    let mut commande = Command::new(&lancement.programme);
    commande
        .args(&lancement.arguments)
        .current_dir(&lancement.dossier)
        .env_clear()
        .envs(
            lancement
                .environnement
                .iter()
                .map(|(cle, valeur)| (cle, valeur)),
        )
        .stdin(Stdio::from(esclave.try_clone()?))
        .stdout(Stdio::from(esclave.try_clone()?))
        .stderr(Stdio::from(esclave.try_clone()?));
    // SAFETY : entre fork et exec, seuls setsid et ioctl, sûrs après un fork.
    unsafe {
        commande.pre_exec(|| {
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    commande.spawn()
}

/// Seul fil qui signale et récolte le chef : à sa sortie, tue son groupe, le récolte, puis lance
/// `ensuite` sauf fermeture, qui suit `ESCALADE`.
fn veiller(mut chef: Child, ensuite: Option<Lancement>, esclave: &OwnedFd, fermeture: &AtomicBool) {
    let mut suivant = ensuite;
    let mut demande: Option<Instant> = None;
    let mut envoyes = 0;
    loop {
        if chef_sorti(&chef) {
            // Le groupe se vide avant que son numéro se libère.
            signaler(groupe(&chef), libc::SIGKILL);
            let _ = chef.wait();
            let lance = suivant
                .take()
                .filter(|_| !fermeture.load(Ordering::Relaxed))
                .map(|lancement| lancer(&lancement, esclave));
            match lance {
                Some(Ok(nouveau)) => chef = nouveau,
                _ => return,
            }
            continue;
        }
        if fermeture.load(Ordering::Relaxed) {
            let depuis = demande.get_or_insert_with(Instant::now).elapsed();
            while let Some(&(delai, signal)) = ESCALADE.get(envoyes)
                && depuis >= delai
            {
                signaler_le_groupe(&chef, signal);
                envoyes += 1;
            }
        }
        std::thread::sleep(PAS);
    }
}

/// Lit le maître et envoie la sortie par lots de 16 ms, jusqu'à la fin de l'esclave ou la
/// fermeture d'`arret`, puis 1 Mio au plus de reste.
fn lire(mut maitre: File, arret: &OwnedFd, sortie: &Mutex<Sortie>) {
    let mut lot = Vec::new();
    let mut apres_l_arret = 0;
    let mut bloc = vec![0u8; 65536];
    let mut echeance: Option<Instant> = None;
    let envoyer = |lot: &mut Vec<u8>| {
        if !lot.is_empty() {
            (sortie.lock().unwrap_or_else(PoisonError::into_inner))(std::mem::take(lot));
        }
    };
    loop {
        let attente = echeance.map_or(-1, |fin| {
            let reste = fin.saturating_duration_since(Instant::now()).as_micros();
            i32::try_from(reste.div_ceil(1000)).unwrap_or(i32::MAX)
        });
        let mut attendus = [maitre.as_raw_fd(), arret.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // SAFETY : `attendus` porte deux pollfd valides sur des descripteurs ouverts.
        let pret = unsafe { libc::poll(attendus.as_mut_ptr(), 2, attente) };
        if pret < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            break;
        }
        let lisible = pret > 0 && attendus[0].revents != 0;
        let arrete = pret > 0 && attendus[1].revents != 0;
        if lisible {
            match maitre.read(&mut bloc) {
                Ok(0) => break,
                Ok(lus) => {
                    lot.extend_from_slice(&bloc[..lus]);
                    echeance.get_or_insert_with(|| Instant::now() + LOT);
                    if arrete {
                        apres_l_arret += lus;
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                Err(_) => break,
            }
        }
        if arrete && (!lisible || apres_l_arret >= LOT_MAXIMAL) {
            break;
        }
        if echeance.is_some_and(|fin| Instant::now() >= fin) || lot.len() >= LOT_MAXIMAL {
            envoyer(&mut lot);
            echeance = None;
        }
    }
    envoyer(&mut lot);
}

/// Identifiant de session Claude de la pièce : UUID v8 (RFC 9562) tiré du SHA-256 du nom.
pub fn uuid_de_session(nom: &str) -> String {
    let mut octets: [u8; 16] = Sha256::digest(nom.as_bytes())[..16]
        .try_into()
        .unwrap_or_default();
    octets[6] = (octets[6] & 0x0f) | 0x80;
    octets[8] = (octets[8] & 0x3f) | 0x80;
    let hex: String = octets.iter().map(|o| format!("{o:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// Arguments de `claude` pour la pièce, depuis la racine du dépôt.
pub fn arguments_de_claude(nom: &str) -> Vec<OsString> {
    [
        "--session-id".to_owned(),
        uuid_de_session(nom),
        "--name".to_owned(),
        nom.to_owned(),
        "--append-system-prompt".to_owned(),
        format!("Ce terminal travaille la pièce {nom}, dans pieces/{nom}/."),
    ]
    .into_iter()
    .map(OsString::from)
    .collect()
}

/// Environnement du terminal : celui de l'appli sans les variables de session de Claude Code,
/// avec le `PATH` du shell interactif et la pièce.
pub fn environnement(
    herite: impl Iterator<Item = (OsString, OsString)>,
    path: Option<&OsStr>,
    nom: &str,
) -> Vec<(OsString, OsString)> {
    let mut variables: Vec<(OsString, OsString)> = herite
        .filter(|(cle, _)| {
            let cle = cle.as_bytes();
            cle != b"CLAUDECODE"
                && !cle.starts_with(b"CLAUDE_CODE_")
                && !matches!(cle, b"TERM" | b"COLORTERM" | b"IRWR_PIECE")
                && (path.is_none() || cle != b"PATH")
        })
        .collect();
    variables.extend([
        ("TERM".into(), "xterm-256color".into()),
        ("COLORTERM".into(), "truecolor".into()),
        ("IRWR_PIECE".into(), nom.into()),
    ]);
    if let Some(path) = path {
        variables.push(("PATH".into(), path.to_owned()));
    }
    variables
}

/// Le shell de l'utilisateur : `$SHELL` s'il est absolu.
// shortcut: pas de repli sur le shell de passwd, /bin/sh sans $SHELL ; à ajouter avec la vie des terminaux.
pub fn shell() -> PathBuf {
    std::env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|chemin| chemin.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/bin/sh"))
}

/// Le `PATH` imprimé entre les deux marques, s'il y est entier.
pub fn extraire_path(sortie: &[u8]) -> Option<OsString> {
    let texte = String::from_utf8_lossy(sortie);
    let mut morceaux = texte.split(MARQUE);
    morceaux.next()?;
    let path = morceaux.next()?;
    morceaux.next()?;
    let path = path.trim_matches('\n');
    (!path.is_empty() && !path.contains('\n')).then(|| OsString::from(path))
}

/// Chaque dossier du `PATH` rendu à son chemin réel : un dossier propre à un shell (fnm) peut
/// disparaître avec lui. Un dossier introuvable reste tel quel.
pub fn path_reel(path: &OsStr) -> OsString {
    let dossiers: Vec<PathBuf> = std::env::split_paths(path)
        .map(|dossier| std::fs::canonicalize(&dossier).unwrap_or(dossier))
        .collect();
    std::env::join_paths(dossiers).unwrap_or_else(|_| path.to_owned())
}

/// Interroge le shell interactif, sans terminal ni entrée, et rend son `PATH` réel ; `None`
/// au-delà du délai ou sans marques.
pub fn capter_path(shell: &Path, delai: Duration) -> Option<OsString> {
    let script = format!("printf '%s\\n' {MARQUE}; printenv PATH; printf '%s\\n' {MARQUE}");
    let mut commande = Command::new(shell);
    commande
        .args(["-i", "-c", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // SAFETY : setsid seul entre fork et exec : aucun terminal de contrôle, groupe à part.
    unsafe {
        commande.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut enfant = commande.spawn().ok()?;
    let mut lecture = enfant.stdout.take()?;
    let (envoi, reception) = mpsc::channel();
    std::thread::spawn(move || {
        let mut lu = Vec::new();
        let mut bloc = [0u8; 4096];
        while let Ok(n @ 1..) = lecture.read(&mut bloc) {
            lu.extend_from_slice(&bloc[..n]);
            if let Some(path) = extraire_path(&lu) {
                let _ = envoi.send(path);
                return;
            }
        }
    });
    let path = reception.recv_timeout(delai).ok();
    // Le chef non récolté tient le groupe.
    signaler(groupe(&enfant), libc::SIGKILL);
    let _ = enfant.wait();
    path.map(|path| path_reel(&path))
}

/// Premier fichier exécutable `nom` des dossiers absolus du `PATH`.
pub fn trouver(path: &OsStr, nom: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .filter(|dossier| dossier.is_absolute())
        .map(|dossier| dossier.join(nom))
        .find(|chemin| {
            std::fs::metadata(chemin)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
}
