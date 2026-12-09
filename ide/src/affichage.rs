//! `affichage()` : seule source de l'écran. Fonction pure qui déduit ce que montre une pièce de
//! son état lu, de son verrou et de la demande de l'appli dans la file des runs.

use crate::etat::{Ecart, Etat, EtatLu, NomEtat, Verrou, Vues};
use crate::runs::Demande;
use serde::Serialize;

/// État montré sur la ligne d'état et dans la liste (tableau 4A, plus l'erreur d'usage).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum EtatAffiche {
    #[serde(rename = "jamais")]
    Jamais,
    #[serde(rename = "en cours")]
    EnCours,
    #[serde(rename = "en attente")]
    EnAttente,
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
    #[serde(rename = "périmé")]
    Perime,
    #[serde(rename = "illisible")]
    Illisible,
}

impl EtatAffiche {
    /// Symbole et mot de l'état (5A) : jamais la couleur seule.
    fn symbole_et_mot(self) -> (&'static str, &'static str) {
        match self {
            EtatAffiche::Jamais => ("○", "jamais généré"),
            EtatAffiche::EnCours => ("↻", "en cours"),
            EtatAffiche::EnAttente => ("…", "en attente"),
            EtatAffiche::Ok => ("✓", "OK"),
            EtatAffiche::Avertissement => ("!", "AVERTISSEMENT"),
            EtatAffiche::Echec => ("✗", "ÉCHEC"),
            EtatAffiche::ErreurUsage => ("✗", "erreur d'usage"),
            EtatAffiche::Interrompu => ("■", "interrompu"),
            EtatAffiche::Perime => ("△", "périmé"),
            EtatAffiche::Illisible => ("?", "état illisible"),
        }
    }
}

/// Marque d'une vue (4A) : au plus une, par priorité en cours > dernier réussi > périmé.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Marque {
    /// Rien à montrer : la vue se vide.
    #[serde(rename = "vide")]
    Vide,
    /// Grisée sous un bandeau « en cours ».
    #[serde(rename = "en cours")]
    EnCours,
    #[serde(rename = "nette")]
    Nette,
    /// 3D d'un ÉCHEC : « dernier rendu réussi, pas la version actuelle ».
    #[serde(rename = "dernier réussi")]
    DernierReussi,
    #[serde(rename = "périmé")]
    Perime,
}

/// Bandeau posé sur une vue : son texte, et s'il se pose même quand la vue n'a rien à montrer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Bandeau {
    pub texte: &'static str,
    pub meme_vide: bool,
}

/// Le bandeau d'une vue sous sa marque : « en cours » même sur une vue vide, les autres sur une
/// vue montrée seulement.
fn bandeau(marque: Marque) -> Option<Bandeau> {
    let (texte, meme_vide) = match marque {
        Marque::Vide | Marque::Nette => return None,
        Marque::EnCours => ("en cours", true),
        Marque::DernierReussi => ("dernier rendu réussi, pas la version actuelle", false),
        Marque::Perime => ("périmé", false),
    };
    Some(Bandeau { texte, meme_vide })
}

/// Ce que l'écran montre d'une pièce. `stl` et `pngs` à `None` : garder ce qui est affiché,
/// sauf sous la marque `vide`. Les chemins sont relatifs à `out/`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Affichage {
    pub etat: EtatAffiche,
    pub symbole: &'static str,
    pub mot: &'static str,
    pub detail: Option<String>,
    /// Run lancé hors de l'appli (terminal), vu à son verrou.
    pub externe: bool,
    pub arreter: bool,
    /// Début du run en cours, pour le chrono.
    pub chrono: Option<String>,
    /// Fin du dernier run.
    pub fin: Option<String>,
    /// Date dont l'écran montre l'âge : la fin du dernier run, rien pendant un run.
    pub age: Option<String>,
    /// Générer se lit « Relancer » : un run est en cours ou en attente.
    pub relancer: bool,
    /// Trace dépliée d'office, si la fenêtre est assez haute.
    pub trace_ouverte: bool,
    pub bandeau_3d: Option<Bandeau>,
    pub bandeau_png: Option<Bandeau>,
    /// Jeton de l'état lu, distinct à chaque run : marque l'adresse des PNG et du STL.
    pub jeton: Option<String>,
    pub vue_3d: Marque,
    pub vues_png: Marque,
    pub stl: Option<String>,
    pub pngs: Option<Vec<String>>,
    pub perimes: Vec<String>,
    pub message: Option<String>,
    pub ecarts: Vec<Ecart>,
    pub log: Option<String>,
    pub dimensions: Option<[Option<f64>; 3]>,
    pub volume: Option<f64>,
    pub vues: Option<Vues>,
}

impl Affichage {
    /// Les données du dernier état lu, sans décision d'affichage.
    fn depuis(lu: &EtatLu, etat_affiche: EtatAffiche) -> Self {
        let (symbole, mot) = etat_affiche.symbole_et_mot();
        let mut affichage = Affichage {
            etat: etat_affiche,
            symbole,
            mot,
            detail: None,
            externe: false,
            arreter: false,
            chrono: None,
            fin: None,
            age: None,
            relancer: false,
            trace_ouverte: false,
            bandeau_3d: None,
            bandeau_png: None,
            jeton: None,
            vue_3d: Marque::Nette,
            vues_png: Marque::Nette,
            stl: None,
            pngs: None,
            perimes: Vec::new(),
            message: None,
            ecarts: Vec::new(),
            log: None,
            dimensions: None,
            volume: None,
            vues: None,
        };
        if let EtatLu::Lu { etat, perimes } = lu {
            affichage.fin = etat.fin.clone();
            affichage.jeton = Some(etat.jeton.clone());
            affichage.perimes = perimes.clone();
            affichage.message = etat.message.clone();
            affichage.ecarts = etat.ecarts.clone();
            affichage.log = Some(etat.log.clone());
            affichage.dimensions = etat.dimensions;
            affichage.volume = etat.volume;
            affichage.vues = etat.vues.clone();
        }
        affichage
    }

    fn marques(mut self, vue_3d: Marque, vues_png: Marque) -> Self {
        self.vue_3d = vue_3d;
        self.vues_png = vues_png;
        self
    }

    /// Les règles de l'écran tirées de l'état et des marques : libellé de Générer, âge, trace,
    /// bandeaux.
    fn regles(mut self) -> Self {
        self.relancer = matches!(self.etat, EtatAffiche::EnCours | EtatAffiche::EnAttente);
        self.age = if self.relancer {
            None
        } else {
            self.fin.clone()
        };
        self.trace_ouverte = matches!(self.etat, EtatAffiche::Echec | EtatAffiche::ErreurUsage);
        self.bandeau_3d = bandeau(self.vue_3d);
        self.bandeau_png = bandeau(self.vues_png);
        self
    }
}

/// Ce que montre une pièce. Pure : `lu` vient de `etat::lire`, `verrou` de
/// `etat::sonder_verrou`, `demande` de la file des runs.
pub fn affichage(lu: &EtatLu, verrou: Verrou, demande: Option<Demande>) -> Affichage {
    selon_la_demande(lu, verrou, demande).regles()
}

fn selon_la_demande(lu: &EtatLu, verrou: Verrou, demande: Option<Demande>) -> Affichage {
    let disque = match lu {
        EtatLu::Lu { etat, .. } => Some(&**etat),
        _ => None,
    };
    let en_cours_sur_disque = disque.filter(|e| e.etat == NomEtat::EnCours);
    let run_tenu = en_cours_sur_disque.is_some() && verrou == Verrou::Tenu;

    match demande {
        Some(Demande::Arrete) => interrompu(lu),
        // Le début d'un « en cours » au verrou libre est celui d'un run mort, pas du sien.
        Some(Demande::Lance) => en_cours(lu, en_cours_sur_disque.filter(|_| run_tenu), false),
        Some(Demande::Relance) => en_cours(lu, None, false),
        Some(Demande::EnAttente) => {
            let mut affichage = Affichage::depuis(lu, EtatAffiche::EnAttente)
                .marques(Marque::EnCours, Marque::EnCours);
            affichage.arreter = run_tenu;
            affichage.externe = run_tenu;
            affichage.detail = run_tenu.then(|| "terminal".to_owned());
            affichage
        }
        None => selon_le_disque(lu, verrou),
    }
}

fn selon_le_disque(lu: &EtatLu, verrou: Verrou) -> Affichage {
    let (etat, perimes) = match lu {
        EtatLu::Absent => {
            return Affichage::depuis(lu, EtatAffiche::Jamais).marques(Marque::Vide, Marque::Vide);
        }
        EtatLu::Illisible(refus) => {
            let mut affichage = Affichage::depuis(lu, EtatAffiche::Illisible);
            affichage.detail = Some(refus.to_string());
            return affichage;
        }
        EtatLu::Lu { etat, perimes } => (etat, perimes),
    };
    match etat.etat {
        NomEtat::EnCours if verrou == Verrou::Tenu => en_cours(lu, Some(etat), true),
        // « en cours » sur disque et verrou libre : le run a été tué (D9).
        NomEtat::EnCours | NomEtat::Interrompu => interrompu(lu),
        NomEtat::Ok | NomEtat::Avertissement if !perimes.is_empty() => {
            let mut affichage = rendu(lu, etat, EtatAffiche::Perime);
            affichage.detail = Some(noms_de_fichier(perimes));
            affichage.marques(Marque::Perime, Marque::Perime)
        }
        NomEtat::Ok => rendu(lu, etat, EtatAffiche::Ok),
        NomEtat::Avertissement => {
            let mut affichage = rendu(lu, etat, EtatAffiche::Avertissement);
            affichage.detail = compte_des_ecarts(etat);
            affichage
        }
        NomEtat::Echec | NomEtat::ErreurUsage => {
            let etat_affiche = if etat.etat == NomEtat::Echec {
                EtatAffiche::Echec
            } else {
                EtatAffiche::ErreurUsage
            };
            let mut affichage = rendu(lu, etat, etat_affiche);
            affichage.detail = compte_des_ecarts(etat);
            // Un ÉCHEC n'exporte pas de STL : la 3D garde le dernier rendu réussi.
            affichage.stl = None;
            let png = if perimes.is_empty() {
                Marque::Nette
            } else {
                Marque::Perime
            };
            affichage.marques(Marque::DernierReussi, png)
        }
    }
}

/// Un run en cours : vues grisées, Arrêter. `disque` : l'état « en cours » qui donne le chrono.
fn en_cours(lu: &EtatLu, disque: Option<&Etat>, externe: bool) -> Affichage {
    let mut affichage =
        Affichage::depuis(lu, EtatAffiche::EnCours).marques(Marque::EnCours, Marque::EnCours);
    affichage.externe = externe;
    affichage.arreter = true;
    affichage.chrono = disque.map(|etat| etat.debut.clone());
    affichage.detail = externe.then(|| "terminal".to_owned());
    affichage
}

/// Run arrêté : les dernières vues restent, la 3D marquée périmée.
fn interrompu(lu: &EtatLu) -> Affichage {
    Affichage::depuis(lu, EtatAffiche::Interrompu).marques(Marque::Perime, Marque::Nette)
}

/// Un état final : les vues et le STL qu'il a écrits.
fn rendu(lu: &EtatLu, etat: &Etat, etat_affiche: EtatAffiche) -> Affichage {
    let mut affichage = Affichage::depuis(lu, etat_affiche);
    affichage.stl = etat.fichier(".stl").cloned();
    affichage.pngs = Some(
        etat.fichiers
            .iter()
            .filter(|f| f.ends_with(".png"))
            .cloned()
            .collect(),
    );
    affichage
}

fn compte_des_ecarts(etat: &Etat) -> Option<String> {
    match etat.ecarts.len() {
        0 => None,
        1 => Some("1 écart".to_owned()),
        n => Some(format!("{n} écarts")),
    }
}

/// « kit.py, jeux.py » : le nom de chaque fichier changé.
fn noms_de_fichier(chemins: &[String]) -> String {
    chemins
        .iter()
        .map(|chemin| chemin.rsplit('/').next().unwrap_or(chemin))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::etat::{Refus, analyser};
    use crate::tests::fixtures;
    use std::fs;

    fn lu(exemple: &str, perimes: &[&str]) -> EtatLu {
        let texte = fs::read(fixtures().join("etats").join(exemple)).unwrap();
        EtatLu::Lu {
            etat: Box::new(analyser(&texte, "exemple").unwrap()),
            perimes: perimes.iter().map(|p| (*p).to_owned()).collect(),
        }
    }

    fn version_2() -> EtatLu {
        let texte = fs::read(fixtures().join("etats/ok.json")).unwrap();
        let mut valeur: serde_json::Value = serde_json::from_slice(&texte).unwrap();
        valeur["version"] = 2.into();
        let refus = analyser(valeur.to_string().as_bytes(), "exemple").unwrap_err();
        EtatLu::Illisible(refus)
    }

    fn sans_fin() -> EtatLu {
        let texte = fs::read(fixtures().join("etats/ok.json")).unwrap();
        let mut valeur: serde_json::Value = serde_json::from_slice(&texte).unwrap();
        valeur.as_object_mut().unwrap().remove("fin");
        EtatLu::Illisible(analyser(valeur.to_string().as_bytes(), "exemple").unwrap_err())
    }

    fn tronque() -> EtatLu {
        let texte = fs::read(fixtures().join("etats/ok.json")).unwrap();
        EtatLu::Illisible(analyser(&texte[..100], "exemple").unwrap_err())
    }

    /// Un cas de la table : entrées décrites pour le bouchon de l'écran, et attendus clés.
    struct Cas {
        nom: &'static str,
        source: &'static str,
        lu: EtatLu,
        verrou: Verrou,
        demande: Option<Demande>,
        etat: EtatAffiche,
        marques: (Marque, Marque),
        arreter: bool,
        detail: Option<&'static str>,
    }

    #[allow(clippy::too_many_arguments)] // une ligne de la table : chaque colonne est un argument
    fn cas(
        nom: &'static str,
        source: &'static str,
        lu: EtatLu,
        verrou: Verrou,
        demande: Option<Demande>,
        etat: EtatAffiche,
        marques: (Marque, Marque),
        arreter: bool,
        detail: Option<&'static str>,
    ) -> Cas {
        Cas {
            nom,
            source,
            lu,
            verrou,
            demande,
            etat,
            marques,
            arreter,
            detail,
        }
    }

    #[rustfmt::skip] // une ligne par cas, alignée comme le tableau 4A
    fn table() -> Vec<Cas> {
        use EtatAffiche as E;
        use Marque as M;
        use Verrou::{Libre, Tenu};
        let grise = (M::EnCours, M::EnCours);
        let nette = (M::Nette, M::Nette);
        let p = "pieces/exemple/piece.py";
        vec![
            // Tableau 4A, une ligne par état.
            cas("jamais", "absent", EtatLu::Absent, Libre, None, E::Jamais, (M::Vide, M::Vide), false, None),
            cas("en_cours", "etats/en_cours.json", lu("en_cours.json", &[]), Tenu, Some(Demande::Lance), E::EnCours, grise, true, None),
            cas("en_attente_terminal", "etats/en_cours.json", lu("en_cours.json", &[]), Tenu, Some(Demande::EnAttente), E::EnAttente, grise, true, Some("terminal")),
            cas("ok", "etats/ok.json", lu("ok.json", &[]), Libre, None, E::Ok, nette, false, None),
            cas("avertissement", "etats/avertissement.json", lu("avertissement.json", &[]), Libre, None, E::Avertissement, nette, false, Some("1 écart")),
            cas("echec", "etats/echec.json", lu("echec.json", &[]), Libre, None, E::Echec, (M::DernierReussi, M::Nette), false, Some("1 écart")),
            cas("interrompu", "etats/interrompu.json", lu("interrompu.json", &[]), Libre, None, E::Interrompu, (M::Perime, M::Nette), false, None),
            cas("perime", "etats/ok.json", lu("ok.json", &["commun/jeux.py"]), Libre, None, E::Perime, (M::Perime, M::Perime), false, Some("jeux.py")),
            cas("illisible", "etats/ok.json sans fin", sans_fin(), Libre, None, E::Illisible, nette, false, Some("champ manquant : fin")),
            // Remplacé, Arrêter, externe (D21), verrou libre (D9), version inconnue.
            cas("remplace", "etats/interrompu.json", lu("interrompu.json", &[]), Libre, Some(Demande::Relance), E::EnCours, grise, true, None),
            cas("remplace_pendant_l_arret", "etats/en_cours.json", lu("en_cours.json", &[]), Tenu, Some(Demande::Relance), E::EnCours, grise, true, None),
            cas("arrete", "etats/en_cours.json", lu("en_cours.json", &[]), Tenu, Some(Demande::Arrete), E::Interrompu, (M::Perime, M::Nette), false, None),
            cas("externe", "etats/en_cours.json", lu("en_cours.json", &[]), Tenu, None, E::EnCours, grise, true, Some("terminal")),
            cas("en_cours_verrou_libre", "etats/en_cours.json", lu("en_cours.json", &[]), Libre, None, E::Interrompu, (M::Perime, M::Nette), false, None),
            cas("version_inconnue", "etats/ok.json, version 2", version_2(), Libre, None, E::Illisible, nette, false, Some("version 2 inconnue")),
            // Autres combinaisons du contrat.
            cas("lance_avant_l_etat", "etats/ok.json", lu("ok.json", &[]), Libre, Some(Demande::Lance), E::EnCours, grise, true, None),
            cas("lance_apres_un_run_tue", "etats/en_cours.json", lu("en_cours.json", &[]), Libre, Some(Demande::Lance), E::EnCours, grise, true, None),
            cas("en_attente_file", "etats/ok.json", lu("ok.json", &[]), Libre, Some(Demande::EnAttente), E::EnAttente, grise, false, None),
            cas("final_verrou_tenu", "etats/ok.json", lu("ok.json", &[]), Tenu, None, E::Ok, nette, false, None),
            cas("echec_exception", "etats/echec_exception.json", lu("echec_exception.json", &[]), Libre, None, E::Echec, (M::DernierReussi, M::Nette), false, None),
            cas("echec_perime", "etats/echec.json", lu("echec.json", &[p]), Libre, None, E::Echec, (M::DernierReussi, M::Perime), false, Some("1 écart")),
            cas("echec_source_disparue", "etats/echec_source_disparue.json", lu("echec_source_disparue.json", &[]), Libre, None, E::Echec, (M::DernierReussi, M::Nette), false, None),
            cas("erreur_usage", "etats/erreur_usage.json", lu("erreur_usage.json", &[]), Libre, None, E::ErreurUsage, (M::DernierReussi, M::Nette), false, None),
            cas("avertissement_perime", "etats/avertissement.json", lu("avertissement.json", &["commun/jeux.py", p]), Libre, None, E::Perime, (M::Perime, M::Perime), false, Some("jeux.py, piece.py")),
        ]
    }

    #[test]
    fn la_table_d_affichage() {
        for cas in table() {
            let obtenu = affichage(&cas.lu, cas.verrou, cas.demande);
            let nom = cas.nom;
            assert_eq!(obtenu.etat, cas.etat, "{nom}");
            assert_eq!((obtenu.vue_3d, obtenu.vues_png), cas.marques, "{nom}");
            assert_eq!(obtenu.arreter, cas.arreter, "{nom}");
            if cas.etat != EtatAffiche::Illisible || cas.detail.is_some() {
                assert_eq!(obtenu.detail.as_deref(), cas.detail, "{nom}");
            }
            assert_eq!(obtenu.symbole, cas.etat.symbole_et_mot().0, "{nom}");
        }
    }

    #[test]
    fn l_externe_et_le_chrono_viennent_de_l_etat_en_cours() {
        let en_cours = lu("en_cours.json", &[]);
        let externe = affichage(&en_cours, Verrou::Tenu, None);
        assert!(externe.externe);
        assert_eq!(externe.chrono.as_deref(), Some("2026-12-08T16:30:00+01:00"));
        let lance = affichage(&en_cours, Verrou::Tenu, Some(Demande::Lance));
        assert!(!lance.externe);
        assert_eq!(lance.chrono, externe.chrono);
        // Un run remplacé repart de zéro : l'ancien début ne compte plus (8A).
        let remplace = affichage(&en_cours, Verrou::Tenu, Some(Demande::Relance));
        assert_eq!(remplace.chrono, None);
        let avant_l_etat = affichage(&lu("ok.json", &[]), Verrou::Libre, Some(Demande::Lance));
        assert_eq!(avant_l_etat.chrono, None);
        let apres_un_run_tue = affichage(&en_cours, Verrou::Libre, Some(Demande::Lance));
        assert_eq!(apres_un_run_tue.chrono, None, "début d'un run mort");
        assert_eq!(avant_l_etat.chrono, None);
    }

    #[test]
    fn un_run_remplace_ne_s_affiche_jamais_interrompu() {
        for (exemple, verrou) in [
            ("interrompu.json", Verrou::Libre),
            ("en_cours.json", Verrou::Libre),
            ("en_cours.json", Verrou::Tenu),
            ("ok.json", Verrou::Libre),
        ] {
            let obtenu = affichage(&lu(exemple, &[]), verrou, Some(Demande::Relance));
            assert_eq!(obtenu.etat, EtatAffiche::EnCours, "{exemple}");
        }
    }

    #[test]
    fn les_vues_suivent_l_etat_final_ou_restent_en_place() {
        let ok = affichage(&lu("ok.json", &[]), Verrou::Libre, None);
        assert_eq!(ok.stl.as_deref(), Some("exemple/exemple.stl"));
        assert_eq!(ok.pngs.as_ref().map(Vec::len), Some(10));
        assert_eq!(ok.fin.as_deref(), Some("2026-12-08T16:30:04+01:00"));
        assert_eq!(ok.log.as_deref(), Some("exemple.log"));
        assert!(ok.vues.is_some());

        let echec = affichage(&lu("echec.json", &[]), Verrou::Libre, None);
        assert_eq!(echec.stl, None, "la 3D garde le dernier STL réussi");
        assert_eq!(echec.pngs.as_ref().map(Vec::len), Some(10));
        assert_eq!(echec.message.as_deref(), Some("rien n'est exporté"));

        let exception = affichage(&lu("echec_exception.json", &[]), Verrou::Libre, None);
        assert_eq!(exception.pngs, Some(Vec::new()));

        for garde in [
            affichage(&lu("en_cours.json", &[]), Verrou::Tenu, None),
            affichage(&lu("interrompu.json", &[]), Verrou::Libre, None),
            affichage(&tronque(), Verrou::Libre, None),
        ] {
            assert_eq!((garde.stl, garde.pngs), (None, None), "{:?}", garde.etat);
        }
        let illisible = affichage(&tronque(), Verrou::Libre, None);
        assert!(illisible.detail.unwrap().starts_with("JSON invalide"));
        assert!(matches!(tronque(), EtatLu::Illisible(Refus::Json(_))));
    }

    #[test]
    fn les_regles_de_l_ecran_viennent_de_l_affichage() {
        let regles = |a: &Affichage| (a.relancer, a.age.is_some(), a.trace_ouverte);
        let texte = |b: Option<Bandeau>| b.map(|b| (b.texte, b.meme_vide));
        let ok = affichage(&lu("ok.json", &[]), Verrou::Libre, None);
        assert_eq!(regles(&ok), (false, true, false));
        assert_eq!((ok.bandeau_3d, ok.bandeau_png), (None, None));
        for demande in [Demande::Lance, Demande::EnAttente, Demande::Relance] {
            let run = affichage(&lu("ok.json", &[]), Verrou::Libre, Some(demande));
            assert_eq!(regles(&run), (true, false, false), "{demande:?}");
            assert_eq!(
                texte(run.bandeau_3d),
                Some(("en cours", true)),
                "{demande:?}"
            );
            assert_eq!(
                texte(run.bandeau_png),
                Some(("en cours", true)),
                "{demande:?}"
            );
        }
        for exemple in ["echec.json", "erreur_usage.json"] {
            let echec = affichage(&lu(exemple, &[]), Verrou::Libre, None);
            assert_eq!(regles(&echec), (false, true, true), "{exemple}");
            let dernier = "dernier rendu réussi, pas la version actuelle";
            assert_eq!(texte(echec.bandeau_3d), Some((dernier, false)), "{exemple}");
            assert_eq!(echec.bandeau_png, None, "{exemple}");
        }
        let perime = affichage(&lu("ok.json", &["commun/jeux.py"]), Verrou::Libre, None);
        assert_eq!(texte(perime.bandeau_3d), Some(("périmé", false)));
        assert_eq!(texte(perime.bandeau_png), Some(("périmé", false)));
        let arrete = affichage(
            &lu("en_cours.json", &[]),
            Verrou::Tenu,
            Some(Demande::Arrete),
        );
        assert_eq!(
            regles(&arrete),
            (false, false, false),
            "interrompu : pas de fin"
        );
        assert_eq!(texte(arrete.bandeau_3d), Some(("périmé", false)));
    }

    #[test]
    fn le_jeton_change_avec_l_etat_lu() {
        let jeton = |exemple| affichage(&lu(exemple, &[]), Verrou::Libre, None).jeton;
        assert_eq!(jeton("ok.json"), jeton("ok.json"));
        assert_ne!(jeton("ok.json"), jeton("avertissement.json"));
        assert_eq!(jeton("ok.json").map(|j| j.len()), Some(16));
        assert_eq!(affichage(&EtatLu::Absent, Verrou::Libre, None).jeton, None);
    }

    /// Sorties de référence lues par le bouchon de l'écran : écrites si elles manquent,
    /// comparées sinon. Une sortie changée exprès : supprimer le fichier et relancer.
    #[test]
    fn les_sorties_de_reference_d_affichage() {
        let dossier = fixtures().join("affichage");
        fs::create_dir_all(&dossier).unwrap();
        let table = table();
        for cas in &table {
            let reference = serde_json::json!({
                "cas": cas.nom,
                "entree": {
                    "etat": cas.source,
                    "perimes": match &cas.lu { EtatLu::Lu { perimes, .. } => perimes.clone(), _ => Vec::new() },
                    "verrou": cas.verrou,
                    "demande": cas.demande,
                },
                "affichage": affichage(&cas.lu, cas.verrou, cas.demande),
            });
            let texte = serde_json::to_string_pretty(&reference).unwrap() + "\n";
            let fichier = dossier.join(format!("{}.json", cas.nom));
            match fs::read_to_string(&fichier) {
                Ok(ecrit) => assert_eq!(
                    ecrit,
                    texte,
                    "{} diffère d'affichage() : le supprimer pour le réécrire",
                    fichier.display()
                ),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    fs::write(&fichier, texte).unwrap()
                }
                Err(e) => panic!("{} : {e}", fichier.display()),
            }
        }
        for entree in fs::read_dir(&dossier).unwrap() {
            let nom = entree.unwrap().file_name().to_string_lossy().into_owned();
            let cas = nom.strip_suffix(".json").unwrap_or(&nom);
            assert!(
                table.iter().any(|c| c.nom == cas),
                "{nom} ne correspond à aucun cas de la table"
            );
        }
    }
}
