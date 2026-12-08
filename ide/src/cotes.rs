//! Les cotes d'une pièce : constantes `NOM = …` de la tête de `piece.py` ou `scene.py`, avant le
//! premier `def`, `class` ou décorateur de niveau module. Seul un nombre écrit sur une ligne se
//! réécrit, et seulement si le fichier n'a pas changé depuis sa lecture.

use crate::etat::empreinte;
use crate::inventaire::FICHIERS;
use serde::Serialize;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Une constante de la tête du fichier.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Cote {
    pub nom: String,
    /// Ligne de l'instruction, comptée depuis 1.
    pub ligne: usize,
    /// Le nombre tel qu'écrit, ou le texte de l'expression d'une constante calculée.
    pub texte: String,
    /// `NOM = nombre` sur une seule ligne : la seule forme éditable.
    pub litterale: bool,
}

/// Les cotes d'une pièce, avec l'empreinte du fichier lu : l'écriture la redemande.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Lecture {
    pub fichier: String,
    pub empreinte: String,
    pub cotes: Vec<Cote>,
}

/// Ce que l'écran demande d'écrire : la constante vue à sa ligne, dans le fichier d'empreinte
/// `empreinte`, et la saisie brute.
#[derive(Clone, Debug, PartialEq)]
pub struct Demande {
    pub constante: String,
    pub ligne: usize,
    pub empreinte: String,
    pub saisie: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Ecriture {
    #[serde(rename = "écrite")]
    Ecrite,
    /// Même valeur que le fichier : rien n'est écrit.
    #[serde(rename = "inchangée")]
    Inchangee,
}

#[derive(Debug, PartialEq)]
pub enum RefusDeCote {
    /// Le fichier n'est plus celui que l'écran a lu.
    ModifieAilleurs,
    SaisieInvalide(String),
    /// Aucune constante de ce nom à cette ligne de la tête.
    Introuvable {
        constante: String,
        ligne: usize,
    },
    Calculee(String),
    SansSource,
    DeuxSources,
    /// Le dossier de la pièce ou sa source est un lien symbolique.
    Lien(PathBuf),
    Disque(String),
}

impl fmt::Display for RefusDeCote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RefusDeCote::ModifieAilleurs => write!(f, "modifié ailleurs : rien écrit, relire"),
            RefusDeCote::SaisieInvalide(saisie) => write!(f, "saisie invalide : {saisie:?}"),
            RefusDeCote::Introuvable { constante, ligne } => {
                write!(f, "aucune constante {constante} à la ligne {ligne}")
            }
            RefusDeCote::Calculee(nom) => write!(f, "{nom} est calculée : lecture seule"),
            RefusDeCote::SansSource => write!(f, "ni piece.py ni scene.py"),
            RefusDeCote::DeuxSources => write!(f, "piece.py et scene.py à la fois"),
            RefusDeCote::Lien(chemin) => {
                write!(f, "lien symbolique refusé : {}", chemin.display())
            }
            RefusDeCote::Disque(erreur) => write!(f, "écriture impossible : {erreur}"),
        }
    }
}

impl From<io::Error> for RefusDeCote {
    fn from(erreur: io::Error) -> Self {
        RefusDeCote::Disque(erreur.to_string())
    }
}

/// Une constante trouvée, avec la place de son nombre dans le texte s'il est éditable.
struct Trouvee {
    cote: Cote,
    nombre: Option<Range<usize>>,
}

/// Une instruction qui commence en colonne 0 : son code, sans le commentaire final ;
/// `point_virgule` si un `;` la clôt : elle n'est alors pas éditable.
struct Instruction {
    debut: usize,
    fin: usize,
    ligne: usize,
    point_virgule: bool,
}

/// Les cotes de la tête de `source`.
pub fn cotes(source: &str) -> Vec<Cote> {
    lister(source).into_iter().map(|t| t.cote).collect()
}

fn lister(source: &str) -> Vec<Trouvee> {
    let mut trouvees = Vec::new();
    for instruction in instructions(source) {
        let code = &source[instruction.debut..instruction.fin];
        if fin_de_tete(code) {
            break;
        }
        let Some((nom, apres_egal)) = affectation(code) else {
            continue;
        };
        let brut = &code[apres_egal..];
        let texte = brut.trim_matches(BLANCS);
        let debut =
            instruction.debut + apres_egal + (brut.len() - brut.trim_start_matches(BLANCS).len());
        let nombre = (!instruction.point_virgule && !texte.contains('\n') && nombre_python(texte))
            .then(|| debut..debut + texte.len());
        trouvees.push(Trouvee {
            cote: Cote {
                nom: nom.to_owned(),
                ligne: instruction.ligne,
                texte: texte.to_owned(),
                litterale: nombre.is_some(),
            },
            nombre,
        });
    }
    trouvees
}

/// Blancs d'une ligne Python, fin de ligne Windows comprise.
const BLANCS: &[char] = &[' ', '\t', '\r', '\x0c'];

fn identifiant(octet: u8) -> bool {
    octet.is_ascii_alphanumeric() || octet == b'_' || octet >= 0x80
}

/// Premier mot du code : un identifiant Python.
fn premier_mot(code: &str) -> &str {
    let fin = code
        .bytes()
        .position(|o| !identifiant(o))
        .unwrap_or(code.len());
    &code[..fin]
}

/// Vrai pour un `def`, `async def`, `class` ou décorateur : la tête s'arrête là.
fn fin_de_tete(code: &str) -> bool {
    match premier_mot(code) {
        "def" | "class" => true,
        "async" => premier_mot(code["async".len()..].trim_start_matches(BLANCS)) == "def",
        "" => code.starts_with('@'),
        _ => false,
    }
}

/// `NOM = …` (NOM en `[A-Z][A-Z0-9_]*`, `=` seul) : le nom et la position après le `=`.
fn affectation(code: &str) -> Option<(&str, usize)> {
    let nom = premier_mot(code);
    let mut octets = nom.bytes();
    let conforme = octets.next().is_some_and(|o| o.is_ascii_uppercase())
        && octets.all(|o| o.is_ascii_uppercase() || o.is_ascii_digit() || o == b'_');
    if !conforme {
        return None;
    }
    let reste = code[nom.len()..].trim_start_matches(BLANCS);
    let apres = reste.strip_prefix('=').filter(|r| !r.starts_with('='))?;
    Some((nom, code.len() - apres.len()))
}

/// Les instructions de `source` qui commencent en colonne 0, en suivant chaînes, crochets,
/// commentaires, `;` et `\` de fin de ligne.
fn instructions(source: &str) -> Vec<Instruction> {
    let octets = source.as_bytes();
    let mut trouvees = Vec::new();
    let mut courante: Option<(usize, usize, bool)> = None;
    let mut profondeur = 0usize;
    let mut commentaire: Option<usize> = None;
    let mut ligne = 1;
    let mut i = 0;
    let mut fermer = |courante: &mut Option<(usize, usize, bool)>,
                      commentaire: Option<usize>,
                      fin: usize,
                      point_virgule: bool| {
        if let Some((debut, ligne, colonne_zero)) = courante.take()
            && colonne_zero
        {
            let fin = commentaire.unwrap_or(fin);
            let fin = debut + source[debut..fin].trim_end_matches(BLANCS).len();
            trouvees.push(Instruction {
                debut,
                fin,
                ligne,
                point_virgule,
            });
        }
    };
    while i < octets.len() {
        let octet = octets[i];
        match octet {
            b'\n' => {
                if profondeur == 0 {
                    fermer(&mut courante, commentaire.take(), i, false);
                }
                ligne += 1;
                i += 1;
            }
            b'#' => {
                if courante.is_some() {
                    commentaire = Some(i);
                }
                i = octets[i..]
                    .iter()
                    .position(|&o| o == b'\n')
                    .map_or(octets.len(), |n| i + n);
            }
            b' ' | b'\t' | b'\r' | b'\x0c' => i += 1,
            b';' if profondeur == 0 => {
                fermer(&mut courante, None, i, true);
                i += 1;
            }
            b'\\' if matches!(octets.get(i + 1), Some(b'\n')) => {
                ligne += 1;
                i += 2;
            }
            b'\\' if octets[i + 1..].starts_with(b"\r\n") => {
                ligne += 1;
                i += 3;
            }
            _ => {
                if courante.is_none() {
                    let colonne_zero = i == 0 || octets[i - 1] == b'\n';
                    courante = Some((i, ligne, colonne_zero));
                }
                commentaire = None;
                match octet {
                    b'\'' | b'"' => {
                        let fin = fin_de_chaine(octets, i);
                        ligne += octets[i..fin].iter().filter(|&&o| o == b'\n').count();
                        i = fin;
                        continue;
                    }
                    b'(' | b'[' | b'{' => profondeur += 1,
                    b')' | b']' | b'}' => profondeur = profondeur.saturating_sub(1),
                    _ => {}
                }
                i += 1;
            }
        }
    }
    fermer(&mut courante, commentaire, octets.len(), false);
    trouvees
}

/// Position juste après la chaîne qui commence en `debut` (guillemet simple ou triple). Une
/// chaîne simple s'arrête aussi à la fin de la ligne ; `\` saute toujours le caractère suivant.
fn fin_de_chaine(octets: &[u8], debut: usize) -> usize {
    let guillemet = octets[debut];
    let triple = [guillemet; 3];
    let longue = octets[debut..].starts_with(&triple);
    let mut i = debut + if longue { 3 } else { 1 };
    while i < octets.len() {
        match octets[i] {
            b'\\' => i += 2,
            b'\n' if !longue => return i,
            o if o == guillemet && (!longue || octets[i..].starts_with(&triple)) => {
                return i + if longue { 3 } else { 1 };
            }
            _ => i += 1,
        }
    }
    octets.len()
}

/// `chiffre (_? chiffre)*`, avancé dans `octets` ; faux si aucun chiffre.
fn chiffres(octets: &[u8], i: &mut usize) -> bool {
    if !octets.get(*i).is_some_and(u8::is_ascii_digit) {
        return false;
    }
    *i += 1;
    loop {
        match (octets.get(*i), octets.get(*i + 1)) {
            (Some(o), _) if o.is_ascii_digit() => *i += 1,
            (Some(b'_'), Some(o)) if o.is_ascii_digit() => *i += 2,
            _ => return true,
        }
    }
}

/// Nombre décimal de Python, signe `-` collé admis : `14`, `-3.5`, `1_000`, `.5`, `5.`, `1e-3`.
fn nombre_python(texte: &str) -> bool {
    let octets = texte.as_bytes();
    let mut i = usize::from(octets.first() == Some(&b'-'));
    let entier = chiffres(octets, &mut i);
    let mut fraction = false;
    if octets.get(i) == Some(&b'.') {
        i += 1;
        fraction = chiffres(octets, &mut i);
    }
    if !entier && !fraction {
        return false;
    }
    if matches!(octets.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(octets.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if !chiffres(octets, &mut i) {
            return false;
        }
    }
    i == octets.len()
}

/// Valeur d'un nombre écrit par Python ou par `ecrire_nombre`.
fn valeur(texte: &str) -> Option<f64> {
    texte.replace('_', "").parse().ok()
}

/// La saisie (virgule ou point), réécrite au format de `original` : `14.0` → `15.0`,
/// `14` → `15`, `7` → `7.5`. `None` si elle n'est pas un nombre décimal fini.
fn ecrire_nombre(saisie: &str, original: &str) -> Option<String> {
    let octets = saisie.trim().as_bytes();
    let mut i = 0;
    let negatif = octets.first() == Some(&b'-');
    i += usize::from(negatif);
    let debut_entier = i;
    while octets.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let entier = &octets[debut_entier..i];
    let mut fraction: Option<&[u8]> = None;
    if matches!(octets.get(i), Some(b'.' | b',')) {
        let debut = i + 1;
        i = debut;
        while octets.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        fraction = Some(&octets[debut..i]);
    }
    if entier.is_empty() && fraction.is_none_or(<[u8]>::is_empty) {
        return None;
    }
    let mut exposant: Option<&[u8]> = None;
    if matches!(octets.get(i), Some(b'e' | b'E')) {
        let debut = i;
        i += 1;
        if matches!(octets.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let chiffres_debut = i;
        while octets.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == chiffres_debut {
            return None;
        }
        exposant = Some(&octets[debut..i]);
    }
    if i != octets.len() {
        return None;
    }
    let texte = |o: &[u8]| String::from_utf8_lossy(o).into_owned();
    let signe = if negatif { "-" } else { "" };
    let sans_zeros = texte(entier).trim_start_matches('0').to_owned();
    let entier = if sans_zeros.is_empty() {
        "0".to_owned()
    } else {
        sans_zeros
    };
    let fraction = fraction.map(texte).unwrap_or_default();
    let flottant = original.contains(['.', 'e', 'E']);
    let ecrit = match exposant {
        Some(exposant) if fraction.is_empty() => format!("{signe}{entier}{}", texte(exposant)),
        Some(exposant) => format!("{signe}{entier}.{fraction}{}", texte(exposant)),
        None if fraction.bytes().all(|o| o == b'0') && !flottant => format!("{signe}{entier}"),
        None if fraction.is_empty() => format!("{signe}{entier}.0"),
        None => format!("{signe}{entier}.{fraction}"),
    };
    valeur(&ecrit).filter(|v| v.is_finite()).map(|_| ecrit)
}

/// `source` avec la constante `constante` de la ligne `ligne` portée à `saisie`, ou `None` si la
/// valeur ne change pas.
pub fn reecrire(
    source: &str,
    constante: &str,
    ligne: usize,
    saisie: &str,
) -> Result<Option<String>, RefusDeCote> {
    let trouvee = lister(source)
        .into_iter()
        .find(|t| t.cote.nom == constante && t.cote.ligne == ligne)
        .ok_or_else(|| RefusDeCote::Introuvable {
            constante: constante.to_owned(),
            ligne,
        })?;
    let nombre = trouvee
        .nombre
        .ok_or_else(|| RefusDeCote::Calculee(constante.to_owned()))?;
    let original = &source[nombre.clone()];
    let ecrit = ecrire_nombre(saisie, original)
        .ok_or_else(|| RefusDeCote::SaisieInvalide(saisie.to_owned()))?;
    if valeur(original) == valeur(&ecrit) {
        return Ok(None);
    }
    Ok(Some(format!(
        "{}{ecrit}{}",
        &source[..nombre.start],
        &source[nombre.end..]
    )))
}

/// Le fichier source de la pièce, ni lien symbolique ni doublé d'un autre ; `nom` est déjà
/// validé par la règle de nom.
fn source_de(racine: &Path, nom: &str) -> Result<(PathBuf, &'static str), RefusDeCote> {
    let dossier = racine.join("pieces").join(nom);
    let genre = fs::symlink_metadata(&dossier).map_err(|_| RefusDeCote::SansSource)?;
    if genre.file_type().is_symlink() {
        return Err(RefusDeCote::Lien(dossier));
    }
    let mut trouves = Vec::new();
    for (fichier, _) in FICHIERS {
        let chemin = dossier.join(fichier);
        let Ok(genre) = fs::symlink_metadata(&chemin) else {
            continue;
        };
        if genre.file_type().is_symlink() {
            return Err(RefusDeCote::Lien(chemin));
        }
        if genre.is_file() {
            trouves.push((chemin, fichier));
        }
    }
    match trouves.len() {
        0 => Err(RefusDeCote::SansSource),
        1 => Ok(trouves.remove(0)),
        _ => Err(RefusDeCote::DeuxSources),
    }
}

/// Les cotes de la pièce `nom`, ou `None` sans source lisible en UTF-8.
pub fn lire(racine: &Path, nom: &str) -> Option<Lecture> {
    let (chemin, fichier) = source_de(racine, nom).ok()?;
    let octets = fs::read(&chemin)
        .inspect_err(|e| {
            crate::tracer_une_fois(&chemin, e);
        })
        .ok()?;
    let texte = std::str::from_utf8(&octets).ok()?;
    Some(Lecture {
        fichier: fichier.to_owned(),
        empreinte: empreinte(&octets),
        cotes: cotes(texte),
    })
}

/// Écrit la cote demandée dans la source de `nom` si le fichier est encore celui de la demande :
/// fichier temporaire caché du même dossier, relecture, puis renommage. `nom` est déjà validé.
pub fn ecrire(racine: &Path, nom: &str, demande: &Demande) -> Result<Ecriture, RefusDeCote> {
    let (chemin, fichier) = source_de(racine, nom)?;
    let octets = fs::read(&chemin)?;
    if empreinte(&octets) != demande.empreinte {
        return Err(RefusDeCote::ModifieAilleurs);
    }
    let texte = std::str::from_utf8(&octets)
        .map_err(|_| RefusDeCote::Disque(format!("{fichier} n'est pas en UTF-8")))?;
    let Some(nouveau) = reecrire(texte, &demande.constante, demande.ligne, &demande.saisie)? else {
        return Ok(Ecriture::Inchangee);
    };
    let temporaire = chemin.with_file_name(format!(".{fichier}.cote"));
    let remplace = remplacer(&chemin, &temporaire, &demande.empreinte, nouveau.as_bytes());
    if remplace.is_err() {
        let _ = fs::remove_file(&temporaire);
    }
    remplace.map(|()| Ecriture::Ecrite)
}

/// Écrit `octets` dans `temporaire` avec les droits de `chemin`, vérifie que `chemin` a encore
/// l'empreinte `attendue`, puis renomme. Un temporaire laissé là est remplacé, jamais suivi.
fn remplacer(
    chemin: &Path,
    temporaire: &Path,
    attendue: &str,
    octets: &[u8],
) -> Result<(), RefusDeCote> {
    let droits = fs::metadata(chemin)?.permissions();
    match fs::remove_file(temporaire) {
        Err(erreur) if erreur.kind() != io::ErrorKind::NotFound => return Err(erreur.into()),
        _ => {}
    }
    let mut fichier = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temporaire)?;
    fichier.write_all(octets)?;
    fichier.set_permissions(droits)?;
    fichier.sync_all()?;
    drop(fichier);
    if empreinte(&fs::read(chemin)?) != attendue {
        return Err(RefusDeCote::ModifieAilleurs);
    }
    fs::rename(temporaire, chemin)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{dossier_jetable, fixtures};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    fn cas() -> Vec<serde_json::Value> {
        let texte = fs::read_to_string(fixtures().join("cotes.json")).unwrap();
        let tout: serde_json::Value = serde_json::from_str(&texte).unwrap();
        tout["cas"].as_array().unwrap().clone()
    }

    fn texte(valeur: &serde_json::Value) -> &str {
        valeur.as_str().unwrap()
    }

    #[test]
    fn les_cotes_suivent_les_cas_communs() {
        let tous = cas();
        assert!(tous.len() >= 5);
        for un in &tous {
            let attendues: Vec<Cote> = un["cotes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| Cote {
                    nom: texte(&c["nom"]).to_owned(),
                    ligne: usize::try_from(c["ligne"].as_u64().unwrap()).unwrap(),
                    texte: texte(&c["texte"]).to_owned(),
                    litterale: c["litterale"].as_bool().unwrap(),
                })
                .collect();
            assert_eq!(cotes(texte(&un["source"])), attendues, "cas {}", un["nom"]);
        }
    }

    #[test]
    fn les_reecritures_suivent_les_cas_communs() {
        let mut vus = 0;
        for un in cas() {
            let source = texte(&un["source"]);
            for r in un["reecritures"].as_array().unwrap() {
                vus += 1;
                let constante = texte(&r["constante"]);
                let ligne = usize::try_from(r["ligne"].as_u64().unwrap()).unwrap();
                let saisie = texte(&r["saisie"]);
                let obtenu = reecrire(source, constante, ligne, saisie);
                let attendu = match r["refus"].as_str() {
                    Some("introuvable") => Err(RefusDeCote::Introuvable {
                        constante: constante.to_owned(),
                        ligne,
                    }),
                    Some("calculée") => Err(RefusDeCote::Calculee(constante.to_owned())),
                    Some("saisie invalide") => Err(RefusDeCote::SaisieInvalide(saisie.to_owned())),
                    Some(autre) => panic!("refus inconnu : {autre}"),
                    None => Ok(r["attendu"].as_str().map(str::to_owned)),
                };
                assert_eq!(obtenu, attendu, "cas {} : {r}", un["nom"]);
            }
        }
        assert!(vus >= 40);
    }

    /// Un dépôt jetable avec la pièce `exemple` en build123d.
    fn depot(nom: &str, source: &str) -> PathBuf {
        let racine = dossier_jetable(nom);
        fs::create_dir_all(racine.join("pieces/exemple")).unwrap();
        fs::write(racine.join("pieces/exemple/piece.py"), source).unwrap();
        racine
    }

    const SOURCE: &str =
        "PAS = 14.0  # pas\nLOBES = 7\nTOTAL = PAS * LOBES\n\n\ndef construire():\n    pass\n";

    fn demande(lecture: &Lecture, constante: &str, saisie: &str) -> Demande {
        let cote = lecture.cotes.iter().find(|c| c.nom == constante).unwrap();
        Demande {
            constante: constante.to_owned(),
            ligne: cote.ligne,
            empreinte: lecture.empreinte.clone(),
            saisie: saisie.to_owned(),
        }
    }

    fn source(racine: &Path) -> String {
        fs::read_to_string(racine.join("pieces/exemple/piece.py")).unwrap()
    }

    /// Rien d'autre que la source dans le dossier de la pièce : aucun temporaire laissé.
    fn seule_la_source(racine: &Path) {
        let noms: Vec<String> = fs::read_dir(racine.join("pieces/exemple"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(noms, ["piece.py"]);
    }

    #[test]
    fn la_lecture_donne_le_fichier_son_empreinte_et_ses_cotes() {
        let racine = depot("cotes-lecture", SOURCE);
        let lecture = lire(&racine, "exemple").unwrap();
        assert_eq!(lecture.fichier, "piece.py");
        assert_eq!(lecture.empreinte, empreinte(SOURCE.as_bytes()));
        assert_eq!(lecture.cotes, cotes(SOURCE));
        assert_eq!(lecture.cotes.len(), 3);
        assert!(!lecture.cotes[2].litterale);
        assert_eq!(lire(&racine, "absente"), None);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn une_cote_s_ecrit_commentaire_et_droits_gardes() {
        let racine = depot("cotes-ecrite", SOURCE);
        let chemin = racine.join("pieces/exemple/piece.py");
        fs::set_permissions(&chemin, fs::Permissions::from_mode(0o640)).unwrap();
        let lecture = lire(&racine, "exemple").unwrap();
        assert_eq!(
            ecrire(&racine, "exemple", &demande(&lecture, "PAS", "15,5")),
            Ok(Ecriture::Ecrite)
        );
        assert_eq!(source(&racine), SOURCE.replace("PAS = 14.0", "PAS = 15.5"));
        assert_eq!(fs::metadata(&chemin).unwrap().mode() & 0o777, 0o640);
        seule_la_source(&racine);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn une_valeur_identique_n_ecrit_rien() {
        let racine = depot("cotes-identique", SOURCE);
        let chemin = racine.join("pieces/exemple/piece.py");
        let avant = fs::metadata(&chemin).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let lecture = lire(&racine, "exemple").unwrap();
        for saisie in ["14", "14,0", "14.00"] {
            assert_eq!(
                ecrire(&racine, "exemple", &demande(&lecture, "PAS", saisie)),
                Ok(Ecriture::Inchangee)
            );
        }
        let apres = fs::metadata(&chemin).unwrap();
        assert_eq!(
            (apres.ino(), apres.mtime(), apres.mtime_nsec()),
            (avant.ino(), avant.mtime(), avant.mtime_nsec())
        );
        seule_la_source(&racine);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn une_ligne_deplacee_est_refusee_sans_ecrire() {
        let racine = depot("cotes-deplacee", SOURCE);
        let lecture = lire(&racine, "exemple").unwrap();
        let decalee = format!("import math\n{SOURCE}");
        fs::write(racine.join("pieces/exemple/piece.py"), &decalee).unwrap();
        assert_eq!(
            ecrire(&racine, "exemple", &demande(&lecture, "PAS", "15")),
            Err(RefusDeCote::ModifieAilleurs)
        );
        assert_eq!(source(&racine), decalee);
        // Relue, la cote est à sa nouvelle ligne ; l'ancienne ne la désigne plus.
        let relue = lire(&racine, "exemple").unwrap();
        let ancienne = Demande {
            empreinte: relue.empreinte.clone(),
            ..demande(&lecture, "PAS", "15")
        };
        assert_eq!(
            ecrire(&racine, "exemple", &ancienne),
            Err(RefusDeCote::Introuvable {
                constante: "PAS".to_owned(),
                ligne: 1
            })
        );
        assert_eq!(source(&racine), decalee);
        seule_la_source(&racine);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_fichier_change_entre_lecture_et_ecriture_est_refuse() {
        let racine = depot("cotes-change", SOURCE);
        let lecture = lire(&racine, "exemple").unwrap();
        let change = SOURCE.replace("    pass", "    return None");
        fs::write(racine.join("pieces/exemple/piece.py"), &change).unwrap();
        let refus = ecrire(&racine, "exemple", &demande(&lecture, "PAS", "15")).unwrap_err();
        assert_eq!(refus, RefusDeCote::ModifieAilleurs);
        assert_eq!(refus.to_string(), "modifié ailleurs : rien écrit, relire");
        assert_eq!(source(&racine), change);
        seule_la_source(&racine);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn une_saisie_invalide_ou_une_calculee_n_ecrit_rien() {
        let racine = depot("cotes-invalide", SOURCE);
        let lecture = lire(&racine, "exemple").unwrap();
        for saisie in ["abc", "1,5,0", "", "inf", "1e999"] {
            assert_eq!(
                ecrire(&racine, "exemple", &demande(&lecture, "PAS", saisie)),
                Err(RefusDeCote::SaisieInvalide(saisie.to_owned()))
            );
        }
        assert_eq!(
            ecrire(&racine, "exemple", &demande(&lecture, "TOTAL", "3")),
            Err(RefusDeCote::Calculee("TOTAL".to_owned()))
        );
        assert_eq!(source(&racine), SOURCE);
        seule_la_source(&racine);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_temporaire_laisse_est_remplace_sans_suivre_son_lien() {
        let racine = depot("cotes-temporaire", SOURCE);
        let dehors = racine.join("dehors.txt");
        fs::write(&dehors, "intact").unwrap();
        symlink(&dehors, racine.join("pieces/exemple/.piece.py.cote")).unwrap();
        let lecture = lire(&racine, "exemple").unwrap();
        assert_eq!(
            ecrire(&racine, "exemple", &demande(&lecture, "LOBES", "8")),
            Ok(Ecriture::Ecrite)
        );
        assert_eq!(fs::read_to_string(&dehors).unwrap(), "intact");
        assert_eq!(source(&racine), SOURCE.replace("LOBES = 7", "LOBES = 8"));
        seule_la_source(&racine);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_lien_symbolique_ou_deux_sources_sont_refuses() {
        let racine = depot("cotes-liens", SOURCE);
        let dehors = racine.join("dehors");
        fs::create_dir_all(&dehors).unwrap();
        fs::write(dehors.join("piece.py"), SOURCE).unwrap();
        let lecture = lire(&racine, "exemple").unwrap();
        let d = demande(&lecture, "PAS", "15");

        symlink(&dehors, racine.join("pieces/lien")).unwrap();
        assert_eq!(
            ecrire(&racine, "lien", &d),
            Err(RefusDeCote::Lien(racine.join("pieces/lien")))
        );
        fs::create_dir_all(racine.join("pieces/fichier_lien")).unwrap();
        symlink(
            dehors.join("piece.py"),
            racine.join("pieces/fichier_lien/piece.py"),
        )
        .unwrap();
        assert_eq!(
            ecrire(&racine, "fichier_lien", &d),
            Err(RefusDeCote::Lien(
                racine.join("pieces/fichier_lien/piece.py")
            ))
        );
        assert_eq!(lire(&racine, "fichier_lien"), None);
        assert_eq!(fs::read_to_string(dehors.join("piece.py")).unwrap(), SOURCE);

        fs::write(racine.join("pieces/exemple/scene.py"), "").unwrap();
        assert_eq!(
            ecrire(&racine, "exemple", &d),
            Err(RefusDeCote::DeuxSources)
        );
        assert_eq!(lire(&racine, "exemple"), None);
        assert_eq!(ecrire(&racine, "absente", &d), Err(RefusDeCote::SansSource));
        fs::remove_dir_all(racine).unwrap();
    }
}
