//! Colle Tauri : les commandes de `COMMANDES`, l'événement `affichage` poussé à chaque
//! changement, la portée du protocole asset (`<racine>/out/`), les fils de surveillance et des
//! runs.

use ide::affichage::{Affichage, EtatAffiche, affichage};
use ide::bambu::{self, Lanceur, RefusBambu};
use ide::cotes::{self, Demande, Lecture, RefusDeCote, Retour};
use ide::etat;
use ide::inventaire::{Filiere, inventaire, nom_valide};
use ide::preferences::{self, Preferences};
use ide::runs::{Commande, Declencheur, FileDesRuns, Fin, Issue, Journal, RefusDArret, Runs};
use ide::surveillance::{Cible, Surveillance};
use ide::terminal::{self, Lancement, Terminal, Terminaux};
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use tauri::ipc::{Channel, InvokeResponseBody};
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
    /// Le dernier run voulu n'a pas pu partir (« uv introuvable ») ; effacé à la demande suivante.
    pub lancement: Option<String>,
    /// Les cotes de la source, `None` sans source unique lisible.
    pub cotes: Option<Lecture>,
    /// L'export qu'ouvre Bambu Studio, relatif à `out/` ; `None` sans rendu réussi.
    pub export: Option<String>,
}

/// Tout ce que l'écran montre ; `sortie` : chemin absolu de `out/`, base du protocole asset ;
/// `bambu` : Bambu Studio trouvé.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Atelier {
    pub sortie: String,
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
            )
        })
    }
}

/// Lit l'inventaire, l'état et le verrou de chaque pièce, et en déduit l'affichage et l'export.
pub fn photographier(racine: &Path, file: &FileDesRuns, bambu: bool) -> Atelier {
    let sortie = racine.join("out");
    let trouve = inventaire(racine);
    let pieces = trouve
        .pieces
        .into_iter()
        .map(|piece| {
            let (lu, verrou) = etat::lire_avec_verrou(racine, &sortie, &piece.nom);
            let vu = affichage(&lu, verrou, file.demande(&piece.nom));
            PieceAffichee {
                export: bambu::export(&lu, &vu, piece.filiere),
                affichage: vu,
                lancement: file.erreur(&piece.nom).map(str::to_owned),
                cotes: cotes::lire(racine, &piece.nom),
                nom: piece.nom,
                filiere: piece.filiere,
            }
        })
        .collect();
    Atelier {
        sortie: sortie.to_string_lossy().into_owned(),
        pieces,
        ecartes: trouve.ecartes,
        bambu,
    }
}

/// Le dernier `Atelier` envoyé à l'écran, et Bambu Studio tel que trouvé au démarrage.
pub struct Ecran {
    racine: PathBuf,
    atelier: Atelier,
    bambu: Option<Lanceur>,
}

/// Ce que l'appli lance, où elle note ses runs et où elle garde les préférences de l'écran ; les
/// tests y mettent un faux `generer` et un dossier jetable.
pub struct Reglage {
    pub commande: Commande,
    pub journal: Option<Journal>,
    pub preferences: Option<PathBuf>,
    /// Cherche Bambu Studio ; appelée hors du fil principal, la fenêtre ne l'attend pas.
    pub chercher_bambu: Box<dyn FnOnce() -> Option<Lanceur> + Send>,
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
    SansTerminal(String),
    Terminal(String),
}

impl fmt::Display for ErreurDeCommande {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErreurDeCommande::NomInvalide(nom) => write!(f, "nom de pièce invalide : {nom:?}"),
            ErreurDeCommande::PieceInconnue(nom) => write!(f, "pièce inconnue : {nom}"),
            ErreurDeCommande::Arret(refus) => write!(f, "rien à arrêter : {refus}"),
            ErreurDeCommande::Cote(refus) => write!(f, "{refus}"),
            ErreurDeCommande::Preferences(raison) => {
                write!(f, "préférences non enregistrées : {raison}")
            }
            ErreurDeCommande::Bambu(refus) => write!(f, "{refus}"),
            ErreurDeCommande::SansTerminal(nom) => write!(f, "aucun terminal ouvert pour {nom}"),
            ErreurDeCommande::Terminal(raison) => write!(f, "terminal : {raison}"),
        }
    }
}

impl Serialize for ErreurDeCommande {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Le nom venu de l'écran, validé par la règle de nom puis trouvé dans l'inventaire.
fn verifier(racine: &Path, nom: &str) -> Result<(), ErreurDeCommande> {
    if !nom_valide(nom) {
        return Err(ErreurDeCommande::NomInvalide(nom.to_owned()));
    }
    if !inventaire(racine).pieces.iter().any(|p| p.nom == nom) {
        return Err(ErreurDeCommande::PieceInconnue(nom.to_owned()));
    }
    Ok(())
}

fn verrouiller<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// L'atelier tel qu'affiché : l'écran l'appelle à son chargement, puis suit l'événement.
#[tauri::command]
pub fn atelier(ecran: State<'_, Mutex<Ecran>>) -> Atelier {
    verrouiller(&ecran).atelier.clone()
}

/// Générer : un run de la pièce, lancé par le fil des runs. Pendant un run de l'appli, rien de
/// plus ; derrière un run de terminal, un seul attend.
#[tauri::command]
pub fn generer(
    runs: State<'_, Mutex<Runs>>,
    pilote: State<'_, Pilote>,
    nom: String,
) -> Result<(), ErreurDeCommande> {
    let mut runs = verrouiller(&runs);
    verifier(runs.racine(), &nom)?;
    runs.demander(&nom, Declencheur::Bouton, Instant::now());
    drop(runs);
    pilote.reveiller();
    Ok(())
}

/// Arrêter : le run de l'appli, ou celui d'un terminal qu'admet la garde `groupe_a_signaler`.
#[tauri::command]
pub fn arreter(
    runs: State<'_, Mutex<Runs>>,
    pilote: State<'_, Pilote>,
    nom: String,
) -> Result<(), ErreurDeCommande> {
    let mut runs = verrouiller(&runs);
    verifier(runs.racine(), &nom)?;
    runs.arreter(&nom, Instant::now())
        .map_err(ErreurDeCommande::Arret)?;
    drop(runs);
    pilote.reveiller();
    Ok(())
}

/// Écrit une cote littérale dans la source de la pièce, si le fichier est encore celui dont
/// l'écran a reçu l'empreinte ; la seule commande qui écrit dans le dépôt.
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
    verifier(&racine, &nom)?;
    let demande = Demande {
        constante,
        ligne,
        empreinte,
        saisie,
    };
    cotes::ecrire(&racine, &nom, &demande).map_err(ErreurDeCommande::Cote)
}

/// Les préférences à l'ouverture : la dernière pièce affichée, ou la plus récemment modifiée si
/// elle a disparu ; fichier absent ou illisible, les défauts.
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
    preferences::a_ouvrir(lues, &racine, &inventaire(&racine).pieces)
}

/// Note la pièce affichée et le dépli des vues ; une pièce hors de l'inventaire est refusée.
#[tauri::command]
pub fn noter_preferences(
    runs: State<'_, Mutex<Runs>>,
    fichier: State<'_, FichierDePreferences>,
    preferences: Preferences,
) -> Result<(), ErreurDeCommande> {
    let racine = verrouiller(&runs).racine().to_path_buf();
    if let Some(nom) = &preferences.derniere_piece {
        verifier(&racine, nom)?;
    }
    let fichier = verrouiller(&fichier.0);
    let chemin = fichier.as_deref().ok_or_else(|| {
        ErreurDeCommande::Preferences("dossier de configuration introuvable".to_owned())
    })?;
    preferences::ecrire(chemin, &preferences)
        .map_err(|e| ErreurDeCommande::Preferences(e.to_string()))
}

/// Ouvre l'export de la pièce dans Bambu Studio. L'écran ne donne que le nom : le fichier est
/// l'export de l'atelier affiché, validé dans `out/<nom>/` avant le lancement.
#[tauri::command]
pub fn ouvrir_bambu(ecran: State<'_, Mutex<Ecran>>, nom: String) -> Result<(), ErreurDeCommande> {
    let (racine, lanceur, export) = {
        let ecran = verrouiller(&ecran);
        let export = ecran
            .atelier
            .pieces
            .iter()
            .find(|p| p.nom == nom)
            .and_then(|p| p.export.clone());
        (ecran.racine.clone(), ecran.bambu.clone(), export)
    };
    verifier(&racine, &nom)?;
    let lanceur = lanceur.ok_or(ErreurDeCommande::Bambu(RefusBambu::Introuvable))?;
    let export = export.ok_or(ErreurDeCommande::Bambu(RefusBambu::PasDExport))?;
    let fichier =
        bambu::valider(&racine.join("out"), &nom, &export).map_err(ErreurDeCommande::Bambu)?;
    bambu::lancer(&lanceur, &fichier).map_err(ErreurDeCommande::Bambu)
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

/// `PATH` du shell interactif, capté au premier terminal ouvert ; `None` si le shell s'est tu.
static PATH_DU_SHELL: OnceLock<Option<OsString>> = OnceLock::new();

/// Ouvre le terminal de la pièce à la taille de sa zone, ou rattache sa sortie à ce `canal` et
/// lui redonne cette taille s'il vit déjà. Rust choisit le programme : `claude` sur la session
/// de la pièce, puis le shell ; le shell seul sans `claude`.
#[tauri::command]
pub async fn terminal_ouvrir(
    ecran: State<'_, Mutex<Ecran>>,
    terminaux: State<'_, Mutex<Terminaux>>,
    nom: String,
    canal: Channel,
    colonnes: u16,
    lignes: u16,
) -> Result<(), ErreurDeCommande> {
    let sortie = move || -> terminal::Sortie {
        let canal = canal.clone();
        Box::new(move |octets| {
            let _ = canal.send(InvokeResponseBody::Raw(octets));
        })
    };
    if let Some(vivant) = verrouiller(&terminaux).vivant(&nom) {
        vivant.rattacher(sortie());
        let _ = vivant.taille(colonnes, lignes);
        return Ok(());
    }
    let racine = verrouiller(&ecran).racine.clone();
    verifier(&racine, &nom)?;
    let pour_lancer = nom.clone();
    let (premier, ensuite) =
        tauri::async_runtime::spawn_blocking(move || lancements(&racine, &pour_lancer))
            .await
            .map_err(|erreur| ErreurDeCommande::Terminal(erreur.to_string()))?;
    let mut terminaux = verrouiller(&terminaux);
    if let Some(vivant) = terminaux.vivant(&nom) {
        vivant.rattacher(sortie());
        let _ = vivant.taille(colonnes, lignes);
        return Ok(());
    }
    let ouvert = Terminal::ouvrir(&premier, ensuite, (colonnes, lignes), sortie())
        .map_err(|erreur| ErreurDeCommande::Terminal(erreur.to_string()))?;
    terminaux.0.insert(nom, ouvert);
    Ok(())
}

/// Programmes du terminal de la pièce : `claude` puis le shell, ou le shell seul. Capte le `PATH`
/// du shell au premier appel, jusqu'à 5 s.
fn lancements(racine: &Path, nom: &str) -> (Lancement, Option<Lancement>) {
    let shell = terminal::shell();
    let path = PATH_DU_SHELL
        .get_or_init(|| terminal::capter_path(&shell, terminal::DELAI_DU_SHELL))
        .clone();
    let environnement = terminal::environnement(std::env::vars_os(), path.as_deref(), nom);
    let dans_le_shell = Lancement {
        programme: shell,
        arguments: vec!["-i".into()],
        dossier: racine.to_path_buf(),
        environnement: environnement.clone(),
    };
    match path.as_deref().and_then(|p| terminal::trouver(p, "claude")) {
        Some(claude) => (
            Lancement {
                programme: claude,
                arguments: terminal::arguments_de_claude(nom),
                dossier: racine.to_path_buf(),
                environnement,
            },
            Some(dans_le_shell),
        ),
        None => (dans_le_shell, None),
    }
}

/// Frappes de l'écran vers le terminal de la pièce.
// shortcut: écriture sous le verrou, bloquante si le programme ne lit plus ; un fil écrivain par terminal avec la vie des terminaux.
#[tauri::command]
pub async fn terminal_ecrire(
    terminaux: State<'_, Mutex<Terminaux>>,
    nom: String,
    texte: String,
) -> Result<(), ErreurDeCommande> {
    let terminaux = verrouiller(&terminaux);
    let terminal = terminaux
        .vivant(&nom)
        .ok_or_else(|| ErreurDeCommande::SansTerminal(nom.clone()))?;
    terminal
        .ecrire(texte.as_bytes())
        .map_err(|erreur| ErreurDeCommande::Terminal(erreur.to_string()))
}

/// Taille de la zone du terminal, en cellules, propagée au programme.
#[tauri::command]
pub async fn terminal_taille(
    terminaux: State<'_, Mutex<Terminaux>>,
    nom: String,
    colonnes: u16,
    lignes: u16,
) -> Result<(), ErreurDeCommande> {
    let terminaux = verrouiller(&terminaux);
    let terminal = terminaux
        .vivant(&nom)
        .ok_or_else(|| ErreurDeCommande::SansTerminal(nom.clone()))?;
    terminal
        .taille(colonnes, lignes)
        .map_err(|erreur| ErreurDeCommande::Terminal(erreur.to_string()))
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
    let atelier = photographier(racine, &runs.file(), false);
    app.manage(Mutex::new(runs));
    app.manage(Mutex::new(Ecran {
        racine: racine.to_path_buf(),
        atelier,
        bambu: None,
    }));
    let (reveil, reception) = mpsc::channel();
    app.manage(Pilote {
        reveil,
        journal: reglage.journal,
    });
    app.manage(FichierDePreferences(Mutex::new(reglage.preferences)));
    app.manage(Mutex::new(Terminaux::default()));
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

/// À la fermeture de l'appli : ses runs s'arrêtent, chacun noté au journal.
pub fn fermer<R: Runtime>(app: &AppHandle<R>) {
    let (Some(runs), Some(pilote)) = (app.try_state::<Mutex<Runs>>(), app.try_state::<Pilote>())
    else {
        return;
    };
    let fins = verrouiller(&runs).fermer();
    pilote.noter(&fins);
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
pub fn rafraichir<R: Runtime>(app: &AppHandle<R>) {
    let etat = app.state::<Mutex<Ecran>>();
    let mut ecran = verrouiller(&etat);
    // Ordre des verrous : `Ecran`, puis `Runs`.
    let file = verrouiller(&app.state::<Mutex<Runs>>()).file();
    let nouveau = photographier(&ecran.racine, &file, ecran.bambu.is_some());
    if nouveau == ecran.atelier {
        return;
    }
    ecran.atelier = nouveau.clone();
    if let Err(erreur) = app.emit(EVENEMENT, nouveau) {
        eprintln!("ide : événement {EVENEMENT} non envoyé : {erreur}");
    }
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

    /// Réglage des tests : un `generer` introuvable, aucun journal, les préférences dans le dépôt
    /// jetable ; rien ne se lance vraiment.
    fn reglage(racine: &Path) -> Reglage {
        Reglage {
            commande: Commande {
                programme: racine.join("nulle-part/uv"),
                ..Commande::generer()
            },
            journal: None,
            preferences: Some(racine.join("config/preferences.json")),
            chercher_bambu: Box::new(|| None),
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
        let atelier = photographier(&racine, &FileDesRuns::default(), false);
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
        let atelier = photographier(&racine, &file, false);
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
            let obtenu = arreter(app.state(), app.state(), nom.to_owned()).unwrap_err();
            assert_eq!(obtenu.to_string(), refus);
        }
        assert_eq!(
            arreter(app.state(), app.state(), "exemple".to_owned()),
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
        };
        noter_preferences(app.state(), app.state(), notees.clone()).unwrap();
        assert_eq!(preferences::lire(&fichier), notees);
        assert_eq!(preferences(app.state(), app.state()), notees);
        let sans_piece = Preferences {
            derniere_piece: None,
            vues_depliees: false,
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
            }
        );
        fs::write(&fichier, "pas du JSON").unwrap();
        assert_eq!(
            preferences(app.state(), app.state()),
            Preferences {
                derniere_piece: Some("neuve".to_owned()),
                vues_depliees: false,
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
        let mut atelier =
            serde_json::to_value(photographier(&racine, &FileDesRuns::default(), false)).unwrap();
        atelier["sortie"] = "/depot/out".into();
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
        // L'empreinte d'un fichier que Claude aurait réécrit depuis la lecture.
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
}
