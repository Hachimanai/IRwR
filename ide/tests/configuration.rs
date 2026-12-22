//! Garde-fous de la configuration Tauri et de l'écran servi : CSP, commandes, capabilities,
//! fenêtre.

use std::fs;
use std::path::{Path, PathBuf};

/// Permissions qu'une capability peut accorder ; un lot qui expose une commande y ajoute la
/// sienne, avec son test.
const PERMISSIONS_ADMISES: &[&str] = &[
    "allow-atelier",
    "allow-creer-piece",
    "allow-generer",
    "allow-arreter",
    "allow-ecrire-cote",
    "allow-preferences",
    "allow-noter-preferences",
    "allow-ouvrir-bambu",
    "allow-tracer-ecran",
    "allow-terminal-ouvrir",
    "allow-terminal-ecrire",
    "allow-terminal-taille",
    "allow-terminal-fermer",
    "allow-terminal-lu",
    "allow-quitter",
    "allow-fermeture-montree",
    "core:event:allow-listen",
    "core:event:allow-unlisten",
];

/// Sources qu'une directive de la CSP peut nommer : aucune origine distante ; `ipc:`, l'IPC locale
/// de Tauri, évite le repli `postMessage`.
const SOURCES_ADMISES: &[&str] = &["'self'", "'none'", "ipc:"];

/// Protocole asset (PNG et STL de `out/`) : `asset:` sous Linux, `http://asset.localhost`
/// ailleurs ; admis dans ces seules directives.
const SOURCES_ASSET: &[&str] = &["asset:", "http://asset.localhost"];
const DIRECTIVES_ASSET: &[&str] = &["img-src", "connect-src"];
/// PNG gardés en mémoire par l'écran (URL `blob:`) : admis dans `img-src` seul.
const DIRECTIVE_BLOB: &str = "img-src";
/// Balises `<style>` posées par xterm.js : `'unsafe-inline'` admis dans `style-src-elem` seul.
const DIRECTIVE_STYLE_EN_LIGNE: &str = "style-src-elem";
/// Clés admises dans `tauri.conf.json` : une clé nouvelle (`devUrl`, `devCsp`, `assetProtocol`,
/// capabilities en ligne…) passe par ce test, avec la sienne.
const CLES_RACINE: &[&str] = &[
    "productName",
    "version",
    "identifier",
    "build",
    "app",
    "bundle",
];
const CLES_BUILD: &[&str] = &["frontendDist"];
const CLES_APP: &[&str] = &["withGlobalTauri", "windows", "security"];
const CLES_SECURITE: &[&str] = &["csp", "freezePrototype", "assetProtocol"];
const CLES_ASSET: &[&str] = &["enable", "scope"];
const CLES_FENETRE: &[&str] = &["label", "title", "width", "height", "minWidth", "minHeight"];
const CLES_BUNDLE: &[&str] = &["active", "icon"];

/// Dossiers de `ui/` copiés tels quels, hors de ces garde-fous (`SOURCES.md`).
const COPIES: &[&str] = &["three", "fonts", "xterm"];

fn chemin(relatif: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relatif)
}

fn lire(fichier: &Path) -> String {
    fs::read_to_string(fichier).unwrap_or_else(|e| panic!("{}: {e}", fichier.display()))
}

fn json(relatif: &str) -> serde_json::Value {
    serde_json::from_str(&lire(&chemin(relatif))).unwrap()
}

/// Fichiers de `dossier`, sous-dossiers compris, dont l'extension est dans `extensions`.
fn fichiers(dossier: &Path, extensions: &[&str], exclus: &[&str]) -> Vec<PathBuf> {
    let mut trouves = Vec::new();
    for entree in fs::read_dir(dossier).unwrap() {
        let chemin = entree.unwrap().path();
        let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
        if chemin.is_dir() {
            if !exclus.contains(&nom.as_str()) {
                trouves.extend(fichiers(&chemin, extensions, exclus));
            }
        } else if chemin
            .extension()
            .is_some_and(|e| extensions.contains(&e.to_string_lossy().as_ref()))
        {
            trouves.push(chemin);
        }
    }
    trouves
}

fn cles(objet: &serde_json::Value) -> Vec<String> {
    objet.as_object().unwrap().keys().cloned().collect()
}

#[test]
fn la_configuration_ne_porte_que_des_cles_relues() {
    let conf = json("tauri.conf.json");
    for (bloc, admises) in [
        (&conf, CLES_RACINE),
        (&conf["build"], CLES_BUILD),
        (&conf["bundle"], CLES_BUNDLE),
        (&conf["app"]["windows"][0], CLES_FENETRE),
        (&conf["app"], CLES_APP),
        (&conf["app"]["security"], CLES_SECURITE),
        (&conf["app"]["security"]["assetProtocol"], CLES_ASSET),
    ] {
        for cle in cles(bloc) {
            assert!(admises.contains(&cle.as_str()), "clé non relue : {cle}");
        }
    }
    assert_eq!(conf["app"]["security"]["freezePrototype"], true);
}

#[test]
fn la_csp_ne_nomme_que_le_dossier_servi() {
    let conf = json("tauri.conf.json");
    let csp = conf["app"]["security"]["csp"].as_str().unwrap();
    let directives: Vec<Vec<&str>> = csp
        .split(';')
        .map(|d| d.split_whitespace().collect())
        .filter(|mots: &Vec<&str>| !mots.is_empty())
        .collect();
    for nom in [
        "default-src",
        "script-src",
        "style-src",
        "connect-src",
        "object-src",
    ] {
        assert!(
            directives.iter().any(|mots| mots[0] == nom),
            "{nom} manque à la CSP"
        );
    }
    for mots in directives {
        for source in &mots[1..] {
            let asset = SOURCES_ASSET.contains(source) && DIRECTIVES_ASSET.contains(&mots[0]);
            let blob = *source == "blob:" && mots[0] == DIRECTIVE_BLOB;
            let style = *source == "'unsafe-inline'" && mots[0] == DIRECTIVE_STYLE_EN_LIGNE;
            assert!(
                SOURCES_ADMISES.contains(source) || asset || blob || style,
                "{} admet {source}, hors de 'self'",
                mots[0]
            );
        }
    }
}

#[test]
fn le_protocole_asset_part_sans_portee() {
    let conf = json("tauri.conf.json");
    let asset = &conf["app"]["security"]["assetProtocol"];
    assert_eq!(asset["enable"], true);
    assert_eq!(
        asset["scope"],
        serde_json::json!([]),
        "la portée se pose au démarrage, limitée à <racine>/out/ (commandes.rs)"
    );
}

/// Noms de la liste `COMMANDES` de `build.rs`.
fn commandes_declarees() -> Vec<String> {
    let build = lire(&chemin("build.rs"));
    let debut = build
        .find("const COMMANDES")
        .expect("COMMANDES manque à build.rs");
    let liste = &build[debut..];
    let liste = &liste[liste.find("= &[").unwrap() + 4..liste.find("];").unwrap()];
    liste
        .split(',')
        .map(|nom| nom.trim().trim_matches('"').to_owned())
        .filter(|nom| !nom.is_empty())
        .collect()
}

/// Fonctions marquées `#[tauri::command]` dans `src/`.
fn commandes_ecrites() -> Vec<String> {
    let mut noms = Vec::new();
    for fichier in fichiers(&chemin("src"), &["rs"], &[]) {
        let texte = lire(&fichier);
        for suite in texte.split("#[tauri::command").skip(1) {
            let apres_fn = suite.split_once("fn ").expect("commande sans fn").1;
            let nom: String = apres_fn
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            noms.push(nom);
        }
    }
    noms
}

#[test]
fn chaque_commande_ecrite_est_declaree_dans_build_rs() {
    let declarees = commandes_declarees();
    for nom in commandes_ecrites() {
        assert!(
            declarees.contains(&nom),
            "la commande {nom} manque à COMMANDES (build.rs) : sans elle, Tauri ne la filtre pas"
        );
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
    let mut vues = 0;
    for fichier in fichiers(&chemin("capabilities"), &["json", "toml"], &[]) {
        let nom = fichier.display();
        let capability: serde_json::Value = serde_json::from_str(&lire(&fichier))
            .unwrap_or_else(|e| panic!("{nom} : JSON attendu ({e})"));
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
    for fichier in fichiers(&chemin("ui"), &["html"], COPIES) {
        let nom = fichier.display();
        let mots: Vec<String> = lire(&fichier)
            .to_lowercase()
            .split_ascii_whitespace()
            .map(str::to_owned)
            .collect();
        let page = mots.join(" ");
        assert!(!page.contains("<style"), "{nom} : balise <style> en ligne");
        for suite in page.split(" on").skip(1) {
            let attribut: String = suite
                .chars()
                .take_while(char::is_ascii_alphabetic)
                .collect();
            let gestionnaire = suite[attribut.len()..].trim_start().starts_with('=');
            assert!(!gestionnaire, "{nom} : gestionnaire en ligne on{attribut}=");
        }
        for suite in page.split(" style").skip(1) {
            assert!(
                !suite.trim_start().starts_with('='),
                "{nom} : attribut style en ligne"
            );
        }
        for balise in page.split("<script").skip(1) {
            let ouverture = balise.split('>').next().unwrap_or_default();
            assert!(
                ouverture.contains(" src="),
                "{nom} : script en ligne <script{ouverture}>"
            );
        }
    }
}

#[test]
fn l_ecran_ne_charge_rien_de_distant() {
    let ecran = fichiers(&chemin("ui"), &["html", "css", "js"], COPIES);
    assert!(ecran.len() >= 3, "écran introuvable");
    for fichier in ecran {
        let sans_commentaires = lire(&fichier)
            .lines()
            .filter(|ligne| !ligne.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for motif in ["http:", "https:", "//", "@import"] {
            assert!(
                !sans_commentaires.contains(motif),
                "{} contient « {motif} »",
                fichier.display()
            );
        }
    }
}

#[test]
fn seul_pont_js_touche_le_global_tauri() {
    for fichier in fichiers(&chemin("ui"), &["html", "js"], COPIES) {
        if fichier.file_name().unwrap() == "pont.js" {
            continue;
        }
        assert!(
            !lire(&fichier).contains("__TAURI__"),
            "{} touche window.__TAURI__ : passer par pont.js",
            fichier.display()
        );
    }
}
