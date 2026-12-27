//! Les projets du dépôt (`Ebauche`, `Piece`, `Lot`, `Hybride`), leur filière et la validation
//! des identifiants à 1 ou 2 segments (`IdPiece`), alignés sur `atelier/generer.py`.

use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Fichier source de chaque filière, dans l'ordre de `FICHIERS`.
pub(crate) const FICHIERS: [(&str, Filiere); 2] = [
    ("piece.py", Filiere::Build123d),
    ("scene.py", Filiere::Blender),
];

/// Extensions d'images reconnues dans `pieces/<racine>/schemas/`.
const EXTENSIONS_SCHEMA: &[&str] = &["png", "jpg", "jpeg", "webp", "svg"];

/// Image de schéma dans `pieces/<racine>/schemas/`, avec son jeton de version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Schema {
    pub nom: String,
    pub chemin: String,
    pub jeton: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Filiere {
    Build123d,
    Blender,
    /// `piece.py` et `scene.py` dans le même dossier : `generer` refuse la pièce (erreur d'usage).
    Deux,
}

/// Genre d'une entrée racine ou d'une sous-pièce exposée à l'écran.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GenreEntree {
    Ebauche,
    Piece,
    Lot,
    Hybride,
}

/// Longueur maximale d'un segment de nom (évite `ENAMETOOLONG` sur `out/<nom>.json.tmp`).
pub const NOM_MAX: usize = 64;

/// Identifiant canonique validé : `<nom>` (1 segment) ou `<lot>/<piece>` (2 segments).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IdPiece {
    racine: String,
    feuille: Option<String>,
}

/// Refus de résolution d'un dossier segment par segment sans suivre de lien symbolique.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErreurChemin {
    Absent(PathBuf),
    Lien(PathBuf),
    PasUnDossier(PathBuf),
}

impl IdPiece {
    /// Analyse `<nom>` ou `<lot>/<piece>`, chaque segment validé par `nom_valide`.
    pub fn analyser(texte: &str) -> Option<Self> {
        match texte.split_once('/') {
            None => nom_valide(texte).then(|| IdPiece {
                racine: texte.to_owned(),
                feuille: None,
            }),
            Some((lot, piece)) => (nom_valide(lot) && nom_valide(piece)).then(|| IdPiece {
                racine: lot.to_owned(),
                feuille: Some(piece.to_owned()),
            }),
        }
    }

    pub fn racine(&self) -> &str {
        &self.racine
    }

    pub fn feuille(&self) -> &str {
        self.feuille.as_deref().unwrap_or(&self.racine)
    }

    pub fn est_sous_piece(&self) -> bool {
        self.feuille.is_some()
    }

    /// Résout `base/<racine>[/<feuille>]` en vérifiant `symlink_metadata` sur `base` et chaque
    /// segment, sans jamais suivre de lien symbolique.
    pub fn dossier_dans(&self, base: &Path) -> Result<PathBuf, ErreurChemin> {
        verifier_dossier_reel(base)?;
        let premier = base.join(&self.racine);
        verifier_dossier_reel(&premier)?;
        match &self.feuille {
            None => Ok(premier),
            Some(feuille) => {
                let second = premier.join(feuille);
                verifier_dossier_reel(&second)?;
                Ok(second)
            }
        }
    }
}

fn verifier_dossier_reel(chemin: &Path) -> Result<(), ErreurChemin> {
    let meta = match fs::symlink_metadata(chemin) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(ErreurChemin::Absent(chemin.to_path_buf()));
        }
        Err(_) => return Err(ErreurChemin::PasUnDossier(chemin.to_path_buf())),
    };
    let genre = meta.file_type();
    if genre.is_symlink() {
        return Err(ErreurChemin::Lien(chemin.to_path_buf()));
    }
    if !genre.is_dir() {
        return Err(ErreurChemin::PasUnDossier(chemin.to_path_buf()));
    }
    Ok(())
}

/// Pourquoi la création de l'ébauche est refusée.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefusDeCreation {
    NomInvalide(String),
    NomTropLong(usize),
    DejaExistante(String),
    PiecesInvalide(String),
    Ecriture(String),
}

impl fmt::Display for RefusDeCreation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RefusDeCreation::NomInvalide(nom) => {
                let apercu: String = nom.chars().take(NOM_MAX).collect();
                write!(f, "nom de pièce invalide : {apercu:?}")
            }
            RefusDeCreation::NomTropLong(max) => write!(f, "nom trop long ({max} caractères max)"),
            RefusDeCreation::DejaExistante(nom) => write!(f, "pièce déjà existante : {nom}"),
            RefusDeCreation::PiecesInvalide(raison) => {
                write!(f, "dossier pieces/ indisponible : {raison}")
            }
            RefusDeCreation::Ecriture(raison) => write!(f, "écriture impossible : {raison}"),
        }
    }
}

fn ecrire_nouveau(chemin: &Path, contenu: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(chemin)?
        .write_all(contenu)
}

/// Crée atomiquement une ébauche `pieces/<nom>/NOTES.md`, sans suivre de lien symbolique ni
/// écraser un dossier existant.
pub fn creer_piece(racine: &Path, nom: &str) -> Result<(), RefusDeCreation> {
    creer_piece_avec(racine, nom, ecrire_nouveau)
}

fn creer_piece_avec(
    racine: &Path,
    nom: &str,
    ecrire: impl Fn(&Path, &[u8]) -> io::Result<()>,
) -> Result<(), RefusDeCreation> {
    if !syntaxe_segment(nom) {
        return Err(RefusDeCreation::NomInvalide(nom.to_owned()));
    }
    if nom.len() > NOM_MAX {
        return Err(RefusDeCreation::NomTropLong(NOM_MAX));
    }
    let pieces = racine.join("pieces");
    let meta = fs::symlink_metadata(&pieces)
        .map_err(|erreur| RefusDeCreation::PiecesInvalide(erreur.to_string()))?;
    if !meta.file_type().is_dir() {
        return Err(RefusDeCreation::PiecesInvalide(
            "n'est pas un dossier réel".to_owned(),
        ));
    }
    let dossier = pieces.join(nom);
    if let Err(erreur) = fs::create_dir(&dossier) {
        return Err(if erreur.kind() == io::ErrorKind::AlreadyExists {
            RefusDeCreation::DejaExistante(nom.to_owned())
        } else {
            RefusDeCreation::Ecriture(erreur.to_string())
        });
    }
    let notes = format!("# {nom}\n");
    if let Err(erreur) = ecrire(&dossier.join("NOTES.md"), notes.as_bytes()) {
        let _ = fs::remove_dir_all(&dossier);
        return Err(RefusDeCreation::Ecriture(erreur.to_string()));
    }
    Ok(())
}

/// Une pièce générable : pièce seule (`<nom>`) ou sous-pièce d'un lot (`<lot>/<piece>`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Piece {
    pub nom: String,
    pub filiere: Filiere,
}

/// Une entrée racine de `pieces/` : ébauche, pièce seule, lot ou conflit hybride.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Entree {
    Ebauche { nom: String },
    Piece { nom: String, filiere: Filiere },
    Lot { nom: String, pieces: Vec<Piece> },
    Hybride { nom: String },
}

impl Entree {
    pub fn nom(&self) -> &str {
        match self {
            Entree::Ebauche { nom }
            | Entree::Piece { nom, .. }
            | Entree::Lot { nom, .. }
            | Entree::Hybride { nom } => nom,
        }
    }
}

/// Les entrées racines, toutes les pièces générables et les dossiers écartés.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Inventaire {
    pub entrees: Vec<Entree>,
    pub pieces: Vec<Piece>,
    pub ecartes: Vec<String>,
}

impl Inventaire {
    pub fn entree(&self, nom: &str) -> Option<&Entree> {
        self.entrees.iter().find(|e| e.nom() == nom)
    }

    pub fn est_racine(&self, nom: &str) -> bool {
        self.entree(nom).is_some()
    }

    pub fn est_piece_ou_sous_piece(&self, cible: &str) -> bool {
        self.pieces.iter().any(|p| p.nom == cible)
    }

    /// Cible acceptable pour `derniere_piece` : toute entrée racine ou toute sous-pièce.
    pub fn est_cible_selection(&self, cible: &str) -> bool {
        self.est_racine(cible) || self.est_piece_ou_sous_piece(cible)
    }

    /// Identifiants générables désignés par `cible` : 1 pour une pièce ou sous-pièce, N pour un
    /// lot, `None` pour une ébauche, un dossier hybride ou un inconnu.
    pub fn cibles_generables(&self, cible: &str) -> Option<Vec<String>> {
        if let Some(entree) = self.entree(cible) {
            return match entree {
                Entree::Piece { nom, .. } => Some(vec![nom.clone()]),
                Entree::Lot { pieces, .. } => Some(pieces.iter().map(|p| p.nom.clone()).collect()),
                Entree::Ebauche { .. } | Entree::Hybride { .. } => None,
            };
        }
        self.est_piece_ou_sous_piece(cible)
            .then(|| vec![cible.to_owned()])
    }
}

fn syntaxe_segment(nom: &str) -> bool {
    let mut lettres = nom.bytes();
    lettres.next().is_some_and(|b| b.is_ascii_lowercase())
        && lettres.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Règle de segment de `generer` : `[a-z][a-z0-9_]{0,63}`, en entier.
pub fn nom_valide(nom: &str) -> bool {
    nom.len() <= NOM_MAX && syntaxe_segment(nom)
}

/// Règle d'identifiant canonique : `<nom>` ou `<lot>/<piece>`.
pub fn id_valide(identifiant: &str) -> bool {
    IdPiece::analyser(identifiant).is_some()
}

/// Résout `pieces/<nom_racine>/schemas` en vérifiant chaque segment sans suivre de lien.
pub fn dossier_schemas(racine: &Path, nom_racine: &str) -> Option<PathBuf> {
    if !nom_valide(nom_racine) {
        return None;
    }
    let pieces = racine.join("pieces");
    verifier_dossier_reel(&pieces).ok()?;
    let dossier = pieces.join(nom_racine);
    verifier_dossier_reel(&dossier).ok()?;
    let schemas = dossier.join("schemas");
    verifier_dossier_reel(&schemas).ok()?;
    Some(schemas)
}

fn jeton_fichier(meta: &fs::Metadata) -> String {
    let horodatage = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| (d.as_secs(), d.subsec_nanos()))
        .unwrap_or((0, 0));
    format!("{}-{}-{}", meta.len(), horodatage.0, horodatage.1)
}

/// Images régulières (hors fichiers cachés et liens) de `pieces/<nom_racine>/schemas/`, triées.
pub fn schemas_de(racine: &Path, nom_racine: &str) -> Vec<Schema> {
    let Some(dossier) = dossier_schemas(racine, nom_racine) else {
        return Vec::new();
    };
    let Ok(entrees) = fs::read_dir(&dossier) else {
        return Vec::new();
    };
    let mut trouves = Vec::new();
    for entree in entrees.flatten() {
        let nom = entree.file_name().to_string_lossy().into_owned();
        if nom.starts_with('.') {
            continue;
        }
        let chemin = entree.path();
        let extension = chemin
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if !extension
            .as_deref()
            .is_some_and(|e| EXTENSIONS_SCHEMA.contains(&e))
        {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&chemin) else {
            continue;
        };
        let genre = meta.file_type();
        if genre.is_symlink() || !genre.is_file() {
            continue;
        }
        trouves.push(Schema {
            chemin: format!("{nom_racine}/schemas/{nom}"),
            jeton: jeton_fichier(&meta),
            nom,
        });
    }
    trouves.sort_by(|a, b| a.nom.cmp(&b.nom));
    trouves
}

fn filieres_du_dossier(dossier: &Path) -> Vec<Filiere> {
    FICHIERS
        .into_iter()
        .filter(|(fichier, _)| dossier.join(fichier).is_file())
        .map(|(_, filiere)| filiere)
        .collect()
}

fn filiere_unique(filieres: &[Filiere]) -> Filiere {
    match filieres {
        [une] => *une,
        _ => Filiere::Deux,
    }
}

/// Lit `pieces/` sur 2 niveaux au plus : ébauches (`NOTES.md` seul), pièces seules, lots et
/// dossiers hybrides, aligné sur `inventaire()` de `atelier/generer.py`.
pub fn inventaire(racine: &Path) -> Inventaire {
    let pieces = racine.join("pieces");
    let dossiers = match fs::read_dir(&pieces) {
        Ok(dossiers) => dossiers,
        Err(e) => {
            crate::tracer_sauf_absent(&pieces, &e);
            return Inventaire::default();
        }
    };
    let mut par_nom: BTreeMap<String, PathBuf> = BTreeMap::new();
    for dossier in dossiers.flatten() {
        let chemin = dossier.path();
        if chemin.is_dir() {
            let nom = dossier.file_name().to_string_lossy().into_owned();
            par_nom.insert(nom, chemin);
        }
    }
    let mut resultat = Inventaire::default();
    for (nom, chemin) in par_nom {
        let racine_filieres = filieres_du_dossier(&chemin);
        let mut sous_pieces: BTreeMap<String, Vec<Filiere>> = BTreeMap::new();
        if let Ok(enfants) = fs::read_dir(&chemin) {
            for enfant in enfants.flatten() {
                let sous_chemin = enfant.path();
                if sous_chemin.is_dir() {
                    let filieres = filieres_du_dossier(&sous_chemin);
                    if !filieres.is_empty() {
                        let sous_nom = enfant.file_name().to_string_lossy().into_owned();
                        sous_pieces.insert(sous_nom, filieres);
                    }
                }
            }
        }
        if racine_filieres.is_empty() && sous_pieces.is_empty() {
            if nom_valide(&nom) && chemin.join("NOTES.md").is_file() {
                resultat.entrees.push(Entree::Ebauche { nom });
            }
            continue;
        }
        if !nom_valide(&nom) {
            resultat.ecartes.push(nom);
            continue;
        }
        if !racine_filieres.is_empty() && !sous_pieces.is_empty() {
            resultat.entrees.push(Entree::Hybride { nom });
            continue;
        }
        if !racine_filieres.is_empty() {
            let filiere = filiere_unique(&racine_filieres);
            resultat.pieces.push(Piece {
                nom: nom.clone(),
                filiere,
            });
            resultat.entrees.push(Entree::Piece { nom, filiere });
            continue;
        }
        let mut enfants_valides = Vec::new();
        for (sous, filieres) in sous_pieces {
            let id = format!("{nom}/{sous}");
            if !nom_valide(&sous) {
                resultat.ecartes.push(id);
                continue;
            }
            let piece = Piece {
                nom: id,
                filiere: filiere_unique(&filieres),
            };
            resultat.pieces.push(piece.clone());
            enfants_valides.push(piece);
        }
        if !enfants_valides.is_empty() {
            resultat.entrees.push(Entree::Lot {
                nom,
                pieces: enfants_valides,
            });
        }
    }
    resultat.ecartes.sort();
    resultat
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{dossier_jetable, fixtures};
    use std::os::unix::fs::symlink;

    fn noms(cle: &str) -> Vec<String> {
        let texte = fs::read_to_string(fixtures().join("noms.json")).unwrap();
        let cas: serde_json::Value = serde_json::from_str(&texte).unwrap();
        cas[cle]
            .as_array()
            .unwrap()
            .iter()
            .map(|nom| nom.as_str().unwrap().to_owned())
            .collect()
    }

    fn simple_dossier(nom: &str) -> bool {
        !nom.is_empty() && !nom.contains('/') && nom != "." && nom != ".."
    }

    #[test]
    fn la_regle_de_nom_suit_les_cas_communs() {
        let valides = noms("valides");
        let invalides = noms("invalides");
        let ids_valides = noms("ids_valides");
        let ids_invalides = noms("ids_invalides");
        assert!(!valides.is_empty() && !invalides.is_empty());
        assert!(!ids_valides.is_empty() && !ids_invalides.is_empty());
        for nom in valides {
            assert!(nom_valide(&nom), "{nom:?} devrait être valide");
        }
        for nom in invalides {
            assert!(!nom_valide(&nom), "{nom:?} devrait être invalide");
        }
        for id in ids_valides {
            assert!(id_valide(&id), "{id:?} devrait être un id valide");
        }
        for id in ids_invalides {
            assert!(!id_valide(&id), "{id:?} devrait être un id invalide");
        }
    }

    fn piece(racine: &Path, nom: &str, fichier: &str) {
        let dossier = racine.join("pieces").join(nom);
        fs::create_dir_all(&dossier).unwrap();
        fs::write(dossier.join(fichier), "").unwrap();
    }

    #[test]
    fn l_inventaire_liste_les_noms_conformes_et_ecarte_les_autres() {
        let racine = dossier_jetable("inventaire");
        let valides = noms("valides");
        for nom in &valides {
            piece(&racine, nom, "piece.py");
        }
        let invalides: Vec<String> = noms("invalides")
            .into_iter()
            .filter(|nom| simple_dossier(nom))
            .collect();
        for nom in &invalides {
            piece(&racine, nom, "scene.py");
        }
        let trouve = inventaire(&racine);
        let mut attendus = valides.clone();
        attendus.sort();
        let listes: Vec<&str> = trouve.pieces.iter().map(|p| p.nom.as_str()).collect();
        assert_eq!(listes, attendus);
        assert!(
            trouve
                .pieces
                .iter()
                .all(|p| p.filiere == Filiere::Build123d)
        );
        let mut ecartes = invalides.clone();
        ecartes.sort();
        assert_eq!(trouve.ecartes, ecartes);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn l_inventaire_classe_ebauche_piece_lot_hybride_et_ecartes() {
        let racine = dossier_jetable("inventaire-lots");
        // Ébauche : NOTES.md seul.
        fs::create_dir_all(racine.join("pieces/brouillon")).unwrap();
        fs::write(racine.join("pieces/brouillon/NOTES.md"), "# brouillon\n").unwrap();
        // Pièces seules et deux filières.
        piece(&racine, "gachette", "piece.py");
        piece(&racine, "vase", "scene.py");
        piece(&racine, "double", "piece.py");
        piece(&racine, "double", "scene.py");
        // Lot avec 2 sous-pièces valides, 1 sous-dossier non pièce et 1 sous-pièce au nom invalide.
        piece(&racine, "cadeau/socle", "piece.py");
        piece(&racine, "cadeau/boulon", "scene.py");
        fs::create_dir_all(racine.join("pieces/cadeau/photos")).unwrap();
        piece(&racine, "cadeau/Mauvaise", "piece.py");
        // Profondeur 3 ignorée.
        piece(&racine, "cadeau/socle/profond", "piece.py");
        // Hybride : source racine + sous-pièce.
        piece(&racine, "hybride", "piece.py");
        piece(&racine, "hybride/sous", "piece.py");
        // Lot au nom racine invalide.
        piece(&racine, "MonLot/sous", "piece.py");
        // Dossier vide et fichier à la racine ignorés.
        fs::create_dir_all(racine.join("pieces/vide")).unwrap();
        fs::create_dir_all(racine.join("pieces/dossier/piece.py")).unwrap();
        fs::write(racine.join("pieces/notes.md"), "").unwrap();

        let trouve = inventaire(&racine);
        assert_eq!(
            trouve.entrees,
            vec![
                Entree::Ebauche {
                    nom: "brouillon".into()
                },
                Entree::Lot {
                    nom: "cadeau".into(),
                    pieces: vec![
                        Piece {
                            nom: "cadeau/boulon".into(),
                            filiere: Filiere::Blender
                        },
                        Piece {
                            nom: "cadeau/socle".into(),
                            filiere: Filiere::Build123d
                        },
                    ],
                },
                Entree::Piece {
                    nom: "double".into(),
                    filiere: Filiere::Deux
                },
                Entree::Piece {
                    nom: "gachette".into(),
                    filiere: Filiere::Build123d
                },
                Entree::Hybride {
                    nom: "hybride".into()
                },
                Entree::Piece {
                    nom: "vase".into(),
                    filiere: Filiere::Blender
                },
            ]
        );
        assert_eq!(trouve.ecartes, vec!["MonLot", "cadeau/Mauvaise"]);
        assert_eq!(trouve.cibles_generables("brouillon"), None);
        assert_eq!(trouve.cibles_generables("hybride"), None);
        assert_eq!(trouve.cibles_generables("hybride/sous"), None);
        assert_eq!(
            trouve.cibles_generables("cadeau"),
            Some(vec!["cadeau/boulon".into(), "cadeau/socle".into()])
        );
        assert_eq!(
            trouve.cibles_generables("cadeau/socle"),
            Some(vec!["cadeau/socle".into()])
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn dossier_dans_refuse_les_liens_symboliques_a_chaque_segment() {
        let racine = dossier_jetable("id-symlinks");
        let base = racine.join("pieces");
        let ailleurs = racine.join("ailleurs");
        fs::create_dir_all(base.join("lot/sous")).unwrap();
        fs::create_dir_all(ailleurs.join("sous")).unwrap();
        symlink(&ailleurs, base.join("lot_lie")).unwrap();
        symlink(ailleurs.join("sous"), base.join("lot/sous_lie")).unwrap();

        let valide = IdPiece::analyser("lot/sous").unwrap();
        assert_eq!(valide.dossier_dans(&base), Ok(base.join("lot/sous")));

        let lien_lot = IdPiece::analyser("lot_lie/sous").unwrap();
        assert_eq!(
            lien_lot.dossier_dans(&base),
            Err(ErreurChemin::Lien(base.join("lot_lie")))
        );

        let lien_sous = IdPiece::analyser("lot/sous_lie").unwrap();
        assert_eq!(
            lien_sous.dossier_dans(&base),
            Err(ErreurChemin::Lien(base.join("lot/sous_lie")))
        );

        let base_liee = racine.join("base_liee");
        symlink(&base, &base_liee).unwrap();
        assert_eq!(
            valide.dossier_dans(&base_liee),
            Err(ErreurChemin::Lien(base_liee))
        );
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_dossier_pieces_illisible_donne_un_inventaire_vide_et_se_trace() {
        use std::os::unix::fs::PermissionsExt;
        let racine = dossier_jetable("pieces-illisible");
        piece(&racine, "gachette", "piece.py");
        let pieces = racine.join("pieces");
        fs::set_permissions(&pieces, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read_dir(&pieces).is_ok() {
            eprintln!("sauté : un dossier en 000 reste lisible (super-utilisateur)");
        } else {
            assert_eq!(inventaire(&racine), Inventaire::default());
            let refus = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
            assert!(!crate::tracer_une_fois(&pieces, &refus), "déjà tracée");
        }
        fs::set_permissions(&pieces, fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn sans_dossier_pieces_l_inventaire_est_vide() {
        let racine: PathBuf = dossier_jetable("sans-pieces-inventaire");
        assert_eq!(inventaire(&racine), Inventaire::default());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn creer_piece_cree_une_ebauche_avec_notes_seul() {
        let racine = dossier_jetable("creer-ebauche");
        fs::create_dir_all(racine.join("pieces")).unwrap();
        creer_piece(&racine, "support").unwrap();
        assert_eq!(
            fs::read_to_string(racine.join("pieces/support/NOTES.md")).unwrap(),
            "# support\n"
        );
        assert!(!racine.join("pieces/support/piece.py").exists());
        assert!(!racine.join("pieces/support/scene.py").exists());
        let trouve = inventaire(&racine);
        assert_eq!(
            trouve.entrees,
            vec![Entree::Ebauche {
                nom: "support".into()
            }]
        );
        assert!(trouve.pieces.is_empty());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn creer_piece_refuse_nom_invalide_trop_long_existant_et_liens_symboliques() {
        let racine = dossier_jetable("creer-refus");
        assert!(matches!(
            creer_piece(&racine, "neuve"),
            Err(RefusDeCreation::PiecesInvalide(_))
        ));
        let cible = racine.join("cible_pieces");
        fs::create_dir_all(&cible).unwrap();
        symlink(&cible, racine.join("pieces")).unwrap();
        assert!(matches!(
            creer_piece(&racine, "neuve"),
            Err(RefusDeCreation::PiecesInvalide(_))
        ));
        fs::remove_file(racine.join("pieces")).unwrap();
        fs::create_dir_all(racine.join("pieces")).unwrap();

        for mauvais in ["Test", "1a", "a-b", "../x", "a/b", ""] {
            assert_eq!(
                creer_piece(&racine, mauvais),
                Err(RefusDeCreation::NomInvalide(mauvais.to_owned())),
                "{mauvais:?}"
            );
        }
        let trop_long = "a".repeat(NOM_MAX + 1);
        assert_eq!(
            creer_piece(&racine, &trop_long),
            Err(RefusDeCreation::NomTropLong(NOM_MAX))
        );
        assert!(!racine.join("pieces").join(&trop_long).exists());

        fs::create_dir_all(racine.join("pieces/vide")).unwrap();
        fs::write(racine.join("pieces/fichier"), "").unwrap();
        symlink(&cible, racine.join("pieces/lien")).unwrap();
        symlink(racine.join("absent"), racine.join("pieces/casse")).unwrap();
        for pris in ["vide", "fichier", "lien", "casse"] {
            assert_eq!(
                creer_piece(&racine, pris),
                Err(RefusDeCreation::DejaExistante(pris.to_owned())),
                "{pris}"
            );
        }
        assert!(racine.join("pieces/vide").is_dir());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn creer_piece_supprime_le_dossier_si_l_ecriture_echoue() {
        let racine = dossier_jetable("creer-rollback");
        fs::create_dir_all(racine.join("pieces")).unwrap();
        let echec = creer_piece_avec(&racine, "rate_notes", |_, _| {
            Err(io::Error::other("disque plein"))
        });
        assert!(matches!(echec, Err(RefusDeCreation::Ecriture(_))));
        assert!(!racine.join("pieces/rate_notes").exists());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn schemas_de_filtre_trie_refuse_les_liens_et_change_de_jeton() {
        let racine = dossier_jetable("schemas-de");
        let schemas = racine.join("pieces/boite/schemas");
        fs::create_dir_all(&schemas).unwrap();
        fs::write(schemas.join("b_vue.PNG"), b"png-b").unwrap();
        fs::write(schemas.join("a_cotes.svg"), b"<svg/>").unwrap();
        fs::write(schemas.join("c_croquis.jpg"), b"jpg").unwrap();
        fs::write(schemas.join(".cache.png"), b"cache").unwrap();
        fs::write(schemas.join("notes.txt"), b"txt").unwrap();
        fs::create_dir_all(schemas.join("sous.png")).unwrap();
        let ailleurs = racine.join("ailleurs.png");
        fs::write(&ailleurs, b"secret").unwrap();
        symlink(&ailleurs, schemas.join("lien.png")).unwrap();

        let liste = schemas_de(&racine, "boite");
        let noms: Vec<&str> = liste.iter().map(|s| s.nom.as_str()).collect();
        assert_eq!(noms, vec!["a_cotes.svg", "b_vue.PNG", "c_croquis.jpg"]);
        assert_eq!(liste[0].chemin, "boite/schemas/a_cotes.svg");

        let jeton_avant = liste[1].jeton.clone();
        fs::write(schemas.join("b_vue.PNG"), b"png-b-plus-long").unwrap();
        let apres = schemas_de(&racine, "boite");
        assert_ne!(apres[1].jeton, jeton_avant);

        // Un dossier schemas/ qui est un lien symbolique est refusé.
        fs::create_dir_all(racine.join("pieces/liee")).unwrap();
        symlink(&schemas, racine.join("pieces/liee/schemas")).unwrap();
        assert!(schemas_de(&racine, "liee").is_empty());
        assert!(schemas_de(&racine, "../boite").is_empty());
        assert!(schemas_de(&racine, "absente").is_empty());

        fs::remove_dir_all(racine).unwrap();
    }
}
