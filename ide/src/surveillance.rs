//! Événements de fichiers du dépôt : `pieces/`, `commun/` et `out/` (sur 2 niveaux d'état/verrou
//! seulement), et la racine. Surveiller des dossiers voit les sauvegardes par renommage.

use crate::inventaire::nom_valide;
use notify_debouncer_full::notify::{self, EventKindMask, RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache, new_debouncer_opt};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

/// Attente qui regroupe la rafale d'événements d'un enregistrement.
const REGROUPEMENT: Duration = Duration::from_millis(200);

/// Dossiers surveillés et leur mode ; `out/` est filtré par `classer` à 2 niveaux max.
const DOSSIERS: [(&str, RecursiveMode); 3] = [
    ("pieces", RecursiveMode::Recursive),
    ("commun", RecursiveMode::Recursive),
    ("out", RecursiveMode::Recursive),
];

/// Ce qu'un événement a touché : `veiller` relit l'état d'une pièce, les sources ou les dossiers
/// surveillés selon la cible, puis l'écran.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cible {
    /// Une source ou une dépendance : l'inventaire et les empreintes de toutes les pièces.
    Sources,
    /// `out/<nom>.json`.
    Etat(String),
    /// `out/<nom>.lock`, dont la fermeture signale un run fini, même tué.
    Verrou(String),
    /// `pieces/`, `commun/` ou `out/` lui-même : à surveiller de nouveau.
    Dossiers,
    /// Événements perdus (file du noyau pleine) : tout relire.
    Tout,
}

/// La cible d'un chemin touché, ou `None` s'il ne change rien à l'écran.
pub fn classer(racine: &Path, chemin: &Path) -> Option<Cible> {
    let relatif = chemin.strip_prefix(racine).ok()?;
    let composants: Vec<&str> = relatif
        .components()
        .map(|c| match c {
            Component::Normal(nom) => nom.to_str(),
            _ => None,
        })
        .collect::<Option<_>>()?;
    match composants.as_slice() {
        ["pieces" | "commun" | "out"] => Some(Cible::Dossiers),
        ["pieces" | "commun", reste @ ..]
            if !reste.contains(&"__pycache__")
                && !reste
                    .last()
                    .is_some_and(|f| crate::cotes::est_temporaire(f)) =>
        {
            Some(Cible::Sources)
        }
        ["out", fichier] => classer_fichier_out(None, fichier),
        ["out", lot, fichier] if nom_valide(lot) => classer_fichier_out(Some(lot), fichier),
        _ => None,
    }
}

fn classer_fichier_out(lot: Option<&str>, fichier: &str) -> Option<Cible> {
    let cible = |nom: &str| match lot {
        Some(prefixe) => format!("{prefixe}/{nom}"),
        None => nom.to_owned(),
    };
    if let Some(nom) = fichier.strip_suffix(".json").filter(|n| nom_valide(n)) {
        Some(Cible::Etat(cible(nom)))
    } else {
        let nom = fichier.strip_suffix(".lock").filter(|n| nom_valide(n))?;
        Some(Cible::Verrou(cible(nom)))
    }
}

/// La surveillance en marche ; s'arrête quand elle est lâchée.
pub struct Surveillance {
    racine: PathBuf,
    veille: Debouncer<RecommendedWatcher, RecommendedCache>,
    /// Faux si un dossier existant n'a pas pu être surveillé (limite inotify) : relire en repli.
    complete: bool,
}

impl Surveillance {
    /// Surveille `racine` ; chaque rafale d'événements arrive en un lot de cibles.
    pub fn demarrer(racine: &Path) -> notify::Result<(Self, Receiver<BTreeSet<Cible>>)> {
        let (envoi, reception) = mpsc::channel();
        let pour_classer = racine.to_path_buf();
        let rappel = move |resultat: DebounceEventResult| {
            let cibles: BTreeSet<Cible> = match resultat {
                Ok(evenements) => evenements
                    .iter()
                    .flat_map(|e| {
                        let perdus = e.event.need_rescan().then_some(Cible::Tout);
                        e.event
                            .paths
                            .iter()
                            .filter_map(|p| classer(&pour_classer, p))
                            .chain(perdus)
                    })
                    .collect(),
                Err(erreurs) => {
                    for erreur in erreurs {
                        eprintln!("ide : surveillance : {erreur}");
                    }
                    BTreeSet::from([Cible::Tout])
                }
            };
            if !cibles.is_empty() {
                let _ = envoi.send(cibles);
            }
        };
        // Pas d'ouverture ni de fermeture en lecture : la sonde du verrou ne se voit pas
        // elle-même. La fermeture après écriture reste : c'est le verrou relâché.
        let reglage = notify_debouncer_full::Config::default()
            .with_timeout(REGROUPEMENT)
            .with_notify_config(
                notify::Config::default()
                    .with_event_kinds(EventKindMask::CORE | EventKindMask::ACCESS_CLOSE),
            );
        let veille = new_debouncer_opt(reglage, rappel, RecommendedCache::new())?;
        let mut surveillance = Surveillance {
            racine: racine.to_path_buf(),
            veille,
            complete: false,
        };
        surveillance
            .veille
            .watch(racine, RecursiveMode::NonRecursive)?;
        surveillance.suivre_les_dossiers();
        Ok((surveillance, reception))
    }

    /// (Re)surveille ceux de `pieces/`, `commun/` et `out/` qui existent ; à rappeler sur
    /// `Cible::Dossiers`.
    pub fn suivre_les_dossiers(&mut self) {
        self.complete = true;
        for (dossier, mode) in DOSSIERS {
            let chemin = self.racine.join(dossier);
            let _ = self.veille.unwatch(&chemin);
            if chemin.is_dir()
                && let Err(erreur) = self.veille.watch(&chemin, mode)
            {
                eprintln!("ide : surveillance de {} : {erreur}", chemin.display());
                self.complete = false;
            }
        }
    }

    /// Vrai si chaque dossier existant est surveillé ; sinon, des sauvegardes échappent aux
    /// événements.
    pub fn complete(&self) -> bool {
        self.complete
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::dossier_jetable;
    use std::fs;
    use std::time::Instant;

    #[test]
    fn classer_les_chemins_du_depot() {
        let r = Path::new("/depot");
        let cas = [
            ("/depot/pieces/gachette/piece.py", Some(Cible::Sources)),
            ("/depot/pieces/range_epice/kit.py", Some(Cible::Sources)),
            ("/depot/pieces/gachette/.piece.py.swp", Some(Cible::Sources)),
            ("/depot/pieces/gachette/.piece.py.cote", None),
            ("/depot/pieces/gachette/.scene.py.cote", None),
            ("/depot/commun/jeux.py", Some(Cible::Sources)),
            ("/depot/commun/__pycache__/jeux.cpython-314.pyc", None),
            ("/depot/pieces/__pycache__/x.pyc", None),
            ("/depot/pieces", Some(Cible::Dossiers)),
            ("/depot/out", Some(Cible::Dossiers)),
            (
                "/depot/out/gachette.json",
                Some(Cible::Etat("gachette".into())),
            ),
            (
                "/depot/out/gachette.lock",
                Some(Cible::Verrou("gachette".into())),
            ),
            ("/depot/out/gachette.json.tmp", None),
            ("/depot/out/gachette.log", None),
            ("/depot/out/gachette", None),
            ("/depot/out/gachette/face.png", None),
            (
                "/depot/out/cadeau_didier/boulon.json",
                Some(Cible::Etat("cadeau_didier/boulon".into())),
            ),
            (
                "/depot/out/cadeau_didier/boulon.lock",
                Some(Cible::Verrou("cadeau_didier/boulon".into())),
            ),
            ("/depot/out/cadeau_didier/boulon.json.tmp", None),
            ("/depot/out/cadeau_didier/boulon.log", None),
            ("/depot/out/cadeau_didier/boulon", None),
            ("/depot/out/cadeau_didier/boulon/face.png", None),
            ("/depot/out/cadeau_didier/boulon/boulon.stl", None),
            ("/depot/out/Cadeau/boulon.json", None),
            ("/depot/out/cadeau_didier/Boulon.json", None),
            ("/depot/out/cadeau_didier/boulon/extra.json", None),
            ("/depot/out/Gachette.json", None),
            ("/depot/out/.json", None),
            ("/depot/atelier/generer.py", None),
            ("/depot/README.md", None),
            ("/ailleurs/pieces/x/piece.py", None),
        ];
        for (chemin, attendu) in cas {
            assert_eq!(classer(r, Path::new(chemin)), attendu, "{chemin}");
        }
    }

    /// Attend un lot qui contient `cible`, jusqu'à 10 s.
    fn attendre(reception: &Receiver<BTreeSet<Cible>>, cible: &Cible) -> bool {
        let fin = Instant::now() + Duration::from_secs(10);
        while let Some(reste) = fin.checked_duration_since(Instant::now()) {
            match reception.recv_timeout(reste) {
                Ok(cibles) if cibles.contains(cible) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        false
    }

    /// Vide les lots en attente, le temps d'une rafale.
    fn vider(reception: &Receiver<BTreeSet<Cible>>) {
        while reception.recv_timeout(REGROUPEMENT * 3).is_ok() {}
    }

    #[test]
    fn une_sauvegarde_par_renommage_est_vue() {
        let racine = dossier_jetable("renommage");
        fs::create_dir_all(racine.join("pieces/exemple")).unwrap();
        fs::write(racine.join("pieces/exemple/piece.py"), "A = 1\n").unwrap();
        let (_surveillance, reception) = Surveillance::demarrer(&racine).unwrap();
        vider(&reception);
        let temporaire = racine.join("pieces/exemple/piece.py.tmp");
        fs::write(&temporaire, "A = 2\n").unwrap();
        vider(&reception);
        fs::rename(&temporaire, racine.join("pieces/exemple/piece.py")).unwrap();
        assert!(attendre(&reception, &Cible::Sources));
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_dossier_de_sortie_ne_apres_le_demarrage_est_suivi() {
        let racine = dossier_jetable("sortie-tardive");
        fs::create_dir_all(racine.join("pieces")).unwrap();
        let (mut surveillance, reception) = Surveillance::demarrer(&racine).unwrap();
        fs::create_dir_all(racine.join("out")).unwrap();
        assert!(attendre(&reception, &Cible::Dossiers));
        surveillance.suivre_les_dossiers();
        vider(&reception);
        fs::write(racine.join("out/exemple.json.tmp"), "{}").unwrap();
        fs::rename(
            racine.join("out/exemple.json.tmp"),
            racine.join("out/exemple.json"),
        )
        .unwrap();
        assert!(attendre(&reception, &Cible::Etat("exemple".into())));
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn un_dossier_qu_on_ne_peut_pas_surveiller_rend_la_surveillance_incomplete() {
        // Root surveille même un dossier en 000 : le cas ne se reproduit pas.
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let racine = dossier_jetable("incomplete");
        fs::create_dir_all(racine.join("pieces")).unwrap();
        let droits = |mode| fs::Permissions::from_mode(mode);
        fs::set_permissions(racine.join("pieces"), droits(0o000)).unwrap();
        let (mut surveillance, _reception) = Surveillance::demarrer(&racine).unwrap();
        assert!(!surveillance.complete());
        fs::set_permissions(racine.join("pieces"), droits(0o755)).unwrap();
        surveillance.suivre_les_dossiers();
        assert!(surveillance.complete());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn la_sonde_du_verrou_ne_se_voit_pas_elle_meme() {
        let racine = dossier_jetable("sonde-muette");
        fs::create_dir_all(racine.join("out")).unwrap();
        fs::write(racine.join("out/exemple.lock"), "").unwrap();
        let (_surveillance, reception) = Surveillance::demarrer(&racine).unwrap();
        vider(&reception);
        for _ in 0..5 {
            crate::etat::sonder_verrou(&racine.join("out/exemple.lock"));
        }
        assert!(reception.recv_timeout(REGROUPEMENT * 5).is_err());
        fs::remove_dir_all(racine).unwrap();
    }

    #[test]
    fn la_surveillance_recursive_voit_out_lot_et_ignore_ses_exports() {
        let racine = dossier_jetable("sortie-lot");
        fs::create_dir_all(racine.join("out/cadeau/boulon")).unwrap();
        let (_surveillance, reception) = Surveillance::demarrer(&racine).unwrap();
        vider(&reception);

        // Un export ou PNG sous out/<lot>/<piece>/ ne déclenche aucune cible.
        fs::write(racine.join("out/cadeau/boulon/face.png"), "png").unwrap();
        fs::write(racine.join("out/cadeau/boulon/boulon.stl"), "stl").unwrap();
        assert!(reception.recv_timeout(REGROUPEMENT * 4).is_err());

        // L'état JSON 2 niveaux remonte bien sous `cadeau/boulon`.
        fs::write(racine.join("out/cadeau/boulon.json.tmp"), "{}").unwrap();
        fs::rename(
            racine.join("out/cadeau/boulon.json.tmp"),
            racine.join("out/cadeau/boulon.json"),
        )
        .unwrap();
        assert!(attendre(&reception, &Cible::Etat("cadeau/boulon".into())));
        fs::remove_dir_all(racine).unwrap();
    }
}
