//! Runs de `generer` lancés par l'appli, un à la fois, chacun dans son groupe : relancés à
//! l'enregistrement d'une source, arrêtés par SIGTERM puis SIGKILL.

use crate::etat::{self, DOSSIERS_EMPREINTES, EtatLu, NomEtat, Verrou};
use crate::inventaire::{FICHIERS, inventaire};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Attente qui regroupe les enregistrements rapprochés avant de lancer.
pub const ATTENTE: Duration = Duration::from_secs(1);
/// Délai entre SIGTERM et SIGKILL au groupe d'un run arrêté.
pub const ESCALADE: Duration = Duration::from_secs(2);
/// Cadence de suivi d'un run de l'appli : sa fin se voit à ce tour près.
const SUIVI: Duration = Duration::from_millis(100);
/// Cadence de sonde du verrou d'un run en attente derrière un autre : chaque sonde peut faire
/// écrire « attente… » à un `generer` qui démarre.
const SONDE: Duration = Duration::from_secs(2);

/// Ce que l'appli attend d'un run de la pièce : `affichage()` en tire l'état montré.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Demande {
    /// Run voulu, pas encore lancé : derrière un autre run ou dans la file.
    EnAttente,
    /// Run lancé par l'appli, ou sur le point de l'être.
    Lance,
    /// Run annulé pour être relancé sur la dernière version : jamais montré interrompu.
    Relance,
    /// Run arrêté par le bouton Arrêter, le sien ou celui d'un terminal.
    Arrete,
}

/// La file des runs de l'appli, par pièce, et l'échec du dernier lancement de chacune.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileDesRuns {
    pub demandes: BTreeMap<String, Demande>,
    pub erreurs: BTreeMap<String, String>,
}

impl FileDesRuns {
    pub fn demande(&self, nom: &str) -> Option<Demande> {
        self.demandes.get(nom).copied()
    }

    pub fn erreur(&self, nom: &str) -> Option<&str> {
        self.erreurs.get(nom).map(String::as_str)
    }
}

/// Ce qui a demandé un run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declencheur {
    Bouton,
    /// La source de la pièce a changé.
    Enregistrement,
    /// Un fichier relevé dans ses empreintes a changé.
    Dependance,
}

impl fmt::Display for Declencheur {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Declencheur::Bouton => "bouton",
            Declencheur::Enregistrement => "enregistrement",
            Declencheur::Dependance => "dépendance",
        })
    }
}

/// Le programme qui génère une pièce ; le nom de la pièce s'ajoute en dernier argument, et le
/// run part du dossier du dépôt.
#[derive(Clone, Debug)]
pub struct Commande {
    pub programme: PathBuf,
    pub arguments: Vec<OsString>,
}

impl Commande {
    /// `uv run generer <nom>`, lancé sans shell.
    pub fn generer() -> Self {
        Commande {
            programme: PathBuf::from("uv"),
            arguments: vec!["run".into(), "generer".into()],
        }
    }

    /// Lance le run dans son propre groupe de processus. stdout se perd : `generer` le recopie
    /// dans `out/<nom>.log` ; stderr rejoint celui de l'appli, pour les erreurs d'avant le verrou.
    fn lancer(&self, racine: &Path, nom: &str) -> Result<Child, ErreurDeLancement> {
        Command::new(&self.programme)
            .args(&self.arguments)
            .arg(nom)
            .current_dir(racine)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .process_group(0)
            .spawn()
            .map_err(|erreur| {
                let programme = self
                    .programme
                    .file_name()
                    .unwrap_or(self.programme.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                if erreur.kind() == io::ErrorKind::NotFound {
                    ErreurDeLancement::Introuvable(programme)
                } else {
                    ErreurDeLancement::Refus(programme, erreur.to_string())
                }
            })
    }
}

/// Pourquoi un run n'a pas pu partir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErreurDeLancement {
    Introuvable(String),
    Refus(String, String),
}

impl fmt::Display for ErreurDeLancement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErreurDeLancement::Introuvable(programme) => {
                write!(
                    f,
                    "{programme} introuvable : l'installer, voir docs/postes.md"
                )
            }
            ErreurDeLancement::Refus(programme, erreur) => {
                write!(f, "{programme} ne se lance pas ({erreur})")
            }
        }
    }
}

/// Comment un run s'est terminé.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    Code(i32),
    Signal(i32),
    Lancement(ErreurDeLancement),
    /// Le statut du run n'a pas pu être lu.
    Perdue(String),
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Issue::Code(code) => write!(f, "code {code}"),
            Issue::Signal(signal) => write!(f, "signal {signal}"),
            Issue::Lancement(erreur) => write!(f, "{erreur}"),
            Issue::Perdue(erreur) => write!(f, "statut perdu ({erreur})"),
        }
    }
}

/// Un run terminé : une ligne du journal de l'appli.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fin {
    pub nom: String,
    pub declencheur: Declencheur,
    pub debut: SystemTime,
    pub duree: Duration,
    pub issue: Issue,
}

impl fmt::Display for Fin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} {} {:.1} s {}",
            horodatage(self.debut),
            self.nom,
            self.declencheur,
            self.duree.as_secs_f64(),
            self.issue
        )
    }
}

/// `AAAA-MM-JJTHH:MM:SSZ`, en temps universel.
pub fn horodatage(instant: SystemTime) -> String {
    let secondes = instant
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    let (jours, reste) = (secondes.div_euclid(86_400), secondes.rem_euclid(86_400));
    // Date civile d'un nombre de jours depuis 1970 (algorithme de H. Hinnant).
    let z = jours + 719_468;
    let ere = z.div_euclid(146_097);
    let jour_de_l_ere = z - ere * 146_097;
    let annee_de_l_ere = (jour_de_l_ere - jour_de_l_ere / 1460 + jour_de_l_ere / 36_524
        - jour_de_l_ere / 146_096)
        / 365;
    let jour_de_l_annee =
        jour_de_l_ere - (365 * annee_de_l_ere + annee_de_l_ere / 4 - annee_de_l_ere / 100);
    let mois_decale = (5 * jour_de_l_annee + 2) / 153;
    let jour = jour_de_l_annee - (153 * mois_decale + 2) / 5 + 1;
    let mois = if mois_decale < 10 {
        mois_decale + 3
    } else {
        mois_decale - 9
    };
    let annee = annee_de_l_ere + ere * 400 + i64::from(mois <= 2);
    format!(
        "{annee:04}-{mois:02}-{jour:02}T{:02}:{:02}:{:02}Z",
        reste / 3600,
        reste % 3600 / 60,
        reste % 60
    )
}

/// Journal des runs de l'appli : une ligne par run, hors du dépôt.
#[derive(Clone, Debug)]
pub struct Journal(pub PathBuf);

impl Journal {
    pub fn ecrire(&self, fin: &Fin) {
        let ecrit = self
            .0
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| OpenOptions::new().create(true).append(true).open(&self.0))
            .and_then(|mut fichier| writeln!(fichier, "{fin}"));
        if let Err(erreur) = ecrit {
            eprintln!("ide : journal {} non écrit : {erreur}", self.0.display());
        }
    }
}

/// Pourquoi Arrêter n'envoie aucun signal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefusDArret {
    /// Ni run de l'appli, ni run en cours vu à l'état.
    RienEnCours,
    /// L'état dit « en cours », mais le verrou est libre : le run est déjà fini.
    VerrouLibre,
    /// Le groupe lu ne peut pas être celui d'un run : 0, 1, négatif ou celui de l'appli.
    GroupeInterdit(i64),
}

impl fmt::Display for RefusDArret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RefusDArret::RienEnCours => f.write_str("aucun run en cours"),
            RefusDArret::VerrouLibre => f.write_str("le run est déjà fini (verrou libre)"),
            RefusDArret::GroupeInterdit(groupe) => {
                write!(f, "groupe de processus {groupe} refusé")
            }
        }
    }
}

/// Garde d'Arrêter un run de terminal : le groupe de l'état « en cours », verrou tenu, hors de 0,
/// 1, l'appli et les `interdits` (chefs de terminaux vivants).
pub fn groupe_a_signaler(
    lu: &EtatLu,
    verrou: Verrou,
    groupe_de_l_appli: i32,
    interdits: &[i32],
) -> Result<i32, RefusDArret> {
    let EtatLu::Lu { etat, .. } = lu else {
        return Err(RefusDArret::RienEnCours);
    };
    if etat.etat != NomEtat::EnCours {
        return Err(RefusDArret::RienEnCours);
    }
    if verrou != Verrou::Tenu {
        return Err(RefusDArret::VerrouLibre);
    }
    i32::try_from(etat.groupe)
        .ok()
        .filter(|groupe| *groupe > 1 && *groupe != groupe_de_l_appli && !interdits.contains(groupe))
        .ok_or(RefusDArret::GroupeInterdit(etat.groupe))
}

/// Envoie `signal` au groupe, jamais à 0 ni à 1 (l'appli ou tout le système). Le groupe d'un run
/// de l'appli : le PID de son chef, non récolté.
pub(crate) fn signaler(groupe: i32, signal: i32) {
    if groupe <= 1 {
        return;
    }
    // SAFETY : killpg ne touche aucune mémoire ; le groupe est vérifié plus haut.
    if unsafe { libc::killpg(groupe, signal) } != 0 {
        let erreur = io::Error::last_os_error();
        // Un groupe déjà vide n'a plus rien à arrêter.
        if erreur.raw_os_error() != Some(libc::ESRCH) {
            eprintln!("ide : signal {signal} au groupe {groupe} non envoyé : {erreur}");
        }
    }
}

/// Vrai quand le chef du run est sorti, sans le récolter : tant qu'il ne l'est pas, son numéro
/// de groupe ne peut pas être repris par un autre processus.
pub(crate) fn chef_sorti(enfant: &Child) -> bool {
    // SAFETY : siginfo_t est une structure C sans invariant ; tout à zéro est une valeur valide.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY : `info` est une structure valide à remplir ; WNOWAIT laisse l'enfant à récolter.
    let retour = unsafe {
        libc::waitid(
            libc::P_PID,
            enfant.id(),
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        )
    };
    // SAFETY : rempli par waitid ; si_pid reste à 0 tant que l'enfant tourne.
    retour != 0 || unsafe { info.si_pid() } != 0
}

struct RunDeLAppli {
    enfant: Child,
    declencheur: Declencheur,
    debut: SystemTime,
    lance_a: Instant,
    /// Envoi du SIGTERM, puis du SIGKILL.
    sigterm: Option<Instant>,
    sigkill: bool,
}

impl RunDeLAppli {
    fn groupe(&self) -> i32 {
        i32::try_from(self.enfant.id()).unwrap_or(0)
    }

    fn terminer(&mut self, maintenant: Instant) {
        if self.sigterm.is_none() {
            signaler(self.groupe(), libc::SIGTERM);
            self.sigterm = Some(maintenant);
        }
    }
}

/// Run voulu, pas encore lancé.
struct Voulu {
    declencheur: Declencheur,
    echeance: Instant,
    /// Remplace un run annulé : montré « en cours », jamais « interrompu ».
    relance: bool,
}

/// Ce qui retient un run voulu.
#[derive(Clone, Copy)]
enum Blocage {
    /// Un autre run de l'appli tourne : un seul à la fois.
    File,
    /// Verrou tenu par un run externe à la dernière sonde ; porte l'instant de la suivante.
    Verrou(Instant),
}

/// Ce que l'appli suit d'une pièce.
#[derive(Default)]
struct Suivi {
    run: Option<RunDeLAppli>,
    voulu: Option<Voulu>,
    /// Arrêter demandé sur le run de l'appli.
    arrete: bool,
    /// Arrêt d'un run externe : son groupe, l'heure du SIGKILL et les groupes interdits par
    /// Arrêter.
    externe: Option<(i32, Instant, Vec<i32>)>,
    /// Pourquoi le run voulu attend, une fois son échéance passée.
    bloque: Option<Blocage>,
    erreur: Option<String>,
}

impl Suivi {
    fn demande(&self) -> Option<Demande> {
        if self.externe.is_some() || (self.run.is_some() && self.arrete) {
            return Some(Demande::Arrete);
        }
        let derriere_un_terminal = matches!(self.bloque, Some(Blocage::Verrou(_)));
        match (&self.run, &self.voulu) {
            (None, Some(_)) if derriere_un_terminal => Some(Demande::EnAttente),
            (_, Some(voulu)) if voulu.relance => Some(Demande::Relance),
            (Some(_), _) => Some(Demande::Lance),
            (None, Some(_)) if self.bloque.is_some() => Some(Demande::EnAttente),
            (None, Some(_)) => Some(Demande::Lance),
            (None, None) => None,
        }
    }
}

/// Les runs de l'appli et ce qu'elle sait des sources, pour relancer à l'enregistrement.
pub struct Runs {
    racine: PathBuf,
    sortie: PathBuf,
    commande: Commande,
    groupe_de_l_appli: i32,
    pieces: BTreeMap<String, Suivi>,
    /// Empreinte de chaque `.py` de `pieces/` et `commun/` au dernier regard.
    sources: BTreeMap<String, String>,
    /// Fichiers relevés au dernier état final de chaque pièce : un état « en cours » ne porte que
    /// la source.
    dependances: BTreeMap<String, BTreeSet<String>>,
    /// Appli fermée : plus aucun run ne se demande.
    ferme: bool,
}

impl Runs {
    /// Prend l'instantané des sources : ouvrir l'appli ne relance rien.
    pub fn new(racine: &Path, commande: Commande) -> Self {
        let mut runs = Runs {
            racine: racine.to_path_buf(),
            sortie: racine.join("out"),
            commande,
            // SAFETY : getpgrp ne peut pas échouer et ne touche aucune mémoire.
            groupe_de_l_appli: unsafe { libc::getpgrp() },
            pieces: BTreeMap::new(),
            sources: empreintes_des_sources(racine),
            dependances: BTreeMap::new(),
            ferme: false,
        };
        runs.relire_les_dependances();
        runs
    }

    pub fn racine(&self) -> &Path {
        &self.racine
    }

    /// Demande un run. Pendant un run de l'appli, l'annule et le relance : tout de suite pour un
    /// bouton, après l'attente pour un enregistrement, qui regroupe les suivants.
    pub fn demander(&mut self, nom: &str, declencheur: Declencheur, maintenant: Instant) {
        if self.ferme {
            return;
        }
        // Un Générer en attente le reste : un enregistrement ne le rend pas sautable.
        let attendu = self.pieces.get(nom).and_then(|s| s.voulu.as_ref());
        let declencheur = match attendu {
            Some(v) if v.declencheur == Declencheur::Bouton => Declencheur::Bouton,
            _ => declencheur,
        };
        let echeance = match declencheur {
            Declencheur::Bouton => maintenant,
            Declencheur::Enregistrement | Declencheur::Dependance => maintenant + ATTENTE,
        };
        let derriere = self.derriere_un_autre_run(nom, echeance);
        let suivi = self.pieces.entry(nom.to_owned()).or_default();
        suivi.erreur = None;
        // Sans run de l'appli, un verrou tenu est celui d'un terminal, sinon un autre run passe
        // avant : l'écran montre l'attente dès la demande. La sonde suivante tombe à l'échéance.
        if suivi.run.is_none() {
            let prochaine = if echeance > maintenant {
                echeance
            } else {
                maintenant + SONDE
            };
            suivi.bloque = if sonder(&self.sortie, nom) == Verrou::Tenu {
                Some(Blocage::Verrou(prochaine))
            } else {
                derriere.then_some(Blocage::File)
            };
        }
        let relance = match &mut suivi.run {
            Some(_) => true,
            None => suivi.voulu.as_ref().is_some_and(|v| v.relance),
        };
        suivi.arrete = false;
        // Relance posée avant le signal : l'écran ne voit jamais ce run interrompu.
        suivi.voulu = Some(Voulu {
            declencheur,
            echeance,
            relance,
        });
        if let Some(run) = &mut suivi.run {
            run.terminer(maintenant);
        }
    }

    /// Vrai si un autre run de l'appli tourne, ou partira avant celui de `nom` voulu à `echeance`.
    fn derriere_un_autre_run(&self, nom: &str, echeance: Instant) -> bool {
        self.pieces.iter().any(|(autre, s)| {
            autre != nom
                && (s.run.is_some()
                    || (s.externe.is_none()
                        && !matches!(s.bloque, Some(Blocage::Verrou(_)))
                        && s.voulu
                            .as_ref()
                            .is_some_and(|v| (v.echeance, autre.as_str()) < (echeance, nom))))
        })
    }

    /// Demande un run pour chaque cible de `noms` dans l'ordre (un lot enfile ses sous-pièces).
    pub fn demander_plusieurs(
        &mut self,
        noms: &[String],
        declencheur: Declencheur,
        maintenant: Instant,
    ) {
        for nom in noms {
            self.demander(nom, declencheur, maintenant);
        }
    }

    /// Clés suivies (`<racine>` ou `<racine>/<piece>`) appartenant au dossier racine donné.
    pub fn cibles_de_racine(&self, racine: &str) -> Vec<String> {
        let prefixe = format!("{racine}/");
        self.pieces
            .keys()
            .filter(|k| k.as_str() == racine || k.starts_with(&prefixe))
            .cloned()
            .collect()
    }

    /// Arrête toutes les cibles de `noms` : réussit dès qu'au moins une sous-pièce est retirée ou
    /// signalée, sinon rend le refus le plus significatif (`GroupeInterdit` > `VerrouLibre` > `RienEnCours`).
    pub fn arreter_plusieurs(
        &mut self,
        noms: &[String],
        maintenant: Instant,
        interdits: &[i32],
    ) -> Result<(), RefusDArret> {
        let priorite = |r: &RefusDArret| match r {
            RefusDArret::GroupeInterdit(_) => 2,
            RefusDArret::VerrouLibre => 1,
            RefusDArret::RienEnCours => 0,
        };
        let mut meilleur_refus: Option<RefusDArret> = None;
        let mut reussi = false;
        for nom in noms {
            match self.arreter(nom, maintenant, interdits) {
                Ok(()) => reussi = true,
                Err(refus) => {
                    if meilleur_refus
                        .as_ref()
                        .is_none_or(|actuel| priorite(&refus) > priorite(actuel))
                    {
                        meilleur_refus = Some(refus);
                    }
                }
            }
        }
        if reussi {
            Ok(())
        } else {
            Err(meilleur_refus.unwrap_or(RefusDArret::RienEnCours))
        }
    }

    /// Arrêter : retire le run voulu, termine celui de l'appli, sinon signale le run externe
    /// qu'admet `groupe_a_signaler`, jamais l'un des groupes `interdits`.
    pub fn arreter(
        &mut self,
        nom: &str,
        maintenant: Instant,
        interdits: &[i32],
    ) -> Result<(), RefusDArret> {
        let suivi = self.pieces.entry(nom.to_owned()).or_default();
        let retire = suivi.voulu.take().is_some();
        if let Some(run) = &mut suivi.run {
            suivi.arrete = true;
            run.terminer(maintenant);
            return Ok(());
        }
        if suivi.externe.is_some() {
            return Ok(());
        }
        match groupe_externe(
            &self.racine,
            &self.sortie,
            nom,
            self.groupe_de_l_appli,
            interdits,
        ) {
            Ok(groupe) => {
                signaler(groupe, libc::SIGTERM);
                suivi.externe = Some((groupe, maintenant + ESCALADE, interdits.to_vec()));
                Ok(())
            }
            Err(_) if retire => Ok(()),
            Err(refus) => Err(refus),
        }
    }

    /// Fait avancer les runs : récolte ceux qui ont fini, escalade au SIGKILL, puis lance le
    /// prochain run voulu, un seul à la fois. Rend les runs terminés.
    pub fn avancer(&mut self, maintenant: Instant) -> Vec<Fin> {
        let mut fins = Vec::new();
        for (nom, suivi) in &mut self.pieces {
            if let Some(run) = &mut suivi.run {
                if chef_sorti(&run.enfant) {
                    // Le groupe se vide avant que son numéro se libère : aucun petit-fils ne reste.
                    signaler(run.groupe(), libc::SIGKILL);
                    let issue = match run.enfant.wait() {
                        Ok(statut) => statut
                            .code()
                            .map(Issue::Code)
                            .or(statut.signal().map(Issue::Signal))
                            .unwrap_or(Issue::Perdue(statut.to_string())),
                        Err(erreur) => Issue::Perdue(erreur.to_string()),
                    };
                    // Sorti sans état (usage, uv), sans qu'on l'arrête : l'écran doit le dire.
                    if run.sigterm.is_none() && !etat_de_ce_run(&self.sortie, nom, run.groupe()) {
                        suivi.erreur = Some(format!(
                            "generer s'est arrêté ({issue}) sans écrire son état : voir la sortie de l'appli"
                        ));
                    }
                    fins.push(Fin {
                        nom: nom.clone(),
                        declencheur: run.declencheur,
                        debut: run.debut,
                        duree: maintenant.saturating_duration_since(run.lance_a),
                        issue,
                    });
                    suivi.run = None;
                    suivi.arrete = false;
                } else if !run.sigkill
                    && run
                        .sigterm
                        .is_some_and(|envoi| maintenant >= envoi + ESCALADE)
                {
                    signaler(run.groupe(), libc::SIGKILL);
                    run.sigkill = true;
                }
            }
            if let Some((groupe, sigkill, interdits)) = &suivi.externe
                && maintenant >= *sigkill
            {
                // Garde relue : le verrou relâché ou un autre run, et le SIGKILL ne part pas.
                let admis = groupe_externe(
                    &self.racine,
                    &self.sortie,
                    nom,
                    self.groupe_de_l_appli,
                    interdits,
                );
                if admis == Ok(*groupe) {
                    signaler(*groupe, libc::SIGKILL);
                }
                suivi.externe = None;
            }
        }
        // L'état final est écrit avant la fin du run : ses dépendances se relisent.
        for fin in &fins {
            self.relire_l_etat(&fin.nom);
        }
        self.lancer_le_suivant(maintenant, &mut fins);
        fins
    }

    fn lancer_le_suivant(&mut self, maintenant: Instant, fins: &mut Vec<Fin>) {
        let mut occupe = self.pieces.values().any(|s| s.run.is_some());
        let mut prets: Vec<(Instant, String)> = self
            .pieces
            .iter()
            .filter(|(_, s)| s.externe.is_none())
            .filter_map(|(nom, s)| Some((s.voulu.as_ref()?.echeance, nom.clone())))
            .filter(|(echeance, _)| *echeance <= maintenant)
            .collect();
        prets.sort();
        for (_, nom) in prets {
            let Some(suivi) = self.pieces.get_mut(&nom) else {
                continue;
            };
            if occupe {
                suivi.bloque = Some(Blocage::File);
                continue;
            }
            if let Some(Blocage::Verrou(prochaine)) = suivi.bloque
                && maintenant < prochaine
            {
                continue;
            }
            if sonder(&self.sortie, &nom) == Verrou::Tenu {
                suivi.bloque = Some(Blocage::Verrou(maintenant + SONDE));
                continue;
            }
            let Some(voulu) = suivi.voulu.take() else {
                continue;
            };
            suivi.bloque = None;
            if voulu.declencheur != Declencheur::Bouton
                && deja_produit(&self.racine, &self.sortie, &nom, self.dependances.get(&nom))
            {
                continue;
            }
            match self.commande.lancer(&self.racine, &nom) {
                Ok(enfant) => {
                    suivi.run = Some(RunDeLAppli {
                        enfant,
                        declencheur: voulu.declencheur,
                        debut: SystemTime::now(),
                        lance_a: maintenant,
                        sigterm: None,
                        sigkill: false,
                    });
                    occupe = true;
                }
                Err(erreur) => {
                    suivi.erreur = Some(erreur.to_string());
                    fins.push(Fin {
                        nom,
                        declencheur: voulu.declencheur,
                        debut: SystemTime::now(),
                        duree: Duration::ZERO,
                        issue: Issue::Lancement(erreur),
                    });
                }
            }
        }
    }

    /// Délai jusqu'au prochain `avancer` utile ; `None` : rien à faire avant une demande.
    pub fn prochain_tour(&self, maintenant: Instant) -> Option<Duration> {
        if self.pieces.values().any(|s| s.run.is_some()) {
            return Some(SUIVI);
        }
        self.pieces
            .values()
            .flat_map(|s| {
                // Pendant l'arrêt d'un run externe, seul le SIGKILL compte : le run voulu attend.
                let voulu =
                    s.voulu
                        .as_ref()
                        .filter(|_| s.externe.is_none())
                        .map(|v| match s.bloque {
                            Some(Blocage::Verrou(prochaine)) => v.echeance.max(prochaine),
                            Some(Blocage::File) | None => v.echeance,
                        });
                voulu
                    .into_iter()
                    .chain(s.externe.as_ref().map(|(_, sigkill, _)| *sigkill))
            })
            .min()
            .map(|echeance| echeance.saturating_duration_since(maintenant))
    }

    /// Vrai tant qu'un run de l'appli tourne ou qu'un arrêt attend son SIGKILL.
    pub fn actif(&self) -> bool {
        self.pieces
            .values()
            .any(|s| s.run.is_some() || s.externe.is_some())
    }

    /// Ce que l'appli attend de chaque pièce, pour `affichage()`.
    pub fn file(&self) -> FileDesRuns {
        let mut file = FileDesRuns::default();
        for (nom, suivi) in &self.pieces {
            let mut demande = suivi.demande();
            // Un run voulu qu'un autre précède attend, même demandé ou relancé avant lui.
            let devance = suivi.run.is_none()
                && suivi
                    .voulu
                    .as_ref()
                    .is_some_and(|v| self.derriere_un_autre_run(nom, v.echeance));
            if matches!(demande, Some(Demande::Lance | Demande::Relance)) && devance {
                demande = Some(Demande::EnAttente);
            }
            if let Some(demande) = demande {
                file.demandes.insert(nom.clone(), demande);
            }
            if let Some(erreur) = &suivi.erreur {
                file.erreurs.insert(nom.clone(), erreur.clone());
            }
        }
        file
    }

    /// Enregistre l'empreinte des sources créées pour `nom` et retire l'autre filière obsolète
    /// afin d'éviter un run initial.
    pub fn noter_creation(&mut self, nom: &str) {
        for (fichier, _) in FICHIERS {
            let relatif = format!("pieces/{nom}/{fichier}");
            let chemin = self.racine.join(&relatif);
            match fs::read(&chemin) {
                Ok(octets) => {
                    self.sources.insert(relatif, etat::empreinte(&octets));
                }
                Err(erreur) if erreur.kind() == io::ErrorKind::NotFound => {
                    self.sources.remove(&relatif);
                }
                Err(erreur) => {
                    crate::tracer_sauf_absent(&chemin, &erreur);
                }
            }
        }
    }

    /// Relit les sources après un événement de `pieces/` ou `commun/` ; demande un run pour
    /// chaque pièce dont la source ou une dépendance a changé. Rend leurs noms.
    pub fn sources_changees(&mut self, maintenant: Instant) -> Vec<String> {
        let nouvelles = empreintes_des_sources(&self.racine);
        let changees: BTreeSet<String> = self
            .sources
            .keys()
            .chain(nouvelles.keys())
            .filter(|chemin| self.sources.get(*chemin) != nouvelles.get(*chemin))
            .cloned()
            .collect();
        self.sources = nouvelles;
        self.relire_les_dependances();
        if changees.is_empty() {
            return Vec::new();
        }
        let mut demandees = Vec::new();
        for piece in inventaire(&self.racine).pieces {
            let dossier = format!("pieces/{}/", piece.nom);
            let source = FICHIERS
                .iter()
                .any(|(fichier, _)| changees.contains(&format!("{dossier}{fichier}")));
            let dependance = self
                .dependances
                .get(&piece.nom)
                .is_some_and(|fichiers| !fichiers.is_disjoint(&changees));
            let declencheur = match (source, dependance) {
                (true, _) => Declencheur::Enregistrement,
                (false, true) => Declencheur::Dependance,
                (false, false) => continue,
            };
            self.demander(&piece.nom, declencheur, maintenant);
            demandees.push(piece.nom);
        }
        demandees
    }

    fn relire_les_dependances(&mut self) {
        for piece in inventaire(&self.racine).pieces {
            self.relire_l_etat(&piece.nom);
        }
    }

    /// Garde les fichiers relevés par l'état de `nom` : un run complet les remplace, un échec ou un
    /// arrêt les complète, « en cours » ne change rien.
    pub fn relire_l_etat(&mut self, nom: &str) {
        let Ok(texte) = fs::read(self.sortie.join(format!("{nom}.json"))) else {
            return;
        };
        let Ok(etat) = etat::analyser(&texte, nom) else {
            return;
        };
        let fichiers = etat.empreintes.into_keys();
        match etat.etat {
            NomEtat::EnCours => {}
            NomEtat::Ok | NomEtat::Avertissement => {
                self.dependances.insert(nom.to_owned(), fichiers.collect());
            }
            NomEtat::Echec | NomEtat::ErreurUsage | NomEtat::Interrompu => {
                self.dependances
                    .entry(nom.to_owned())
                    .or_default()
                    .extend(fichiers);
            }
        }
    }

    /// À la fermeture de l'appli : refuse toute demande, retire les runs voulus, termine ceux de
    /// l'appli et attend leur fin, SIGKILL compris. Rend les runs terminés.
    pub fn fermer(&mut self) -> Vec<Fin> {
        self.ferme = true;
        let debut = Instant::now();
        for suivi in self.pieces.values_mut() {
            suivi.voulu = None;
            if let Some(run) = &mut suivi.run {
                suivi.arrete = true;
                run.terminer(debut);
            }
        }
        let mut fins = Vec::new();
        while self.actif() {
            fins.extend(self.avancer(Instant::now()));
            if self.actif() {
                std::thread::sleep(SUIVI);
            }
        }
        fins
    }
}

/// Le verrou `out/<nom>.lock` de la pièce, sondé sans le prendre.
fn sonder(sortie: &Path, nom: &str) -> Verrou {
    etat::sonder_verrou(&sortie.join(format!("{nom}.lock")))
}

/// Vrai si `out/<nom>.json` est un état final produit qui a haché la source et chaque dépendance
/// `connue`, sans empreinte changée : un run de terminal a déjà rendu la version courante.
fn deja_produit(
    racine: &Path,
    sortie: &Path,
    nom: &str,
    connues: Option<&BTreeSet<String>>,
) -> bool {
    let source = format!("pieces/{nom}/");
    matches!(
        etat::lire(racine, sortie, nom),
        EtatLu::Lu { etat, perimes } if perimes.is_empty()
            && etat.empreintes.keys().any(|chemin| chemin.starts_with(&source))
            && connues.into_iter().flatten().all(|f| etat.empreintes.contains_key(f))
            && matches!(
                etat.etat,
                NomEtat::Ok | NomEtat::Avertissement | NomEtat::Echec | NomEtat::ErreurUsage
            )
    )
}

/// Vrai si `out/<nom>.json` a été écrit par le run de ce groupe.
fn etat_de_ce_run(sortie: &Path, nom: &str, groupe: i32) -> bool {
    fs::read(sortie.join(format!("{nom}.json")))
        .ok()
        .and_then(|texte| etat::analyser(&texte, nom).ok())
        .is_some_and(|etat| etat.groupe == i64::from(groupe))
}

/// Le groupe du run externe de `nom` qu'admet `groupe_a_signaler`, l'état relu après la sonde :
/// un run remplacé entre deux lectures ne fait pas signaler l'ancien groupe.
fn groupe_externe(
    racine: &Path,
    sortie: &Path,
    nom: &str,
    groupe_de_l_appli: i32,
    interdits: &[i32],
) -> Result<i32, RefusDArret> {
    let avant = etat::lire(racine, sortie, nom);
    let verrou = sonder(sortie, nom);
    let groupe = groupe_a_signaler(&avant, verrou, groupe_de_l_appli, interdits)?;
    let relu = etat::lire(racine, sortie, nom);
    match groupe_a_signaler(&relu, verrou, groupe_de_l_appli, interdits) {
        Ok(relu) if relu == groupe => Ok(groupe),
        Ok(_) | Err(_) => Err(RefusDArret::RienEnCours),
    }
}

/// Empreinte de chaque `.py` de `pieces/` et `commun/`, hors `__pycache__` et fichiers cachés ;
/// chemins relatifs à la racine, comme les clés de `empreintes`.
fn empreintes_des_sources(racine: &Path) -> BTreeMap<String, String> {
    let mut sources = BTreeMap::new();
    let mut a_lire: Vec<PathBuf> = DOSSIERS_EMPREINTES.iter().map(|d| racine.join(d)).collect();
    while let Some(dossier) = a_lire.pop() {
        let entrees = match fs::read_dir(&dossier) {
            Ok(entrees) => entrees,
            Err(erreur) => {
                crate::tracer_sauf_absent(&dossier, &erreur);
                continue;
            }
        };
        for entree in entrees.flatten() {
            let nom = entree.file_name().to_string_lossy().into_owned();
            if nom.starts_with('.') || nom == "__pycache__" {
                continue;
            }
            let chemin = entree.path();
            let Ok(genre) = entree.file_type() else {
                continue;
            };
            if genre.is_dir() {
                a_lire.push(chemin);
            } else if nom.ends_with(".py")
                && let Ok(relatif) = chemin.strip_prefix(racine)
            {
                match fs::read(&chemin) {
                    Ok(octets) => {
                        sources.insert(
                            relatif.to_string_lossy().into_owned(),
                            etat::empreinte(&octets),
                        );
                    }
                    Err(erreur) => {
                        crate::tracer_sauf_absent(&chemin, &erreur);
                    }
                }
            }
        }
    }
    sources
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::etat::{Etat, analyser};
    use crate::tests::{dossier_jetable, fixtures};

    fn etat(exemple: &str) -> Etat {
        let texte = fs::read(fixtures().join("etats").join(exemple)).unwrap();
        analyser(&texte, "exemple").unwrap()
    }

    fn lu(mut etat: Etat, groupe: i64) -> EtatLu {
        etat.groupe = groupe;
        EtatLu::Lu {
            etat: Box::new(etat),
            perimes: Vec::new(),
        }
    }

    #[rustfmt::skip] // une ligne par cas
    #[test]
    fn la_garde_de_d21_ne_laisse_passer_qu_un_run_en_cours_au_verrou_tenu() {
        let appli = 4242;
        let en_cours = || etat("en_cours.json");
        assert_eq!(
            groupe_a_signaler(&lu(en_cours(), 5000), Verrou::Tenu, appli, &[]),
            Ok(5000)
        );
        let terminaux = [5000, 6000];
        for (cas, lu_, verrou, refus) in [
            ("verrou libre", lu(en_cours(), 5000), Verrou::Libre, RefusDArret::VerrouLibre),
            ("état final", lu(etat("ok.json"), 5000), Verrou::Tenu, RefusDArret::RienEnCours),
            ("interrompu", lu(etat("interrompu.json"), 5000), Verrou::Tenu, RefusDArret::RienEnCours),
            ("absent", EtatLu::Absent, Verrou::Tenu, RefusDArret::RienEnCours),
            ("groupe de l'appli", lu(en_cours(), 4242), Verrou::Tenu, RefusDArret::GroupeInterdit(4242)),
            ("groupe 0", lu(en_cours(), 0), Verrou::Tenu, RefusDArret::GroupeInterdit(0)),
            ("groupe 1", lu(en_cours(), 1), Verrou::Tenu, RefusDArret::GroupeInterdit(1)),
            ("négatif", lu(en_cours(), -7), Verrou::Tenu, RefusDArret::GroupeInterdit(-7)),
            ("hors pid_t", lu(en_cours(), i64::MAX), Verrou::Tenu, RefusDArret::GroupeInterdit(i64::MAX)),
            ("chef d'un terminal vivant", lu(en_cours(), 6000), Verrou::Tenu, RefusDArret::GroupeInterdit(6000)),
        ] {
            let interdits = if cas.starts_with("chef") { &terminaux[..] } else { &[] };
            assert_eq!(groupe_a_signaler(&lu_, verrou, appli, interdits), Err(refus), "{cas}");
        }
    }

    #[test]
    fn l_horodatage_est_en_temps_universel() {
        for (secondes, attendu) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_868_800, "2000-03-01T00:00:00Z"),
            (1_735_689_599, "2024-12-31T23:59:59Z"),
            (1_796_761_378, "2026-12-08T20:22:58Z"),
        ] {
            let instant = UNIX_EPOCH + Duration::from_secs(secondes);
            assert_eq!(horodatage(instant), attendu);
        }
    }

    #[test]
    fn une_ligne_de_journal_par_run() {
        let dossier = dossier_jetable("journal");
        let journal = Journal(dossier.join("logs/runs.log"));
        let fin = |nom: &str, declencheur, issue| Fin {
            nom: nom.to_owned(),
            declencheur,
            debut: UNIX_EPOCH + Duration::from_secs(951_868_800),
            duree: Duration::from_millis(3_250),
            issue,
        };
        journal.ecrire(&fin("gachette", Declencheur::Bouton, Issue::Code(0)));
        journal.ecrire(&fin("vase", Declencheur::Dependance, Issue::Signal(9)));
        journal.ecrire(&fin(
            "kit",
            Declencheur::Enregistrement,
            Issue::Lancement(ErreurDeLancement::Introuvable("uv".to_owned())),
        ));
        assert_eq!(
            fs::read_to_string(&journal.0).unwrap(),
            "2000-03-01T00:00:00Z gachette bouton 3.2 s code 0\n\
             2000-03-01T00:00:00Z vase dépendance 3.2 s signal 9\n\
             2000-03-01T00:00:00Z kit enregistrement 3.2 s \
             uv introuvable : l'installer, voir docs/postes.md\n"
        );
        fs::remove_dir_all(dossier).unwrap();
    }

    #[test]
    fn uv_introuvable_ne_laisse_aucun_run_en_cours() {
        let racine = dossier_jetable("uv-introuvable");
        let commande = Commande {
            programme: racine.join("nulle-part/uv"),
            ..Commande::generer()
        };
        let mut runs = Runs::new(&racine, commande);
        let maintenant = Instant::now();
        runs.demander("exemple", Declencheur::Bouton, maintenant);
        let fins = runs.avancer(maintenant);
        let attendu = "uv introuvable : l'installer, voir docs/postes.md";
        assert_eq!(fins.len(), 1);
        assert_eq!(fins[0].issue.to_string(), attendu);
        assert_eq!(runs.file().demande("exemple"), None, "plus rien en cours");
        assert_eq!(runs.file().erreur("exemple"), Some(attendu));
        assert!(!runs.actif());
        assert_eq!(runs.prochain_tour(maintenant), None);
        runs.demander("exemple", Declencheur::Enregistrement, maintenant);
        assert_eq!(
            runs.file().erreur("exemple"),
            None,
            "une demande efface l'erreur"
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn la_demande_sonde_le_verrou_et_la_sonde_suivante_tombe_a_l_echeance() {
        let racine = dossier_jetable("sonde-a-la-demande");
        fs::create_dir_all(racine.join("out")).unwrap();
        let verrou = fs::File::create(racine.join("out/exemple.lock")).unwrap();
        verrou.lock().unwrap();
        let mut runs = Runs::new(&racine, Commande::generer());
        let maintenant = Instant::now();
        runs.demander("exemple", Declencheur::Enregistrement, maintenant);
        assert_eq!(runs.file().demande("exemple"), Some(Demande::EnAttente));
        assert_eq!(
            runs.prochain_tour(maintenant),
            Some(ATTENTE),
            "sonde à l'échéance"
        );
        runs.demander("exemple", Declencheur::Bouton, maintenant);
        assert_eq!(runs.prochain_tour(maintenant), Some(SONDE));
        verrou.unlock().unwrap();
        runs.demander("exemple", Declencheur::Bouton, maintenant);
        assert_eq!(
            runs.file().demande("exemple"),
            Some(Demande::Lance),
            "verrou libre : l'attente tombe"
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_programme_sans_droit_d_execution_est_refuse() {
        use std::os::unix::fs::PermissionsExt;
        let racine = dossier_jetable("refus");
        let programme = racine.join("uv");
        fs::write(&programme, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&programme, fs::Permissions::from_mode(0o644)).unwrap();
        let mut runs = Runs::new(
            &racine,
            Commande {
                programme,
                arguments: Vec::new(),
            },
        );
        let maintenant = Instant::now();
        runs.demander("exemple", Declencheur::Bouton, maintenant);
        let fins = runs.avancer(maintenant);
        assert_eq!(fins.len(), 1);
        let Issue::Lancement(ErreurDeLancement::Refus(nom, _)) = &fins[0].issue else {
            panic!("refus attendu : {:?}", fins[0].issue);
        };
        assert_eq!(nom, "uv");
        let erreur = runs.file().erreur("exemple").map(str::to_owned);
        assert_eq!(erreur, Some(fins[0].issue.to_string()));
        assert!(
            erreur.is_some_and(|e| e.starts_with("uv ne se lance pas (")),
            "le refus se lit à l'écran"
        );
        assert_eq!(runs.file().demande("exemple"), None, "plus rien en cours");
        assert!(!runs.actif());
        fs::remove_dir_all(racine).unwrap();
    }

    /// Dépôt à trois pièces : `a` et `b` relèvent `commun/jeux.py`, `c` ne relève rien, et `d`
    /// est « en cours », sans dépendance lue.
    fn depot_a_dependances(nom: &str) -> PathBuf {
        let racine = dossier_jetable(nom);
        fs::create_dir_all(racine.join("commun")).unwrap();
        fs::create_dir_all(racine.join("out")).unwrap();
        fs::write(racine.join("commun/jeux.py"), "JEU = 0.2\n").unwrap();
        for piece in ["a", "b", "c", "d"] {
            fs::create_dir_all(racine.join("pieces").join(piece)).unwrap();
            fs::write(racine.join("pieces").join(piece).join("piece.py"), piece).unwrap();
            let mut etat = etat(if piece == "d" {
                "en_cours.json"
            } else {
                "ok.json"
            });
            etat.log = format!("{piece}.log");
            etat.fichiers.clear();
            etat.empreintes = [format!("pieces/{piece}/piece.py")]
                .into_iter()
                .chain((piece == "a" || piece == "b").then(|| "commun/jeux.py".to_owned()))
                .map(|chemin| (chemin, "0".repeat(64)))
                .collect();
            fs::write(
                racine.join("out").join(format!("{piece}.json")),
                serde_json::to_string(&etat).unwrap(),
            )
            .unwrap();
        }
        racine
    }

    #[test]
    fn un_changement_de_dependance_met_en_file_les_pieces_concernees_et_elles_seules() {
        let racine = depot_a_dependances("dependantes");
        let mut runs = Runs::new(&racine, Commande::generer());
        let maintenant = Instant::now();
        assert!(
            runs.sources_changees(maintenant).is_empty(),
            "rien relancé à l'ouverture"
        );
        assert_eq!(runs.file(), FileDesRuns::default());

        fs::write(racine.join("commun/jeux.py"), "JEU = 0.3\n").unwrap();
        assert_eq!(runs.sources_changees(maintenant), ["a", "b"]);
        let file = runs.file();
        assert_eq!(file.demandes.keys().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(file.demande("a"), Some(Demande::Lance));
        assert_eq!(
            runs.prochain_tour(maintenant),
            Some(ATTENTE),
            "attente courte"
        );
        assert!(
            runs.sources_changees(maintenant).is_empty(),
            "rien de plus sans changement"
        );

        // Un fichier qui naît et la source d'une pièce : seule celle-ci.
        fs::write(racine.join("commun/neuf.py"), "").unwrap();
        fs::write(racine.join("pieces/c/piece.py"), "c2").unwrap();
        fs::write(racine.join("pieces/c/NOTES.md"), "pas une source").unwrap();
        assert_eq!(runs.sources_changees(maintenant), ["c"]);

        // `d` est « en cours » : ses dépendances viennent de son dernier état final.
        fs::write(racine.join("pieces/d/piece.py"), "d2").unwrap();
        assert_eq!(runs.sources_changees(maintenant), ["d"]);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn les_dependances_d_un_run_en_cours_restent_celles_du_dernier_etat_final() {
        let racine = depot_a_dependances("dependances-gardees");
        let mut runs = Runs::new(&racine, Commande::generer());
        // `a` repart : son état « en cours » ne porte que la source.
        let mut en_cours = etat("en_cours.json");
        en_cours.log = "a.log".to_owned();
        en_cours.empreintes = [("pieces/a/piece.py".to_owned(), "0".repeat(64))].into();
        fs::write(
            racine.join("out/a.json"),
            serde_json::to_string(&en_cours).unwrap(),
        )
        .unwrap();
        fs::write(racine.join("pieces/b/piece.py"), "b2").unwrap();
        assert_eq!(runs.sources_changees(Instant::now()), ["b"]);
        fs::write(racine.join("commun/jeux.py"), "JEU = 0.4\n").unwrap();
        assert_eq!(runs.sources_changees(Instant::now()), ["a", "b"]);
        fs::remove_dir_all(racine).unwrap();
    }

    /// Écrit l'état `exemple` adapté à la pièce `nom`, avec ces empreintes.
    fn poser(racine: &Path, nom: &str, exemple: &str, empreintes: &[&str]) {
        let mut etat = etat(exemple);
        etat.log = format!("{nom}.log");
        etat.fichiers.clear();
        etat.empreintes = empreintes
            .iter()
            .map(|chemin| ((*chemin).to_owned(), "0".repeat(64)))
            .collect();
        fs::write(
            racine.join("out").join(format!("{nom}.json")),
            serde_json::to_string(&etat).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn un_run_arrete_ou_en_echec_garde_les_dependances_connues() {
        let racine = depot_a_dependances("dependances-interrompu");
        let mut runs = Runs::new(&racine, Commande::generer());
        // Arrêté avant ses imports : l'état ne relève que la source.
        for exemple in ["interrompu.json", "echec.json"] {
            poser(&racine, "a", exemple, &["pieces/a/piece.py"]);
            runs.relire_l_etat("a");
        }
        fs::write(racine.join("commun/jeux.py"), "JEU = 0.5\n").unwrap();
        assert_eq!(runs.sources_changees(Instant::now()), ["a", "b"]);
        // Un run complet remplace ce qui était relevé.
        poser(&racine, "a", "ok.json", &["pieces/a/piece.py"]);
        runs.relire_l_etat("a");
        fs::write(racine.join("commun/jeux.py"), "JEU = 0.6\n").unwrap();
        assert_eq!(runs.sources_changees(Instant::now()), ["b"]);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn les_dependances_d_un_run_fini_valent_pour_le_run_suivant() {
        let racine = depot_a_dependances("dependances-apres-run");
        fs::create_dir_all(racine.join("pieces/neuve")).unwrap();
        fs::write(racine.join("pieces/neuve/piece.py"), "n").unwrap();
        let mut runs = Runs::new(&racine, Commande::generer());
        // Jamais générée à l'ouverture, puis un run fini qui relève `commun/jeux.py`.
        poser(
            &racine,
            "neuve",
            "ok.json",
            &["pieces/neuve/piece.py", "commun/jeux.py"],
        );
        runs.relire_l_etat("neuve");
        // Le run suivant est « en cours », avec la seule source.
        poser(
            &racine,
            "neuve",
            "en_cours.json",
            &["pieces/neuve/piece.py"],
        );
        runs.relire_l_etat("neuve");
        fs::write(racine.join("commun/jeux.py"), "JEU = 0.7\n").unwrap();
        assert_eq!(runs.sources_changees(Instant::now()), ["a", "b", "neuve"]);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn arreter_un_run_voulu_le_retire_sans_rien_signaler() {
        let racine = dossier_jetable("arret-voulu");
        let mut runs = Runs::new(&racine, Commande::generer());
        let maintenant = Instant::now();
        runs.demander("exemple", Declencheur::Enregistrement, maintenant);
        assert_eq!(runs.file().demande("exemple"), Some(Demande::Lance));
        assert_eq!(runs.arreter("exemple", maintenant, &[]), Ok(()));
        assert_eq!(runs.file(), FileDesRuns::default());
        assert!(!runs.actif());
        assert_eq!(runs.prochain_tour(maintenant), None, "rien ne part");
        fs::remove_dir_all(racine).unwrap();
    }

    /// Une commande qui ne se lance pas : chaque lancement tenté rend une fin, sans processus.
    fn introuvable(racine: &Path) -> Commande {
        Commande {
            programme: racine.join("nulle-part/uv"),
            ..Commande::generer()
        }
    }

    #[test]
    fn un_enregistrement_ne_relance_pas_un_etat_final_deja_a_jour() {
        let racine = dossier_jetable("deja-a-jour");
        fs::create_dir_all(racine.join("pieces/a")).unwrap();
        fs::create_dir_all(racine.join("commun")).unwrap();
        fs::create_dir_all(racine.join("out")).unwrap();
        fs::write(racine.join("pieces/a/piece.py"), "a").unwrap();
        fs::write(racine.join("commun/kit.py"), "k").unwrap();
        let a_jour = [
            ("pieces/a/piece.py".to_owned(), etat::empreinte(b"a")),
            ("commun/kit.py".to_owned(), etat::empreinte(b"k")),
        ];
        let mut runs = Runs::new(&racine, introuvable(&racine));
        let lance = |runs: &mut Runs, exemple: &str, empreintes: &[(String, String)], quoi| {
            let mut etat = etat(exemple);
            etat.log = "a.log".to_owned();
            etat.fichiers.clear();
            etat.empreintes = empreintes.iter().cloned().collect();
            fs::write(
                racine.join("out/a.json"),
                serde_json::to_string(&etat).unwrap(),
            )
            .unwrap();
            runs.relire_l_etat("a");
            let maintenant = Instant::now();
            runs.demander("a", quoi, maintenant);
            let lances = runs.avancer(maintenant + ATTENTE).len();
            assert_eq!(runs.file().demande("a"), None, "{exemple}");
            lances
        };
        // Un état final produit et à jour suffit : un enregistrement ne relance pas.
        for exemple in [
            "ok.json",
            "avertissement.json",
            "echec.json",
            "erreur_usage.json",
        ] {
            assert_eq!(
                lance(&mut runs, exemple, &a_jour, Declencheur::Enregistrement),
                0,
                "{exemple}"
            );
            assert_eq!(
                lance(&mut runs, exemple, &a_jour, Declencheur::Dependance),
                0,
                "{exemple}"
            );
        }
        // Générer lance toujours ; un état périmé, interrompu ou en cours relance.
        assert_eq!(lance(&mut runs, "ok.json", &a_jour, Declencheur::Bouton), 1);
        let ancien = [("pieces/a/piece.py".to_owned(), "0".repeat(64))];
        assert_eq!(
            lance(&mut runs, "ok.json", &ancien, Declencheur::Enregistrement),
            1
        );
        // Arrêté avant d'importer kit.py : sa sauvegarde relance quand même.
        let source_seule = &a_jour[..1];
        assert_eq!(
            lance(
                &mut runs,
                "interrompu.json",
                source_seule,
                Declencheur::Dependance
            ),
            1
        );
        assert_eq!(
            lance(
                &mut runs,
                "en_cours.json",
                source_seule,
                Declencheur::Enregistrement
            ),
            1
        );
        // Un ÉCHEC sans la source dans ses empreintes (source disparue) ne dit rien d'à jour.
        for exemple in ["echec_source_disparue.json", "echec.json"] {
            assert_eq!(
                lance(&mut runs, exemple, &[], Declencheur::Enregistrement),
                1,
                "{exemple}"
            );
        }
        let kit_seul = &a_jour[1..];
        assert_eq!(
            lance(&mut runs, "ok.json", kit_seul, Declencheur::Dependance),
            1
        );
        // Un ÉCHEC sorti avant ses imports ne liste pas kit.py, connu d'un run réussi : relance.
        assert_eq!(
            lance(&mut runs, "ok.json", &a_jour, Declencheur::Enregistrement),
            0
        );
        assert_eq!(
            lance(
                &mut runs,
                "echec.json",
                source_seule,
                Declencheur::Dependance
            ),
            1
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn une_demande_derriere_un_autre_run_se_lit_en_attente_des_la_demande() {
        let racine = dossier_jetable("en-file");
        let commande = Commande {
            programme: PathBuf::from("/bin/sh"),
            arguments: vec!["-c".into(), "sleep 30".into()],
        };
        let mut runs = Runs::new(&racine, commande);
        let maintenant = Instant::now();
        runs.demander("a", Declencheur::Bouton, maintenant);
        assert!(runs.avancer(maintenant).is_empty());
        assert!(runs.actif(), "a tourne");
        runs.demander("b", Declencheur::Enregistrement, maintenant);
        assert_eq!(runs.file().demande("b"), Some(Demande::EnAttente));
        runs.fermer();
        // Sans run, deux demandes ensemble : la seconde attend la première.
        let mut runs = Runs::new(&racine, introuvable(&racine));
        runs.demander("c", Declencheur::Enregistrement, maintenant);
        runs.demander("d", Declencheur::Enregistrement, maintenant);
        assert_eq!(runs.file().demande("c"), Some(Demande::Lance));
        assert_eq!(runs.file().demande("d"), Some(Demande::EnAttente));
        // Un Générer demandé après un enregistrement passe devant : l'enregistrement attend.
        let mut seuls = Runs::new(&racine, introuvable(&racine));
        seuls.demander("e", Declencheur::Enregistrement, maintenant);
        assert_eq!(seuls.file().demande("e"), Some(Demande::Lance));
        seuls.demander("f", Declencheur::Bouton, maintenant + ATTENTE / 2);
        assert_eq!(seuls.file().demande("f"), Some(Demande::Lance));
        assert_eq!(seuls.file().demande("e"), Some(Demande::EnAttente));
        // Générer en attente reste Générer quand un enregistrement suit.
        runs.demander("d", Declencheur::Bouton, maintenant);
        runs.demander("d", Declencheur::Enregistrement, maintenant);
        let voulu = runs.pieces["d"].voulu.as_ref().unwrap();
        assert_eq!(voulu.declencheur, Declencheur::Bouton);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn apres_la_fermeture_aucun_run_ne_part() {
        let racine = dossier_jetable("ferme");
        let mut runs = Runs::new(&racine, introuvable(&racine));
        runs.fermer();
        let maintenant = Instant::now();
        runs.demander("exemple", Declencheur::Enregistrement, maintenant);
        runs.demander("exemple", Declencheur::Bouton, maintenant);
        assert!(runs.avancer(maintenant + ATTENTE).is_empty(), "rien lancé");
        assert_eq!(runs.file(), FileDesRuns::default());
        assert!(!runs.actif());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn le_sigkill_d_arreter_garde_les_groupes_interdits_du_premier_signal() {
        use std::os::unix::process::CommandExt;
        let racine = dossier_jetable("sigkill-interdits");
        fs::create_dir_all(racine.join("out")).unwrap();
        let verrou = fs::File::create(racine.join("out/exemple.lock")).unwrap();
        verrou.lock().unwrap();
        let mut enfant = Command::new("sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let groupe = i32::try_from(enfant.id()).unwrap();
        let etat = fs::read_to_string(fixtures().join("etats/en_cours.json"))
            .unwrap()
            .replace("48213", &groupe.to_string());
        fs::write(racine.join("out/exemple.json"), etat).unwrap();
        let mut runs = Runs::new(&racine, Commande::generer());
        let maintenant = Instant::now();
        // Interdit au premier signal : le SIGKILL ne part pas ; sinon la garde l'admet.
        for (interdits, tue) in [(vec![groupe], false), (Vec::new(), true)] {
            runs.pieces.insert(
                "exemple".to_owned(),
                Suivi {
                    externe: Some((groupe, maintenant, interdits)),
                    ..Suivi::default()
                },
            );
            runs.avancer(maintenant);
            std::thread::sleep(Duration::from_millis(200));
            assert_eq!(enfant.try_wait().unwrap().is_some(), tue, "tué : {tue}");
        }
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn pendant_l_arret_d_un_run_externe_le_run_voulu_n_emballe_pas_la_boucle() {
        let racine = dossier_jetable("sans-boucle");
        let mut runs = Runs::new(&racine, Commande::generer());
        let maintenant = Instant::now();
        runs.pieces.insert(
            "exemple".to_owned(),
            Suivi {
                externe: Some((5000, maintenant + ESCALADE, Vec::new())),
                ..Suivi::default()
            },
        );
        runs.demander("exemple", Declencheur::Bouton, maintenant);
        assert_eq!(
            runs.prochain_tour(maintenant),
            Some(ESCALADE),
            "seul le SIGKILL compte"
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[rustfmt::skip] // une ligne par cas
    #[test]
    fn la_demande_suit_le_suivi_de_la_piece() {
        let maintenant = Instant::now();
        let voulu = |relance| {
            Some(Voulu {
                declencheur: Declencheur::Enregistrement,
                echeance: maintenant,
                relance,
            })
        };
        let cas = [
            (Suivi::default(), None),
            (Suivi { voulu: voulu(false), ..Suivi::default() }, Some(Demande::Lance)),
            (
                Suivi { voulu: voulu(false), bloque: Some(Blocage::File), ..Suivi::default() },
                Some(Demande::EnAttente),
            ),
            (
                Suivi { voulu: voulu(true), bloque: Some(Blocage::File), ..Suivi::default() },
                Some(Demande::Relance),
            ),
            (
                Suivi { voulu: voulu(true), bloque: Some(Blocage::Verrou(maintenant)), ..Suivi::default() },
                Some(Demande::EnAttente),
            ),
            (
                Suivi { externe: Some((5000, maintenant, Vec::new())), ..Suivi::default() },
                Some(Demande::Arrete),
            ),
        ];
        for (suivi, attendue) in cas {
            assert_eq!(suivi.demande(), attendue);
        }
    }

    #[test]
    fn la_demande_garde_sa_forme_serialisee() {
        let formes: Vec<String> = [
            Demande::EnAttente,
            Demande::Lance,
            Demande::Relance,
            Demande::Arrete,
        ]
        .iter()
        .map(|d| serde_json::to_string(d).unwrap())
        .collect();
        assert_eq!(
            formes,
            [
                r#""en_attente""#,
                r#""lance""#,
                r#""relance""#,
                r#""arrete""#
            ]
        );
    }

    #[test]
    fn noter_creation_evite_le_run_initial_mais_relance_sur_edition() {
        let racine = dossier_jetable("noter-creation");
        fs::create_dir_all(racine.join("pieces")).unwrap();
        let commande = Commande {
            programme: racine.join("nulle-part/uv"),
            ..Commande::generer()
        };
        let mut runs = Runs::new(&racine, commande);
        crate::inventaire::creer_piece(&racine, "neuve").unwrap();
        runs.noter_creation("neuve");
        assert!(runs.sources_changees(Instant::now()).is_empty());
        assert_eq!(runs.file().demande("neuve"), None);

        fs::write(racine.join("pieces/neuve/piece.py"), "X = 10\n").unwrap();
        assert_eq!(runs.sources_changees(Instant::now()), vec!["neuve"]);
        assert!(runs.file().demande("neuve").is_some());

        // Suppression externe puis recréation d'ébauche : aucune clé obsolète ne reste.
        let mut runs_bascule = Runs::new(
            &racine,
            Commande {
                programme: racine.join("nulle-part/uv"),
                ..Commande::generer()
            },
        );
        fs::remove_dir_all(racine.join("pieces/neuve")).unwrap();
        crate::inventaire::creer_piece(&racine, "neuve").unwrap();
        runs_bascule.noter_creation("neuve");
        assert!(runs_bascule.sources_changees(Instant::now()).is_empty());
        assert_eq!(runs_bascule.file().demande("neuve"), None);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn sources_changees_ignore_ebauche_et_hybride_et_relance_lot() {
        let racine = dossier_jetable("runs-lots");
        fs::create_dir_all(racine.join("pieces/ebauche")).unwrap();
        fs::write(racine.join("pieces/ebauche/NOTES.md"), "# ebauche\n").unwrap();
        fs::create_dir_all(racine.join("pieces/hybride/sous")).unwrap();
        fs::write(racine.join("pieces/hybride/piece.py"), "A = 1\n").unwrap();
        fs::write(racine.join("pieces/hybride/sous/piece.py"), "B = 1\n").unwrap();
        fs::create_dir_all(racine.join("pieces/lot/a")).unwrap();
        fs::create_dir_all(racine.join("pieces/lot/b")).unwrap();
        fs::write(racine.join("pieces/lot/a/piece.py"), "A = 1\n").unwrap();
        fs::write(racine.join("pieces/lot/b/piece.py"), "B = 1\n").unwrap();

        let mut runs = Runs::new(
            &racine,
            Commande {
                programme: racine.join("nulle-part/uv"),
                ..Commande::generer()
            },
        );
        fs::write(racine.join("pieces/ebauche/NOTES.md"), "# modifiee\n").unwrap();
        fs::write(racine.join("pieces/hybride/piece.py"), "A = 2\n").unwrap();
        fs::write(racine.join("pieces/hybride/sous/piece.py"), "B = 2\n").unwrap();
        assert!(runs.sources_changees(Instant::now()).is_empty());

        fs::write(racine.join("pieces/lot/a/piece.py"), "A = 2\n").unwrap();
        assert_eq!(runs.sources_changees(Instant::now()), vec!["lot/a"]);

        let t0 = Instant::now();
        runs.pieces.clear();
        runs.demander_plusieurs(&["lot/a".into(), "lot/b".into()], Declencheur::Bouton, t0);
        runs.pieces
            .get_mut("lot/b")
            .unwrap()
            .voulu
            .as_mut()
            .unwrap()
            .relance = true;
        let file = runs.file();
        assert_eq!(file.demande("lot/a"), Some(Demande::Lance));
        assert_eq!(file.demande("lot/b"), Some(Demande::EnAttente));
        assert_eq!(runs.cibles_de_racine("lot"), vec!["lot/a", "lot/b"]);

        runs.pieces.get_mut("lot/a").unwrap().voulu = None;
        assert_eq!(
            runs.arreter_plusieurs(&["lot/a".into(), "lot/b".into()], t0, &[]),
            Ok(())
        );
        assert_eq!(runs.file().demande("lot/b"), None);

        fs::create_dir_all(racine.join("out/lot")).unwrap();
        let mut en_cours: serde_json::Value =
            serde_json::from_slice(&fs::read(fixtures().join("etats/en_cours.json")).unwrap())
                .unwrap();
        en_cours["log"] = "lot/b.log".into();
        en_cours["groupe"] = 6000.into();
        fs::write(racine.join("out/lot/b.json"), en_cours.to_string()).unwrap();
        let verrou = fs::File::create(racine.join("out/lot/b.lock")).unwrap();
        verrou.lock().unwrap();
        assert_eq!(
            runs.arreter_plusieurs(&["lot/a".into(), "lot/b".into()], t0, &[6000]),
            Err(RefusDArret::GroupeInterdit(6000))
        );
        drop(verrou);
        assert_eq!(
            runs.arreter_plusieurs(&[], t0, &[]),
            Err(RefusDArret::RienEnCours)
        );
        fs::remove_dir_all(racine).unwrap();
    }
}
