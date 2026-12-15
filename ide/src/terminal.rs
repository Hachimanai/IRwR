//! Terminal d'une pièce : un pseudo-terminal dont le maître reste dans l'appli, `claude` lancé
//! dans sa propre session, puis le shell quand il se termine ; la sortie part par lots.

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
    maitre: File,
    sortie: Arc<Mutex<Sortie>>,
    fini: Arc<AtomicBool>,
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
        let (enfant, ensuite) = match (lancer(premier, &esclave), ensuite) {
            (Ok(enfant), ensuite) => (enfant, ensuite),
            (Err(_), Some(repli)) => (lancer(&repli, &esclave)?, None),
            (Err(erreur), None) => return Err(erreur),
        };
        let sortie = Arc::new(Mutex::new(sortie));
        let fini = Arc::new(AtomicBool::new(false));
        let lecteur = maitre.try_clone()?;
        let pour_lire = Arc::clone(&sortie);
        std::thread::Builder::new()
            .name("terminal-lecture".to_owned())
            .spawn(move || lire(lecteur, &pour_lire))?;
        let pour_veiller = Arc::clone(&fini);
        let pour_finir = Arc::clone(&sortie);
        std::thread::Builder::new()
            .name("terminal-vie".to_owned())
            .spawn(move || {
                veiller(enfant, ensuite, &esclave, &pour_veiller);
                drop(esclave);
                // Laisse passer le dernier lot de la lecture avant de marquer la fin.
                std::thread::sleep(Duration::from_millis(100));
                (pour_finir.lock().unwrap_or_else(PoisonError::into_inner))(Vec::new());
            })?;
        Ok(Terminal {
            maitre,
            sortie,
            fini,
        })
    }

    /// Envoie la sortie à un nouvel écran (page rechargée) ; l'ancien ne reçoit plus rien.
    pub fn rattacher(&self, sortie: Sortie) {
        *self.sortie.lock().unwrap_or_else(PoisonError::into_inner) = sortie;
    }

    /// Vrai quand le dernier programme du terminal est sorti.
    pub fn fini(&self) -> bool {
        self.fini.load(Ordering::Relaxed)
    }

    /// Frappes de l'écran, vers le programme du terminal.
    pub fn ecrire(&self, octets: &[u8]) -> io::Result<()> {
        (&self.maitre).write_all(octets)
    }

    /// Nouvelle taille, en cellules ; le programme reçoit SIGWINCH.
    pub fn taille(&self, colonnes: u16, lignes: u16) -> io::Result<()> {
        poser_taille(&self.maitre, colonnes, lignes)
    }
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

/// Maître et esclave d'un pseudo-terminal neuf, tous deux fermés à l'exec d'un autre enfant.
fn ouvrir_pty() -> io::Result<(File, OwnedFd)> {
    // SAFETY : posix_openpt ne touche aucune mémoire ; le descripteur rendu est vérifié.
    let brut = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
    if brut < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY : `brut` vient d'être ouvert et n'appartient qu'ici.
    let maitre = unsafe { File::from_raw_fd(brut) };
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

/// Attend la sortie du chef sans le récolter, tue son groupe, puis le récolte : le numéro de
/// groupe ne peut pas être repris entre-temps. Lance ensuite `ensuite` sur le même esclave.
fn veiller(mut enfant: Child, ensuite: Option<Lancement>, esclave: &OwnedFd, fini: &AtomicBool) {
    let mut suivant = ensuite;
    loop {
        attendre_sans_recolter(&enfant);
        let groupe = i32::try_from(enfant.id()).unwrap_or(0);
        if groupe > 1 {
            // SAFETY : killpg ne touche aucune mémoire ; le chef non récolté tient le groupe.
            unsafe { libc::killpg(groupe, libc::SIGKILL) };
        }
        let _ = enfant.wait();
        match suivant.take().map(|lancement| lancer(&lancement, esclave)) {
            Some(Ok(nouvel)) => enfant = nouvel,
            _ => break,
        }
    }
    fini.store(true, Ordering::Relaxed);
}

fn attendre_sans_recolter(enfant: &Child) {
    loop {
        // SAFETY : siginfo_t est une structure C sans invariant ; tout à zéro est valide.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY : `info` est une structure valide à remplir ; WNOWAIT laisse l'enfant à récolter.
        let retour = unsafe {
            libc::waitid(
                libc::P_PID,
                enfant.id(),
                &mut info,
                libc::WEXITED | libc::WNOWAIT,
            )
        };
        if retour == 0 || io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return;
        }
    }
}

/// Lit le maître et envoie la sortie par lots de 16 ms au plus, jusqu'à ce que plus personne ne
/// tienne l'esclave.
fn lire(mut maitre: File, sortie: &Mutex<Sortie>) {
    let mut lot = Vec::new();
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
        let mut attendu = libc::pollfd {
            fd: maitre.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY : `attendu` est un pollfd valide sur le maître ouvert.
        let pret = unsafe { libc::poll(&raw mut attendu, 1, attente) };
        if pret < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            break;
        }
        if pret > 0 {
            match maitre.read(&mut bloc) {
                Ok(0) => break,
                Ok(lus) => {
                    lot.extend_from_slice(&bloc[..lus]);
                    echeance.get_or_insert_with(|| Instant::now() + LOT);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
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
    if let Ok(groupe) = i32::try_from(enfant.id()) {
        // SAFETY : killpg ne touche aucune mémoire ; le chef non récolté tient le groupe.
        unsafe { libc::killpg(groupe, libc::SIGKILL) };
    }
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
