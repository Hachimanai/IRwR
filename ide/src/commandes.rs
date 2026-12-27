//! Colle Tauri : les commandes de `COMMANDES`, l'événement `affichage` poussé à chaque
//! changement, la portée du protocole asset (`<racine>/out/`), les fils de surveillance et des
//! runs.

use ide::affichage::{self, Affichage, EtatAffiche, ZoneDuTerminal, affichage};
use ide::bambu::{self, Lanceur, RefusBambu};
use ide::cotes::{self, Demande, Lecture, RefusDeCote, Retour};
use ide::etat;
use ide::inventaire::{
    self, Entree, Filiere, GenreEntree, IdPiece, Schema, id_valide, inventaire, nom_valide,
};
use ide::preferences::{self, Preferences};
use ide::runs::{Commande, Declencheur, FileDesRuns, Fin, Issue, Journal, RefusDArret, Runs};
use ide::surveillance::{Cible, Surveillance};
use ide::terminal::{
    self, EtatDesTerminaux, Indisponible, Lancement, Programmes, Raison, Terminal, Terminaux,
};
use ide::verrouiller;
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

/// Relecture tant qu'un run est en vue : un verrou relâché sans événement se voit quand même.
const RELECTURE: Duration = Duration::from_secs(2);

/// À la fermeture de l'appli, attente maximale de la fin des terminaux.
const FIN_DES_TERMINAUX: Duration = Duration::from_secs(3);

/// Pas de cette attente.
const PAS_DE_LA_FIN: Duration = Duration::from_millis(20);

/// Événement qui porte l'`Atelier` entier à l'écran.
pub const EVENEMENT: &str = "affichage";

/// Événement qui demande à l'écran le bandeau de fermeture de la fenêtre.
pub const EVENEMENT_FERMETURE: &str = "fermeture";

/// Sans accusé du bandeau dans ce délai, la fenêtre fermée ferme l'appli d'office.
pub const ACCUSE: Duration = Duration::from_secs(3);

/// Une entrée affichée de l'atelier (ébauche, pièce seule, lot, dossier hybride, sous-pièce
/// d'un lot, ou racine disparue dont le terminal vit).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PieceAffichee {
    pub nom: String,
    pub libelle: String,
    pub genre: GenreEntree,
    pub cle_terminal: String,
    pub filiere: Option<Filiere>,
    pub disparue: bool,
    pub affichage: Affichage,
    /// Le dernier run voulu n'a pas pu partir (« uv introuvable ») ; effacé à la demande suivante.
    pub lancement: Option<String>,
    /// Les cotes de la source, `None` sans source unique lisible.
    pub cotes: Option<Lecture>,
    /// L'export qu'ouvre Bambu Studio pour une pièce seule/sous-pièce, relatif à `out/`.
    pub export: Option<String>,
    /// Tous les exports valides ouvrables (1 pour une pièce prête, N pour un lot complet).
    pub exports: Vec<String>,
    /// Raison d'indisponibilité de Bambu Studio, décidée par le cœur.
    pub raison_bambu: Option<String>,
    /// Sous-pièces d'un lot (vide pour toute autre entrée).
    pub pieces: Vec<PieceAffichee>,
    /// Images de `pieces/<cle_terminal>/schemas/` partagées entre la racine et ses sous-pièces.
    pub schemas: Vec<Schema>,
    pub terminal: ZoneDuTerminal,
}

/// Tout ce que l'écran montre ; `sortie` : chemin absolu de `out/`, `pieces_dir` : chemin absolu
/// de `pieces/`, bases du protocole asset ; `bambu` : Bambu Studio trouvé.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Atelier {
    pub revision: u64,
    pub sortie: String,
    pub pieces_dir: String,
    pub pieces: Vec<PieceAffichee>,
    pub ecartes: Vec<String>,
    pub bambu: bool,
}

impl Atelier {
    fn run_en_vue(&self) -> bool {
        self.pieces.iter().any(|p| {
            matches!(
                p.affichage.etat,
                EtatAffiche::EnCours | EtatAffiche::EnAttente
            ) || p.pieces.iter().any(|s| {
                matches!(
                    s.affichage.etat,
                    EtatAffiche::EnCours | EtatAffiche::EnAttente
                )
            })
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn photographier_piece(
    racine: &Path,
    sortie: &Path,
    file: &FileDesRuns,
    bambu: bool,
    nom: String,
    libelle: String,
    cle_terminal: String,
    filiere: Option<Filiere>,
    schemas: Vec<Schema>,
    terminal: ZoneDuTerminal,
) -> PieceAffichee {
    let (lu, verrou) = etat::lire_avec_verrou(racine, sortie, &nom);
    let disparue = filiere.is_none();
    let vu = affichage(&lu, verrou, file.demande(&nom));
    let vu = if disparue { vu.disparue() } else { vu };
    let export = filiere.and_then(|f| bambu::export(&lu, &vu, f));
    let exports: Vec<String> = export.iter().cloned().collect();
    let raison_bambu = affichage::raison_bambu(bambu, GenreEntree::Piece, exports.len(), 1);
    PieceAffichee {
        lancement: file.erreur(&nom).map(str::to_owned),
        cotes: filiere.and_then(|_| cotes::lire(racine, &nom)),
        affichage: vu,
        export,
        exports,
        raison_bambu,
        pieces: Vec::new(),
        schemas,
        terminal,
        disparue,
        genre: GenreEntree::Piece,
        cle_terminal,
        libelle,
        nom,
        filiere,
    }
}

/// Sous-pièces connues d'une racine disparue : clés suivies et fichiers `out/<nom>/*.json`.
fn sous_pieces_disparues<S: AsRef<str>>(
    sortie: &Path,
    nom: &str,
    cles: impl IntoIterator<Item = S>,
) -> Vec<String> {
    if !nom_valide(nom) {
        return Vec::new();
    }
    let mut ids = BTreeSet::new();
    let prefixe = format!("{nom}/");
    for cle in cles {
        let cle = cle.as_ref();
        if cle.starts_with(&prefixe) && id_valide(cle) {
            ids.insert(cle.to_owned());
        }
    }
    if let Some(id) = IdPiece::analyser(nom)
        && let Ok(dossier) = id.dossier_dans(sortie)
        && let Ok(entrees) = std::fs::read_dir(&dossier)
    {
        for entree in entrees.flatten() {
            if !entree.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let nom_fichier = entree.file_name();
            let Some(texte) = nom_fichier.to_str() else {
                continue;
            };
            if let Some(feuille) = texte.strip_suffix(".json")
                && nom_valide(feuille)
            {
                ids.insert(format!("{nom}/{feuille}"));
            }
        }
    }
    ids.into_iter().collect()
}

/// Lit l'inventaire (`Ebauche`, `Piece`, `Lot`, `Hybride`), l'état et le verrou de chaque pièce
/// et sous-pièce, et ajoute les racines disparues dont le terminal vit.
pub fn photographier(
    racine: &Path,
    file: &FileDesRuns,
    bambu: bool,
    terminaux: &EtatDesTerminaux,
) -> Atelier {
    let sortie = racine.join("out");
    let pieces_dir = racine.join("pieces");
    let trouve = inventaire(racine);
    let mut pieces = Vec::new();
    for entree in &trouve.entrees {
        let nom = entree.nom().to_owned();
        let schemas = inventaire::schemas_de(racine, &nom);
        let zone = affichage::terminal(
            terminaux.vies.get(&nom),
            terminaux.indisponible.as_ref(),
            false,
        );
        match entree {
            Entree::Ebauche { .. } => {
                pieces.push(PieceAffichee {
                    libelle: nom.clone(),
                    cle_terminal: nom.clone(),
                    nom,
                    genre: GenreEntree::Ebauche,
                    filiere: None,
                    disparue: false,
                    affichage: Affichage::ebauche(),
                    lancement: None,
                    cotes: None,
                    export: None,
                    exports: Vec::new(),
                    raison_bambu: affichage::raison_bambu(bambu, GenreEntree::Ebauche, 0, 0),
                    pieces: Vec::new(),
                    schemas,
                    terminal: zone,
                });
            }
            Entree::Hybride { .. } => {
                pieces.push(PieceAffichee {
                    libelle: nom.clone(),
                    cle_terminal: nom.clone(),
                    nom,
                    genre: GenreEntree::Hybride,
                    filiere: None,
                    disparue: false,
                    affichage: Affichage::hybride(),
                    lancement: None,
                    cotes: None,
                    export: None,
                    exports: Vec::new(),
                    raison_bambu: affichage::raison_bambu(bambu, GenreEntree::Hybride, 0, 0),
                    pieces: Vec::new(),
                    schemas,
                    terminal: zone,
                });
            }
            Entree::Piece { filiere, .. } => {
                pieces.push(photographier_piece(
                    racine,
                    &sortie,
                    file,
                    bambu,
                    nom.clone(),
                    nom.clone(),
                    nom,
                    Some(*filiere),
                    schemas,
                    zone,
                ));
            }
            Entree::Lot {
                pieces: enfants, ..
            } => {
                let sous_pieces: Vec<PieceAffichee> = enfants
                    .iter()
                    .map(|enfant| {
                        let libelle = IdPiece::analyser(&enfant.nom)
                            .map(|id| id.feuille().to_owned())
                            .unwrap_or_else(|| enfant.nom.clone());
                        photographier_piece(
                            racine,
                            &sortie,
                            file,
                            bambu,
                            enfant.nom.clone(),
                            libelle,
                            nom.clone(),
                            Some(enfant.filiere),
                            schemas.clone(),
                            zone.clone(),
                        )
                    })
                    .collect();
                let affichages: Vec<Affichage> =
                    sous_pieces.iter().map(|s| s.affichage.clone()).collect();
                let vu = affichage::lot(&affichages);
                let lancement = sous_pieces.iter().find_map(|s| s.lancement.clone());
                let presents: Vec<String> = sous_pieces
                    .iter()
                    .filter_map(|s| s.export.clone())
                    .collect();
                let total = sous_pieces.len();
                let exports = if presents.len() == total && total > 0 {
                    presents.clone()
                } else {
                    Vec::new()
                };
                let raison_bambu =
                    affichage::raison_bambu(bambu, GenreEntree::Lot, presents.len(), total);
                pieces.push(PieceAffichee {
                    libelle: nom.clone(),
                    cle_terminal: nom.clone(),
                    nom,
                    genre: GenreEntree::Lot,
                    filiere: None,
                    disparue: false,
                    affichage: vu,
                    lancement,
                    cotes: None,
                    export: None,
                    exports,
                    raison_bambu,
                    pieces: sous_pieces,
                    schemas,
                    terminal: zone,
                });
            }
        }
    }
    for (nom, vie) in &terminaux.vies {
        if vie.vivante() && !trouve.est_racine(nom) {
            let zone = affichage::terminal(Some(vie), terminaux.indisponible.as_ref(), true);
            let racine_active = file.demande(nom).is_some()
                || file.erreur(nom).is_some()
                || matches!(
                    etat::lire_avec_verrou(racine, &sortie, nom),
                    (etat::EtatLu::Lu { etat, .. }, etat::Verrou::Tenu)
                        if etat.etat == etat::NomEtat::EnCours
                );
            let sous_ids = if racine_active {
                Vec::new()
            } else {
                sous_pieces_disparues(
                    &sortie,
                    nom,
                    file.demandes.keys().chain(file.erreurs.keys()),
                )
            };
            if sous_ids.is_empty() {
                pieces.push(photographier_piece(
                    racine,
                    &sortie,
                    file,
                    bambu,
                    nom.clone(),
                    nom.clone(),
                    nom.clone(),
                    None,
                    Vec::new(),
                    zone,
                ));
            } else {
                let sous_pieces: Vec<PieceAffichee> = sous_ids
                    .into_iter()
                    .map(|sous_nom| {
                        let libelle = IdPiece::analyser(&sous_nom)
                            .map(|id| id.feuille().to_owned())
                            .unwrap_or_else(|| sous_nom.clone());
                        photographier_piece(
                            racine,
                            &sortie,
                            file,
                            bambu,
                            sous_nom,
                            libelle,
                            nom.clone(),
                            None,
                            Vec::new(),
                            zone.clone(),
                        )
                    })
                    .collect();
                let affichages: Vec<Affichage> =
                    sous_pieces.iter().map(|s| s.affichage.clone()).collect();
                let vu = affichage::lot(&affichages).disparue();
                let lancement = sous_pieces.iter().find_map(|s| s.lancement.clone());
                let raison_bambu =
                    affichage::raison_bambu(bambu, GenreEntree::Lot, 0, sous_pieces.len());
                pieces.push(PieceAffichee {
                    libelle: nom.clone(),
                    cle_terminal: nom.clone(),
                    nom: nom.clone(),
                    genre: GenreEntree::Lot,
                    filiere: None,
                    disparue: true,
                    affichage: vu,
                    lancement,
                    cotes: None,
                    export: None,
                    exports: Vec::new(),
                    raison_bambu,
                    pieces: sous_pieces,
                    schemas: Vec::new(),
                    terminal: zone,
                });
            }
        }
    }
    Atelier {
        revision: 0,
        sortie: sortie.to_string_lossy().into_owned(),
        pieces_dir: pieces_dir.to_string_lossy().into_owned(),
        pieces,
        ecartes: trouve.ecartes,
        bambu,
    }
}

/// Le dernier `Atelier` envoyé à l'écran, les dossiers `schemas/` ouverts au protocole asset,
/// et Bambu Studio tel que trouvé au démarrage.
pub struct Ecran {
    racine: PathBuf,
    atelier: Atelier,
    schemas_autorises: BTreeSet<PathBuf>,
    bambu: Option<Lanceur>,
}

/// Ouvre au protocole asset chaque dossier réel `pieces/<racine>/schemas/` non encore autorisé.
fn autoriser_schemas<R: Runtime>(
    app: &AppHandle<R>,
    racine: &Path,
    atelier: &Atelier,
    autorises: &mut BTreeSet<PathBuf>,
) {
    let portee = app.asset_protocol_scope();
    for piece in &atelier.pieces {
        if piece.disparue || piece.schemas.is_empty() {
            continue;
        }
        let Some(dossier) = inventaire::dossier_schemas(racine, &piece.cle_terminal) else {
            continue;
        };
        if autorises.contains(&dossier) {
            continue;
        }
        match portee.allow_directory(&dossier, false) {
            Ok(()) => {
                autorises.insert(dossier);
            }
            Err(erreur) => {
                eprintln!(
                    "ide : protocole asset refusé sur {} : {erreur}",
                    dossier.display()
                );
            }
        }
    }
}

/// Ce que l'appli lance, où elle note ses runs et où elle garde les préférences de l'écran ; les
/// tests y mettent un faux `generer` et un dossier jetable.
pub struct Reglage {
    pub commande: Commande,
    pub journal: Option<Journal>,
    pub preferences: Option<PathBuf>,
    /// Cherche Bambu Studio ; appelée hors du fil principal, la fenêtre ne l'attend pas.
    pub chercher_bambu: Box<dyn FnOnce() -> Option<Lanceur> + Send>,
    /// Shell de l'utilisateur : interrogé pour son `PATH`, lancé dans les terminaux.
    pub shell: PathBuf,
    /// Registre des conversations `agy` par pièce, dans le dossier de configuration ; `None` sans.
    pub sessions: Option<PathBuf>,
    /// Fichier du verrou des terminaux, dans le dossier de configuration ; `None` sans ce dossier.
    pub verrou: Option<PathBuf>,
    /// Sort de l'appli, une fois ses terminaux et ses runs arrêtés.
    pub quitter: Box<dyn Fn() + Send + Sync>,
}

/// Fermetures de la fenêtre : numéro de la dernière demandée et de la dernière dont l'écran a
/// accusé le bandeau.
pub struct Fermeture {
    demandee: AtomicU64,
    accusee: AtomicU64,
    quitter: Box<dyn Fn() + Send + Sync>,
}

/// Ce que l'écran reçoit pour montrer le bandeau : le numéro à renvoyer en accusé et le texte.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct DemandeDeFermeture {
    pub demande: u64,
    pub message: String,
}

/// Texte du bandeau de fermeture quand `vivants` terminaux tournent.
fn message_de_fermeture(vivants: usize) -> String {
    match vivants {
        0 => "Quitter l'atelier ?".to_owned(),
        1 => "Quitter l'atelier ? 1 terminal tourne : il s'arrête.".to_owned(),
        n => format!("Quitter l'atelier ? {n} terminaux tournent : ils s'arrêtent."),
    }
}

/// Fenêtre fermée par l'utilisateur, fermeture retenue : l'écran montre le bandeau ; sans son
/// accusé sous `ACCUSE`, l'appli sort comme sur un signal.
pub fn retenir_la_fermeture<R: Runtime>(app: &AppHandle<R>) {
    let demande = app
        .state::<Fermeture>()
        .demandee
        .fetch_add(1, Ordering::SeqCst)
        + 1;
    let vivants = verrouiller(&app.state::<Mutex<Terminaux>>())
        .etat()
        .vies
        .values()
        .filter(|vie| vie.vivante())
        .count();
    let message = message_de_fermeture(vivants);
    if let Err(erreur) = app.emit(EVENEMENT_FERMETURE, DemandeDeFermeture { demande, message }) {
        eprintln!("ide : événement {EVENEMENT_FERMETURE} non envoyé : {erreur}");
    }
    let pour_attendre = app.clone();
    let lance = std::thread::Builder::new()
        .name("fermeture".to_owned())
        .spawn(move || {
            std::thread::sleep(ACCUSE);
            let accusee = pour_attendre
                .state::<Fermeture>()
                .accusee
                .load(Ordering::SeqCst);
            if accusee < demande {
                eprintln!("ide : bandeau de fermeture sans accusé de l'écran, fermeture");
                sortir(&pour_attendre);
            }
        });
    if let Err(erreur) = lance {
        eprintln!("ide : fermeture sans bandeau : {erreur}");
        sortir(app);
    }
}

/// L'écran montre le bandeau de la demande `demande` : la fenêtre attend sa réponse.
#[tauri::command]
pub fn fermeture_montree(fermeture: State<'_, Fermeture>, demande: u64) {
    fermeture.accusee.fetch_max(demande, Ordering::SeqCst);
}

/// Quitter, depuis le bandeau : terminaux et runs arrêtés, puis l'appli sort.
#[tauri::command]
pub async fn quitter<R: Runtime>(app: AppHandle<R>) {
    let _ = tauri::async_runtime::spawn_blocking(move || sortir(&app)).await;
}

fn sortir<R: Runtime>(app: &AppHandle<R>) {
    fermer(app);
    (app.state::<Fermeture>().quitter)();
}

/// Le shell de l'utilisateur, son `PATH` capté au démarrage (recapté s'il a échoué), et le
/// registre des sessions `agy` ; le verrou sur `path` fait attendre la capture en cours.
pub struct ShellDeLUtilisateur {
    programme: PathBuf,
    path: Mutex<Option<OsString>>,
    sessions: Option<PathBuf>,
}

impl ShellDeLUtilisateur {
    fn path(&self) -> Option<OsString> {
        let mut path = verrouiller(&self.path);
        if path.is_none() {
            *path = terminal::capter_path(&self.programme, terminal::DELAI_DU_SHELL);
        }
        path.clone()
    }
}

/// `preferences.json` dans le dossier de configuration de l'appli, `None` sans ce dossier ; le
/// verrou sérialise les écritures.
pub struct FichierDePreferences(Mutex<Option<PathBuf>>);

/// Le fil des runs : son réveil et le journal où il note chaque run terminé.
pub struct Pilote {
    reveil: Sender<()>,
    journal: Option<Journal>,
}

impl Pilote {
    fn reveiller(&self) {
        let _ = self.reveil.send(());
    }

    fn noter(&self, fins: &[Fin]) {
        for fin in fins {
            if let Issue::Lancement(erreur) = &fin.issue {
                eprintln!("ide : {} : {erreur}", fin.nom);
            }
            if let Some(journal) = &self.journal {
                journal.ecrire(fin);
            }
        }
    }
}

/// Refus d'une commande de l'écran, rendu à l'écran sous forme de texte.
#[derive(Debug, PartialEq)]
pub enum ErreurDeCommande {
    NomInvalide(String),
    PieceInconnue(String),
    Arret(RefusDArret),
    Cote(RefusDeCote),
    Preferences(String),
    Bambu(RefusBambu),
    TerminalFerme,
    Terminal(String),
    Indisponible(Indisponible),
    Creation(String),
}

impl fmt::Display for ErreurDeCommande {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErreurDeCommande::NomInvalide(nom) => {
                let apercu: String = nom.chars().take(inventaire::NOM_MAX).collect();
                write!(f, "nom de pièce invalide : {apercu:?}")
            }
            ErreurDeCommande::PieceInconnue(nom) => write!(f, "pièce inconnue : {nom}"),
            ErreurDeCommande::Arret(refus) => write!(f, "rien à arrêter : {refus}"),
            ErreurDeCommande::Cote(refus) => write!(f, "{refus}"),
            ErreurDeCommande::Preferences(raison) => {
                write!(f, "préférences non enregistrées : {raison}")
            }
            ErreurDeCommande::Bambu(refus) => write!(f, "{refus}"),
            ErreurDeCommande::TerminalFerme => f.write_str("terminal fermé"),
            ErreurDeCommande::Terminal(raison) => write!(f, "terminal : {raison}"),
            ErreurDeCommande::Indisponible(raison) => write!(f, "{raison}"),
            ErreurDeCommande::Creation(raison) => write!(f, "{raison}"),
        }
    }
}

impl Serialize for ErreurDeCommande {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Valide un identifiant générable (pièce seule, sous-pièce ou lot) et rend les cibles à lancer.
fn cibles_generables(racine: &Path, nom: &str) -> Result<Vec<String>, ErreurDeCommande> {
    if !id_valide(nom) {
        return Err(ErreurDeCommande::NomInvalide(nom.to_owned()));
    }
    let trouve = inventaire(racine);
    trouve
        .cibles_generables(nom)
        .ok_or_else(|| ErreurDeCommande::PieceInconnue(nom.to_owned()))
}

/// Valide une pièce seule ou sous-pièce (`ecrire_cote`).
fn verifier_piece_ou_sous_piece(racine: &Path, nom: &str) -> Result<(), ErreurDeCommande> {
    if !id_valide(nom) {
        return Err(ErreurDeCommande::NomInvalide(nom.to_owned()));
    }
    if !inventaire(racine).est_piece_ou_sous_piece(nom) {
        return Err(ErreurDeCommande::PieceInconnue(nom.to_owned()));
    }
    Ok(())
}

/// Valide une clé racine présente dans l'inventaire (`terminal_ouvrir` : ébauche, pièce, lot ou
/// hybride).
fn verifier_racine(racine: &Path, nom: &str) -> Result<(), ErreurDeCommande> {
    if !nom_valide(nom) {
        return Err(ErreurDeCommande::NomInvalide(nom.to_owned()));
    }
    if !inventaire(racine).est_racine(nom) {
        return Err(ErreurDeCommande::PieceInconnue(nom.to_owned()));
    }
    Ok(())
}

/// L'atelier tel qu'affiché : l'écran l'appelle à son chargement, puis suit l'événement.
#[tauri::command]
pub fn atelier(ecran: State<'_, Mutex<Ecran>>) -> Atelier {
    verrouiller(&ecran).atelier.clone()
}

/// Crée une nouvelle ébauche `pieces/<nom>/NOTES.md` et renvoie l'atelier rafraîchi.
#[tauri::command]
pub fn creer_piece<R: Runtime>(
    app: AppHandle<R>,
    runs: State<'_, Mutex<Runs>>,
    terminaux: State<'_, Mutex<Terminaux>>,
    nom: String,
) -> Result<Atelier, ErreurDeCommande> {
    if !nom_valide(&nom) && nom.len() <= inventaire::NOM_MAX {
        return Err(ErreurDeCommande::NomInvalide(nom));
    }
    let mut runs = verrouiller(&runs);
    // Ordre des verrous : `Runs`, puis `Terminaux`.
    {
        let terminaux = verrouiller(&terminaux);
        if terminaux.occupe(&nom) {
            return Err(ErreurDeCommande::Creation(
                "un terminal porte encore ce nom".to_owned(),
            ));
        }
    }
    let racine = runs.racine().to_path_buf();
    inventaire::creer_piece(&racine, &nom)
        .map_err(|erreur| ErreurDeCommande::Creation(erreur.to_string()))?;
    runs.noter_creation(&nom);
    drop(runs);
    Ok(rafraichir(&app))
}

/// Générer : un run de la pièce, de la sous-pièce ou de toutes les sous-pièces d'un lot.
#[tauri::command]
pub fn generer(
    runs: State<'_, Mutex<Runs>>,
    pilote: State<'_, Pilote>,
    nom: String,
) -> Result<(), ErreurDeCommande> {
    let mut runs = verrouiller(&runs);
    let cibles = cibles_generables(runs.racine(), &nom)?;
    runs.demander_plusieurs(&cibles, Declencheur::Bouton, Instant::now());
    drop(runs);
    pilote.reveiller();
    Ok(())
}

/// Arrêter : le run de la pièce, de la sous-pièce ou de toutes les sous-pièces d'un lot.
/// Le groupe du chef d'un terminal vivant n'est jamais signalé.
#[tauri::command]
pub fn arreter(
    runs: State<'_, Mutex<Runs>>,
    pilote: State<'_, Pilote>,
    terminaux: State<'_, Mutex<Terminaux>>,
    nom: String,
) -> Result<(), ErreurDeCommande> {
    let mut runs = verrouiller(&runs);
    // Ordre des verrous : `Runs`, puis `Terminaux`.
    let terminaux = verrouiller(&terminaux);
    let cibles = match cibles_generables(runs.racine(), &nom) {
        Ok(cibles) => cibles,
        Err(_) => match IdPiece::analyser(&nom) {
            Some(id) if vivant(&terminaux, id.racine()).is_ok() => {
                if id.est_sous_piece() {
                    vec![nom.clone()]
                } else {
                    let mut cibles = BTreeSet::new();
                    cibles.insert(nom.clone());
                    let actives = runs.cibles_de_racine(&nom);
                    let sortie = runs.racine().join("out");
                    cibles.extend(sous_pieces_disparues(&sortie, &nom, actives.iter()));
                    cibles.into_iter().collect()
                }
            }
            Some(_) => return Err(ErreurDeCommande::PieceInconnue(nom)),
            None => return Err(ErreurDeCommande::NomInvalide(nom)),
        },
    };
    let interdits = terminaux.groupes();
    drop(terminaux);
    runs.arreter_plusieurs(&cibles, Instant::now(), &interdits)
        .map_err(ErreurDeCommande::Arret)?;
    drop(runs);
    pilote.reveiller();
    Ok(())
}

/// Écrit une cote littérale dans la source d'une pièce ou sous-pièce, si le fichier est encore
/// celui dont l'écran a reçu l'empreinte.
#[tauri::command]
pub fn ecrire_cote(
    runs: State<'_, Mutex<Runs>>,
    nom: String,
    constante: String,
    ligne: usize,
    empreinte: String,
    saisie: String,
) -> Result<Retour, ErreurDeCommande> {
    let racine = verrouiller(&runs).racine().to_path_buf();
    verifier_piece_ou_sous_piece(&racine, &nom)?;
    let demande = Demande {
        constante,
        ligne,
        empreinte,
        saisie,
    };
    cotes::ecrire(&racine, &nom, &demande).map_err(ErreurDeCommande::Cote)
}

/// Les préférences à l'ouverture : `lots_deplies` assaini, dernière sélection ou entrée saine la
/// plus récemment modifiée ; fichier absent ou illisible, les défauts.
#[tauri::command]
pub fn preferences(
    runs: State<'_, Mutex<Runs>>,
    fichier: State<'_, FichierDePreferences>,
) -> Preferences {
    let racine = verrouiller(&runs).racine().to_path_buf();
    let lues = verrouiller(&fichier.0)
        .as_deref()
        .map(preferences::lire)
        .unwrap_or_default();
    preferences::a_ouvrir(lues, &racine, &inventaire(&racine))
}

/// Note les préférences : valide `derniere_piece` sur l'inventaire, refuse une syntaxe invalide
/// dans `lots_deplies` et filtre silencieusement les lots absents.
#[tauri::command]
pub fn noter_preferences(
    runs: State<'_, Mutex<Runs>>,
    fichier: State<'_, FichierDePreferences>,
    mut preferences: Preferences,
) -> Result<(), ErreurDeCommande> {
    let racine = verrouiller(&runs).racine().to_path_buf();
    let trouve = inventaire(&racine);
    if let Some(nom) = &preferences.derniere_piece {
        if !id_valide(nom) {
            return Err(ErreurDeCommande::NomInvalide(nom.clone()));
        }
        if !trouve.est_cible_selection(nom) {
            return Err(ErreurDeCommande::PieceInconnue(nom.clone()));
        }
    }
    for lot in &preferences.lots_deplies {
        if !nom_valide(lot) {
            return Err(ErreurDeCommande::NomInvalide(lot.clone()));
        }
    }
    preferences.lots_deplies = preferences::filtrer_lots(&preferences.lots_deplies, &trouve);
    let fichier = verrouiller(&fichier.0);
    let chemin = fichier.as_deref().ok_or_else(|| {
        ErreurDeCommande::Preferences("dossier de configuration introuvable".to_owned())
    })?;
    preferences::ecrire(chemin, &preferences)
        .map_err(|e| ErreurDeCommande::Preferences(e.to_string()))
}

/// Ouvre les exports validés d'une pièce, sous-pièce ou lot dans Bambu Studio.
#[tauri::command]
pub fn ouvrir_bambu(ecran: State<'_, Mutex<Ecran>>, nom: String) -> Result<(), ErreurDeCommande> {
    if !id_valide(&nom) {
        return Err(ErreurDeCommande::NomInvalide(nom));
    }
    let (racine, lanceur, paires) = {
        let ecran = verrouiller(&ecran);
        let paires = exports_a_ouvrir(&ecran.atelier, &nom);
        (ecran.racine.clone(), ecran.bambu.clone(), paires)
    };
    let _ = cibles_generables(&racine, &nom)?;
    let lanceur = lanceur.ok_or(ErreurDeCommande::Bambu(RefusBambu::Introuvable))?;
    if paires.is_empty() {
        return Err(ErreurDeCommande::Bambu(RefusBambu::PasDExport));
    }
    let sortie = racine.join("out");
    let fichiers: Vec<PathBuf> = paires
        .iter()
        .map(|(id, relatif)| bambu::valider(&sortie, id, relatif))
        .collect::<Result<_, _>>()
        .map_err(ErreurDeCommande::Bambu)?;
    bambu::lancer(&lanceur, &fichiers).map_err(ErreurDeCommande::Bambu)
}

/// Paires `(id_piece, chemin_relatif)` à valider pour Bambu Studio ; vide si incomplet.
fn exports_a_ouvrir(atelier: &Atelier, nom: &str) -> Vec<(String, String)> {
    for entree in &atelier.pieces {
        if entree.nom == nom {
            return match entree.genre {
                GenreEntree::Lot => {
                    if entree.exports.is_empty() {
                        Vec::new()
                    } else {
                        entree
                            .pieces
                            .iter()
                            .filter_map(|s| s.export.as_ref().map(|e| (s.nom.clone(), e.clone())))
                            .collect()
                    }
                }
                GenreEntree::Piece => entree
                    .export
                    .as_ref()
                    .map(|e| vec![(entree.nom.clone(), e.clone())])
                    .unwrap_or_default(),
                GenreEntree::Ebauche | GenreEntree::Hybride => Vec::new(),
            };
        }
        if let Some(sous) = entree.pieces.iter().find(|s| s.nom == nom) {
            return sous
                .export
                .as_ref()
                .map(|e| vec![(sous.nom.clone(), e.clone())])
                .unwrap_or_default();
        }
    }
    Vec::new()
}

/// Étape du démarrage de l'écran, tracée sur stderr après « page chargée ».
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EtapeEcran {
    /// L'écran écoute `affichage` : l'atelier lui est poussé tout de suite.
    Ecoute,
    /// Le premier `affichage` est arrivé à l'écran.
    Recu,
}

/// Trace le démarrage de l'écran ; à l'écoute, lui pousse l'atelier par l'événement, pour que sa
/// livraison se voie à chaque ouverture.
#[tauri::command]
pub fn tracer_ecran<R: Runtime>(
    app: AppHandle<R>,
    ecran: State<'_, Mutex<Ecran>>,
    etape: EtapeEcran,
) {
    match etape {
        EtapeEcran::Ecoute => {
            eprintln!("ide : écran à l'écoute de « {EVENEMENT} »");
            // Verrou tenu jusqu'à l'envoi, comme dans `rafraichir` : pas d'atelier ancien après
            // un plus récent.
            let ecran = verrouiller(&ecran);
            if let Err(erreur) = app.emit(EVENEMENT, ecran.atelier.clone()) {
                eprintln!("ide : événement {EVENEMENT} non envoyé : {erreur}");
            }
        }
        EtapeEcran::Recu => eprintln!("ide : premier « {EVENEMENT} » reçu par l'écran"),
    }
}

/// Le terminal vivant de `nom`, validé par la règle de nom ; une pièce disparue garde le sien.
fn vivant<'a>(terminaux: &'a Terminaux, nom: &str) -> Result<&'a Terminal, ErreurDeCommande> {
    if !nom_valide(nom) {
        return Err(ErreurDeCommande::NomInvalide(nom.to_owned()));
    }
    terminaux.vivant(nom).ok_or(ErreurDeCommande::TerminalFerme)
}

fn refus_du_terminal(erreur: std::io::Error) -> ErreurDeCommande {
    match erreur.kind() {
        std::io::ErrorKind::BrokenPipe => ErreurDeCommande::TerminalFerme,
        _ => ErreurDeCommande::Terminal(erreur.to_string()),
    }
}

/// Ouvre le terminal de la pièce de l'inventaire à la taille de sa zone, ou rattache à ce `canal`
/// celui qui vit. Rust choisit le programme : `agy`, puis le shell. `rattacher` : ne lance
/// rien ; sans terminal vivant, le canal reçoit le lot vide de fin.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn terminal_ouvrir<R: Runtime>(
    app: AppHandle<R>,
    ecran: State<'_, Mutex<Ecran>>,
    terminaux: State<'_, Mutex<Terminaux>>,
    nom: String,
    canal: Channel,
    colonnes: u16,
    lignes: u16,
    rattacher: bool,
    nouvelle: Option<bool>,
) -> Result<(), ErreurDeCommande> {
    let sortie = move || -> terminal::Sortie {
        let canal = canal.clone();
        Box::new(move |octets| {
            let _ = canal.send(InvokeResponseBody::Raw(octets));
        })
    };
    let taille = (colonnes, lignes);
    if !nom_valide(&nom) {
        return Err(ErreurDeCommande::NomInvalide(nom));
    }
    if colonnes == 0 || lignes == 0 {
        return Err(ErreurDeCommande::Terminal("taille nulle".to_owned()));
    }
    {
        let terminaux = verrouiller(&terminaux);
        if let Some(raison) = terminaux.indisponible() {
            return Err(ErreurDeCommande::Indisponible(raison.clone()));
        }
        if terminaux.fermes() {
            return Err(ErreurDeCommande::TerminalFerme);
        }
        if let Some(vivant) = terminaux.vivant(&nom) {
            return vivant
                .rattacher(sortie(), taille)
                .map_err(refus_du_terminal);
        }
        if rattacher {
            sortie()(Vec::new());
            return Ok(());
        }
    }
    let racine = verrouiller(&ecran).racine.clone();
    verifier_racine(&racine, &nom)?;
    verrouiller(&terminaux).ouvrir(&nom);
    rafraichir(&app);
    let nouvelle = nouvelle.unwrap_or(false);
    let pour_lancer = (app.clone(), nom.clone());
    let lances = tauri::async_runtime::spawn_blocking(move || {
        let (app, nom) = pour_lancer;
        programmes(&racine, &nom, &app.state::<ShellDeLUtilisateur>(), nouvelle)
    })
    .await
    .map_err(std::io::Error::other);
    let resultat = {
        let mut terminaux = verrouiller(&terminaux);
        let ouvert = match terminaux.vivant(&nom) {
            _ if terminaux.fermes() => Err(terminal::ferme()),
            Some(vivant) => vivant.rattacher(sortie(), taille).map(|()| None),
            None => lances
                .and_then(|lances| Terminal::ouvrir(lances, taille, sortie(), changement(&app)))
                .map(Some),
        };
        match ouvert {
            Ok(ouvert) => {
                terminaux.ouvert(&nom, ouvert);
                Ok(())
            }
            Err(erreur) => {
                terminaux.ouvert(&nom, None);
                Err(refus_du_terminal(erreur))
            }
        }
    };
    // Ordre des verrous : `Terminaux` relâché avant `rafraichir`.
    rafraichir(&app);
    resultat
}

/// Relit l'atelier à chaque changement de vie d'un terminal.
fn changement<R: Runtime>(app: &AppHandle<R>) -> terminal::Changement {
    let app = app.clone();
    Box::new(move || {
        let _ = rafraichir(&app);
    })
}

/// Programmes du terminal de la pièce : `agy` puis le shell, ou le shell seul ; attend le
/// `PATH` du shell, jusqu'à 5 s.
fn programmes(racine: &Path, nom: &str, shell: &ShellDeLUtilisateur, nouvelle: bool) -> Programmes {
    let path = shell.path();
    let sessions = shell.sessions.as_deref();
    let environnement =
        terminal::environnement(std::env::vars_os(), path.as_deref(), nom, sessions);
    let lancement = |programme, arguments| Lancement {
        programme,
        arguments,
        dossier: racine.to_path_buf(),
        environnement: environnement.clone(),
    };
    let nom_du_shell = terminal::nom_de(&shell.programme);
    let agy = match &path {
        None => Err(Raison::PathNonLu {
            shell: nom_du_shell,
        }),
        Some(path) => ide::trouver(Some(path), "agy").ok_or(Raison::AgyIntrouvable {
            shell: nom_du_shell,
        }),
    };
    let session = sessions.and_then(|fichier| terminal::session_de(fichier, nom));
    Programmes {
        agy: agy.map(|agy| lancement(agy, terminal::arguments_d_agy(session.as_deref(), nouvelle))),
        shell: lancement(shell.programme.clone(), vec!["-i".into()]),
    }
}

/// Frappes de l'écran vers le terminal de la pièce, écrites par son fil écrivain hors du verrou
/// des terminaux.
#[tauri::command]
pub async fn terminal_ecrire(
    terminaux: State<'_, Mutex<Terminaux>>,
    nom: String,
    texte: String,
) -> Result<(), ErreurDeCommande> {
    let ecrivain = vivant(&verrouiller(&terminaux), &nom)?.ecrivain();
    tauri::async_runtime::spawn_blocking(move || ecrivain.ecrire(texte.into_bytes()))
        .await
        .map_err(|erreur| ErreurDeCommande::Terminal(erreur.to_string()))?
        .map_err(refus_du_terminal)
}

/// Taille de la zone du terminal, en cellules, propagée au programme.
#[tauri::command]
pub async fn terminal_taille(
    terminaux: State<'_, Mutex<Terminaux>>,
    nom: String,
    colonnes: u16,
    lignes: u16,
) -> Result<(), ErreurDeCommande> {
    vivant(&verrouiller(&terminaux), &nom)?
        .taille(colonnes, lignes)
        .map_err(refus_du_terminal)
}

/// Ferme le terminal de la pièce : SIGHUP, SIGTERM puis SIGKILL à son groupe, sans attendre.
#[tauri::command]
pub async fn terminal_fermer(
    terminaux: State<'_, Mutex<Terminaux>>,
    nom: String,
) -> Result<(), ErreurDeCommande> {
    vivant(&verrouiller(&terminaux), &nom)?.fermer();
    Ok(())
}

/// L'écran a affiché `octets` de la sortie du terminal : sa lecture reprend sous le seuil.
#[tauri::command]
pub async fn terminal_lu(
    terminaux: State<'_, Mutex<Terminaux>>,
    nom: String,
    octets: usize,
) -> Result<(), ErreurDeCommande> {
    vivant(&verrouiller(&terminaux), &nom)?.acquitter(octets);
    Ok(())
}

/// Ouvre `out/` au protocole asset, lance la surveillance, prend l'instantané des sources
/// (l'ouverture ne relance rien), puis pose l'écran, sans perdre un changement de la première
/// lecture.
pub fn preparer<R: Runtime>(
    app: &AppHandle<R>,
    racine: &Path,
    reglage: Reglage,
) -> tauri::Result<()> {
    app.asset_protocol_scope()
        .allow_directory(racine.join("out"), true)?;
    let surveillance = Surveillance::demarrer(racine);
    let runs = Runs::new(racine, reglage.commande);
    let terminaux = Terminaux::new(reglage.verrou.as_deref().map_or_else(
        || {
            Err(Indisponible::VerrouImpossible(
                "dossier de configuration introuvable".to_owned(),
            ))
        },
        terminal::prendre_l_instance,
    ));
    let atelier = photographier(racine, &runs.file(), false, &terminaux.etat());
    let mut schemas_autorises = BTreeSet::new();
    autoriser_schemas(app, racine, &atelier, &mut schemas_autorises);
    app.manage(Mutex::new(runs));
    app.manage(Mutex::new(Ecran {
        racine: racine.to_path_buf(),
        atelier,
        schemas_autorises,
        bambu: None,
    }));
    let (reveil, reception) = mpsc::channel();
    app.manage(Pilote {
        reveil,
        journal: reglage.journal,
    });
    app.manage(FichierDePreferences(Mutex::new(reglage.preferences)));
    app.manage(Mutex::new(terminaux));
    app.manage(Fermeture {
        demandee: AtomicU64::new(0),
        accusee: AtomicU64::new(0),
        quitter: reglage.quitter,
    });
    app.manage(ShellDeLUtilisateur {
        programme: reglage.shell,
        path: Mutex::new(None),
        sessions: reglage.sessions,
    });
    let pour_capter = app.clone();
    std::thread::Builder::new()
        .name("path-du-shell".to_owned())
        .spawn(move || {
            pour_capter.state::<ShellDeLUtilisateur>().path();
        })?;
    let veille = surveillance
        .inspect_err(|erreur| {
            eprintln!("ide : surveillance impossible, relecture toutes les 2 s : {erreur}")
        })
        .ok();
    let pour_veiller = app.clone();
    std::thread::Builder::new()
        .name("surveillance".to_owned())
        .spawn(move || veiller(&pour_veiller, veille))?;
    let pour_piloter = app.clone();
    std::thread::Builder::new()
        .name("runs".to_owned())
        .spawn(move || piloter(&pour_piloter, &reception))?;
    let pour_bambu = app.clone();
    let chercher = reglage.chercher_bambu;
    std::thread::Builder::new()
        .name("bambu".to_owned())
        .spawn(move || {
            let trouve = chercher();
            verrouiller(&pour_bambu.state::<Mutex<Ecran>>()).bambu = trouve;
            rafraichir(&pour_bambu);
        })?;
    Ok(())
}

/// À la fermeture de l'appli : ses terminaux et ses runs s'arrêtent, chaque run noté au journal ;
/// rend la main une fois les terminaux finis, 3 s au plus.
pub fn fermer<R: Runtime>(app: &AppHandle<R>) {
    let terminaux = app.try_state::<Mutex<Terminaux>>();
    if let Some(terminaux) = &terminaux {
        verrouiller(terminaux).fermer();
    }
    if let (Some(runs), Some(pilote)) = (app.try_state::<Mutex<Runs>>(), app.try_state::<Pilote>())
    {
        let fins = verrouiller(&runs).fermer();
        pilote.noter(&fins);
    }
    if let Some(terminaux) = &terminaux {
        let fin = Instant::now() + FIN_DES_TERMINAUX;
        while !verrouiller(terminaux).tous_finis() && Instant::now() < fin {
            std::thread::sleep(PAS_DE_LA_FIN);
        }
    }
}

/// Fait avancer les runs à chaque réveil et à chaque échéance ; note les runs terminés et relit
/// l'atelier quand la file a changé.
fn piloter<R: Runtime>(app: &AppHandle<R>, reception: &Receiver<()>) {
    let pilote = app.state::<Pilote>();
    let runs = app.state::<Mutex<Runs>>();
    let mut publiee = FileDesRuns::default();
    loop {
        let (fins, file, attente) = {
            let mut runs = verrouiller(&runs);
            let maintenant = Instant::now();
            let fins = runs.avancer(maintenant);
            (fins, runs.file(), runs.prochain_tour(maintenant))
        };
        pilote.noter(&fins);
        if file != publiee || !fins.is_empty() {
            rafraichir(app);
            publiee = file;
        }
        let deconnecte = match attente {
            Some(delai) => matches!(
                reception.recv_timeout(delai),
                Err(RecvTimeoutError::Disconnected)
            ),
            None => reception.recv().is_err(),
        };
        if deconnecte {
            return;
        }
    }
}

/// Vrai sans surveillance complète : l'atelier et les sources se relisent toutes les 2 s.
fn en_repli(veille: Option<&Surveillance>) -> bool {
    veille.is_none_or(|surveillance| !surveillance.complete())
}

/// Relit l'atelier à chaque lot d'événements, toutes les 2 s si un run est en vue ou en repli ;
/// une source changée demande ses runs.
fn veiller<R: Runtime>(
    app: &AppHandle<R>,
    mut veille: Option<(Surveillance, Receiver<BTreeSet<Cible>>)>,
) {
    let mut repli_trace = veille.is_none();
    loop {
        let en_vue = verrouiller(&app.state::<Mutex<Ecran>>())
            .atelier
            .run_en_vue();
        let repli = en_repli(veille.as_ref().map(|(surveillance, _)| surveillance));
        if repli && !repli_trace {
            eprintln!("ide : surveillance incomplète, relecture toutes les 2 s");
        }
        repli_trace = repli;
        let cibles = match &veille {
            None => {
                std::thread::sleep(RELECTURE);
                BTreeSet::new()
            }
            Some((_, reception)) if en_vue || repli => match reception.recv_timeout(RELECTURE) {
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
        let etats: Vec<&str> = cibles
            .iter()
            .filter_map(|cible| match cible {
                Cible::Etat(nom) => Some(nom.as_str()),
                _ => None,
            })
            .collect();
        if !etats.is_empty() {
            let runs = app.state::<Mutex<Runs>>();
            let mut runs = verrouiller(&runs);
            for nom in etats {
                runs.relire_l_etat(nom);
            }
        }
        let sources = repli || cibles.contains(&Cible::Sources) || cibles.contains(&Cible::Tout);
        if sources
            && !verrouiller(&app.state::<Mutex<Runs>>())
                .sources_changees(Instant::now())
                .is_empty()
        {
            app.state::<Pilote>().reveiller();
        }
        rafraichir(app);
    }
}

/// Relit l'atelier et pousse l'événement s'il a changé, sous le verrou `Ecran` de la lecture de
/// la file à l'envoi : aucun atelier ancien ne suit un plus récent.
pub fn rafraichir<R: Runtime>(app: &AppHandle<R>) -> Atelier {
    let etat = app.state::<Mutex<Ecran>>();
    let mut ecran = verrouiller(&etat);
    // Ordre des verrous : `Ecran`, puis `Runs`, puis `Terminaux`.
    let file = verrouiller(&app.state::<Mutex<Runs>>()).file();
    let terminaux = verrouiller(&app.state::<Mutex<Terminaux>>()).etat();
    let mut nouveau = photographier(&ecran.racine, &file, ecran.bambu.is_some(), &terminaux);
    let racine = ecran.racine.clone();
    autoriser_schemas(app, &racine, &nouveau, &mut ecran.schemas_autorises);
    nouveau.revision = ecran.atelier.revision;
    if nouveau == ecran.atelier {
        return ecran.atelier.clone();
    }
    nouveau.revision += 1;
    ecran.atelier = nouveau.clone();
    if let Err(erreur) = app.emit(EVENEMENT, nouveau.clone()) {
        eprintln!("ide : événement {EVENEMENT} non envoyé : {erreur}");
    }
    nouveau
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide::cotes::Ecriture;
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

    /// Écrit un script exécutable par temporaire et renommage : évite ETXTBSY si déjà exécuté.
    fn script(chemin: &Path, corps: &str) {
        use std::os::unix::fs::PermissionsExt;
        static COMPTEUR: AtomicU64 = AtomicU64::new(0);
        let dossier = chemin.parent().unwrap();
        fs::create_dir_all(dossier).unwrap();
        let nom = chemin.file_name().unwrap().to_string_lossy();
        let rang = COMPTEUR.fetch_add(1, Ordering::Relaxed);
        let temporaire = dossier.join(format!(".{nom}.{}.{rang}.tmp", std::process::id()));
        fs::write(&temporaire, format!("#!/bin/sh\n{corps}\n")).unwrap();
        fs::set_permissions(&temporaire, fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(&temporaire, chemin).unwrap();
    }

    /// Faux shell : rend entre marques un `PATH` qui mène au faux `agy`, sinon renvoie ses
    /// frappes. Faux `agy` : note son PID dans `lances`, annonce ses arguments, exécute `corps`.
    fn faux_programmes(racine: &Path, agy: &str) {
        let marque = "--irwr-path--";
        script(
            &racine.join("faux-shell"),
            &format!(
                "if [ \"$2\" = -c ]; then printf '%s\\n' {marque} '{}:/usr/bin:/bin' {marque}; exit 0; fi\necho \"shell $$\"; exec cat",
                racine.join("bin").display()
            ),
        );
        script(
            &racine.join("bin/agy"),
            &format!(
                "echo $$ >> '{}'\necho \"agy $$ $*\"\n{agy}",
                racine.join("lances").display()
            ),
        );
    }

    /// Réglage des tests : un `generer` introuvable, aucun journal, les préférences dans le dépôt
    /// jetable, les faux shell et `agy` ; rien d'autre ne se lance vraiment.
    fn reglage(racine: &Path) -> Reglage {
        faux_programmes(racine, "exec cat");
        Reglage {
            commande: Commande {
                programme: racine.join("nulle-part/uv"),
                ..Commande::generer()
            },
            journal: None,
            preferences: Some(racine.join("config/preferences.json")),
            chercher_bambu: Box::new(|| None),
            shell: racine.join("faux-shell"),
            sessions: Some(racine.join("config/sessions.json")),
            verrou: Some(racine.join("verrou/terminaux.lock")),
            quitter: Box::new(|| {}),
        }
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
        let atelier = photographier(
            &racine,
            &FileDesRuns::default(),
            false,
            &EtatDesTerminaux::default(),
        );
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

        let file = FileDesRuns {
            demandes: [("neuve".to_owned(), ide::runs::Demande::Lance)].into(),
            erreurs: [("neuve".to_owned(), "uv introuvable".to_owned())].into(),
        };
        let atelier = photographier(&racine, &file, false, &EtatDesTerminaux::default());
        assert_eq!(atelier.pieces[1].affichage.etat, EtatAffiche::EnCours);
        assert_eq!(
            atelier.pieces[1].lancement.as_deref(),
            Some("uv introuvable")
        );
        assert_eq!(atelier.pieces[0].lancement, None);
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
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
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
        // Un dossier schemas/ créé après le démarrage est autorisé à chaud au rafraîchissement,
        // en non-récursif, sans ouvrir piece.py ni un sous-dossier.
        fs::create_dir_all(racine.join("pieces/exemple/schemas/sous")).unwrap();
        fs::write(racine.join("pieces/exemple/schemas/cotes.png"), b"png").unwrap();
        fs::write(
            racine.join("pieces/exemple/schemas/sous/profond.png"),
            b"png",
        )
        .unwrap();
        let rafraichi = rafraichir(app.handle());
        let piece_ex = rafraichi
            .pieces
            .iter()
            .find(|p| p.nom == "exemple")
            .unwrap();
        assert_eq!(piece_ex.schemas.len(), 1);
        assert_eq!(piece_ex.schemas[0].nom, "cotes.png");
        assert!(portee.is_allowed(racine.join("pieces/exemple/schemas/cotes.png")));
        assert!(!portee.is_allowed(racine.join("pieces/exemple/schemas/sous/profond.png")));
        assert!(!portee.is_allowed(racine.join("pieces/exemple/piece.py")));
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
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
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
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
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

    #[test]
    fn generer_et_arreter_refusent_un_nom_hors_de_l_inventaire() {
        let racine = depot("refus");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        for (nom, refus) in [
            ("../exemple", "nom de pièce invalide : \"../exemple\""),
            ("Mauvais", "nom de pièce invalide : \"Mauvais\""),
            ("absente", "pièce inconnue : absente"),
        ] {
            let obtenu = generer(app.state(), app.state(), nom.to_owned()).unwrap_err();
            assert_eq!(obtenu.to_string(), refus);
            assert_eq!(serde_json::to_value(&obtenu).unwrap(), refus);
            let obtenu =
                arreter(app.state(), app.state(), app.state(), nom.to_owned()).unwrap_err();
            assert_eq!(obtenu.to_string(), refus);
        }
        assert_eq!(
            arreter(app.state(), app.state(), app.state(), "exemple".to_owned()),
            Err(ErreurDeCommande::Arret(RefusDArret::RienEnCours))
        );
        assert_eq!(
            atelier(app.state()).pieces[0].affichage.etat,
            EtatAffiche::Jamais
        );
        fs::remove_dir_all(racine).unwrap();
    }

    /// Liste triée de tous les fichiers sous `dossier`, liens compris.
    fn arborescence(dossier: &Path) -> Vec<PathBuf> {
        let mut trouves = Vec::new();
        for entree in fs::read_dir(dossier).unwrap() {
            let chemin = entree.unwrap().path();
            if chemin.is_dir() && !chemin.is_symlink() {
                trouves.extend(arborescence(&chemin));
            }
            trouves.push(chemin);
        }
        trouves.sort();
        trouves
    }

    #[test]
    fn ecrire_cote_refuse_un_nom_hors_de_l_inventaire_sans_rien_creer() {
        let racine = depot("cote-refus");
        fs::write(racine.join("pieces/exemple/piece.py"), "PAS = 14.0\n").unwrap();
        fs::write(racine.join("pieces/Mauvais/piece.py"), "PAS = 14.0\n").unwrap();
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let lecture = atelier(app.state()).pieces[0].cotes.clone().unwrap();
        let avant = arborescence(&racine);
        for (nom, refus) in [
            ("../exemple", "nom de pièce invalide : \"../exemple\""),
            (
                "exemple/../exemple",
                "nom de pièce invalide : \"exemple/../exemple\"",
            ),
            ("Mauvais", "nom de pièce invalide : \"Mauvais\""),
            ("absente", "pièce inconnue : absente"),
            ("", "nom de pièce invalide : \"\""),
        ] {
            let obtenu = ecrire_cote(
                app.state(),
                nom.to_owned(),
                "PAS".to_owned(),
                1,
                lecture.empreinte.clone(),
                "15".to_owned(),
            )
            .unwrap_err();
            assert_eq!(obtenu.to_string(), refus);
        }
        assert_eq!(arborescence(&racine), avant);
        assert_eq!(
            fs::read_to_string(racine.join("pieces/Mauvais/piece.py")).unwrap(),
            "PAS = 14.0\n"
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn ecrire_cote_ecrit_et_l_atelier_porte_les_cotes() {
        let racine = depot("cote-ecrite");
        let source = racine.join("pieces/exemple/piece.py");
        fs::write(&source, "PAS = 14.0  # pas\nTOTAL = 2 * PAS\n").unwrap();
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let lecture = atelier(app.state()).pieces[0].cotes.clone().unwrap();
        assert_eq!(lecture.fichier, "piece.py");
        let valeur = serde_json::to_value(&lecture).unwrap();
        assert_eq!(valeur["cotes"][0]["texte"], "14.0");
        assert_eq!(valeur["cotes"][1]["litterale"], false);
        let ecrire = |constante: &str, ligne, empreinte: &str, saisie: &str| {
            ecrire_cote(
                app.state(),
                "exemple".to_owned(),
                constante.to_owned(),
                ligne,
                empreinte.to_owned(),
                saisie.to_owned(),
            )
        };
        assert_eq!(
            ecrire("PAS", 1, &lecture.empreinte, "14").map(|r| r.ecriture),
            Ok(Ecriture::Inchangee)
        );
        assert_eq!(
            ecrire("TOTAL", 2, &lecture.empreinte, "3")
                .unwrap_err()
                .to_string(),
            "TOTAL est calculée : lecture seule"
        );
        let ecrite = ecrire("PAS", 1, &lecture.empreinte, "15").unwrap();
        assert_eq!(
            serde_json::to_value(&ecrite).unwrap(),
            serde_json::json!({"ecriture": "écrite", "empreinte": ide::etat::empreinte(b"PAS = 15.0  # pas\nTOTAL = 2 * PAS\n")})
        );
        assert_eq!(
            fs::read_to_string(&source).unwrap(),
            "PAS = 15.0  # pas\nTOTAL = 2 * PAS\n"
        );
        assert_eq!(
            ecrire("PAS", 1, &lecture.empreinte, "16")
                .unwrap_err()
                .to_string(),
            "modifié ailleurs : rien écrit, relire"
        );
        assert_eq!(serde_json::to_value(Ecriture::Ecrite).unwrap(), "écrite");
        let neuve = &atelier(app.state()).pieces[1];
        assert_eq!(
            neuve.cotes.as_ref().map(|l| l.fichier.as_str()),
            Some("scene.py")
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn uv_introuvable_arrive_avec_l_evenement() {
        let racine = depot("uv-introuvable");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let (envoi, reception) = std::sync::mpsc::channel();
        app.listen_any(EVENEMENT, move |evenement| {
            let _ = envoi.send(evenement.payload().to_owned());
        });
        generer(app.state(), app.state(), "exemple".to_owned()).unwrap();
        let fin = Instant::now() + Duration::from_secs(10);
        loop {
            let reste = fin.saturating_duration_since(Instant::now());
            let recu = reception.recv_timeout(reste).expect("événement attendu");
            let recu: serde_json::Value = serde_json::from_str(&recu).unwrap();
            let piece = &recu["pieces"][0];
            if piece["lancement"].is_string() {
                assert_eq!(
                    piece["lancement"],
                    "uv introuvable : l'installer, voir docs/postes.md"
                );
                assert_eq!(
                    piece["affichage"]["etat"], "jamais",
                    "rien ne reste en cours"
                );
                break;
            }
        }
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn noter_preferences_ecrit_et_preferences_rouvre_la_piece_notee() {
        let racine = depot("preferences");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let fichier = racine.join("config/preferences.json");
        assert!(!fichier.exists());
        let notees = Preferences {
            derniere_piece: Some("neuve".to_owned()),
            vues_depliees: true,
            hauteur_terminal: 22,
            terminal_replie: true,
            ..Preferences::default()
        };
        noter_preferences(app.state(), app.state(), notees.clone()).unwrap();
        assert_eq!(preferences::lire(&fichier), notees);
        assert_eq!(preferences(app.state(), app.state()), notees);
        let sans_piece = Preferences {
            derniere_piece: None,
            vues_depliees: false,
            ..Preferences::default()
        };
        noter_preferences(app.state(), app.state(), sans_piece.clone()).unwrap();
        assert_eq!(preferences::lire(&fichier), sans_piece);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn preferences_rouvre_la_plus_recente_si_la_piece_notee_a_disparu() {
        let racine = depot("preferences-disparue");
        let date = std::time::SystemTime::now() - Duration::from_secs(600);
        fs::File::options()
            .write(true)
            .open(racine.join("pieces/exemple/piece.py"))
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(date))
            .unwrap();
        let fichier = racine.join("config/preferences.json");
        preferences::ecrire(
            &fichier,
            &Preferences {
                derniere_piece: Some("supprimee".to_owned()),
                vues_depliees: true,
                ..Preferences::default()
            },
        )
        .unwrap();
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        assert_eq!(
            preferences(app.state(), app.state()),
            Preferences {
                derniere_piece: Some("neuve".to_owned()),
                vues_depliees: true,
                ..Preferences::default()
            }
        );
        fs::write(&fichier, "pas du JSON").unwrap();
        assert_eq!(
            preferences(app.state(), app.state()),
            Preferences {
                derniere_piece: Some("neuve".to_owned()),
                vues_depliees: false,
                ..Preferences::default()
            }
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn noter_preferences_refuse_un_nom_hors_de_l_inventaire_sans_rien_ecrire() {
        let racine = depot("preferences-refus");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        for (nom, refus) in [
            ("../exemple", "nom de pièce invalide : \"../exemple\""),
            ("Mauvais", "nom de pièce invalide : \"Mauvais\""),
            ("absente", "pièce inconnue : absente"),
            ("", "nom de pièce invalide : \"\""),
        ] {
            let demande = Preferences {
                derniere_piece: Some(nom.to_owned()),
                vues_depliees: true,
                ..Preferences::default()
            };
            let obtenu = noter_preferences(app.state(), app.state(), demande).unwrap_err();
            assert_eq!(obtenu.to_string(), refus);
        }
        assert!(!racine.join("config").exists());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn sans_dossier_de_configuration_les_preferences_valent_les_defauts() {
        let racine = depot("preferences-sans-dossier");
        let app = tauri::test::mock_app();
        let sans = Reglage {
            preferences: None,
            ..reglage(&racine)
        };
        preparer(app.handle(), &racine, sans).unwrap();
        assert!(
            !preferences(app.state(), app.state()).vues_depliees,
            "défauts"
        );
        assert_eq!(
            noter_preferences(app.state(), app.state(), Preferences::default())
                .unwrap_err()
                .to_string(),
            "préférences non enregistrées : dossier de configuration introuvable"
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn la_demande_de_l_ecran_refuse_un_champ_inconnu() {
        let refus = serde_json::from_value::<Preferences>(serde_json::json!({
            "derniere_piece": "exemple",
            "chemin": "/etc/passwd"
        }));
        assert!(refus.is_err());
    }

    /// Un faux Bambu Studio qui note ses arguments dans `argv` du dépôt jetable.
    fn faux_bambu(racine: &Path) -> Lanceur {
        let programme = racine.join("faux-bambu");
        let note = racine.join("argv");
        fs::write(
            &programme,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{n}.tmp'; mv '{n}.tmp' '{n}'\n",
                n = note.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&programme, fs::Permissions::from_mode(0o755)).unwrap();
        Lanceur {
            programme,
            arguments: Vec::new(),
        }
    }

    #[test]
    fn ouvrir_bambu_ouvre_l_export_valide_de_la_piece_seulement() {
        let racine = depot("bambu");
        fs::copy(fixtures().join("ok.json"), racine.join("out/exemple.json")).unwrap();
        fs::create_dir_all(racine.join("out/exemple")).unwrap();
        fs::write(racine.join("out/exemple/exemple.step"), "step").unwrap();
        let app = tauri::test::mock_app();
        let lanceur = faux_bambu(&racine);
        let reglage = Reglage {
            chercher_bambu: Box::new(move || Some(lanceur)),
            ..reglage(&racine)
        };
        preparer(app.handle(), &racine, reglage).unwrap();
        attendre_bambu(&app);
        let atelier = atelier(app.state());
        assert!(atelier.bambu);
        assert_eq!(
            atelier.pieces[0].export.as_deref(),
            Some("exemple/exemple.step")
        );
        assert_eq!(atelier.pieces[1].export, None, "jamais générée");

        for (nom, refus) in [
            ("../exemple", "nom de pièce invalide : \"../exemple\""),
            ("absente", "pièce inconnue : absente"),
            ("neuve", "pas d'export à ouvrir"),
        ] {
            let obtenu = ouvrir_bambu(app.state(), nom.to_owned()).unwrap_err();
            assert_eq!(obtenu.to_string(), refus);
        }
        ouvrir_bambu(app.state(), "exemple".to_owned()).unwrap();
        let attendu = racine
            .canonicalize()
            .unwrap()
            .join("out/exemple/exemple.step");
        let note = racine.join("argv");
        let fin = Instant::now() + Duration::from_secs(10);
        while !note.exists() {
            assert!(Instant::now() < fin, "faux Bambu Studio jamais lancé");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            fs::read_to_string(note).unwrap(),
            format!("{}\n", attendu.display())
        );

        // L'export remplacé par un lien vers un fichier hors de out/exemple/ : refusé.
        fs::remove_file(racine.join("out/exemple/exemple.step")).unwrap();
        symlink(
            racine.join("pieces/exemple/piece.py"),
            racine.join("out/exemple/exemple.step"),
        )
        .unwrap();
        let obtenu = ouvrir_bambu(app.state(), "exemple".to_owned()).unwrap_err();
        assert_eq!(
            obtenu.to_string(),
            "export refusé, hors de son dossier de out/ : exemple/exemple.step"
        );
        fs::remove_dir_all(racine).unwrap();
    }

    /// Attend que le fil de recherche ait posé Bambu Studio.
    fn attendre_bambu<R: Runtime>(app: &tauri::App<R>) {
        let fin = Instant::now() + Duration::from_secs(10);
        while !atelier(app.state()).bambu {
            assert!(Instant::now() < fin, "Bambu Studio jamais posé");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn une_surveillance_incomplete_passe_en_relecture_de_repli() {
        // Root surveille même un dossier en 000 : le cas ne se reproduit pas.
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let racine = depot("repli");
        assert!(en_repli(None));
        let droits = |mode| fs::Permissions::from_mode(mode);
        fs::set_permissions(racine.join("pieces"), droits(0o000)).unwrap();
        let (mut surveillance, _reception) = Surveillance::demarrer(&racine).unwrap();
        assert!(en_repli(Some(&surveillance)));
        fs::set_permissions(racine.join("pieces"), droits(0o755)).unwrap();
        surveillance.suivre_les_dossiers();
        assert!(!en_repli(Some(&surveillance)));
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn la_recherche_de_bambu_studio_ne_retient_pas_le_demarrage() {
        let racine = depot("bambu-lent");
        let app = tauri::test::mock_app();
        let (liberer, attente) = mpsc::channel::<()>();
        let lanceur = faux_bambu(&racine);
        let reglage = Reglage {
            chercher_bambu: Box::new(move || attente.recv().ok().map(|()| lanceur)),
            ..reglage(&racine)
        };
        preparer(app.handle(), &racine, reglage).unwrap();
        assert!(
            !atelier(app.state()).bambu,
            "écran posé avant la fin de la recherche"
        );
        liberer.send(()).unwrap();
        attendre_bambu(&app);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn ouvrir_bambu_sans_bambu_studio_est_refuse() {
        let racine = depot("sans-bambu");
        fs::copy(fixtures().join("ok.json"), racine.join("out/exemple.json")).unwrap();
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        assert!(!atelier(app.state()).bambu);
        let obtenu = ouvrir_bambu(app.state(), "exemple".to_owned()).unwrap_err();
        assert_eq!(obtenu, ErreurDeCommande::Bambu(RefusBambu::Introuvable));
        assert_eq!(obtenu.to_string(), "Bambu Studio introuvable");
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn l_ecran_a_l_ecoute_recoit_l_atelier_par_l_evenement() {
        let racine = depot("ecoute");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let (envoi, reception) = std::sync::mpsc::channel();
        app.listen_any(EVENEMENT, move |evenement| {
            let _ = envoi.send(evenement.payload().to_owned());
        });
        tracer_ecran(app.handle().clone(), app.state(), EtapeEcran::Recu);
        assert!(reception.recv_timeout(Duration::from_millis(200)).is_err());
        tracer_ecran(app.handle().clone(), app.state(), EtapeEcran::Ecoute);
        let recu = reception.recv_timeout(Duration::from_secs(5)).unwrap();
        let recu: serde_json::Value = serde_json::from_str(&recu).unwrap();
        assert_eq!(recu, serde_json::to_value(atelier(app.state())).unwrap());
        assert_eq!(
            serde_json::from_value::<EtapeEcran>("ecoute".into()).unwrap(),
            EtapeEcran::Ecoute
        );
        assert!(serde_json::from_value::<EtapeEcran>("autre".into()).is_err());
        fs::remove_dir_all(racine).unwrap();
    }

    /// Sortie de référence lue par le banc d'écran : écrite si elle manque, comparée sinon.
    /// Changée exprès : supprimer le fichier et relancer.
    fn comparer_a_la_reference(fichier: &Path, texte: &str) {
        match fs::read_to_string(fichier) {
            Ok(ecrit) => assert_eq!(
                ecrit,
                texte,
                "{} diffère : le supprimer pour le réécrire",
                fichier.display()
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                fs::write(fichier, texte).unwrap()
            }
            Err(e) => panic!("{} : {e}", fichier.display()),
        }
    }

    /// Source de la pièce `exemple` des sorties de référence d'`atelier` et d'`ecrire_cote` : le
    /// banc écrit les cotes de l'une avec les réponses de l'autre.
    const SOURCE_DE_REFERENCE: &str = "PAS = 14.0  # pas\nTOTAL = 2 * PAS\n";

    /// Enveloppe de référence de la commande `atelier`, lue par le banc d'écran : écrite si elle
    /// manque, comparée sinon. `sortie` y vaut `/depot/out`, hors de tout dossier jetable.
    #[test]
    fn la_sortie_de_reference_de_l_atelier() {
        let racine = depot("atelier-reference");
        fs::write(racine.join("pieces/exemple/piece.py"), SOURCE_DE_REFERENCE).unwrap();
        // Un rendu réussi, devenu périmé : son export reste ouvrable dans Bambu Studio.
        fs::copy(fixtures().join("ok.json"), racine.join("out/exemple.json")).unwrap();
        let mut atelier = serde_json::to_value(photographier(
            &racine,
            &FileDesRuns::default(),
            false,
            &EtatDesTerminaux::default(),
        ))
        .unwrap();
        atelier["sortie"] = "/depot/out".into();
        atelier["pieces_dir"] = "/depot/pieces".into();
        let texte = serde_json::to_string_pretty(&atelier).unwrap() + "\n";
        comparer_a_la_reference(&fixtures().join("../atelier.json"), &texte);
        fs::remove_dir_all(racine).unwrap();
    }

    /// Réponses de référence de `ecrire_cote`, lues par le banc : chaque cas écrit sur la source
    /// d'`exemple` et rend le `Retour` ou le texte du refus.
    #[test]
    fn les_sorties_de_reference_de_ecrire_cote() {
        let source = SOURCE_DE_REFERENCE;
        let lue = ide::etat::empreinte(source.as_bytes());
        // L'empreinte d'un fichier que l'agent aurait réécrit depuis la lecture.
        let autre = "0".repeat(64);
        let cas = [
            ("ecrite", "PAS", 1, lue.as_str(), "15,5"),
            ("inchangee", "PAS", 1, lue.as_str(), "14"),
            ("saisie_invalide", "PAS", 1, lue.as_str(), "15,5,0"),
            ("modifie_ailleurs", "PAS", 1, autre.as_str(), "15"),
        ];
        let dossier = fixtures().join("../ecrire_cote");
        fs::create_dir_all(&dossier).unwrap();
        for (nom, constante, ligne, empreinte, saisie) in cas {
            let racine = depot(&format!("cote-reference-{nom}"));
            fs::write(racine.join("pieces/exemple/piece.py"), source).unwrap();
            let app = tauri::test::mock_app();
            preparer(app.handle(), &racine, reglage(&racine)).unwrap();
            let demande = serde_json::json!({
                "nom": "exemple",
                "constante": constante,
                "ligne": ligne,
                "empreinte": empreinte,
                "saisie": saisie,
            });
            let reponse = match ecrire_cote(
                app.state(),
                "exemple".to_owned(),
                constante.to_owned(),
                ligne,
                empreinte.to_owned(),
                saisie.to_owned(),
            ) {
                Ok(retour) => serde_json::json!({"demande": demande, "retour": retour}),
                Err(refus) => serde_json::json!({"demande": demande, "refus": refus.to_string()}),
            };
            let texte = serde_json::to_string_pretty(&reponse).unwrap() + "\n";
            comparer_a_la_reference(&dossier.join(format!("{nom}.json")), &texte);
            fs::remove_dir_all(racine).unwrap();
        }
        for entree in fs::read_dir(&dossier).unwrap() {
            let fichier = entree.unwrap().file_name().to_string_lossy().into_owned();
            let sans = fichier.strip_suffix(".json").unwrap_or(&fichier);
            assert!(
                cas.iter().any(|(c, ..)| *c == sans),
                "{fichier} ne correspond à aucun cas"
            );
        }
    }

    /// Un canal de terminal dont la sortie arrive au récepteur rendu.
    fn canal() -> (Channel, Receiver<Vec<u8>>) {
        let (envoi, reception) = mpsc::channel();
        let canal = Channel::new(move |corps| {
            if let InvokeResponseBody::Raw(octets) = corps {
                let _ = envoi.send(octets);
            }
            Ok(())
        });
        (canal, reception)
    }

    fn ouvrir_terminal<R: Runtime>(
        app: &AppHandle<R>,
        nom: &str,
        taille: (u16, u16),
    ) -> (Result<(), ErreurDeCommande>, Receiver<Vec<u8>>) {
        demander_terminal(app, nom, taille, false)
    }

    /// `terminal_ouvrir` ; `rattacher` : seulement rattacher un terminal vivant.
    fn demander_terminal<R: Runtime>(
        app: &AppHandle<R>,
        nom: &str,
        taille: (u16, u16),
        rattacher: bool,
    ) -> (Result<(), ErreurDeCommande>, Receiver<Vec<u8>>) {
        let (canal, reception) = canal();
        let ouvert = tauri::async_runtime::block_on(terminal_ouvrir(
            app.clone(),
            app.state(),
            app.state(),
            nom.to_owned(),
            canal,
            taille.0,
            taille.1,
            rattacher,
            None,
        ));
        (ouvert, reception)
    }

    fn ecrire<R: Runtime>(
        app: &AppHandle<R>,
        nom: &str,
        texte: &str,
    ) -> Result<(), ErreurDeCommande> {
        tauri::async_runtime::block_on(terminal_ecrire(
            app.state(),
            nom.to_owned(),
            texte.to_owned(),
        ))
    }

    /// La sortie reçue jusqu'à ce qu'elle contienne `attendu`, 5 s au plus.
    fn lire_jusqu_a(reception: &Receiver<Vec<u8>>, attendu: &str) -> String {
        let fin = Instant::now() + Duration::from_secs(5);
        let mut lu = Vec::new();
        while !String::from_utf8_lossy(&lu).contains(attendu) {
            let reste = fin.saturating_duration_since(Instant::now());
            let lot = reception.recv_timeout(reste).unwrap_or_else(|_| {
                panic!(
                    "« {attendu} » attendu, reçu {:?}",
                    String::from_utf8_lossy(&lu)
                )
            });
            lu.extend(lot);
        }
        String::from_utf8_lossy(&lu).into_owned()
    }

    fn attendre_que(condition: impl Fn() -> bool, quoi: &str) {
        let fin = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < fin, "{quoi} : délai dépassé");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn lances(racine: &Path) -> usize {
        fs::read_to_string(racine.join("lances")).map_or(0, |l| l.lines().count())
    }

    fn zone<R: Runtime>(app: &AppHandle<R>, nom: &str) -> ZoneDuTerminal {
        rafraichir(app);
        atelier(app.state())
            .pieces
            .into_iter()
            .find(|p| p.nom == nom)
            .unwrap()
            .terminal
    }

    #[test]
    fn le_terminal_lance_agy_sur_la_session_de_la_piece_et_rattache_sans_second_enfant() {
        let racine = depot("terminal-ouvrir");
        fs::create_dir_all(racine.join("config")).unwrap();
        fs::write(
            racine.join("config/sessions.json"),
            r#"{"exemple": "11111111-2222-4333-8444-555555555555"}"#,
        )
        .unwrap();
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let (ouvert, sortie) = ouvrir_terminal(app.handle(), "exemple", (80, 24));
        ouvert.unwrap();
        let lu = lire_jusqu_a(&sortie, "agy ");
        assert!(
            lu.contains("--conversation 11111111-2222-4333-8444-555555555555"),
            "{lu}"
        );
        assert_eq!(
            zone(app.handle(), "exemple").etat,
            affichage::EtatDuTerminal::Agy
        );
        assert!(zone(app.handle(), "exemple").pastille);
        assert!(!zone(app.handle(), "neuve").pastille);

        // Page remplacée : la réouverture rattache le même agy au nouveau canal.
        let (rouvert, nouvelle) = ouvrir_terminal(app.handle(), "exemple", (80, 24));
        rouvert.unwrap();
        ecrire(app.handle(), "exemple", "bonjour\n").unwrap();
        lire_jusqu_a(&nouvelle, "bonjour");
        assert!(
            !sortie
                .try_iter()
                .flatten()
                .collect::<Vec<u8>>()
                .windows(7)
                .any(|m| m == b"bonjour"),
            "l'ancien canal reçoit encore"
        );
        assert_eq!(lances(&racine), 1);

        // Deux ouvertures en même temps, retenues sur le PATH jusqu'à ce que toutes deux aient
        // passé le premier contrôle : un seul enfant.
        let handle = app.handle();
        let shell = app.state::<ShellDeLUtilisateur>();
        let retenue = verrouiller(&shell.path);
        let (a, b) = std::thread::scope(|fil| {
            let a = fil.spawn(|| ouvrir_terminal(handle, "neuve", (80, 24)).0);
            let b = fil.spawn(|| ouvrir_terminal(handle, "neuve", (80, 24)).0);
            std::thread::sleep(Duration::from_millis(300));
            drop(retenue);
            (a.join().unwrap(), b.join().unwrap())
        });
        a.unwrap();
        b.unwrap();
        attendre_que(|| lances(&racine) >= 2, "agy de neuve");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(lances(&racine), 2, "deux agy pour neuve");
        fermer(app.handle());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn rattacher_seulement_ne_lance_rien_et_rend_la_fin_sans_terminal_vivant() {
        let racine = depot("terminal-rattacher");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let fin = |reception: &Receiver<Vec<u8>>| {
            let lot = reception.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(lot.is_empty(), "{lot:?}");
        };
        let (rattache, sortie) = demander_terminal(app.handle(), "exemple", (80, 24), true);
        rattache.unwrap();
        fin(&sortie);
        assert_eq!(lances(&racine), 0, "un rattachement a lancé agy");
        assert_eq!(
            zone(app.handle(), "exemple").etat,
            affichage::EtatDuTerminal::Aucun
        );

        // Vivant : rattaché au nouveau canal, sans second enfant.
        let (ouvert, premiere) = ouvrir_terminal(app.handle(), "exemple", (80, 24));
        ouvert.unwrap();
        lire_jusqu_a(&premiere, "agy ");
        let (rattache, seconde) = demander_terminal(app.handle(), "exemple", (80, 24), true);
        rattache.unwrap();
        ecrire(app.handle(), "exemple", "bonjour\n").unwrap();
        lire_jusqu_a(&seconde, "bonjour");
        assert_eq!(lances(&racine), 1);

        // Fini : la fin, et toujours aucun lancement.
        tauri::async_runtime::block_on(terminal_fermer(app.state(), "exemple".to_owned())).unwrap();
        attendre_que(
            || zone(app.handle(), "exemple").etat == affichage::EtatDuTerminal::Aucun,
            "fin du terminal",
        );
        let (rattache, apres) = demander_terminal(app.handle(), "exemple", (80, 24), true);
        rattache.unwrap();
        fin(&apres);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(lances(&racine), 1, "un rattachement a relancé agy");
        fermer(app.handle());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn les_commandes_du_terminal_refusent_un_terminal_ferme_un_nom_invalide_et_une_taille_nulle() {
        let racine = depot("terminal-refus");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let refus = |r: Result<(), ErreurDeCommande>| r.unwrap_err().to_string();
        assert_eq!(
            refus(ecrire(app.handle(), "exemple", "x")),
            "terminal fermé"
        );
        assert_eq!(
            refus(ecrire(app.handle(), "../exemple", "x")),
            "nom de pièce invalide : \"../exemple\""
        );
        let taille = |nom: &str, c, l| {
            tauri::async_runtime::block_on(terminal_taille(app.state(), nom.to_owned(), c, l))
        };
        let fermer_ = |nom: &str| {
            tauri::async_runtime::block_on(terminal_fermer(app.state(), nom.to_owned()))
        };
        let lu = |nom: &str| {
            tauri::async_runtime::block_on(terminal_lu(app.state(), nom.to_owned(), 10))
        };
        assert_eq!(refus(taille("exemple", 80, 24)), "terminal fermé");
        assert_eq!(refus(fermer_("exemple")), "terminal fermé");
        assert_eq!(refus(lu("exemple")), "terminal fermé");
        assert_eq!(
            refus(ouvrir_terminal(app.handle(), "absente", (80, 24)).0),
            "pièce inconnue : absente"
        );
        assert_eq!(
            refus(ouvrir_terminal(app.handle(), "exemple", (80, 0)).0),
            "terminal : taille nulle"
        );
        assert_eq!(lances(&racine), 0, "un agy lancé pour un refus");

        let (ouvert, sortie) = ouvrir_terminal(app.handle(), "exemple", (80, 24));
        ouvert.unwrap();
        lire_jusqu_a(&sortie, "agy ");
        assert_eq!(refus(taille("exemple", 0, 24)), "terminal : taille nulle");
        taille("exemple", 100, 30).unwrap();
        lu("exemple").unwrap();
        fermer_("exemple").unwrap();
        attendre_que(
            || zone(app.handle(), "exemple").etat == affichage::EtatDuTerminal::Aucun,
            "fin du terminal",
        );
        assert_eq!(
            refus(ecrire(app.handle(), "exemple", "x")),
            "terminal fermé"
        );
        assert_eq!(refus(fermer_("exemple")), "terminal fermé");
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_second_exemplaire_n_ouvre_aucun_terminal() {
        let racine = depot("terminal-second");
        let premiere = tauri::test::mock_app();
        preparer(premiere.handle(), &racine, reglage(&racine)).unwrap();
        let seconde = tauri::test::mock_app();
        preparer(seconde.handle(), &racine, reglage(&racine)).unwrap();
        let (ouvert, _sortie) = ouvrir_terminal(seconde.handle(), "exemple", (80, 24));
        assert_eq!(
            ouvert.unwrap_err().to_string(),
            "terminaux ouverts dans une autre fenêtre"
        );
        let attendue = ZoneDuTerminal {
            etat: affichage::EtatDuTerminal::AutreFenetre,
            message: Some("terminaux ouverts dans une autre fenêtre".to_owned()),
            pastille: false,
        };
        assert_eq!(zone(seconde.handle(), "exemple"), attendue);
        assert_eq!(
            zone(premiere.handle(), "exemple").etat,
            affichage::EtatDuTerminal::Aucun
        );

        let sans = tauri::test::mock_app();
        preparer(
            sans.handle(),
            &racine,
            Reglage {
                verrou: None,
                ..reglage(&racine)
            },
        )
        .unwrap();
        assert_eq!(
            ouvrir_terminal(sans.handle(), "exemple", (80, 24))
                .0
                .unwrap_err()
                .to_string(),
            "verrou des terminaux impossible : dossier de configuration introuvable"
        );
        assert_eq!(lances(&racine), 0);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn une_piece_disparue_garde_son_terminal_et_sa_ligne() {
        let racine = depot("terminal-disparue");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let (ouvert, sortie) = ouvrir_terminal(app.handle(), "neuve", (80, 24));
        ouvert.unwrap();
        lire_jusqu_a(&sortie, "agy ");
        fs::remove_dir_all(racine.join("pieces/neuve")).unwrap();
        rafraichir(app.handle());
        let lignes = atelier(app.state()).pieces;
        assert_eq!(
            lignes.iter().map(|p| p.nom.as_str()).collect::<Vec<_>>(),
            ["exemple", "neuve"]
        );
        let ligne = serde_json::to_value(&lignes[1]).unwrap();
        assert_eq!(ligne["disparue"], true);
        assert_eq!(ligne["filiere"], serde_json::Value::Null);
        assert_eq!(ligne["cotes"], serde_json::Value::Null);
        assert_eq!(ligne["export"], serde_json::Value::Null);
        assert_eq!(
            ligne["terminal"],
            serde_json::json!({"etat": "agy", "message": "pièce disparue", "pastille": true})
        );
        assert_eq!(ligne["affichage"]["generer"], false);
        // Arrêter se sert, comme sur une pièce de l'inventaire.
        assert!(!matches!(
            arreter(app.state(), app.state(), app.state(), "neuve".to_owned()),
            Err(ErreurDeCommande::PieceInconnue(_))
        ));
        // Écrire et fermer se valident sur le terminal vivant ; la pièce n'est jamais notée.
        ecrire(app.handle(), "neuve", "encore\n").unwrap();
        lire_jusqu_a(&sortie, "encore");
        let notee = Preferences {
            derniere_piece: Some("neuve".to_owned()),
            vues_depliees: false,
            ..Preferences::default()
        };
        assert_eq!(
            noter_preferences(app.state(), app.state(), notee)
                .unwrap_err()
                .to_string(),
            "pièce inconnue : neuve"
        );
        assert_eq!(
            ouvrir_terminal(app.handle(), "neuve", (80, 24)).0,
            Ok(()),
            "rattacher une pièce disparue"
        );
        tauri::async_runtime::block_on(terminal_fermer(app.state(), "neuve".to_owned())).unwrap();
        attendre_que(
            || {
                rafraichir(app.handle());
                atelier(app.state()).pieces.len() == 1
            },
            "ligne retirée à la fin du terminal",
        );
        fs::remove_dir_all(racine).unwrap();
    }

    /// Une appli au terminal `exemple` ouvert et au run de `neuve` lancé, sur un faux `generer` qui
    /// dort ; rend les PID d'agy et du run, et la réception des sorties de l'appli.
    fn appli_au_travail(
        racine: &Path,
    ) -> (
        tauri::App<tauri::test::MockRuntime>,
        i32,
        i32,
        Receiver<Instant>,
    ) {
        script(
            &racine.join("faux-generer"),
            &format!(
                "echo $$ > '{}'\nexec sleep 60",
                racine.join("generer").display()
            ),
        );
        let (sortie, sorties) = mpsc::channel();
        let sortie = Mutex::new(sortie);
        let reglage = Reglage {
            commande: Commande {
                programme: racine.join("faux-generer"),
                arguments: Vec::new(),
            },
            quitter: Box::new(move || {
                let _ = verrouiller(&sortie).send(Instant::now());
            }),
            ..reglage(racine)
        };
        let app = tauri::test::mock_app();
        preparer(app.handle(), racine, reglage).unwrap();
        let (ouvert, lu) = ouvrir_terminal(app.handle(), "exemple", (80, 24));
        ouvert.unwrap();
        let agy = lire_jusqu_a(&lu, "agy ")
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        generer(app.state(), app.state(), "neuve".to_owned()).unwrap();
        attendre_que(|| racine.join("generer").exists(), "run lancé");
        let run = fs::read_to_string(racine.join("generer"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        (app, agy, run, sorties)
    }

    /// Les demandes de bandeau poussées à l'écran.
    fn bandeaux<R: Runtime>(app: &AppHandle<R>) -> Receiver<DemandeDeFermeture> {
        let (envoi, reception) = mpsc::channel();
        app.listen(EVENEMENT_FERMETURE, move |evenement| {
            let _ = envoi.send(serde_json::from_str(evenement.payload()).unwrap());
        });
        reception
    }

    fn mort(pid: i32) -> bool {
        !Path::new(&format!("/proc/{pid}")).exists()
    }

    /// Demandes de bandeau de référence, lues par le banc d'écran : écrites si elles manquent,
    /// comparées sinon.
    #[test]
    fn le_bandeau_dit_combien_de_terminaux_s_arretent() {
        assert_eq!(message_de_fermeture(0), "Quitter l'atelier ?");
        assert_eq!(
            message_de_fermeture(1),
            "Quitter l'atelier ? 1 terminal tourne : il s'arrête."
        );
        assert_eq!(
            message_de_fermeture(2),
            "Quitter l'atelier ? 2 terminaux tournent : ils s'arrêtent."
        );
        let demandes: Vec<DemandeDeFermeture> = [2, 1, 0]
            .into_iter()
            .map(|vivants| DemandeDeFermeture {
                demande: 1,
                message: message_de_fermeture(vivants),
            })
            .collect();
        let texte = serde_json::to_string_pretty(&demandes).unwrap() + "\n";
        comparer_a_la_reference(&fixtures().join("../fermeture.json"), &texte);
    }

    #[test]
    fn un_ecran_muet_laisse_fermer_d_office_apres_le_delai() {
        let racine = depot("fermeture-muette");
        let (app, agy, run, sorties) = appli_au_travail(&racine);
        let demandes = bandeaux(app.handle());
        let debut = Instant::now();
        retenir_la_fermeture(app.handle());
        assert_eq!(
            demandes.recv_timeout(Duration::from_secs(1)).unwrap(),
            DemandeDeFermeture {
                demande: 1,
                message: "Quitter l'atelier ? 1 terminal tourne : il s'arrête.".to_owned()
            }
        );
        let sortie = sorties
            .recv_timeout(ACCUSE * 3)
            .expect("aucune fermeture d'office");
        assert!(sortie - debut >= ACCUSE, "fermée avant le délai");
        assert!(mort(agy), "agy {agy} survit à la fermeture d'office");
        assert!(mort(run), "le run {run} survit à la fermeture d'office");
        assert!(!verrouiller(&app.state::<Mutex<Runs>>()).actif());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_bandeau_accuse_attend_la_reponse_meme_a_la_seconde_demande() {
        let racine = depot("fermeture-accusee");
        let (app, agy, run, sorties) = appli_au_travail(&racine);
        let demandes = bandeaux(app.handle());
        for attendue in [1, 2] {
            retenir_la_fermeture(app.handle());
            let demande = demandes
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .demande;
            assert_eq!(demande, attendue);
            fermeture_montree(app.state(), demande);
        }
        assert!(
            sorties
                .recv_timeout(ACCUSE + Duration::from_secs(1))
                .is_err(),
            "fermée malgré l'accusé"
        );
        assert!(!mort(agy) && !mort(run));
        // Après Annuler, une nouvelle demande a son propre délai.
        retenir_la_fermeture(app.handle());
        assert_eq!(
            demandes
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .demande,
            3
        );
        sorties
            .recv_timeout(ACCUSE * 3)
            .expect("aucune fermeture d'office");
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn quitter_arrete_terminaux_et_runs_puis_sort() {
        let racine = depot("quitter");
        let (app, agy, run, sorties) = appli_au_travail(&racine);
        tauri::async_runtime::block_on(quitter(app.handle().clone()));
        sorties.try_recv().expect("l'appli ne sort pas");
        assert!(mort(agy), "agy {agy} survit à Quitter");
        assert!(mort(run), "le run {run} survit à Quitter");
        assert!(!verrouiller(&app.state::<Mutex<Runs>>()).actif());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn fermer_l_appli_arrete_ses_terminaux() {
        let racine = depot("terminal-fermeture");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let (ouvert, sortie) = ouvrir_terminal(app.handle(), "exemple", (80, 24));
        ouvert.unwrap();
        let lu = lire_jusqu_a(&sortie, "agy ");
        let pid: i32 = lu.split_whitespace().nth(1).unwrap().parse().unwrap();
        let debut = Instant::now();
        fermer(app.handle());
        assert!(
            debut.elapsed() < FIN_DES_TERMINAUX,
            "fermer attend au-delà de son délai"
        );
        assert!(verrouiller(&app.state::<Mutex<Terminaux>>()).tous_finis());
        assert!(
            !Path::new(&format!("/proc/{pid}")).exists(),
            "agy {pid} survit à la fermeture"
        );
        // Après la fermeture, plus aucun terminal ne s'ouvre.
        let (rouvert, _) = ouvrir_terminal(app.handle(), "neuve", (80, 24));
        assert_eq!(rouvert.unwrap_err().to_string(), "terminal fermé");
        assert_eq!(lances(&racine), 1);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn arreter_refuse_le_groupe_du_chef_d_un_terminal_vivant() {
        let racine = depot("terminal-arreter");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let (ouvert, sortie) = ouvrir_terminal(app.handle(), "exemple", (80, 24));
        ouvert.unwrap();
        lire_jusqu_a(&sortie, "agy ");
        let chef = verrouiller(&app.state::<Mutex<Terminaux>>()).groupes()[0];
        // Un état « en cours » qui porte le groupe d'agy, verrou tenu.
        let mut etat: serde_json::Value =
            serde_json::from_slice(&fs::read(fixtures().join("en_cours.json")).unwrap()).unwrap();
        etat["groupe"] = chef.into();
        fs::write(racine.join("out/exemple.json"), etat.to_string()).unwrap();
        fs::write(racine.join("out/exemple.lock"), "").unwrap();
        let verrou = fs::File::open(racine.join("out/exemple.lock")).unwrap();
        verrou.lock().unwrap();
        assert_eq!(
            arreter(app.state(), app.state(), app.state(), "exemple".to_owned()),
            Err(ErreurDeCommande::Arret(RefusDArret::GroupeInterdit(
                i64::from(chef)
            )))
        );
        assert!(Path::new(&format!("/proc/{chef}")).exists(), "agy signalé");
        drop(verrou);
        fermer(app.handle());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn les_transitions_pendant_des_rafraichissements_en_boucle_ne_bloquent_pas() {
        let racine = depot("terminal-transitions");
        let app = tauri::test::mock_app();
        let reglage = reglage(&racine);
        // agy sort tout de suite, le shell aussi : deux transitions par ouverture.
        faux_programmes(&racine, "exit 0");
        script(
            &racine.join("faux-shell"),
            &format!(
                "if [ \"$2\" = -c ]; then printf '%s\\n' --irwr-path-- '{}:/usr/bin:/bin' --irwr-path--; exit 0; fi\nexit 0",
                racine.join("bin").display()
            ),
        );
        preparer(app.handle(), &racine, reglage).unwrap();
        let (fini, attente) = mpsc::channel();
        let arret = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        // Fils détachés : un blocage fait échouer le test au lieu de le figer.
        let (pour_rafraichir, rafraichi) = (app.handle().clone(), std::sync::Arc::clone(&arret));
        std::thread::spawn(move || {
            while !rafraichi.load(std::sync::atomic::Ordering::Relaxed) {
                rafraichir(&pour_rafraichir);
            }
        });
        let pour_ouvrir = app.handle().clone();
        std::thread::spawn(move || {
            for _ in 0..10 {
                for nom in ["exemple", "neuve"] {
                    let (ouvert, sortie) = ouvrir_terminal(&pour_ouvrir, nom, (80, 24));
                    ouvert.unwrap();
                    let _ = sortie.iter().find(Vec::is_empty);
                }
            }
            let _ = fini.send(());
        });
        let fin = attente.recv_timeout(Duration::from_secs(30));
        arret.store(true, std::sync::atomic::Ordering::Relaxed);
        fin.expect("blocage entre les transitions et les rafraîchissements");
        assert_eq!(lances(&racine), 20);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn quitter_pendant_la_capture_du_path_ne_lance_pas_agy() {
        let racine = depot("terminal-quitter-en-vol");
        let app = tauri::test::mock_app();
        let reglage = reglage(&racine);
        // Capture du PATH lente : Quitter arrive pendant l'ouverture.
        let corps = fs::read_to_string(racine.join("faux-shell")).unwrap();
        let corps = corps.trim_start_matches("#!/bin/sh\n");
        script(
            &racine.join("faux-shell"),
            &format!("[ \"$2\" = -c ] && sleep 0.5\n{corps}"),
        );
        preparer(app.handle(), &racine, reglage).unwrap();
        let pour_ouvrir = app.handle().clone();
        let ouverture =
            std::thread::spawn(move || ouvrir_terminal(&pour_ouvrir, "exemple", (80, 24)).0);
        std::thread::sleep(Duration::from_millis(150));
        fermer(app.handle());
        assert_eq!(
            ouverture.join().unwrap(),
            Err(ErreurDeCommande::TerminalFerme)
        );
        assert_eq!(lances(&racine), 0);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn la_capture_du_path_ratee_se_retente_et_rend_agy_introuvable() {
        let racine = depot("terminal-capture");
        faux_programmes(&racine, "exec cat");
        let essai = racine.join("essai");
        // Muet la première fois (aucune marque), puis le PATH du faux agy.
        script(
            &racine.join("shell-muet"),
            &format!(
                "if [ ! -e '{e}' ]; then : > '{e}'; echo bruit; exit 0; fi\nprintf '%s\\n' --irwr-path-- '{}' --irwr-path--",
                racine.join("bin").display(),
                e = essai.display()
            ),
        );
        let sessions = racine.join("config/sessions.json");
        let shell = ShellDeLUtilisateur {
            programme: racine.join("shell-muet"),
            path: Mutex::new(None),
            sessions: Some(sessions.clone()),
        };
        let sans = programmes(&racine, "exemple", &shell, false);
        assert_eq!(
            sans.agy,
            Err(Raison::PathNonLu {
                shell: "shell-muet".to_owned()
            }),
            "agy trouvé sans PATH capté"
        );
        assert_eq!(sans.shell.programme, racine.join("shell-muet"));
        let avec = programmes(&racine, "exemple", &shell, false);
        let agy = avec.agy.expect("PATH non recapté");
        assert_eq!(
            agy.programme,
            racine.canonicalize().unwrap().join("bin/agy")
        );
        assert_eq!(agy.dossier, racine);
        assert!(
            agy.environnement
                .iter()
                .any(|(k, v)| k == "IRWR_PIECE" && v == "exemple")
        );
        assert!(
            agy.environnement
                .iter()
                .any(|(k, v)| k == "IRWR_SESSIONS" && v == sessions.as_os_str())
        );
        let neuve = programmes(&racine, "exemple", &shell, true);
        assert_eq!(
            neuve.agy.unwrap().arguments,
            vec![
                OsString::from("--no-server"),
                OsString::from("-i"),
                OsString::from("/nouvelle-piece")
            ]
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn creer_piece_cree_sans_run_incremente_revision_et_refuse_les_collisions() {
        let racine = depot("creer-piece-cmd");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();

        let avant = atelier(app.handle().state());
        assert_eq!(avant.revision, 0);

        let cree = creer_piece(
            app.handle().clone(),
            app.handle().state(),
            app.handle().state(),
            "support_x".to_owned(),
        )
        .unwrap();
        assert_eq!(cree.revision, 1);
        assert!(
            cree.pieces
                .iter()
                .any(|p| p.nom == "support_x" && p.genre == GenreEntree::Ebauche)
        );
        assert!(
            verrouiller(&app.handle().state::<Mutex<Runs>>())
                .sources_changees(Instant::now())
                .is_empty()
        );
        // Sans changement, rafraichir ne fait pas avancer la révision.
        assert_eq!(rafraichir(app.handle()).revision, 1);

        // Collision avec une pièce disparue dont le terminal vit.
        let (ouvert, sortie) = ouvrir_terminal(app.handle(), "neuve", (80, 24));
        assert_eq!(ouvert, Ok(()));
        fs::remove_dir_all(racine.join("pieces/neuve")).unwrap();
        let refus = creer_piece(
            app.handle().clone(),
            app.handle().state(),
            app.handle().state(),
            "neuve".to_owned(),
        );
        assert_eq!(
            refus,
            Err(ErreurDeCommande::Creation(
                "un terminal porte encore ce nom".to_owned()
            ))
        );
        verrouiller(&app.handle().state::<Mutex<Terminaux>>())
            .vivant("neuve")
            .unwrap()
            .fermer();
        let _ = sortie.recv_timeout(Duration::from_secs(5));
        // Une fois le terminal effectivement sorti, la pièce disparue redevient créable.
        let mut termine = false;
        let limite = Instant::now() + Duration::from_secs(5);
        while Instant::now() < limite {
            if !verrouiller(&app.handle().state::<Mutex<Terminaux>>()).occupe("neuve") {
                termine = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(termine, "le terminal de neuve n'est pas sorti");
        let recreee = creer_piece(
            app.handle().clone(),
            app.handle().state(),
            app.handle().state(),
            "neuve".to_owned(),
        )
        .unwrap();
        assert!(
            recreee
                .pieces
                .iter()
                .any(|p| p.nom == "neuve" && p.genre == GenreEntree::Ebauche)
        );
        let rev_avant = recreee.revision;
        // Une erreur disque (pièce déjà existante) remonte sans incrémenter revision.
        assert_eq!(
            creer_piece(
                app.handle().clone(),
                app.handle().state(),
                app.handle().state(),
                "neuve".to_owned(),
            ),
            Err(ErreurDeCommande::Creation(
                "pièce déjà existante : neuve".to_owned()
            ))
        );
        assert_eq!(atelier(app.handle().state()).revision, rev_avant);
        fermer(app.handle());

        // Collision avec une ouverture en cours, et non-blocage sur un terminal fini en échec.
        let mut terminaux = Terminaux::new(Err(Indisponible::AutreFenetre));
        terminaux.ouvrir("en_ouverture");
        assert!(terminaux.occupe("en_ouverture"));
        terminaux.ouvert("en_ouverture", None);
        assert!(!terminaux.occupe("en_ouverture"));

        // Non-blocage sur un nom invalide.
        assert_eq!(
            creer_piece(
                app.handle().clone(),
                app.handle().state(),
                app.handle().state(),
                "Mauvais".to_owned(),
            ),
            Err(ErreurDeCommande::NomInvalide("Mauvais".to_owned()))
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn commandes_gerent_lots_ebauches_hybrides_et_bambu_multi_fichiers() {
        let racine = depot("lots-cmd");
        // Lot avec 2 sous-pièces build123d.
        for sous in ["boulon", "socle"] {
            fs::create_dir_all(racine.join(format!("pieces/cadeau/{sous}"))).unwrap();
            fs::write(
                racine.join(format!("pieces/cadeau/{sous}/piece.py")),
                "PAS = 10.0\n",
            )
            .unwrap();
            let mut ok: serde_json::Value =
                serde_json::from_slice(&fs::read(fixtures().join("ok.json")).unwrap()).unwrap();
            ok["log"] = format!("cadeau/{sous}.log").into();
            ok["fichiers"] = serde_json::json!([
                format!("cadeau/{sous}/{sous}.step"),
                format!("cadeau/{sous}/{sous}.stl")
            ]);
            ok["empreintes"] =
                serde_json::json!({ format!("pieces/cadeau/{sous}/piece.py"): "ab" });
            fs::create_dir_all(racine.join(format!("out/cadeau/{sous}"))).unwrap();
            fs::write(
                racine.join(format!("out/cadeau/{sous}.json")),
                ok.to_string(),
            )
            .unwrap();
            fs::write(
                racine.join(format!("out/cadeau/{sous}/{sous}.step")),
                "step",
            )
            .unwrap();
        }
        // Ébauche et Hybride.
        fs::create_dir_all(racine.join("pieces/brouillon")).unwrap();
        fs::write(racine.join("pieces/brouillon/NOTES.md"), "# brouillon\n").unwrap();
        fs::create_dir_all(racine.join("pieces/hybride/sous")).unwrap();
        fs::write(racine.join("pieces/hybride/piece.py"), "").unwrap();
        fs::write(racine.join("pieces/hybride/sous/piece.py"), "PAS = 10.0\n").unwrap();

        let app = tauri::test::mock_app();
        let lanceur = faux_bambu(&racine);
        let reg = Reglage {
            chercher_bambu: Box::new(move || Some(lanceur)),
            ..reglage(&racine)
        };
        preparer(app.handle(), &racine, reg).unwrap();
        attendre_bambu(&app);

        let vu = atelier(app.state());
        let lot = vu.pieces.iter().find(|p| p.nom == "cadeau").unwrap();
        assert_eq!(lot.genre, GenreEntree::Lot);
        assert_eq!(lot.pieces.len(), 2);
        assert_eq!(lot.pieces[0].libelle, "boulon");
        assert_eq!(lot.pieces[0].cle_terminal, "cadeau");
        assert_eq!(lot.exports.len(), 2);
        assert_eq!(lot.raison_bambu, None);

        // Ébauche, hybride et sous-pièce hybride refusées pour generer/arreter/ouvrir_bambu/ecrire_cote.
        for refusee in ["brouillon", "hybride"] {
            assert_eq!(
                generer(app.state(), app.state(), refusee.into()),
                Err(ErreurDeCommande::PieceInconnue(refusee.into()))
            );
            assert_eq!(
                arreter(app.state(), app.state(), app.state(), refusee.into()),
                Err(ErreurDeCommande::PieceInconnue(refusee.into()))
            );
            assert_eq!(
                ouvrir_bambu(app.state(), refusee.into()),
                Err(ErreurDeCommande::PieceInconnue(refusee.into()))
            );
            assert_eq!(
                ecrire_cote(
                    app.state(),
                    refusee.into(),
                    "PAS".into(),
                    1,
                    "ab".into(),
                    "12".into()
                ),
                Err(ErreurDeCommande::PieceInconnue(refusee.into()))
            );
        }
        // Garde anti-écriture sur la sous-pièce d'un dossier hybride.
        let empreinte_hyb = cotes::lire(&racine, "hybride/sous").unwrap().empreinte;
        assert_eq!(
            ecrire_cote(
                app.state(),
                "hybride/sous".into(),
                "PAS".into(),
                1,
                empreinte_hyb,
                "12".into()
            ),
            Err(ErreurDeCommande::PieceInconnue("hybride/sous".into()))
        );
        assert_eq!(
            fs::read_to_string(racine.join("pieces/hybride/sous/piece.py")).unwrap(),
            "PAS = 10.0\n"
        );
        assert_eq!(
            generer(app.state(), app.state(), "hybride/sous".into()),
            Err(ErreurDeCommande::PieceInconnue("hybride/sous".into()))
        );
        assert_eq!(
            arreter(app.state(), app.state(), app.state(), "hybride/sous".into()),
            Err(ErreurDeCommande::PieceInconnue("hybride/sous".into()))
        );
        assert_eq!(
            ouvrir_bambu(app.state(), "hybride/sous".into()),
            Err(ErreurDeCommande::PieceInconnue("hybride/sous".into()))
        );
        assert_eq!(
            noter_preferences(
                app.state(),
                app.state(),
                Preferences {
                    derniere_piece: Some("hybride/sous".into()),
                    ..Preferences::default()
                }
            ),
            Err(ErreurDeCommande::PieceInconnue("hybride/sous".into()))
        );
        assert!(
            ecrire_cote(
                app.state(),
                "cadeau".into(),
                "PAS".into(),
                1,
                "ab".into(),
                "12".into()
            )
            .is_err()
        );
        let cotes_boulon = lot.pieces[0].cotes.clone().unwrap();
        assert_eq!(
            ecrire_cote(
                app.state(),
                "cadeau/boulon".into(),
                "PAS".into(),
                1,
                cotes_boulon.empreinte,
                "12".into()
            )
            .unwrap()
            .ecriture,
            Ecriture::Ecrite
        );

        let (ouvert_eb, _) = ouvrir_terminal(app.handle(), "brouillon", (80, 24));
        assert_eq!(ouvert_eb, Ok(()));
        let (ouvert_hyb, _) = ouvrir_terminal(app.handle(), "hybride", (80, 24));
        assert_eq!(ouvert_hyb, Ok(()));
        for ouverte in ["brouillon", "hybride", "hybride/sous"] {
            assert_eq!(
                arreter(app.state(), app.state(), app.state(), ouverte.into()),
                Err(ErreurDeCommande::Arret(RefusDArret::RienEnCours))
            );
        }
        assert!(
            ouvrir_terminal(app.handle(), "cadeau/boulon", (80, 24))
                .0
                .is_err()
        );

        // Bambu Studio sur le lot ouvre les 2 .step validés ; sur une sous-pièce ouvre 1 .step.
        ouvrir_bambu(app.state(), "cadeau".into()).unwrap();
        let note = racine.join("argv");
        let fin = Instant::now() + Duration::from_secs(10);
        while !note.exists() {
            assert!(Instant::now() < fin, "faux Bambu Studio jamais lancé");
            std::thread::sleep(Duration::from_millis(20));
        }
        let canon = racine.canonicalize().unwrap();
        assert_eq!(
            fs::read_to_string(&note).unwrap(),
            format!(
                "{}\n{}\n",
                canon.join("out/cadeau/boulon/boulon.step").display(),
                canon.join("out/cadeau/socle/socle.step").display()
            )
        );
        fs::remove_file(&note).unwrap();
        ouvrir_bambu(app.state(), "cadeau/boulon".into()).unwrap();
        let fin = Instant::now() + Duration::from_secs(10);
        while !note.exists() {
            assert!(
                Instant::now() < fin,
                "faux Bambu Studio sous-pièce jamais lancé"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            fs::read_to_string(&note).unwrap(),
            format!(
                "{}\n",
                canon.join("out/cadeau/boulon/boulon.step").display()
            )
        );

        // Symlink sur 1 des N exports du lot : refusé sans lancement partiel.
        fs::remove_file(&note).unwrap();
        fs::remove_file(racine.join("out/cadeau/socle/socle.step")).unwrap();
        symlink(
            racine.join("pieces/cadeau/socle/piece.py"),
            racine.join("out/cadeau/socle/socle.step"),
        )
        .unwrap();
        assert!(matches!(
            ouvrir_bambu(app.state(), "cadeau".into()),
            Err(ErreurDeCommande::Bambu(RefusBambu::HorsDeLaSortie(_)))
        ));
        assert!(!note.exists());

        // Lot partiel (1/2 sans export) : exports vide, raison explicite, ouvrir_bambu refusé.
        fs::remove_file(racine.join("out/cadeau/socle.json")).unwrap();
        let partiel = rafraichir(app.handle());
        let lot_partiel = partiel.pieces.iter().find(|p| p.nom == "cadeau").unwrap();
        assert!(lot_partiel.exports.is_empty());
        assert_eq!(
            lot_partiel.raison_bambu.as_deref(),
            Some("1/2 pièce sans export")
        );
        assert_eq!(
            ouvrir_bambu(app.state(), "cadeau".into()),
            Err(ErreurDeCommande::Bambu(RefusBambu::PasDExport))
        );

        // noter_preferences refuse une syntaxe invalide dans lots_deplies mais filtre sur disque.
        assert!(
            noter_preferences(
                app.state(),
                app.state(),
                Preferences {
                    lots_deplies: vec!["../x".into()],
                    ..Preferences::default()
                }
            )
            .is_err()
        );
        for cible in ["brouillon", "cadeau", "hybride"] {
            noter_preferences(
                app.state(),
                app.state(),
                Preferences {
                    derniere_piece: Some(cible.into()),
                    ..Preferences::default()
                },
            )
            .unwrap();
            assert_eq!(
                preferences(app.state(), app.state())
                    .derniere_piece
                    .as_deref(),
                Some(cible)
            );
        }
        noter_preferences(
            app.state(),
            app.state(),
            Preferences {
                derniere_piece: Some("cadeau/socle".into()),
                lots_deplies: vec!["cadeau".into(), "disparu".into()],
                mode_lot_3d: ide::preferences::ModeLot3d::Origine,
                ..Preferences::default()
            },
        )
        .unwrap();
        let sur_disque = preferences::lire(&racine.join("config/preferences.json"));
        assert_eq!(sur_disque.lots_deplies, vec!["cadeau"]);
        let lues = preferences(app.state(), app.state());
        assert_eq!(lues.derniere_piece.as_deref(), Some("cadeau/socle"));
        assert_eq!(lues.lots_deplies, vec!["cadeau"]);
        assert_eq!(lues.mode_lot_3d, ide::preferences::ModeLot3d::Origine);

        // Lot disparu avec terminal racine vivant : photographier expose l'arrêt et run_en_vue.
        let (ouvert_lot, _) = ouvrir_terminal(app.handle(), "cadeau", (80, 24));
        assert_eq!(ouvert_lot, Ok(()));
        {
            let etat_runs = app.state::<Mutex<Runs>>();
            let mut r = verrouiller(&etat_runs);
            r.demander_plusieurs(
                &["cadeau/boulon".into(), "cadeau/socle".into()],
                Declencheur::Enregistrement,
                Instant::now() + Duration::from_secs(60),
            );
        }
        fs::remove_dir_all(racine.join("pieces/cadeau")).unwrap();
        let avant_arret = rafraichir(app.handle());
        let lot_disparu = avant_arret
            .pieces
            .iter()
            .find(|p| p.nom == "cadeau")
            .unwrap();
        assert!(lot_disparu.disparue);
        assert_eq!(lot_disparu.genre, GenreEntree::Lot);
        assert!(lot_disparu.affichage.arreter);
        assert!(!lot_disparu.affichage.generer);
        assert!(matches!(
            lot_disparu.affichage.etat,
            EtatAffiche::EnCours | EtatAffiche::EnAttente
        ));
        assert_eq!(lot_disparu.pieces.len(), 2);
        assert!(avant_arret.run_en_vue());
        // arreter sur une sous-pièce du lot disparu ne retire qu'elle.
        assert_eq!(
            arreter(
                app.state(),
                app.state(),
                app.state(),
                "cadeau/boulon".into()
            ),
            Ok(())
        );
        {
            let file = verrouiller(&app.state::<Mutex<Runs>>()).file();
            assert!(file.demande("cadeau/boulon").is_none());
            assert!(file.demande("cadeau/socle").is_some());
        }
        assert_eq!(
            arreter(app.state(), app.state(), app.state(), "cadeau".into()),
            Ok(())
        );
        let file = verrouiller(&app.state::<Mutex<Runs>>()).file();
        assert!(file.demande("cadeau/boulon").is_none());
        assert!(file.demande("cadeau/socle").is_none());
        let apres_arret = rafraichir(app.handle());
        let lot_arrete = apres_arret
            .pieces
            .iter()
            .find(|p| p.nom == "cadeau")
            .unwrap();
        assert!(lot_arrete.disparue);
        assert!(!lot_arrete.affichage.arreter);
        assert!(!apres_arret.run_en_vue());

        fermer(app.handle());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn generer_et_arreter_gerent_lot_et_sous_piece_presents() {
        let racine = depot("lot-generer-arreter");
        for sous in ["boulon", "socle"] {
            fs::create_dir_all(racine.join(format!("pieces/cadeau/{sous}"))).unwrap();
            fs::write(
                racine.join(format!("pieces/cadeau/{sous}/piece.py")),
                "PAS = 10.0\n",
            )
            .unwrap();
        }
        script(&racine.join("faux-generer"), "exec sleep 60");
        let reg = Reglage {
            commande: Commande {
                programme: racine.join("faux-generer"),
                arguments: Vec::new(),
            },
            ..reglage(&racine)
        };
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reg).unwrap();

        // generer sur un lot enfile ses sous-pièces : la première démarre, la seconde attend.
        generer(app.state(), app.state(), "cadeau".into()).unwrap();
        attendre_que(
            || {
                let file = verrouiller(&app.state::<Mutex<Runs>>()).file();
                file.demande("cadeau/boulon") == Some(ide::runs::Demande::Lance)
                    && file.demande("cadeau/socle") == Some(ide::runs::Demande::EnAttente)
            },
            "lot enfilé dans Runs",
        );

        // arreter sur une sous-pièce ne retire qu'elle et laisse la seconde tourner.
        arreter(
            app.state(),
            app.state(),
            app.state(),
            "cadeau/boulon".into(),
        )
        .unwrap();
        attendre_que(
            || {
                let file = verrouiller(&app.state::<Mutex<Runs>>()).file();
                file.demande("cadeau/boulon").is_none()
                    && file.demande("cadeau/socle") == Some(ide::runs::Demande::Lance)
            },
            "seule la sous-pièce ciblée s'arrête",
        );

        // arreter sur la seconde sous-pièce vide la file.
        arreter(app.state(), app.state(), app.state(), "cadeau/socle".into()).unwrap();
        attendre_que(
            || {
                let file = verrouiller(&app.state::<Mutex<Runs>>()).file();
                file.demande("cadeau/socle").is_none()
            },
            "seconde sous-pièce arrêtée",
        );

        // generer sur une sous-pièce seule n'enfile qu'elle.
        generer(app.state(), app.state(), "cadeau/socle".into()).unwrap();
        attendre_que(
            || {
                let file = verrouiller(&app.state::<Mutex<Runs>>()).file();
                file.demande("cadeau/socle") == Some(ide::runs::Demande::Lance)
                    && file.demande("cadeau/boulon").is_none()
            },
            "sous-pièce seule lancée",
        );
        arreter(app.state(), app.state(), app.state(), "cadeau/socle".into()).unwrap();
        attendre_que(
            || {
                verrouiller(&app.state::<Mutex<Runs>>())
                    .file()
                    .demande("cadeau/socle")
                    .is_none()
            },
            "file vidée avant test arrêt lot",
        );

        // arreter sur un lot présent stoppe toutes ses sous-pièces.
        generer(app.state(), app.state(), "cadeau".into()).unwrap();
        attendre_que(
            || {
                let file = verrouiller(&app.state::<Mutex<Runs>>()).file();
                file.demande("cadeau/boulon") == Some(ide::runs::Demande::Lance)
                    && file.demande("cadeau/socle") == Some(ide::runs::Demande::EnAttente)
            },
            "lot relancé",
        );
        arreter(app.state(), app.state(), app.state(), "cadeau".into()).unwrap();
        attendre_que(
            || {
                let file = verrouiller(&app.state::<Mutex<Runs>>()).file();
                file.demande("cadeau/boulon").is_none() && file.demande("cadeau/socle").is_none()
            },
            "toutes les sous-pièces du lot arrêtées",
        );

        fermer(app.handle());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn arreter_et_photographier_lot_disparu_avec_run_externe() {
        let racine = depot("lot-disparu-externe");
        fs::create_dir_all(racine.join("pieces/cadeau/boulon")).unwrap();
        fs::write(racine.join("pieces/cadeau/boulon/piece.py"), "PAS = 10.0\n").unwrap();
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();

        let (ouvert, _) = ouvrir_terminal(app.handle(), "cadeau", (80, 24));
        assert_eq!(ouvert, Ok(()));

        // Run externe en cours sur out/cadeau/boulon avec groupe interdit (celui du processus).
        let groupe = unsafe { libc::getpgrp() };
        let mut en_cours: serde_json::Value =
            serde_json::from_slice(&fs::read(fixtures().join("en_cours.json")).unwrap()).unwrap();
        en_cours["log"] = "cadeau/boulon.log".into();
        en_cours["groupe"] = groupe.into();
        en_cours["empreintes"] = serde_json::json!({ "pieces/cadeau/boulon/piece.py": "ab" });
        fs::create_dir_all(racine.join("out/cadeau")).unwrap();
        fs::write(racine.join("out/cadeau/boulon.json"), en_cours.to_string()).unwrap();
        let verrou = fs::File::options()
            .create(true)
            .append(true)
            .open(racine.join("out/cadeau/boulon.lock"))
            .unwrap();
        verrou.lock().unwrap();

        fs::remove_dir_all(racine.join("pieces/cadeau")).unwrap();
        let vu = rafraichir(app.handle());
        let lot = vu.pieces.iter().find(|p| p.nom == "cadeau").unwrap();
        assert!(lot.disparue);
        assert_eq!(lot.genre, GenreEntree::Lot);
        assert_eq!(lot.affichage.etat, EtatAffiche::EnCours);
        assert!(lot.affichage.externe);
        assert!(lot.affichage.arreter);
        assert!(!lot.affichage.generer);
        assert!(vu.run_en_vue());
        assert_eq!(lot.pieces.len(), 1);
        let sous = &lot.pieces[0];
        assert!(sous.disparue);
        assert!(!sous.affichage.generer);
        assert!(sous.export.is_none());
        assert!(sous.cotes.is_none());
        assert_eq!(sous.cle_terminal, "cadeau");

        assert_eq!(
            arreter(
                app.state(),
                app.state(),
                app.state(),
                "cadeau/boulon".into()
            ),
            Err(ErreurDeCommande::Arret(RefusDArret::GroupeInterdit(
                i64::from(groupe)
            )))
        );
        assert_eq!(
            arreter(app.state(), app.state(), app.state(), "cadeau".into()),
            Err(ErreurDeCommande::Arret(RefusDArret::GroupeInterdit(
                i64::from(groupe)
            )))
        );

        drop(verrou);
        fermer(app.handle());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn terminal_ouvrir_refuse_noms_trop_longs_et_sous_pieces() {
        let racine = depot("terminal-nom-long");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();

        let cas = [
            "a".repeat(inventaire::NOM_MAX + 1),
            "../".repeat(30),
            format!("{}/{}", "a".repeat(40), "b".repeat(40)),
            "cadeau/boulon".to_owned(),
        ];
        for nom in &cas {
            for (rattacher, colonnes, lignes) in [(true, 80, 24), (false, 80, 24), (true, 0, 0)] {
                let (canal_test, _) = canal();
                let res = tauri::async_runtime::block_on(terminal_ouvrir(
                    app.handle().clone(),
                    app.handle().state(),
                    app.handle().state(),
                    nom.clone(),
                    canal_test,
                    colonnes,
                    lignes,
                    rattacher,
                    None,
                ));
                assert_eq!(
                    res,
                    Err(ErreurDeCommande::NomInvalide(nom.clone())),
                    "nom={nom:?} rattacher={rattacher} taille=({colonnes},{lignes})"
                );
            }
        }

        // Même quand les terminaux sont indisponibles, NomInvalide prime.
        fs::create_dir_all(racine.join("config")).unwrap();
        let verrou_pris = fs::File::options()
            .create(true)
            .append(true)
            .open(racine.join("config/autre.lock"))
            .unwrap();
        verrou_pris.lock().unwrap();
        let app2 = tauri::test::mock_app();
        let mut reg2 = reglage(&racine);
        reg2.verrou = Some(racine.join("config/autre.lock"));
        preparer(app2.handle(), &racine, reg2).unwrap();
        let trop_long = "a".repeat(inventaire::NOM_MAX + 1);
        let (canal_indispo, _) = canal();
        let res = tauri::async_runtime::block_on(terminal_ouvrir(
            app2.handle().clone(),
            app2.handle().state(),
            app2.handle().state(),
            trop_long.clone(),
            canal_indispo,
            80,
            24,
            true,
            None,
        ));
        assert_eq!(res, Err(ErreurDeCommande::NomInvalide(trop_long)));

        fermer(app2.handle());
        drop(verrou_pris);
        fermer(app.handle());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn sous_pieces_disparues_filtre_symlinks_dossiers_et_cles_invalides() {
        let racine = depot("sous-disparues-filtre");
        let sortie = racine.join("out");
        let ailleurs = racine.join("ailleurs");
        fs::create_dir_all(sortie.join("cadeau")).unwrap();
        fs::create_dir_all(&ailleurs).unwrap();
        fs::write(ailleurs.join("secret.json"), "{}").unwrap();

        fs::write(sortie.join("cadeau/valide.json"), "{}").unwrap();
        fs::write(sortie.join("cadeau/Mauvais.json"), "{}").unwrap();
        fs::write(sortie.join("cadeau/note.txt"), "").unwrap();
        fs::create_dir_all(sortie.join("cadeau/dir.json")).unwrap();
        let tube = sortie.join("cadeau/tube.json");
        let chemin_tube = std::ffi::CString::new(tube.to_str().unwrap()).unwrap();
        // SAFETY : chemin terminé par un zéro, valide pendant l'appel.
        assert_eq!(unsafe { libc::mkfifo(chemin_tube.as_ptr(), 0o600) }, 0);
        symlink(
            ailleurs.join("secret.json"),
            sortie.join("cadeau/piege.json"),
        )
        .unwrap();
        symlink(&ailleurs, sortie.join("lot_lie")).unwrap();
        let sortie_liee = racine.join("out_lien");
        symlink(&sortie, &sortie_liee).unwrap();

        let cles = [
            "cadeau",
            "cadeau/en_file",
            "cadeau/valide",
            "cadeau/Mauvais",
            "cadeau/../x",
            "cadeau_bis/autre",
            "autre/x",
        ];
        assert_eq!(
            sous_pieces_disparues(&sortie, "cadeau", cles),
            vec!["cadeau/en_file", "cadeau/valide"]
        );
        assert_eq!(
            sous_pieces_disparues(&sortie, "cadeau/valide", cles),
            Vec::<String>::new()
        );
        assert_eq!(
            sous_pieces_disparues(&sortie_liee, "cadeau", std::iter::empty::<&str>()),
            Vec::<String>::new()
        );
        assert_eq!(
            sous_pieces_disparues(&sortie, "lot_lie", std::iter::empty::<&str>()),
            Vec::<String>::new()
        );

        // Un lot disparu sans out/<lot>/*.json mais avec une erreur de lancement est vu par photographier.
        let mut file = FileDesRuns::default();
        file.erreurs
            .insert("fantome/boulon".to_owned(), "uv introuvable".to_owned());
        let mut terminaux = EtatDesTerminaux::default();
        terminaux
            .vies
            .insert("fantome".to_owned(), ide::terminal::Vie::Agy);
        let vu = photographier(&racine, &file, false, &terminaux);
        let lot = vu.pieces.iter().find(|p| p.nom == "fantome").unwrap();
        assert!(lot.disparue);
        assert_eq!(lot.genre, GenreEntree::Lot);
        assert_eq!(lot.lancement.as_deref(), Some("uv introuvable"));
        assert_eq!(lot.pieces.len(), 1);
        assert_eq!(lot.pieces[0].nom, "fantome/boulon");

        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn racine_disparue_active_avec_out_lot_residuel_reste_arretable_et_visible() {
        let racine = depot("racine-active-residuel");
        fs::create_dir_all(racine.join("pieces/boite")).unwrap();
        fs::write(racine.join("pieces/boite/piece.py"), "PAS = 10.0\n").unwrap();
        // Fichier résiduel d'un ancien lot converti en pièce seule.
        fs::create_dir_all(racine.join("out/boite")).unwrap();
        fs::write(
            racine.join("out/boite/ancien.json"),
            fs::read(fixtures().join("ok.json")).unwrap(),
        )
        .unwrap();

        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let (ouvert, _) = ouvrir_terminal(app.handle(), "boite", (80, 24));
        assert_eq!(ouvert, Ok(()));
        {
            let etat_runs = app.state::<Mutex<Runs>>();
            let mut r = verrouiller(&etat_runs);
            // Clé historique inactive d'un ancien sous-élément + demande active sur la racine.
            let _ = r.arreter("boite/ancien", Instant::now(), &[]);
            r.demander(
                "boite",
                Declencheur::Enregistrement,
                Instant::now() + Duration::from_secs(60),
            );
        }
        fs::remove_dir_all(racine.join("pieces/boite")).unwrap();

        let vu = rafraichir(app.handle());
        let boite = vu.pieces.iter().find(|p| p.nom == "boite").unwrap();
        assert!(boite.disparue);
        assert_eq!(boite.genre, GenreEntree::Piece);
        assert!(matches!(
            boite.affichage.etat,
            EtatAffiche::EnCours | EtatAffiche::EnAttente
        ));
        assert!(vu.run_en_vue());
        assert_eq!(
            arreter(app.state(), app.state(), app.state(), "boite".into()),
            Ok(())
        );
        assert!(
            verrouiller(&app.state::<Mutex<Runs>>())
                .file()
                .demande("boite")
                .is_none()
        );

        // Erreur de lancement sur racine disparue + out/<nom>/*.json résiduel : reste Piece.
        let mut file_err = FileDesRuns::default();
        file_err
            .erreurs
            .insert("boite".to_owned(), "uv introuvable".to_owned());
        let mut terms_err = EtatDesTerminaux::default();
        terms_err
            .vies
            .insert("boite".to_owned(), ide::terminal::Vie::Agy);
        let vu_err = photographier(&racine, &file_err, false, &terms_err);
        let b_err = vu_err.pieces.iter().find(|p| p.nom == "boite").unwrap();
        assert_eq!(b_err.genre, GenreEntree::Piece);
        assert_eq!(b_err.lancement.as_deref(), Some("uv introuvable"));

        fermer(app.handle());
        fs::remove_dir_all(racine).unwrap();

        // Run externe sur racine disparue absente de Runs.pieces + clé historique et out/<nom>/*.json résiduel.
        let racine2 = depot("racine-externe-residuel");
        fs::create_dir_all(racine2.join("pieces/boite")).unwrap();
        fs::write(racine2.join("pieces/boite/piece.py"), "PAS = 10.0\n").unwrap();
        fs::create_dir_all(racine2.join("out/boite")).unwrap();
        fs::write(
            racine2.join("out/boite/ancien.json"),
            fs::read(fixtures().join("ok.json")).unwrap(),
        )
        .unwrap();
        let app2 = tauri::test::mock_app();
        preparer(app2.handle(), &racine2, reglage(&racine2)).unwrap();
        let (ouvert2, _) = ouvrir_terminal(app2.handle(), "boite", (80, 24));
        assert_eq!(ouvert2, Ok(()));
        {
            let etat_runs = app2.state::<Mutex<Runs>>();
            let mut r = verrouiller(&etat_runs);
            let _ = r.arreter("boite/ancien", Instant::now(), &[]);
        }
        let groupe = unsafe { libc::getpgrp() };
        let mut en_cours: serde_json::Value =
            serde_json::from_slice(&fs::read(fixtures().join("en_cours.json")).unwrap()).unwrap();
        en_cours["log"] = "boite.log".into();
        en_cours["groupe"] = groupe.into();
        en_cours["empreintes"] = serde_json::json!({ "pieces/boite/piece.py": "ab" });
        fs::write(racine2.join("out/boite.json"), en_cours.to_string()).unwrap();
        let verrou = fs::File::options()
            .create(true)
            .append(true)
            .open(racine2.join("out/boite.lock"))
            .unwrap();
        verrou.lock().unwrap();
        fs::remove_dir_all(racine2.join("pieces/boite")).unwrap();

        let vu_ext = rafraichir(app2.handle());
        let b_ext = vu_ext.pieces.iter().find(|p| p.nom == "boite").unwrap();
        assert!(b_ext.disparue);
        assert_eq!(b_ext.genre, GenreEntree::Piece);
        assert_eq!(b_ext.affichage.etat, EtatAffiche::EnCours);
        assert!(b_ext.affichage.externe);
        assert!(b_ext.affichage.arreter);
        assert!(vu_ext.run_en_vue());
        assert_eq!(
            arreter(app2.state(), app2.state(), app2.state(), "boite".into()),
            Err(ErreurDeCommande::Arret(RefusDArret::GroupeInterdit(
                i64::from(groupe)
            )))
        );

        drop(verrou);
        fermer(app2.handle());
        fs::remove_dir_all(racine2).unwrap();
    }

    #[test]
    fn terminal_ouvrir_nouvelle_passe_l_amorce_et_l_ignore_au_rattachement() {
        let racine = depot("terminal-nouvelle");
        let app = tauri::test::mock_app();
        preparer(app.handle(), &racine, reglage(&racine)).unwrap();
        let (canal_ouvrir, reception) = canal();
        let ouvert = tauri::async_runtime::block_on(terminal_ouvrir(
            app.handle().clone(),
            app.handle().state(),
            app.handle().state(),
            "exemple".to_owned(),
            canal_ouvrir,
            80,
            24,
            false,
            Some(true),
        ));
        assert_eq!(ouvert, Ok(()));
        let mut lu = String::new();
        let fin = Instant::now() + Duration::from_secs(5);
        while !lu.contains("/nouvelle-piece") && Instant::now() < fin {
            if let Ok(octets) = reception.recv_timeout(Duration::from_millis(100)) {
                lu.push_str(&String::from_utf8_lossy(&octets));
            }
        }
        assert!(
            lu.contains("--no-server -i /nouvelle-piece"),
            "reçu : {lu:?}"
        );
        // Un rattachement avec nouvelle: true ne relance rien et rend le lot vide sans vivant.
        let (canal_rattacher, recu_rattacher) = canal();
        let rattache = tauri::async_runtime::block_on(terminal_ouvrir(
            app.handle().clone(),
            app.handle().state(),
            app.handle().state(),
            "neuve".to_owned(),
            canal_rattacher,
            80,
            24,
            true,
            Some(true),
        ));
        assert_eq!(rattache, Ok(()));
        assert_eq!(
            recu_rattacher.recv_timeout(Duration::from_secs(2)),
            Ok(Vec::new())
        );
        fermer(app.handle());
        fs::remove_dir_all(racine).unwrap();
    }
}
