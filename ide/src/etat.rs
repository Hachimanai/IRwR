//! Lecture de `out/<nom>.json` (version 1, `docs/generer.md`), sonde du verrou `out/<nom>.lock`
//! et pièces « périmées » dont une empreinte ne correspond plus au fichier actuel.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions, TryLockError};
use std::io::{ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Seule version du schéma que l'appli sait lire ; une autre est refusée, jamais devinée.
pub const VERSION: u64 = 1;
/// Caractères hexadécimaux gardés du sha256 d'un état pour son jeton.
const JETON: usize = 16;

/// Champs de la version 1, tous présents dans chaque état, `null` quand ils n'ont pas de valeur.
const CHAMPS: [&str; 14] = [
    "version",
    "etat",
    "code",
    "debut",
    "fin",
    "groupe",
    "empreintes",
    "log",
    "message",
    "ecarts",
    "dimensions",
    "volume",
    "fichiers",
    "vues",
];

/// Dossiers du dépôt dont une empreinte peut nommer un fichier (`DOSSIERS_DEPENDANCES`).
pub(crate) const DOSSIERS_EMPREINTES: [&str; 2] = ["pieces", "commun"];

/// Noms d'état écrits par `generer` (`atelier/generer.py`, `atelier/controles.py`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NomEtat {
    #[serde(rename = "en cours")]
    EnCours,
    #[serde(rename = "OK")]
    Ok,
    #[serde(rename = "AVERTISSEMENT")]
    Avertissement,
    #[serde(rename = "ÉCHEC")]
    Echec,
    #[serde(rename = "erreur d'usage")]
    ErreurUsage,
    #[serde(rename = "interrompu")]
    Interrompu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Niveau {
    #[serde(rename = "ÉCHEC")]
    Echec,
    #[serde(rename = "AVERTISSEMENT")]
    Avertissement,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ecart {
    pub niveau: Niveau,
    pub message: String,
}

/// `{vue: [direction, haut]}` tiré de `VUES` (`atelier/rendu.py`).
pub type Vues = BTreeMap<String, [[f64; 3]; 2]>;

/// `out/<nom>.json`, version 1 ; seuls les champs nullables du contrat sont des `Option`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Etat {
    pub version: u64,
    pub etat: NomEtat,
    pub code: Option<i32>,
    pub debut: String,
    pub fin: Option<String>,
    pub groupe: i64,
    pub empreintes: BTreeMap<String, String>,
    pub log: String,
    pub message: Option<String>,
    pub ecarts: Vec<Ecart>,
    pub dimensions: Option<[Option<f64>; 3]>,
    pub volume: Option<f64>,
    pub fichiers: Vec<String>,
    pub vues: Option<Vues>,
    /// Empreinte courte du texte lu, hors contrat : distincte à chaque run, elle marque l'adresse
    /// des PNG et du STL.
    #[serde(skip)]
    pub jeton: String,
}

impl Etat {
    /// Le premier fichier écrit qui finit par `extension` (« .stl », « .step »), relatif à `out/`.
    pub fn fichier(&self, extension: &str) -> Option<&String> {
        self.fichiers.iter().find(|f| f.ends_with(extension))
    }
}

/// Pourquoi un fichier d'état n'est pas lu.
#[derive(Clone, Debug, PartialEq)]
pub enum Refus {
    Lecture(String),
    Json(String),
    Version(String),
    ChampManquant(&'static str),
    ChampInconnu(String),
    Chemin(String),
}

impl fmt::Display for Refus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refus::Lecture(erreur) => write!(f, "fichier illisible ({erreur})"),
            Refus::Json(erreur) => write!(f, "JSON invalide ({erreur})"),
            Refus::Version(version) => write!(f, "version {version} inconnue"),
            Refus::ChampManquant(champ) => write!(f, "champ manquant : {champ}"),
            Refus::ChampInconnu(champ) => write!(f, "champ inconnu : {champ}"),
            Refus::Chemin(chemin) => write!(f, "chemin hors du contrat : {chemin}"),
        }
    }
}

/// Ce que l'appli sait de l'état d'une pièce, prêt pour `affichage()`.
#[derive(Clone, Debug, PartialEq)]
pub enum EtatLu {
    /// `out/<nom>.json` n'existe pas : jamais généré.
    Absent,
    Illisible(Refus),
    /// `perimes` : fichiers des empreintes changés ou disparus depuis le run.
    Lu {
        etat: Box<Etat>,
        perimes: Vec<String>,
    },
}

/// Verrou `out/<nom>.lock` : tenu par un run de `generer`, ou libre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verrou {
    Tenu,
    Libre,
}

/// Lit le texte d'un état de la pièce `nom` : version, champs, puis chemins vérifiés.
pub fn analyser(texte: &[u8], nom: &str) -> Result<Etat, Refus> {
    let valeur: serde_json::Value =
        serde_json::from_slice(texte).map_err(|e| Refus::Json(e.to_string()))?;
    let objet = valeur
        .as_object()
        .ok_or_else(|| Refus::Json("objet attendu".to_owned()))?;
    let version = objet
        .get("version")
        .ok_or(Refus::ChampManquant("version"))?;
    if version.as_u64() != Some(VERSION) {
        return Err(Refus::Version(version.to_string()));
    }
    if let Some(champ) = CHAMPS.into_iter().find(|c| !objet.contains_key(*c)) {
        return Err(Refus::ChampManquant(champ));
    }
    if let Some(champ) = objet.keys().find(|c| !CHAMPS.contains(&c.as_str())) {
        return Err(Refus::ChampInconnu(champ.clone()));
    }
    let mut etat: Etat = serde_json::from_value(valeur).map_err(|e| Refus::Json(e.to_string()))?;
    verifier_les_chemins(&etat, nom)?;
    etat.jeton = empreinte(texte)[..JETON].to_owned();
    Ok(etat)
}

/// Les chemins de l'état restent ceux du contrat : `<nom>.log`, `<nom>/<fichier>`, et des
/// empreintes relatives sous `pieces/` ou `commun/`, sans `..`.
fn verifier_les_chemins(etat: &Etat, nom: &str) -> Result<(), Refus> {
    if etat.log != format!("{nom}.log") {
        return Err(Refus::Chemin(etat.log.clone()));
    }
    for fichier in &etat.fichiers {
        let valide = fichier
            .strip_prefix(&format!("{nom}/"))
            .is_some_and(composant_simple);
        if !valide {
            return Err(Refus::Chemin(fichier.clone()));
        }
    }
    for chemin in etat.empreintes.keys() {
        let mut composants = chemin.split('/');
        let valide = composants
            .next()
            .is_some_and(|d| DOSSIERS_EMPREINTES.contains(&d))
            && chemin.split('/').count() > 1
            && composants.all(composant_simple);
        if !valide {
            return Err(Refus::Chemin(chemin.clone()));
        }
    }
    Ok(())
}

fn composant_simple(composant: &str) -> bool {
    !composant.is_empty() && composant != "." && composant != ".." && !composant.contains('/')
}

/// Taille maximale d'un fichier d'état JSON, en octets (évite une lecture non bornée).
const TAILLE_MAX_ETAT: u64 = 1024 * 1024;

/// Lit `<sortie>/<nom>.json` sans bloquer sur un tube nommé ni suivre une taille excessive, et
/// compare ses empreintes aux fichiers de `racine`.
pub fn lire(racine: &Path, sortie: &Path, nom: &str) -> EtatLu {
    let chemin = sortie.join(format!("{nom}.json"));
    let ouvert = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&chemin)
    {
        Ok(fichier) => fichier,
        Err(e) if e.kind() == ErrorKind::NotFound => return EtatLu::Absent,
        Err(e) => return EtatLu::Illisible(Refus::Lecture(e.to_string())),
    };
    let meta = match ouvert.metadata() {
        Ok(meta) => meta,
        Err(e) => return EtatLu::Illisible(Refus::Lecture(e.to_string())),
    };
    if !meta.is_file() {
        return EtatLu::Illisible(Refus::Lecture("pas un fichier régulier".to_owned()));
    }
    if meta.len() > TAILLE_MAX_ETAT {
        return EtatLu::Illisible(Refus::Lecture("fichier trop gros".to_owned()));
    }
    let mut texte = Vec::new();
    if let Err(e) = ouvert.take(TAILLE_MAX_ETAT + 1).read_to_end(&mut texte) {
        return EtatLu::Illisible(Refus::Lecture(e.to_string()));
    }
    if texte.len() as u64 > TAILLE_MAX_ETAT {
        return EtatLu::Illisible(Refus::Lecture("fichier trop gros".to_owned()));
    }
    match analyser(&texte, nom) {
        Ok(etat) => {
            let perimes = perimes(&etat, racine);
            EtatLu::Lu {
                etat: Box::new(etat),
                perimes,
            }
        }
        Err(refus) => EtatLu::Illisible(refus),
    }
}

/// L'état et le verrou d'une pièce ; « en cours » au verrou libre se relit une fois, au cas où
/// le run vient de finir.
pub fn lire_avec_verrou(racine: &Path, sortie: &Path, nom: &str) -> (EtatLu, Verrou) {
    let verrou = || sonder_verrou(&sortie.join(format!("{nom}.lock")));
    let lu = lire(racine, sortie, nom);
    let libre = verrou() == Verrou::Libre;
    let en_cours = matches!(&lu, EtatLu::Lu { etat, .. } if etat.etat == NomEtat::EnCours);
    if en_cours && libre {
        return (lire(racine, sortie, nom), verrou());
    }
    (lu, if libre { Verrou::Libre } else { Verrou::Tenu })
}

/// Fichiers des empreintes dont le contenu actuel diffère, ou qui ont disparu.
pub fn perimes(etat: &Etat, racine: &Path) -> Vec<String> {
    etat.empreintes
        .iter()
        .filter(|(chemin, attendue)| {
            fs::read(racine.join(chemin.as_str()))
                .map(|octets| empreinte(&octets))
                .ok()
                .as_ref()
                != Some(*attendue)
        })
        .map(|(chemin, _)| chemin.clone())
        .collect()
}

/// sha256 en hexadécimal minuscule, comme `hashlib.sha256().hexdigest()`.
pub fn empreinte(octets: &[u8]) -> String {
    Sha256::digest(octets)
        .iter()
        .map(|octet| format!("{octet:02x}"))
        .collect()
}

/// Sonde le verrou sans le créer : ouvert en lecture sans attente, pris en partagé puis relâché.
/// Absent ou illisible, il compte comme libre.
pub fn sonder_verrou(chemin: &Path) -> Verrou {
    let ouvert = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(chemin);
    let fichier = match ouvert {
        Ok(fichier) => fichier,
        Err(e) => {
            crate::tracer_sauf_absent(chemin, &e);
            return Verrou::Libre;
        }
    };
    match fichier.try_lock_shared() {
        Err(TryLockError::WouldBlock) => Verrou::Tenu,
        Ok(()) => Verrou::Libre,
        Err(TryLockError::Error(e)) => {
            crate::tracer_une_fois(chemin, &e);
            Verrou::Libre
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{dossier_jetable, fixtures};
    use std::fs::File;

    fn exemple(nom: &str) -> Vec<u8> {
        fs::read(fixtures().join("etats").join(format!("{nom}.json"))).unwrap()
    }

    fn json(nom: &str) -> serde_json::Value {
        serde_json::from_slice(&exemple(nom)).unwrap()
    }

    fn analyser_valeur(valeur: &serde_json::Value) -> Result<Etat, Refus> {
        analyser(valeur.to_string().as_bytes(), "exemple")
    }

    #[test]
    fn chaque_exemple_commun_se_lit() {
        let mut vus = Vec::new();
        for entree in fs::read_dir(fixtures().join("etats")).unwrap() {
            let chemin = entree.unwrap().path();
            let etat = analyser(&fs::read(&chemin).unwrap(), "exemple")
                .unwrap_or_else(|refus| panic!("{} : {refus}", chemin.display()));
            vus.push(etat.etat);
        }
        assert_eq!(vus.len(), 8, "un exemple par état, trois ÉCHEC");
        for attendu in [
            NomEtat::EnCours,
            NomEtat::Ok,
            NomEtat::Avertissement,
            NomEtat::Echec,
            NomEtat::ErreurUsage,
            NomEtat::Interrompu,
        ] {
            assert!(vus.contains(&attendu), "aucun exemple {attendu:?}");
        }
    }

    #[test]
    fn les_champs_nullables_suivent_le_contrat() {
        let en_cours = analyser(&exemple("en_cours"), "exemple").unwrap();
        assert_eq!(en_cours.code, None);
        assert_eq!(en_cours.fin, None);
        assert_eq!(en_cours.vues, None);
        assert_eq!(en_cours.dimensions, None);
        assert_eq!(en_cours.empreintes.len(), 1);

        let ok = analyser(&exemple("ok"), "exemple").unwrap();
        assert_eq!(ok.code, Some(0));
        assert_eq!(ok.dimensions, Some([Some(20.0), Some(10.0), Some(10.0)]));
        assert_eq!(ok.vues.as_ref().map(BTreeMap::len), Some(10));
        assert_eq!(
            ok.vues.unwrap()["iso_avant_droite"],
            [[1.0, -1.3, 1.0], [0.0, 0.0, 1.0]]
        );
        assert!(ok.empreintes.contains_key("commun/jeux.py"));

        let exception = analyser(&exemple("echec_exception"), "exemple").unwrap();
        assert_eq!(exception.etat, NomEtat::Echec);
        assert_eq!(exception.volume, None);
        assert!(exception.fichiers.is_empty() && exception.ecarts.is_empty());

        let disparue = analyser(&exemple("echec_source_disparue"), "exemple").unwrap();
        assert!(disparue.empreintes.is_empty());

        let mut non_fini = json("ok");
        non_fini["dimensions"][1] = serde_json::Value::Null;
        let etat = analyser_valeur(&non_fini).unwrap();
        assert_eq!(etat.dimensions, Some([Some(20.0), None, Some(10.0)]));
    }

    #[test]
    fn un_champ_non_nullable_a_null_est_refuse() {
        for champ in [
            "etat",
            "debut",
            "groupe",
            "empreintes",
            "log",
            "ecarts",
            "fichiers",
        ] {
            let mut valeur = json("ok");
            valeur[champ] = serde_json::Value::Null;
            assert!(
                matches!(analyser_valeur(&valeur), Err(Refus::Json(_))),
                "{champ} à null"
            );
        }
    }

    #[test]
    fn un_texte_remplace_par_un_point_d_interrogation_se_lit_tel_quel() {
        let mut valeur = json("echec");
        valeur["message"] = "pieces/ex?mple/piece.py a levé une exception".into();
        valeur["empreintes"] = serde_json::json!({ "pieces/ex?mple/piece.py": "ab" });
        let etat = analyser_valeur(&valeur).unwrap();
        assert_eq!(
            etat.message.as_deref(),
            Some("pieces/ex?mple/piece.py a levé une exception")
        );
        assert!(etat.empreintes.contains_key("pieces/ex?mple/piece.py"));
    }

    #[test]
    fn une_version_inconnue_est_refusee() {
        for version in [serde_json::json!(2), serde_json::json!(0), "1".into()] {
            let mut valeur = json("ok");
            valeur["version"] = version.clone();
            assert_eq!(
                analyser_valeur(&valeur),
                Err(Refus::Version(version.to_string()))
            );
        }
        let mut sans_version = json("ok");
        sans_version.as_object_mut().unwrap().remove("version");
        assert_eq!(
            analyser_valeur(&sans_version),
            Err(Refus::ChampManquant("version"))
        );
    }

    #[test]
    fn un_champ_manquant_ou_inconnu_est_refuse() {
        for champ in CHAMPS.into_iter().filter(|c| *c != "version") {
            let mut valeur = json("en_cours");
            valeur.as_object_mut().unwrap().remove(champ);
            assert_eq!(analyser_valeur(&valeur), Err(Refus::ChampManquant(champ)));
        }
        let mut valeur = json("ok");
        valeur["nouveau"] = 1.into();
        assert_eq!(
            analyser_valeur(&valeur),
            Err(Refus::ChampInconnu("nouveau".to_owned()))
        );
        let mut niveau = json("avertissement");
        niveau["ecarts"][0]["niveau"] = "INFO".into();
        assert!(matches!(analyser_valeur(&niveau), Err(Refus::Json(_))));
    }

    #[test]
    fn un_texte_illisible_est_refuse() {
        for texte in [&b""[..], b"{", b"[]", b"\xff\xfe{}", &exemple("ok")[..100]] {
            assert!(matches!(analyser(texte, "exemple"), Err(Refus::Json(_))));
        }
    }

    #[test]
    fn un_chemin_hors_du_contrat_est_refuse() {
        let cas: [(&str, serde_json::Value); 9] = [
            ("log", "autre.log".into()),
            ("log", "../exemple.log".into()),
            ("fichiers", serde_json::json!(["autre/face.png"])),
            ("fichiers", serde_json::json!(["exemple/../secret"])),
            ("fichiers", serde_json::json!(["exemple/"])),
            ("fichiers", serde_json::json!(["/etc/passwd"])),
            ("empreintes", serde_json::json!({ "/etc/passwd": "ab" })),
            ("empreintes", serde_json::json!({ "pieces/../../x": "ab" })),
            (
                "empreintes",
                serde_json::json!({ "atelier/generer.py": "ab" }),
            ),
        ];
        for (champ, valeur) in cas {
            let mut etat = json("ok");
            etat[champ] = valeur.clone();
            assert!(
                matches!(analyser_valeur(&etat), Err(Refus::Chemin(_))),
                "{champ} = {valeur}"
            );
        }
        let mut sous_dossier = json("ok");
        sous_dossier["empreintes"] = serde_json::json!({ "pieces": "ab" });
        assert!(matches!(
            analyser_valeur(&sous_dossier),
            Err(Refus::Chemin(_))
        ));
    }

    #[test]
    fn les_dossiers_des_empreintes_sont_ceux_de_generer() {
        let generer = fs::read_to_string(fixtures().join("../../../atelier/generer.py")).unwrap();
        let ligne = generer
            .lines()
            .find(|l| l.starts_with("DOSSIERS_DEPENDANCES = ("))
            .expect("DOSSIERS_DEPENDANCES manque à atelier/generer.py");
        let dossiers: Vec<&str> = ligne.split('"').skip(1).step_by(2).collect();
        assert_eq!(dossiers, DOSSIERS_EMPREINTES);
    }

    #[test]
    fn l_empreinte_est_celle_de_hashlib() {
        assert_eq!(
            empreinte(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn perime_quand_une_empreinte_differe_ou_qu_un_fichier_disparait() {
        let racine = dossier_jetable("perimes");
        fs::create_dir_all(racine.join("pieces/exemple")).unwrap();
        fs::create_dir_all(racine.join("commun")).unwrap();
        fs::write(racine.join("pieces/exemple/piece.py"), "A = 1\n").unwrap();
        fs::write(racine.join("commun/jeux.py"), "J = 0.2\n").unwrap();
        let mut etat = analyser(&exemple("ok"), "exemple").unwrap();
        etat.empreintes = BTreeMap::from([
            ("pieces/exemple/piece.py".to_owned(), empreinte(b"A = 1\n")),
            ("commun/jeux.py".to_owned(), empreinte(b"J = 0.2\n")),
            ("commun/kit.py".to_owned(), empreinte(b"")),
        ]);
        assert_eq!(perimes(&etat, &racine), ["commun/kit.py"]);
        fs::write(racine.join("commun/kit.py"), "").unwrap();
        assert!(perimes(&etat, &racine).is_empty());
        fs::write(racine.join("commun/jeux.py"), "J = 0.3\n").unwrap();
        assert_eq!(perimes(&etat, &racine), ["commun/jeux.py"]);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn lire_distingue_absent_illisible_et_lu() {
        let racine = dossier_jetable("lire");
        let sortie = racine.join("out");
        fs::create_dir_all(&sortie).unwrap();
        assert_eq!(lire(&racine, &sortie, "exemple"), EtatLu::Absent);
        fs::write(sortie.join("exemple.json"), "{").unwrap();
        assert!(matches!(
            lire(&racine, &sortie, "exemple"),
            EtatLu::Illisible(Refus::Json(_))
        ));
        fs::write(
            sortie.join("exemple.json"),
            exemple("echec_source_disparue"),
        )
        .unwrap();
        let EtatLu::Lu { etat, perimes } = lire(&racine, &sortie, "exemple") else {
            panic!("état attendu");
        };
        assert_eq!(etat.etat, NomEtat::Echec);
        assert!(perimes.is_empty());
        fs::write(sortie.join("exemple.json"), exemple("ok")).unwrap();
        let EtatLu::Lu { perimes, .. } = lire(&racine, &sortie, "exemple") else {
            panic!("état attendu");
        };
        assert_eq!(perimes, ["commun/jeux.py", "pieces/exemple/piece.py"]);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn lire_avec_verrou_rend_l_etat_et_le_verrou() {
        let racine = dossier_jetable("lire-verrou");
        let sortie = racine.join("out");
        fs::create_dir_all(&sortie).unwrap();
        fs::write(sortie.join("exemple.json"), exemple("en_cours")).unwrap();
        let (lu, verrou) = lire_avec_verrou(&racine, &sortie, "exemple");
        assert!(matches!(lu, EtatLu::Lu { ref etat, .. } if etat.etat == NomEtat::EnCours));
        assert_eq!(verrou, Verrou::Libre);
        fs::write(sortie.join("exemple.lock"), "").unwrap();
        let tenu = File::open(sortie.join("exemple.lock")).unwrap();
        tenu.lock().unwrap();
        assert_eq!(
            lire_avec_verrou(&racine, &sortie, "exemple").1,
            Verrou::Tenu
        );
        drop(tenu);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_verrou_illisible_compte_libre_et_se_trace_une_fois() {
        use std::os::unix::fs::PermissionsExt;
        let racine = dossier_jetable("verrou-illisible");
        let verrou = racine.join("exemple.lock");
        fs::write(&verrou, "").unwrap();
        fs::set_permissions(&verrou, fs::Permissions::from_mode(0o000)).unwrap();
        if File::open(&verrou).is_ok() {
            eprintln!("sauté : un fichier en 000 reste lisible (super-utilisateur)");
        } else {
            assert_eq!(sonder_verrou(&verrou), Verrou::Libre);
            assert_eq!(sonder_verrou(&verrou), Verrou::Libre);
            let refus = std::io::Error::from(ErrorKind::PermissionDenied);
            assert!(
                !crate::tracer_une_fois(&verrou, &refus),
                "déjà tracée par la sonde"
            );
        }
        fs::set_permissions(&verrou, fs::Permissions::from_mode(0o644)).unwrap();
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_verrou_absent_ou_libre_se_lit_libre_sans_etre_cree() {
        let racine = dossier_jetable("verrou-libre");
        let verrou = racine.join("exemple.lock");
        assert_eq!(sonder_verrou(&verrou), Verrou::Libre);
        assert!(!verrou.exists(), "la sonde ne crée pas le verrou");
        fs::write(&verrou, "").unwrap();
        assert_eq!(sonder_verrou(&verrou), Verrou::Libre);
        let tenu = File::options().append(true).open(&verrou).unwrap();
        tenu.lock().unwrap();
        assert_eq!(sonder_verrou(&verrou), Verrou::Tenu);
        drop(tenu);
        assert_eq!(sonder_verrou(&verrou), Verrou::Libre);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_tube_nomme_a_la_place_du_verrou_ne_fige_pas_la_sonde() {
        let racine = dossier_jetable("verrou-tube");
        let verrou = racine.join("exemple.lock");
        let chemin = std::ffi::CString::new(verrou.to_str().unwrap()).unwrap();
        // SAFETY : chemin terminé par un zéro, valide pendant l'appel.
        assert_eq!(unsafe { libc::mkfifo(chemin.as_ptr(), 0o600) }, 0);
        let (envoi, reception) = std::sync::mpsc::channel();
        let sonde = verrou.clone();
        std::thread::spawn(move || envoi.send(sonder_verrou(&sonde)).unwrap());
        let lu = reception.recv_timeout(std::time::Duration::from_secs(2));
        assert_eq!(lu, Ok(Verrou::Libre), "sonde rendue sans écrivain au tube");
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn analyser_et_lire_acceptent_un_identifiant_de_sous_piece_et_refusent_traversee() {
        let mut valeur = json("ok");
        valeur["log"] = "cadeau/boulon.log".into();
        valeur["fichiers"] =
            serde_json::json!(["cadeau/boulon/boulon.step", "cadeau/boulon/face.png"]);
        valeur["empreintes"] =
            serde_json::json!({ "pieces/cadeau/boulon/piece.py": empreinte(b"A = 1\n") });
        let ok = analyser(valeur.to_string().as_bytes(), "cadeau/boulon").unwrap();
        assert_eq!(ok.log, "cadeau/boulon.log");
        assert_eq!(
            ok.fichier(".step").map(String::as_str),
            Some("cadeau/boulon/boulon.step")
        );

        let racine = dossier_jetable("etat-lot");
        let sortie = racine.join("out");
        fs::create_dir_all(racine.join("pieces/cadeau/boulon")).unwrap();
        fs::create_dir_all(sortie.join("cadeau")).unwrap();
        fs::write(racine.join("pieces/cadeau/boulon/piece.py"), "A = 1\n").unwrap();
        fs::write(sortie.join("cadeau/boulon.json"), valeur.to_string()).unwrap();
        let (lu, verrou) = lire_avec_verrou(&racine, &sortie, "cadeau/boulon");
        assert_eq!(verrou, Verrou::Libre);
        assert!(matches!(lu, EtatLu::Lu { ref perimes, .. } if perimes.is_empty()));
        fs::write(racine.join("pieces/cadeau/boulon/piece.py"), "A = 2\n").unwrap();
        assert!(matches!(
            lire(&racine, &sortie, "cadeau/boulon"),
            EtatLu::Lu { ref perimes, .. } if perimes == &["pieces/cadeau/boulon/piece.py"]
        ));
        fs::remove_dir_all(racine).unwrap();

        let mut mauvais = valeur.clone();
        mauvais["fichiers"] = serde_json::json!(["cadeau/boulon/../autre/a.step"]);
        assert!(matches!(
            analyser(mauvais.to_string().as_bytes(), "cadeau/boulon"),
            Err(Refus::Chemin(_))
        ));
    }

    #[test]
    fn lire_ne_bloque_pas_sur_un_tube_nomme_et_refuse_un_dossier() {
        let racine = dossier_jetable("lire-non-regulier");
        let sortie = racine.join("out");
        fs::create_dir_all(&sortie).unwrap();

        let tube = sortie.join("tube.json");
        let chemin = std::ffi::CString::new(tube.to_str().unwrap()).unwrap();
        // SAFETY : chemin terminé par un zéro, valide pendant l'appel.
        assert_eq!(unsafe { libc::mkfifo(chemin.as_ptr(), 0o600) }, 0);
        let (envoi, reception) = std::sync::mpsc::channel();
        let (r, s) = (racine.clone(), sortie.clone());
        std::thread::spawn(move || envoi.send(lire(&r, &s, "tube")).unwrap());
        let lu = reception
            .recv_timeout(std::time::Duration::from_secs(2))
            .expect("lire ne bloque pas sur un tube nommé");
        assert!(
            matches!(lu, EtatLu::Illisible(Refus::Lecture(ref m)) if m.contains("pas un fichier régulier")),
            "reçu : {lu:?}"
        );

        fs::create_dir_all(sortie.join("dossier.json")).unwrap();
        let lu_dossier = lire(&racine, &sortie, "dossier");
        assert!(
            matches!(lu_dossier, EtatLu::Illisible(Refus::Lecture(ref m)) if m.contains("pas un fichier régulier")),
            "reçu : {lu_dossier:?}"
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn lire_refuse_un_fichier_depassant_la_taille_max() {
        let racine = dossier_jetable("lire-trop-gros");
        let sortie = racine.join("out");
        fs::create_dir_all(&sortie).unwrap();
        // Borne exacte : acceptée si le JSON est valide.
        let mut exact = exemple("ok");
        assert!(exact.len() <= TAILLE_MAX_ETAT as usize);
        exact.resize(TAILLE_MAX_ETAT as usize, b' ');
        fs::write(sortie.join("exemple.json"), exact).unwrap();
        assert!(matches!(
            lire(&racine, &sortie, "exemple"),
            EtatLu::Lu { .. }
        ));

        let gros = vec![b' '; TAILLE_MAX_ETAT as usize + 1];
        fs::write(sortie.join("gros.json"), gros).unwrap();
        let lu = lire(&racine, &sortie, "gros");
        assert!(
            matches!(lu, EtatLu::Illisible(Refus::Lecture(ref m)) if m.contains("fichier trop gros")),
            "reçu : {lu:?}"
        );
        fs::remove_dir_all(racine).unwrap();
    }
}
