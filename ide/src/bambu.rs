//! Bambu Studio : trouvé comme dans `init.sh`, lancé sans shell sur l'export d'une pièce, un
//! fichier régulier de `out/<nom>/`.

use crate::affichage::{Affichage, EtatAffiche};
use crate::etat::EtatLu;
use crate::inventaire::{Filiere, IdPiece};
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Programmes cherchés dans le `PATH`, dans l'ordre d'`init.sh`.
const PROGRAMMES: [&str; 2] = ["bambu-studio", "BambuStudio"];

/// Identifiant Flatpak de Bambu Studio, essayé en dernier.
pub const FLATPAK: &str = "com.bambulab.BambuStudio";

/// Ce qui ouvre un fichier dans Bambu Studio : le programme et ses arguments avant le fichier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lanceur {
    pub programme: PathBuf,
    pub arguments: Vec<String>,
}

/// Pourquoi Bambu Studio ne s'ouvre pas sur la pièce.
#[derive(Debug, PartialEq, Eq)]
pub enum RefusBambu {
    Introuvable,
    /// La pièce n'a pas d'export à jour (ÉCHEC, jamais générée, run en cours).
    PasDExport,
    /// L'export n'est pas un fichier régulier de `out/<nom>/`.
    HorsDeLaSortie(String),
    Lancement(String),
}

impl fmt::Display for RefusBambu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RefusBambu::Introuvable => write!(f, "Bambu Studio introuvable"),
            RefusBambu::PasDExport => write!(f, "pas d'export à ouvrir"),
            RefusBambu::HorsDeLaSortie(chemin) => {
                write!(f, "export refusé, hors de son dossier de out/ : {chemin}")
            }
            RefusBambu::Lancement(erreur) => write!(f, "Bambu Studio non lancé : {erreur}"),
        }
    }
}

/// Cherche Bambu Studio dans les dossiers absolus de `path` : `bambu-studio`, `BambuStudio`,
/// puis `flatpak run com.bambulab.BambuStudio` si `flatpak info` le connaît.
pub fn trouver(path: Option<&OsStr>) -> Option<Lanceur> {
    let chercher = |nom: &str| crate::trouver(path, nom);
    if let Some(programme) = PROGRAMMES.iter().find_map(|nom| chercher(nom)) {
        return Some(Lanceur {
            programme,
            arguments: Vec::new(),
        });
    }
    let flatpak = chercher("flatpak")?;
    let installe = Command::new(&flatpak)
        .args(["info", FLATPAK])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|statut| statut.success());
    installe.then(|| Lanceur {
        programme: flatpak,
        arguments: vec!["run".to_owned(), FLATPAK.to_owned()],
    })
}

/// L'export que Bambu Studio ouvre, relatif à `out/` : le `.step` (build123d) ou le `.stl`
/// (Blender) d'un rendu réussi, périmé compris ; rien pendant un run ni après un ÉCHEC.
pub fn export(lu: &EtatLu, affichage: &Affichage, filiere: Filiere) -> Option<String> {
    if !matches!(
        affichage.etat,
        EtatAffiche::Ok | EtatAffiche::Avertissement | EtatAffiche::Perime
    ) {
        return None;
    }
    let EtatLu::Lu { etat, .. } = lu else {
        return None;
    };
    let extension = match filiere {
        Filiere::Build123d => ".step",
        Filiere::Blender => ".stl",
        Filiere::Deux => return None,
    };
    etat.fichier(extension).cloned()
}

/// Le chemin absolu de l'export `relatif` (`<nom>/<fichier>` ou `<lot>/<piece>/<fichier>`),
/// fichier régulier sans lien symbolique à aucun segment sous `out/`.
pub fn valider(sortie: &Path, nom: &str, relatif: &str) -> Result<PathBuf, RefusBambu> {
    let refus = || RefusBambu::HorsDeLaSortie(relatif.to_owned());
    let id = IdPiece::analyser(nom).ok_or_else(refus)?;
    let fichier = relatif
        .strip_prefix(nom)
        .and_then(|reste| reste.strip_prefix('/'))
        .filter(|f| !f.is_empty() && !f.contains('/') && !f.starts_with('.'))
        .ok_or_else(refus)?;
    let meta_sortie = fs::symlink_metadata(sortie).map_err(|_| refus())?;
    if meta_sortie.file_type().is_symlink() || !meta_sortie.file_type().is_dir() {
        return Err(refus());
    }
    let base = sortie.canonicalize().map_err(|_| refus())?;
    let dossier = id.dossier_dans(&base).map_err(|_| refus())?;
    let chemin = dossier.join(fichier);
    let regulier = fs::symlink_metadata(&chemin)
        .is_ok_and(|m| !m.file_type().is_symlink() && m.file_type().is_file());
    if !regulier {
        return Err(refus());
    }
    Ok(chemin)
}

/// Lance Bambu Studio sur `fichiers` (1 pour une pièce, N pour un lot), sans shell, dans son
/// propre groupe récolté par un fil dédié.
pub fn lancer(lanceur: &Lanceur, fichiers: &[PathBuf]) -> Result<(), RefusBambu> {
    if fichiers.is_empty() {
        return Err(RefusBambu::PasDExport);
    }
    let mut enfant = Command::new(&lanceur.programme)
        .args(&lanceur.arguments)
        .args(fichiers)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e: io::Error| RefusBambu::Lancement(e.to_string()))?;
    std::thread::Builder::new()
        .name("bambu".to_owned())
        .spawn(move || {
            let _ = enfant.wait();
        })
        .map_err(|e| RefusBambu::Lancement(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::affichage::affichage;
    use crate::etat::{Verrou, analyser};
    use crate::tests::fixtures;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::time::{Duration, Instant};

    fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ide-bambu-{}-{nom}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn script(chemin: &Path, corps: &str) {
        fs::write(chemin, format!("#!/bin/sh\n{corps}\n")).unwrap();
        fs::set_permissions(chemin, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn lu(exemple: &str, perimes: &[&str]) -> EtatLu {
        let texte = fs::read(fixtures().join("etats").join(exemple)).unwrap();
        EtatLu::Lu {
            etat: Box::new(analyser(&texte, "exemple").unwrap()),
            perimes: perimes.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    #[test]
    fn trouver_suit_l_ordre_d_init_sh_dans_les_dossiers_absolus() {
        let racine = dossier("trouver");
        let (a, b) = (racine.join("a"), racine.join("b"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let path = std::env::join_paths([&a, &b]).unwrap();
        assert_eq!(trouver(Some(&path)), None);
        assert_eq!(trouver(None), None);

        fs::write(b.join("BambuStudio"), "").unwrap();
        assert_eq!(trouver(Some(&path)), None, "non exécutable");
        script(&b.join("BambuStudio"), "exit 0");
        script(&b.join("bambu-studio"), "exit 0");
        let trouve = trouver(Some(&path)).unwrap();
        assert_eq!(trouve.programme, b.join("bambu-studio"));
        assert!(trouve.arguments.is_empty());

        // Un dossier relatif du PATH n'est jamais suivi.
        let relatif = std::env::join_paths([Path::new("b")]).unwrap();
        assert_eq!(trouver(Some(&relatif)), None);
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn trouver_essaie_flatpak_en_dernier() {
        let racine = dossier("flatpak");
        let path = std::env::join_paths([&racine]).unwrap();
        script(
            &racine.join("flatpak"),
            &format!("[ \"$1 $2\" = \"info {FLATPAK}\" ]"),
        );
        let trouve = trouver(Some(&path)).unwrap();
        assert_eq!(trouve.programme, racine.join("flatpak"));
        assert_eq!(trouve.arguments, ["run", FLATPAK]);
        script(&racine.join("flatpak"), "exit 1");
        assert_eq!(trouver(Some(&path)), None, "flatpak sans Bambu Studio");
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn l_export_suit_la_filiere_et_un_rendu_reussi() {
        let cas = [
            (
                "ok.json",
                &[][..],
                Verrou::Libre,
                Filiere::Build123d,
                Some("exemple/exemple.step"),
            ),
            (
                "ok.json",
                &[],
                Verrou::Libre,
                Filiere::Blender,
                Some("exemple/exemple.stl"),
            ),
            ("ok.json", &[], Verrou::Libre, Filiere::Deux, None),
            (
                "ok.json",
                &["commun/jeux.py"],
                Verrou::Libre,
                Filiere::Build123d,
                Some("exemple/exemple.step"),
            ),
            (
                "avertissement.json",
                &[],
                Verrou::Libre,
                Filiere::Build123d,
                Some("exemple/exemple.step"),
            ),
            ("echec.json", &[], Verrou::Libre, Filiere::Build123d, None),
            ("en_cours.json", &[], Verrou::Tenu, Filiere::Build123d, None),
            (
                "interrompu.json",
                &[],
                Verrou::Libre,
                Filiere::Build123d,
                None,
            ),
            (
                "erreur_usage.json",
                &[],
                Verrou::Libre,
                Filiere::Build123d,
                None,
            ),
        ];
        for (exemple, perimes, verrou, filiere, attendu) in cas {
            let lu = lu(exemple, perimes);
            let vu = affichage(&lu, verrou, None);
            assert_eq!(
                export(&lu, &vu, filiere).as_deref(),
                attendu,
                "{exemple} {filiere:?}"
            );
        }
        let absent = affichage(&EtatLu::Absent, Verrou::Libre, None);
        assert_eq!(export(&EtatLu::Absent, &absent, Filiere::Build123d), None);
        // Un run demandé par l'appli : out/<nom>/ va être vidé.
        let ok = lu("ok.json", &[]);
        let lance = affichage(&ok, Verrou::Libre, Some(crate::runs::Demande::Lance));
        assert_eq!(export(&ok, &lance, Filiere::Build123d), None);
    }

    #[test]
    fn la_3d_et_bambu_studio_ouvrent_le_meme_stl() {
        let EtatLu::Lu { mut etat, perimes } = lu("ok.json", &[]) else {
            panic!("ok.json se lit");
        };
        etat.fichiers = ["exemple/a.png", "exemple/b.stl", "exemple/c.stl"]
            .map(str::to_owned)
            .to_vec();
        let lu = EtatLu::Lu { etat, perimes };
        let vu = affichage(&lu, Verrou::Libre, None);
        assert_eq!(vu.stl.as_deref(), Some("exemple/b.stl"));
        assert_eq!(export(&lu, &vu, Filiere::Blender), vu.stl);
    }

    #[test]
    fn valider_refuse_tout_fichier_hors_de_out_nom() {
        let racine = dossier("valider");
        let sortie = racine.join("out");
        fs::create_dir_all(sortie.join("exemple")).unwrap();
        fs::create_dir_all(sortie.join("autre")).unwrap();
        fs::create_dir_all(racine.join("ailleurs")).unwrap();
        fs::write(sortie.join("exemple/exemple.step"), "step").unwrap();
        fs::write(sortie.join("autre/autre.step"), "step").unwrap();
        fs::write(sortie.join("exemple.json"), "{}").unwrap();
        fs::write(racine.join("ailleurs/secret.step"), "secret").unwrap();
        fs::create_dir_all(sortie.join("exemple/dossier.step")).unwrap();
        symlink(
            racine.join("ailleurs/secret.step"),
            sortie.join("exemple/lien.step"),
        )
        .unwrap();
        symlink(racine.join("ailleurs"), sortie.join("lie")).unwrap();
        fs::write(sortie.join("exemple/.cache.step"), "").unwrap();

        assert_eq!(
            valider(&sortie, "exemple", "exemple/exemple.step").unwrap(),
            sortie.canonicalize().unwrap().join("exemple/exemple.step")
        );
        for (nom, relatif) in [
            ("exemple", "exemple/lien.step"),
            ("exemple", "exemple/dossier.step"),
            ("exemple", "exemple/absent.step"),
            ("exemple", "exemple/.cache.step"),
            ("exemple", "exemple/../ailleurs/secret.step"),
            ("exemple", "exemple/../autre/autre.step"),
            ("exemple", "autre/autre.step"),
            ("exemple", "exemple.json"),
            ("exemple", "/etc/passwd"),
            ("exemple", "exemple/"),
            ("lie", "lie/secret.step"),
        ] {
            assert_eq!(
                valider(&sortie, nom, relatif),
                Err(RefusBambu::HorsDeLaSortie(relatif.to_owned())),
                "{relatif}"
            );
        }
        fs::remove_dir_all(racine).unwrap();
    }

    /// Attend qu'un faux programme ait écrit `fichier` (par renommage), et rend son contenu.
    fn attendre(fichier: &Path) -> String {
        let fin = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(texte) = fs::read_to_string(fichier) {
                return texte;
            }
            assert!(Instant::now() < fin, "{} jamais écrit", fichier.display());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn lancer_passe_le_fichier_en_dernier_argument_sans_shell() {
        let racine = dossier("lancer");
        let note = racine.join("argv");
        let programme = racine.join("faux bambu");
        script(
            &programme,
            &format!(
                "printf '%s|' \"$@\" > '{note}.tmp'; echo >> '{note}.tmp'; mv '{note}.tmp' '{note}'",
                note = note.display()
            ),
        );
        let fichier = racine.join("une pièce; rm -rf $HOME.step");
        let lanceur = Lanceur {
            programme: programme.clone(),
            arguments: vec!["run".to_owned(), FLATPAK.to_owned()],
        };
        lancer(&lanceur, std::slice::from_ref(&fichier)).unwrap();
        assert_eq!(
            attendre(&note),
            format!("run|{FLATPAK}|{}|\n", fichier.display())
        );
        let second = racine.join("seconde.step");
        fs::remove_file(&note).unwrap();
        lancer(&lanceur, &[fichier.clone(), second.clone()]).unwrap();
        assert_eq!(
            attendre(&note),
            format!(
                "run|{FLATPAK}|{}|{}|\n",
                fichier.display(),
                second.display()
            )
        );
        assert_eq!(lancer(&lanceur, &[]), Err(RefusBambu::PasDExport));
        let absent = Lanceur {
            programme: racine.join("absent"),
            arguments: Vec::new(),
        };
        assert!(matches!(
            lancer(&absent, &[fichier]),
            Err(RefusBambu::Lancement(_))
        ));
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn valider_gere_deux_segments_et_refuse_symlink_sur_le_lot() {
        let racine = dossier("valider-lot");
        let sortie = racine.join("out");
        let ailleurs = racine.join("ailleurs");
        fs::create_dir_all(sortie.join("cadeau/boulon")).unwrap();
        fs::create_dir_all(ailleurs.join("boulon")).unwrap();
        fs::write(sortie.join("cadeau/boulon/boulon.step"), "step").unwrap();
        fs::write(ailleurs.join("boulon/boulon.step"), "secret").unwrap();
        symlink(&ailleurs, sortie.join("lot_lie")).unwrap();
        symlink(ailleurs.join("boulon"), sortie.join("cadeau/sous_lie")).unwrap();

        assert_eq!(
            valider(&sortie, "cadeau/boulon", "cadeau/boulon/boulon.step").unwrap(),
            sortie
                .canonicalize()
                .unwrap()
                .join("cadeau/boulon/boulon.step")
        );
        for (id, rel) in [
            ("lot_lie/boulon", "lot_lie/boulon/boulon.step"),
            ("cadeau/sous_lie", "cadeau/sous_lie/boulon.step"),
            ("cadeau/boulon", "cadeau/boulon/../boulon/boulon.step"),
        ] {
            assert_eq!(
                valider(&sortie, id, rel),
                Err(RefusBambu::HorsDeLaSortie(rel.to_owned())),
                "{id} : {rel}"
            );
        }
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn valider_refuse_symlink_ou_fichier_sur_le_dossier_sortie() {
        let racine = dossier("valider-sortie-lien");
        let reel = racine.join("out_reel");
        fs::create_dir_all(reel.join("exemple")).unwrap();
        fs::create_dir_all(reel.join("cadeau/boulon")).unwrap();
        fs::write(reel.join("exemple/exemple.step"), "step").unwrap();
        fs::write(reel.join("cadeau/boulon/boulon.step"), "step").unwrap();

        let lien = racine.join("out_lien");
        symlink(&reel, &lien).unwrap();
        for (id, rel) in [
            ("exemple", "exemple/exemple.step"),
            ("cadeau/boulon", "cadeau/boulon/boulon.step"),
        ] {
            assert_eq!(
                valider(&lien, id, rel),
                Err(RefusBambu::HorsDeLaSortie(rel.to_owned())),
                "symlink sur sortie : {id}"
            );
        }

        let fichier = racine.join("out_fichier");
        fs::write(&fichier, "pas un dossier").unwrap();
        assert_eq!(
            valider(&fichier, "exemple", "exemple/exemple.step"),
            Err(RefusBambu::HorsDeLaSortie(
                "exemple/exemple.step".to_owned()
            ))
        );
        fs::remove_dir_all(racine).unwrap();
    }
}
