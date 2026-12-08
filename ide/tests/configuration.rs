//! Garde-fous de la configuration Tauri et de l'écran servi : CSP, capabilities, fenêtre.

use std::fs;
use std::path::Path;

/// Permissions qu'une capability peut accorder ; un lot qui expose une commande y ajoute la
/// sienne, avec son test.
const PERMISSIONS_ADMISES: &[&str] = &[];

/// Sources qu'une directive de la CSP peut nommer : aucune origine distante.
const SOURCES_ADMISES: &[&str] = &["'self'", "'none'"];

fn lire(chemin: &str) -> String {
    let complet = Path::new(env!("CARGO_MANIFEST_DIR")).join(chemin);
    fs::read_to_string(&complet).unwrap_or_else(|e| panic!("{}: {e}", complet.display()))
}

fn json(chemin: &str) -> serde_json::Value {
    serde_json::from_str(&lire(chemin)).unwrap()
}

#[test]
fn la_csp_ne_nomme_que_le_dossier_servi() {
    let conf = json("tauri.conf.json");
    let csp = conf["app"]["security"]["csp"].as_str().unwrap();
    let directives: Vec<&str> = csp.split(';').map(str::trim).collect();
    for directive in [
        "default-src",
        "script-src",
        "style-src",
        "connect-src",
        "object-src",
    ] {
        assert!(
            directives.iter().any(|d| d.starts_with(directive)),
            "{directive} manque à la CSP"
        );
    }
    for directive in directives {
        let mut mots = directive.split_whitespace();
        let nom = mots.next().unwrap();
        for source in mots {
            assert!(
                SOURCES_ADMISES.contains(&source),
                "{nom} admet {source}, hors de 'self'"
            );
        }
    }
}

#[test]
fn la_fenetre_garde_sa_taille_minimale_et_le_pont_global() {
    let conf = json("tauri.conf.json");
    assert_eq!(conf["build"]["frontendDist"], "ui");
    assert_eq!(conf["app"]["withGlobalTauri"], true);
    let fenetres = conf["app"]["windows"].as_array().unwrap();
    assert_eq!(fenetres.len(), 1);
    assert_eq!(fenetres[0]["label"], "main");
    assert_eq!(fenetres[0]["minWidth"], 1100);
    assert_eq!(fenetres[0]["minHeight"], 480);
}

#[test]
fn les_capabilities_restent_locales_et_limitees() {
    let dossier = Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
    let mut vues = 0;
    for entree in fs::read_dir(dossier).unwrap() {
        let chemin = entree.unwrap().path();
        let capability: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&chemin).unwrap()).unwrap();
        let nom = chemin.display();
        assert_eq!(capability["local"], true, "{nom} : local");
        assert!(
            capability.get("remote").is_none(),
            "{nom} : origine distante"
        );
        assert_eq!(capability["windows"], serde_json::json!(["main"]), "{nom}");
        for permission in capability["permissions"].as_array().unwrap() {
            let permission = permission.as_str().unwrap_or_default();
            assert!(
                PERMISSIONS_ADMISES.contains(&permission),
                "{nom} accorde {permission}, absente de PERMISSIONS_ADMISES"
            );
        }
        vues += 1;
    }
    assert!(vues > 0, "aucune capability");
}

#[test]
fn l_ecran_ne_porte_ni_script_ni_style_en_ligne() {
    let page = lire("ui/index.html").to_lowercase();
    assert!(!page.contains("<style"), "balise <style> en ligne");
    assert!(!page.contains(" style="), "attribut style en ligne");
    for suite in page.split(" on").skip(1) {
        let nom: String = suite
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .collect();
        let attribut = suite[nom.len()..].trim_start().starts_with('=');
        assert!(!attribut, "gestionnaire d'événement en ligne : on{nom}=");
    }
    for balise in page.split("<script").skip(1) {
        let ouverture = balise.split('>').next().unwrap_or_default();
        assert!(
            ouverture.contains(" src="),
            "script en ligne : <script{ouverture}>"
        );
    }
}

#[test]
fn l_ecran_ne_charge_rien_de_distant() {
    for fichier in ["ui/index.html", "ui/styles.css", "ui/pont.js"] {
        let texte = lire(fichier);
        for motif in ["http:", "https:", "//", "@import"] {
            let sans_commentaires = texte
                .lines()
                .filter(|ligne| !ligne.trim_start().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                !sans_commentaires.contains(motif),
                "{fichier} contient « {motif} »"
            );
        }
    }
}
