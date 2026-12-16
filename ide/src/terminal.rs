//! Terminal d'une pièce : un pseudo-terminal tenu par l'appli, `claude` sur la session de la
//! pièce (reprise si elle existe), puis le shell ; sortie par lots, retenue sans acquittement.

use crate::runs::{chef_sorti, signaler};
use crate::verrouiller;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::{CStr, OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Regroupement de la sortie : un envoi par image environ.
const LOT: Duration = Duration::from_millis(16);
/// Au-delà, le lot part sans attendre la fin des 16 ms.
const LOT_MAXIMAL: usize = 1 << 20;
/// Sortie envoyée et non acquittée par l'écran au-delà de laquelle la lecture s'arrête.
pub const PAUSE: usize = 1 << 20;
/// Sous ce reste non acquitté, la lecture reprend.
pub const REPRISE: usize = 256 << 10;
/// Début de la sortie d'un programme où se cherche le refus de sa session.
const DEBUT: usize = 4096;
/// Attente du texte du refus, une fois `claude` sorti en erreur : sa dernière sortie peut être
/// encore à lire.
const DELAI_DU_REFUS: Duration = Duration::from_millis(300);
/// Refus de `--session-id` : la session existe déjà.
const SESSION_PRISE: &str = "is already in use";
/// Refus de `--resume` : aucune session sous cet identifiant.
const SESSION_ABSENTE: &str = "No conversation found";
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
/// Intervalle de la veille du programme du terminal, et de la lecture en pause.
const PAS: Duration = Duration::from_millis(20);
/// Au rattachement, attente maximale du redessin à une ligne de moins.
const REDESSIN: Duration = Duration::from_millis(300);
/// Au rattachement, attente minimale de ce redessin.
const REDESSIN_MIN: Duration = Duration::from_millis(100);
/// Bornes du `PATH` dans la sortie du shell interrogé.
const MARQUE: &str = "--irwr-path--";

/// Reçoit chaque lot de sortie du terminal ; un lot vide marque sa fin.
pub type Sortie = Box<dyn Fn(Vec<u8>) + Send>;
/// Appelé après chaque changement de vie du terminal, sans aucun verrou tenu.
pub type Changement = Box<dyn Fn() + Send + Sync>;

/// Un programme à lancer dans le terminal : chemin absolu, arguments, dossier et environnement
/// complet (rien n'est hérité de l'appli).
#[derive(Clone, Debug, PartialEq)]
pub struct Lancement {
    pub programme: PathBuf,
    pub arguments: Vec<OsString>,
    pub dossier: PathBuf,
    pub environnement: Vec<(OsString, OsString)>,
}

/// Les programmes d'un terminal : `claude`, repris s'il refuse sa session, puis le shell ; le
/// shell seul, avec la raison, sans `claude`.
#[derive(Clone, Debug, PartialEq)]
pub struct Programmes {
    pub claude: Result<Lancement, Raison>,
    pub shell: Lancement,
}

/// Ce qui tourne dans le terminal d'une pièce, tel que l'écran le montre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Vie {
    /// Demandé, en attente du `PATH` du shell.
    Ouverture,
    Claude,
    Shell(Option<Raison>),
    /// Le dernier programme est sorti.
    Fini(Option<Raison>),
}

impl Vie {
    /// Vrai si un programme tourne.
    pub fn vivante(&self) -> bool {
        matches!(self, Vie::Claude | Vie::Shell(_))
    }
}

/// Pourquoi le terminal ne tourne pas comme prévu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Raison {
    ClaudeIntrouvable {
        shell: String,
    },
    /// Le shell n'a pas rendu son `PATH` : lancement raté, sortie sans marques ou délai dépassé.
    PathNonLu {
        shell: String,
    },
    /// `--session-id` puis `--resume` refusés.
    SessionIntrouvable,
    LancementEnEchec {
        programme: String,
        erreur: String,
    },
}

/// Pourquoi cet exemplaire de l'appli n'ouvre aucun terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Indisponible {
    AutreFenetre,
    VerrouImpossible(String),
}

impl Raison {
    /// Le texte de la zone du terminal de la pièce `nom`.
    pub fn message(&self, nom: &str) -> String {
        match self {
            Raison::ClaudeIntrouvable { shell } => {
                format!("claude introuvable via {shell} : voir docs/postes.md")
            }
            Raison::PathNonLu { shell } => {
                format!("claude introuvable : PATH de {shell} non lu : voir docs/postes.md")
            }
            Raison::SessionIntrouvable => {
                format!("session Claude de {nom} introuvable : claude --resume {nom} pour choisir")
            }
            Raison::LancementEnEchec { programme, erreur } => {
                format!("{programme} non lancé : {erreur}")
            }
        }
    }
}

/// Le texte de la zone du terminal et du refus d'ouvrir.
impl std::fmt::Display for Indisponible {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Indisponible::AutreFenetre => f.write_str("terminaux ouverts dans une autre fenêtre"),
            Indisponible::VerrouImpossible(erreur) => {
                write!(f, "verrou des terminaux impossible : {erreur}")
            }
        }
    }
}

/// Prend le verrou des terminaux (`flock` sur `chemin`), tenu tant que le fichier rendu vit et
/// relâché par le noyau à la sortie du processus.
pub fn prendre_l_instance(chemin: &Path) -> Result<File, Indisponible> {
    let ouvrir = || {
        if let Some(dossier) = chemin.parent() {
            std::fs::create_dir_all(dossier)?;
        }
        File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(chemin)
    };
    let fichier = ouvrir().map_err(|e| Indisponible::VerrouImpossible(e.to_string()))?;
    match fichier.try_lock() {
        Ok(()) => Ok(fichier),
        Err(std::fs::TryLockError::WouldBlock) => Err(Indisponible::AutreFenetre),
        Err(std::fs::TryLockError::Error(e)) => Err(Indisponible::VerrouImpossible(e.to_string())),
    }
}

/// Ce que l'écran montre des terminaux : la vie de chacun, ouvertures comprises.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EtatDesTerminaux {
    pub vies: BTreeMap<String, Vie>,
    pub indisponible: Option<Indisponible>,
}

/// Terminaux de l'appli, par nom de pièce ; un terminal fini y reste jusqu'à sa réouverture.
pub struct Terminaux {
    ouverts: HashMap<String, Terminal>,
    ouvertures: BTreeSet<String>,
    instance: Result<File, Indisponible>,
    fermes: bool,
}

impl Terminaux {
    /// `instance` : le verrou des terminaux tenu, ou pourquoi aucun terminal ne s'ouvre.
    pub fn new(instance: Result<File, Indisponible>) -> Self {
        Terminaux {
            ouverts: HashMap::new(),
            ouvertures: BTreeSet::new(),
            instance,
            fermes: false,
        }
    }

    pub fn indisponible(&self) -> Option<&Indisponible> {
        self.instance.as_ref().err()
    }

    /// Le terminal de la pièce, s'il n'est pas fini.
    pub fn vivant(&self, nom: &str) -> Option<&Terminal> {
        self.ouverts.get(nom).filter(|terminal| !terminal.fini())
    }

    /// Note l'ouverture demandée, montrée « ouverture » jusqu'à `ouvert`.
    pub fn ouvrir(&mut self, nom: &str) {
        self.ouvertures.insert(nom.to_owned());
    }

    /// Fin de l'ouverture : le terminal lancé, ou `None` s'il n'a pas pu l'être.
    pub fn ouvert(&mut self, nom: &str, terminal: Option<Terminal>) {
        self.ouvertures.remove(nom);
        if let Some(terminal) = terminal {
            self.ouverts.insert(nom.to_owned(), terminal);
        }
    }

    pub fn etat(&self) -> EtatDesTerminaux {
        let mut vies: BTreeMap<String, Vie> = self
            .ouverts
            .iter()
            .map(|(nom, terminal)| (nom.clone(), terminal.vie()))
            .filter(|(_, vie)| *vie != Vie::Fini(None))
            .collect();
        for nom in &self.ouvertures {
            if !vies.get(nom).is_some_and(Vie::vivante) {
                vies.insert(nom.clone(), Vie::Ouverture);
            }
        }
        EtatDesTerminaux {
            vies,
            indisponible: self.indisponible().cloned(),
        }
    }

    /// Groupe du chef de chaque terminal vivant : Arrêter ne le signale jamais.
    pub fn groupes(&self) -> Vec<i32> {
        self.ouverts.values().filter_map(Terminal::groupe).collect()
    }

    /// Ferme tous les terminaux, et plus aucun ne s'ouvre ; rend la main tout de suite.
    pub fn fermer(&mut self) {
        self.fermes = true;
        self.ouverts.values().for_each(Terminal::fermer);
    }

    /// Vrai après `fermer`, à la fermeture de l'appli.
    pub fn fermes(&self) -> bool {
        self.fermes
    }

    /// Vrai quand aucun terminal ne tourne plus.
    pub fn tous_finis(&self) -> bool {
        self.ouverts.values().all(Terminal::fini)
    }
}

/// Ce que partagent un terminal et ses fils.
struct Commun {
    sortie: Mutex<Sortie>,
    vie: Mutex<Vie>,
    /// Fermé à la fin du dernier programme.
    maitre: Mutex<Option<File>>,
    fermeture: AtomicBool,
    /// PID du chef qui tourne, 0 sans chef.
    chef: AtomicI32,
    /// Octets envoyés à l'écran et pas encore acquittés.
    non_acquittes: AtomicUsize,
    /// Début de la sortie du programme qui tourne.
    debut: Mutex<Vec<u8>>,
    /// Lectures du maître depuis l'ouverture.
    lectures: AtomicUsize,
}

pub fn ferme() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "terminal fermé")
}

impl Commun {
    /// Lance un programme sur l'esclave, chef du terminal, son début de sortie remis à vide.
    fn lancer(&self, lancement: &Lancement, esclave: &OwnedFd) -> io::Result<Child> {
        verrouiller(&self.debut).clear();
        let chef = lancer(lancement, esclave)?;
        self.chef
            .store(i32::try_from(chef.id()).unwrap_or(0), Ordering::Relaxed);
        Ok(chef)
    }

    /// Vrai si le début de la sortie contient `texte`, attendu jusqu'à `delai`.
    fn debut_contient(&self, texte: &str, delai: Duration) -> bool {
        let fin = Instant::now() + delai;
        loop {
            if verrouiller(&self.debut)
                .windows(texte.len())
                .any(|morceau| morceau == texte.as_bytes())
            {
                return true;
            }
            if Instant::now() >= fin {
                return false;
            }
            std::thread::sleep(PAS);
        }
    }

    /// Écrit les frappes au maître ; refusées si le programme ne les lit pas en 1 s.
    fn ecrire(&self, octets: &[u8]) -> io::Result<()> {
        if self.fermeture.load(Ordering::Relaxed) {
            return Err(ferme());
        }
        let mut maitre = verrouiller(&self.maitre)
            .as_ref()
            .ok_or_else(ferme)?
            .try_clone()?;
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
}

/// File des frappes d'un terminal, écrites dans l'ordre par son fil écrivain.
#[derive(Clone)]
pub struct Ecrivain(mpsc::Sender<(Vec<u8>, mpsc::Sender<io::Result<()>>)>);

impl Ecrivain {
    /// Écrit et attend l'écriture : à appeler hors de tout verrou.
    pub fn ecrire(&self, octets: Vec<u8>) -> io::Result<()> {
        let (reponse, attente) = mpsc::channel();
        self.0.send((octets, reponse)).map_err(|_| ferme())?;
        attente.recv().unwrap_or_else(|_| Err(ferme()))
    }
}

/// Étape de la relance de `claude`.
enum Etape {
    /// `claude --session-id`, avec sa reprise si la session existe.
    Claude(Option<Lancement>),
    /// `claude --resume`.
    Reprise,
    Shell,
}

pub struct Terminal {
    commun: Arc<Commun>,
    ecrivain: Ecrivain,
}

impl Terminal {
    /// Ouvre le pseudo-terminal à cette taille et y lance `claude`, sinon le shell ; `changement`
    /// est appelé à chaque programme suivant et à la fin.
    pub fn ouvrir(
        programmes: Programmes,
        (colonnes, lignes): (u16, u16),
        sortie: Sortie,
        changement: Changement,
    ) -> io::Result<Self> {
        let (maitre, esclave) = ouvrir_pty()?;
        poser_taille(&maitre, colonnes, lignes)?;
        let lecteur = maitre.try_clone()?;
        let commun = Arc::new(Commun {
            sortie: Mutex::new(sortie),
            vie: Mutex::new(Vie::Ouverture),
            maitre: Mutex::new(Some(maitre)),
            fermeture: AtomicBool::new(false),
            chef: AtomicI32::new(0),
            non_acquittes: AtomicUsize::new(0),
            debut: Mutex::new(Vec::new()),
            lectures: AtomicUsize::new(0),
        });
        let (arret, signal_d_arret) = tube()?;
        let pour_lire = Arc::clone(&commun);
        let lecture = std::thread::Builder::new()
            .name("terminal-lecture".to_owned())
            .spawn(move || lire(lecteur, &arret, &pour_lire))?;
        let (envoi, frappes) = mpsc::channel::<(Vec<u8>, mpsc::Sender<io::Result<()>>)>();
        let pour_ecrire = Arc::clone(&commun);
        std::thread::Builder::new()
            .name("terminal-ecriture".to_owned())
            .spawn(move || {
                for (octets, reponse) in frappes {
                    let _ = reponse.send(pour_ecrire.ecrire(&octets));
                }
            })?;
        let shell = programmes.shell;
        let claude = programmes.claude.and_then(|claude| {
            commun
                .lancer(&claude, &esclave)
                .map(|chef| (chef, reprise(&claude)))
                .map_err(|erreur| en_echec(&claude, &erreur))
        });
        let (chef, etape, vie) = match claude {
            Ok((chef, reprise)) => (chef, Etape::Claude(reprise), Vie::Claude),
            Err(raison) => (
                commun.lancer(&shell, &esclave)?,
                Etape::Shell,
                Vie::Shell(Some(raison)),
            ),
        };
        *verrouiller(&commun.vie) = vie;
        let pid = chef.id();
        let pour_veiller = Arc::clone(&commun);
        let vie = std::thread::Builder::new()
            .name("terminal-vie".to_owned())
            .spawn(move || {
                let raison = veiller(chef, etape, &shell, &esclave, &pour_veiller, &changement);
                // Une tâche d'une autre session qui tient l'esclave ne garde ni le pty ni la lecture.
                drop(esclave);
                verrouiller(&pour_veiller.maitre).take();
                drop(signal_d_arret);
                let _ = lecture.join();
                {
                    // Sous le verrou de la sortie : un rattachement voit la fin ou reçoit le lot vide.
                    let sortie = verrouiller(&pour_veiller.sortie);
                    *verrouiller(&pour_veiller.vie) = Vie::Fini(raison);
                    sortie(Vec::new());
                }
                changement();
            });
        if let Err(erreur) = vie {
            // Le chef n'a pas de fil pour le récolter : tué et récolté ici.
            if let Ok(groupe) = i32::try_from(pid) {
                signaler(groupe, libc::SIGKILL);
                // SAFETY : waitpid récolte l'enfant `groupe`, lancé plus haut et jamais récolté.
                unsafe { libc::waitpid(groupe, std::ptr::null_mut(), 0) };
            }
            return Err(erreur);
        }
        Ok(Terminal {
            commun,
            ecrivain: Ecrivain(envoi),
        })
    }

    /// Ferme le terminal : SIGHUP au groupe du programme, SIGTERM 0,5 s après, SIGKILL à 2 s ; le
    /// programme suivant ne part pas. Rend la main tout de suite.
    pub fn fermer(&self) {
        self.commun.fermeture.store(true, Ordering::Relaxed);
    }

    /// Envoie la sortie au nouvel écran seul et pose sa taille, après une ligne de moins qui fait
    /// redessiner le programme : la vraie taille revient quand il a répondu, ou après `REDESSIN`,
    /// depuis un fil. Terminal fini : le lot vide de fin.
    pub fn rattacher(&self, sortie: Sortie, (colonnes, lignes): (u16, u16)) -> io::Result<()> {
        {
            let mut actuelle = verrouiller(&self.commun.sortie);
            *actuelle = sortie;
            self.commun.non_acquittes.store(0, Ordering::Relaxed);
            if self.fini() {
                actuelle(Vec::new());
                return Ok(());
            }
        }
        let redessiner = || {
            if lignes == 1 {
                return self.taille(colonnes, lignes);
            }
            self.taille(colonnes, lignes - 1)?;
            let commun = Arc::clone(&self.commun);
            let avant = commun.lectures.load(Ordering::Relaxed);
            std::thread::Builder::new()
                .name("terminal-redessin".to_owned())
                .spawn(move || {
                    let debut = Instant::now();
                    // Une sortie qui coule déjà ne vaut réponse qu'après `REDESSIN_MIN`.
                    while Instant::now() < debut + REDESSIN
                        && (commun.lectures.load(Ordering::Relaxed) == avant
                            || debut.elapsed() < REDESSIN_MIN)
                    {
                        std::thread::sleep(PAS);
                    }
                    let maitre = verrouiller(&commun.maitre);
                    // Une taille posée entre-temps par l'écran reste.
                    if let Some(maitre) = maitre.as_ref()
                        && lire_taille(maitre) == Some((colonnes, lignes - 1))
                    {
                        let _ = poser_taille(maitre, colonnes, lignes);
                    }
                })
                .map(drop)
        };
        match redessiner() {
            // Maître déjà fermé : la fin est engagée, le lot vide suivra sur cette sortie.
            Err(erreur) if erreur.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            autre => autre,
        }
    }

    /// L'écran a affiché `octets` de la sortie : la lecture reprend sous `REPRISE`.
    pub fn acquitter(&self, octets: usize) {
        let _ =
            self.commun
                .non_acquittes
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |reste| {
                    Some(reste.saturating_sub(octets))
                });
    }

    pub fn vie(&self) -> Vie {
        verrouiller(&self.commun.vie).clone()
    }

    /// Vrai quand le dernier programme du terminal est sorti.
    pub fn fini(&self) -> bool {
        matches!(*verrouiller(&self.commun.vie), Vie::Fini(_))
    }

    /// Groupe du chef qui tourne : son PID.
    pub fn groupe(&self) -> Option<i32> {
        Some(self.commun.chef.load(Ordering::Relaxed)).filter(|groupe| *groupe > 1)
    }

    /// La file des frappes, à écrire hors du verrou des terminaux.
    pub fn ecrivain(&self) -> Ecrivain {
        self.ecrivain.clone()
    }

    /// Nouvelle taille, en cellules ; le programme reçoit SIGWINCH.
    pub fn taille(&self, colonnes: u16, lignes: u16) -> io::Result<()> {
        poser_taille(
            verrouiller(&self.commun.maitre)
                .as_ref()
                .ok_or_else(ferme)?,
            colonnes,
            lignes,
        )
    }
}

/// `claude` repris sur sa session : `--session-id` devient `--resume`, le reste ne change pas.
fn reprise(claude: &Lancement) -> Option<Lancement> {
    let position = claude.arguments.iter().position(|a| a == "--session-id")?;
    let mut reprise = claude.clone();
    reprise.arguments[position] = "--resume".into();
    Some(reprise)
}

/// Un programme qui n'a pas démarré, avec l'erreur du système.
fn en_echec(lancement: &Lancement, erreur: &io::Error) -> Raison {
    Raison::LancementEnEchec {
        programme: nom_de(&lancement.programme),
        erreur: erreur.to_string(),
    }
}

/// Le nom de fichier du programme, sinon son chemin.
pub fn nom_de(programme: &Path) -> String {
    programme.file_name().map_or_else(
        || programme.display().to_string(),
        |nom| nom.to_string_lossy().into_owned(),
    )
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
fn lire_taille(maitre: &File) -> Option<(u16, u16)> {
    // SAFETY : winsize est une structure C sans invariant ; tout à zéro est une valeur valide.
    let mut taille: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY : l'ioctl remplit `taille`, une winsize valide, depuis le maître ouvert.
    let retour = unsafe { libc::ioctl(maitre.as_raw_fd(), libc::TIOCGWINSZ, &raw mut taille) };
    (retour == 0).then_some((taille.ws_col, taille.ws_row))
}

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

/// Seul fil qui signale et récolte le chef : lance le programme suivant à sa sortie, suit
/// `ESCALADE` à la fermeture. Rend la raison de la fin, s'il y en a une.
fn veiller(
    mut chef: Child,
    mut etape: Etape,
    shell: &Lancement,
    esclave: &OwnedFd,
    commun: &Commun,
    changement: &Changement,
) -> Option<Raison> {
    let mut demande: Option<Instant> = None;
    let mut envoyes = 0;
    loop {
        if chef_sorti(&chef) {
            // Le groupe se vide avant que son numéro se libère.
            signaler(groupe(&chef), libc::SIGKILL);
            let code = chef.wait().ok().and_then(|statut| statut.code());
            commun.chef.store(0, Ordering::Relaxed);
            if commun.fermeture.load(Ordering::Relaxed) {
                return None;
            }
            let refus = |texte| code == Some(1) && commun.debut_contient(texte, DELAI_DU_REFUS);
            let (suivant, apres, vie) = match etape {
                Etape::Shell => return None,
                Etape::Claude(Some(reprise)) if refus(SESSION_PRISE) => {
                    (reprise, Etape::Reprise, Vie::Claude)
                }
                Etape::Reprise if refus(SESSION_ABSENTE) => (
                    shell.clone(),
                    Etape::Shell,
                    Vie::Shell(Some(Raison::SessionIntrouvable)),
                ),
                Etape::Claude(_) | Etape::Reprise => {
                    (shell.clone(), Etape::Shell, Vie::Shell(None))
                }
            };
            if commun.fermeture.load(Ordering::Relaxed) {
                return None;
            }
            // Une reprise qui ne part pas laisse le shell, comme un claude qui ne part pas.
            let repli = !matches!(apres, Etape::Shell);
            let lance = commun
                .lancer(&suivant, esclave)
                .map(|nouveau| (nouveau, apres, vie))
                .or_else(|erreur| match repli {
                    false => Err(en_echec(&suivant, &erreur)),
                    true => commun
                        .lancer(shell, esclave)
                        .map(|nouveau| {
                            let raison = en_echec(&suivant, &erreur);
                            (nouveau, Etape::Shell, Vie::Shell(Some(raison)))
                        })
                        .map_err(|erreur| en_echec(shell, &erreur)),
                });
            match lance {
                Ok((nouveau, apres, vie)) => {
                    chef = nouveau;
                    etape = apres;
                    *verrouiller(&commun.vie) = vie;
                    changement();
                }
                Err(raison) => return Some(raison),
            }
            continue;
        }
        if commun.fermeture.load(Ordering::Relaxed) {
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

/// Envoie la sortie du maître par lots de 16 ms jusqu'à `arret`, puis 1 Mio de reste au plus.
/// En pause de `PAUSE` octets non acquittés jusqu'à `REPRISE`.
fn lire(mut maitre: File, arret: &OwnedFd, commun: &Commun) {
    let mut lot = Vec::new();
    let mut apres_l_arret = 0;
    let mut bloc = vec![0u8; 65536];
    let mut echeance: Option<Instant> = None;
    let mut en_pause = false;
    let mut arret_vu = false;
    let envoyer = |lot: &mut Vec<u8>| {
        if !lot.is_empty() {
            commun.non_acquittes.fetch_add(lot.len(), Ordering::Relaxed);
            (verrouiller(&commun.sortie))(std::mem::take(lot));
        }
    };
    let en_ms =
        |duree: Duration| i32::try_from(duree.as_micros().div_ceil(1000)).unwrap_or(i32::MAX);
    loop {
        let retenus = commun.non_acquittes.load(Ordering::Relaxed);
        en_pause = !arret_vu && retenus >= if en_pause { REPRISE } else { PAUSE };
        let mut attente = echeance.map_or(-1, |fin| {
            en_ms(fin.saturating_duration_since(Instant::now()))
        });
        if en_pause {
            attente = if attente < 0 {
                en_ms(PAS)
            } else {
                attente.min(en_ms(PAS))
            };
        }
        // Un descripteur négatif n'est pas surveillé : en pause, seul l'arrêt compte.
        let lu = if en_pause { -1 } else { maitre.as_raw_fd() };
        let mut attendus = [lu, arret.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        // SAFETY : `attendus` porte deux pollfd valides, sur des descripteurs ouverts ou ignorés.
        let pret = unsafe { libc::poll(attendus.as_mut_ptr(), 2, attente) };
        if pret < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            break;
        }
        let lisible = pret > 0 && attendus[0].revents != 0;
        let arrete = pret > 0 && attendus[1].revents != 0;
        if arrete && en_pause {
            // Le reste du pty part quand même, dans la limite d'après l'arrêt.
            arret_vu = true;
            continue;
        }
        if lisible {
            match maitre.read(&mut bloc) {
                Ok(0) => break,
                Ok(lus) => {
                    commun.lectures.fetch_add(1, Ordering::Relaxed);
                    let mut debut = verrouiller(&commun.debut);
                    let place = DEBUT.saturating_sub(debut.len()).min(lus);
                    debut.extend_from_slice(&bloc[..place]);
                    drop(debut);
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

/// Le shell de l'utilisateur : `$SHELL` s'il est absolu, sinon celui de `passwd`, sinon `/bin/sh`.
pub fn shell() -> PathBuf {
    std::env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|chemin| chemin.is_absolute())
        .or_else(shell_de_passwd)
        .unwrap_or_else(|| PathBuf::from("/bin/sh"))
}

/// Le shell de l'utilisateur dans `passwd`, s'il est absolu.
pub fn shell_de_passwd() -> Option<PathBuf> {
    // SAFETY : passwd est une structure C sans invariant ; tout à zéro est une valeur valide.
    let mut entree: libc::passwd = unsafe { std::mem::zeroed() };
    let mut tampon = vec![0 as libc::c_char; 16384];
    let mut trouvee: *mut libc::passwd = std::ptr::null_mut();
    // SAFETY : getpwuid_r remplit `entree` avec des chaînes posées dans `tampon`, de la taille dite.
    let retour = unsafe {
        libc::getpwuid_r(
            libc::getuid(),
            &raw mut entree,
            tampon.as_mut_ptr(),
            tampon.len(),
            &raw mut trouvee,
        )
    };
    if retour != 0 || trouvee.is_null() || entree.pw_shell.is_null() {
        return None;
    }
    // SAFETY : pw_shell pointe une chaîne C terminée par un zéro, dans `tampon` encore vivant.
    let chemin = PathBuf::from(OsStr::from_bytes(
        unsafe { CStr::from_ptr(entree.pw_shell) }.to_bytes(),
    ));
    chemin.is_absolute().then_some(chemin)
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

/// Chaque dossier absolu du `PATH` rendu à son chemin réel : un dossier propre à un shell (fnm)
/// peut disparaître avec lui. Un dossier relatif ou introuvable reste tel quel.
pub fn path_reel(path: &OsStr) -> OsString {
    let dossiers: Vec<PathBuf> = std::env::split_paths(path)
        .map(|dossier| match dossier.is_absolute() {
            true => std::fs::canonicalize(&dossier).unwrap_or(dossier),
            false => dossier,
        })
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
    let fin = Instant::now() + delai;
    // Lecture bornée au délai : un démon lancé par les fichiers rc peut garder le tube ouvert.
    std::thread::spawn(move || {
        let mut lu = Vec::new();
        let mut bloc = [0u8; 4096];
        let fd = lecture.as_raw_fd();
        let lisible = || {
            let reste = fin.saturating_duration_since(Instant::now());
            let mut attendu = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let ms = i32::try_from(reste.as_millis()).unwrap_or(i32::MAX);
            // SAFETY : `attendu` est un pollfd valide sur le tube ouvert.
            unsafe { libc::poll(&raw mut attendu, 1, ms) > 0 }
        };
        while lisible()
            && let Ok(n @ 1..) = lecture.read(&mut bloc)
        {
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
