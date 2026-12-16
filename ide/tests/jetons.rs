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
    for surface in ["--fond", "--panneau", "--survol", "--appui"] {
        for texte in TEXTES {
            let rapport = contraste(&css[*texte], &css[surface]);
            assert!(
                rapport >= CONTRASTE_MINIMAL,
                "{texte} sur {surface} : {rapport:.2}:1"
            );
        }
    }
    for fond in ["--action", "--action-survol", "--action-appui"] {
        let bouton = contraste(&css["--sur-action"], &css[fond]);
        assert!(
            bouton >= CONTRASTE_MINIMAL,
            "texte du bouton sur {fond} : {bouton:.2}:1"
        );
    }
}

#[test]
fn le_calcul_retrouve_les_valeurs_connues() {
    assert!((contraste("#000000", "#ffffff") - 21.0).abs() < 1e-9);
    assert!((contraste("#ef7a72", "#1b1e22") - 6.13).abs() < 0.01);
}

/// Mots admis dans la valeur d'une propriété de couleur ou de police, hors `var(--…)`.
const MOTS_ADMIS: &[&str] = &["solid", "none", "transparent", "inherit", "currentcolor"];

/// Déclarations `(propriété, valeur)` hors de `:root` et des `@font-face`, commentaires ôtés.
fn declarations_hors_root() -> Vec<(String, String)> {
    let mut texte = STYLES.to_owned();
    while let Some(debut) = texte.find("/*") {
        let fin = texte[debut..].find("*/").expect("commentaire non fermé") + debut + 2;
        texte.replace_range(debut..fin, "");
    }
    let mut declarations = Vec::new();
    for bloc in texte.split('}') {
        let Some((selecteur, corps)) = bloc.rsplit_once('{') else {
            continue;
        };
        if selecteur.contains(":root") || selecteur.contains("@font-face") {
            continue;
        }
        for declaration in corps.split(';') {
            if let Some((propriete, valeur)) = declaration.split_once(':') {
                declarations.push((
                    propriete.trim().to_lowercase(),
                    valeur.trim().to_lowercase(),
                ));
            }
        }
    }
    declarations
}

/// Propriété qui porte une couleur ou une police.
fn porte_un_jeton(propriete: &str) -> bool {
    [
        "background",
        "border",
        "outline",
        "box-shadow",
        "fill",
        "stroke",
        "text-decoration",
    ]
    .iter()
    .any(|prefixe| propriete.starts_with(prefixe))
        || propriete.ends_with("color")
        || ["font", "font-family", "font-size"].contains(&propriete)
}

/// Mot de la valeur qui n'est ni une variable, ni un mot admis, ni une longueur.
fn mot_litteral(valeur: &str) -> Option<String> {
    let mut reste = valeur.to_owned();
    while let Some(debut) = reste.find("var(") {
        let fin = reste[debut..].find(')').expect("var( non fermé") + debut + 1;
        reste.replace_range(debut..fin, " ");
    }
    reste
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|mot| !mot.is_empty())
        .find(|mot| {
            let longueur = mot.starts_with(|c: char| c.is_ascii_digit() || c == '.');
            !longueur && !MOTS_ADMIS.contains(mot)
        })
        .map(str::to_owned)
}

#[test]
fn hors_de_root_l_ecran_n_emploie_que_des_variables() {
    let declarations = declarations_hors_root();
    assert!(declarations.len() > 10, "feuille de style mal lue");
    for (propriete, valeur) in declarations {
        if porte_un_jeton(&propriete) {
            assert_eq!(
                mot_litteral(&valeur),
                None,
                "{propriete}: {valeur} : passer par une variable de DESIGN.md"
            );
        }
    }
}

#[test]
fn le_garde_fou_voit_les_litteraux() {
    for valeur in [
        "red",
        "#fff",
        "rgb(0 0 0)",
        "1px solid black",
        "14px arial",
        "hsl(0 0% 0%)",
    ] {
        assert!(mot_litteral(valeur).is_some(), "{valeur} non vu");
    }
    for valeur in [
        "var(--fond)",
        "var(--focus-epaisseur) solid var(--action)",
        "transparent",
        "1px solid var(--bordure)",
    ] {
        assert_eq!(mot_litteral(valeur), None, "{valeur}");
    }
    assert!(porte_un_jeton("scrollbar-color"));
    assert!(porte_un_jeton("background-color"));
    assert!(porte_un_jeton("font"));
    assert!(!porte_un_jeton("font-weight"));
}

const TERMINAL: &str = include_str!("../ui/terminal.js");

/// Lignes `| `option` | `--jeton` |` de la section « Terminal » de `DESIGN.md`.
fn theme_du_terminal() -> Vec<(String, String)> {
    let section = &DESIGN[DESIGN
        .find("## Terminal")
        .expect("section Terminal manquante")..];
    let section = &section[..section[3..]
        .find("\n## ")
        .map_or(section.len(), |fin| fin + 3)];
    section
        .lines()
        .filter_map(|ligne| {
            let cellules: Vec<&str> = ligne.split('|').map(str::trim).collect();
            let option = cellules.get(1)?.strip_prefix('`')?.strip_suffix('`')?;
            let jeton = cellules.get(2)?.strip_prefix("`--")?.strip_suffix('`')?;
            Some((option.to_owned(), format!("--{jeton}")))
        })
        .collect()
}

#[test]
fn le_theme_du_terminal_vient_des_jetons() {
    let css = variables_css();
    let theme = theme_du_terminal();
    assert_eq!(theme.len(), 9, "{theme:?}");
    for (option, jeton) in theme {
        assert!(css.contains_key(&jeton), "{jeton} absent de :root");
        let pose = format!("{option}: couleur(\"{jeton}\")");
        assert!(
            TERMINAL.contains(&pose),
            "ui/terminal.js ne pose pas {pose}"
        );
    }
    for litteral in ["#", "rgb(", "rgba(", "hsl("] {
        assert!(
            !TERMINAL.contains(litteral),
            "couleur littérale « {litteral} » dans ui/terminal.js"
        );
    }
}
