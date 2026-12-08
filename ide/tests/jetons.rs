//! Jetons de design : `ui/styles.css` suit `DESIGN.md`, et tout texte atteint 6:1 de contraste.

use std::collections::BTreeMap;

const DESIGN: &str = include_str!("../DESIGN.md");
const STYLES: &str = include_str!("../ui/styles.css");

/// Contraste minimal d'un texte sur le fond ou un panneau (formule WCAG).
const CONTRASTE_MINIMAL: f64 = 6.0;

/// Jetons de couleur portés en texte sur `--fond` et `--panneau`.
const TEXTES: &[&str] = &[
    "--texte",
    "--secondaire",
    "--action",
    "--ok",
    "--avert",
    "--echec",
    "--cours",
];

/// Variables déclarées dans le bloc `:root` de la feuille de style.
fn variables_css() -> BTreeMap<String, String> {
    let debut = STYLES.find(":root {").expect(":root manque");
    let bloc = &STYLES[debut..];
    let bloc = &bloc[..bloc.find('}').expect(":root non fermé")];
    bloc.lines()
        .filter_map(|ligne| ligne.trim().strip_prefix("--"))
        .map(|declaration| {
            let (nom, valeur) = declaration.split_once(':').expect("déclaration sans « : »");
            let valeur = valeur.trim().trim_end_matches(';');
            (format!("--{nom}"), valeur.to_owned())
        })
        .collect()
}

/// Lignes `| `--nom` | `valeur` | …` des tableaux de `DESIGN.md`.
fn variables_design() -> BTreeMap<String, String> {
    DESIGN
        .lines()
        .filter_map(|ligne| ligne.strip_prefix("| `--"))
        .filter_map(|reste| {
            let cellules: Vec<&str> = reste.split('|').map(str::trim).collect();
            let nom = cellules.first()?.trim_end_matches('`');
            let valeur = cellules.get(1)?.strip_prefix('`')?.strip_suffix('`')?;
            Some((format!("--{nom}"), valeur.to_owned()))
        })
        .collect()
}

fn luminance(hexa: &str) -> f64 {
    let hexa = hexa.strip_prefix('#').expect("couleur sans #");
    assert_eq!(hexa.len(), 6, "couleur #rrggbb attendue : {hexa}");
    let canal = |i: usize| {
        let c = f64::from(u8::from_str_radix(&hexa[i..i + 2], 16).unwrap()) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * canal(0) + 0.7152 * canal(2) + 0.0722 * canal(4)
}

fn contraste(a: &str, b: &str) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[test]
fn la_feuille_de_style_recopie_design_md() {
    let css = variables_css();
    assert!(!css.is_empty(), "aucune variable dans :root");
    assert_eq!(css, variables_design());
}

#[test]
fn chaque_texte_atteint_six_contre_un() {
    let css = variables_css();
    for surface in ["--fond", "--panneau"] {
        for texte in TEXTES {
            let rapport = contraste(&css[*texte], &css[surface]);
            assert!(
                rapport >= CONTRASTE_MINIMAL,
                "{texte} sur {surface} : {rapport:.2}:1"
            );
        }
    }
    let bouton = contraste(&css["--sur-action"], &css["--action"]);
    assert!(
        bouton >= CONTRASTE_MINIMAL,
        "texte du bouton : {bouton:.2}:1"
    );
}

#[test]
fn le_calcul_retrouve_les_valeurs_connues() {
    assert!((contraste("#000000", "#ffffff") - 21.0).abs() < 1e-9);
    assert!((contraste("#ef7a72", "#1b1e22") - 6.13).abs() < 0.01);
}

#[test]
fn hors_de_root_l_ecran_n_emploie_que_des_variables() {
    let fin_root = STYLES.find(":root {").unwrap();
    let reste = &STYLES[fin_root..];
    let reste = &reste[reste.find('}').unwrap()..];
    let mut dans_font_face = false;
    for ligne in reste.lines().map(str::trim) {
        if ligne.starts_with("@font-face") {
            dans_font_face = true;
        }
        if ligne == "}" {
            dans_font_face = false;
        }
        assert!(!ligne.contains('#'), "couleur littérale : {ligne}");
        assert!(!ligne.contains("rgb"), "couleur littérale : {ligne}");
        let litterale = |propriete: &str| {
            ligne
                .strip_prefix(propriete)
                .map(|valeur| valeur.trim().trim_end_matches(';'))
                .is_some_and(|valeur| !valeur.starts_with("var(") && valeur != "transparent")
        };
        assert!(!litterale("font-size:"), "taille littérale : {ligne}");
        assert!(!litterale("color:"), "couleur littérale : {ligne}");
        assert!(!litterale("background:"), "couleur littérale : {ligne}");
        if !dans_font_face {
            assert!(!litterale("font-family:"), "police littérale : {ligne}");
        }
    }
}
