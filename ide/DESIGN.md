# Jetons de design de l'IDE

Seule source des jetons de l'écran. `ui/styles.css` les recopie en variables CSS dans `:root`,
et l'écran n'emploie que ces variables : aucune couleur, police ni taille de texte littérale
ailleurs. `cargo test` (`tests/jetons.rs`) vérifie que chaque variable de `:root` porte ici
la même valeur, et calcule les contrastes ci-dessous.

Maquette de référence : écran D de https://claude.ai/artifact/GcRG6x8f4BZDfBCbUzFRfz
(« Disposition retenue »), corrigé par 1A : la 3D au centre, pas d'extrait de code.

## Couleurs

| Variable | Valeur | Usage |
| --- | --- | --- |
| `--fond` | `#15171a` | fond de la fenêtre |
| `--panneau` | `#1b1e22` | panneaux (liste, vues, cotes) |
| `--bordure` | `#2c3036` | bordures, barres de défilement |
| `--texte` | `#e6e3dc` | texte courant |
| `--secondaire` | `#a3a7ad` | libellés, métadonnées |
| `--survol` | `#181a1e` | fond d'un bouton, d'une ligne ou d'une vignette survolés |
| `--appui` | `#121417` | fond d'un bouton, d'une ligne ou d'une vignette appuyés |
| `--action` | `#f0a64a` | réservé à l'action (Générer) et au focus |
| `--action-survol` | `#f5b566` | Générer survolé |
| `--action-appui` | `#e0953a` | Générer appuyé |
| `--sur-action` | `#15171a` | texte posé sur `--action` |
| `--ok` | `#8fd6b0` | état OK |
| `--avert` | `#e8cf6a` | état AVERTISSEMENT |
| `--echec` | `#ef7a72` | état ÉCHEC |
| `--cours` | `#a3a7ad` | en cours, en attente |
| `--selection` | `rgb(240 166 74 / 30%)` | sélection de texte : l'ambre à 30 % |

L'ambre ne marque jamais un état : un état porte sa couleur, son symbole et son mot, jamais
la couleur seule.

## Contraste

Tout texte atteint au moins **6:1** (formule WCAG), sur le fond comme sur un panneau. Le plus
faible est ÉCHEC sur panneau. Un jeton nouveau ou modifié repasse par `tests/jetons.rs`.

| Texte | sur `--fond` | sur `--panneau` |
| --- | --- | --- |
| `--texte` | 14,01 | 13,05 |
| `--secondaire`, `--cours` | 7,43 | 6,92 |
| `--action` | 8,77 | 8,17 |
| `--ok` | 10,62 | 9,89 |
| `--avert` | 11,60 | 10,80 |
| `--echec` | 6,58 | 6,13 |
| `--sur-action` sur `--action` | 8,77 | |
| `--sur-action` sur `--action-survol` | 9,99 | |
| `--sur-action` sur `--action-appui` | 7,29 | |

`--survol` et `--appui` sont plus sombres que `--panneau` : chaque texte y garde au moins son
rapport sur panneau (ÉCHEC : 6,39 et 6,76). Un contrôle grisé ne change pas au survol, la pièce
affichée non plus. Le survol se marque aussi d'un bord : `--secondaire` sur un bouton, liseré
`--secondaire` sur une vignette, bord gauche `--bordure` sur une ligne de la liste.

## Polices

Embarquées dans `ui/fonts/` (version, licence et sha256 : `ui/fonts/SOURCES.md`), en
`@font-face`, sans origine distante.

| Variable | Valeur | Usage |
| --- | --- | --- |
| `--police` | `"Inter", system-ui, sans-serif` | interface |
| `--police-mono` | `"JetBrains Mono", ui-monospace, monospace` | cotes, trace, chrono |

Graisses servies : Inter 400 et 600, JetBrains Mono 400. Cotes, chrono et dimensions en
chiffres tabulaires (`font-variant-numeric: tabular-nums`, classe `.chiffres`).

Les symboles d'état (✓ ! ✗ ↻ … △ ○ ■ ? ●) s'écrivent en `--police` : Inter les a tous,
JetBrains Mono n'a pas ↻.

## Tailles de texte

Rien sous 12 px.

| Variable | Valeur | Usage |
| --- | --- | --- |
| `--taille-etat` | `16px` | ligne d'état, valeurs des cotes, trace |
| `--taille-texte` | `14px` | liste, libellés, boutons ; noms longs tronqués par « … », nom complet en infobulle |
| `--taille-meta` | `12px` | graduations et métadonnées seulement |

## Surfaces natives

| Variable | Valeur | Usage |
| --- | --- | --- |
| `--focus-epaisseur` | `2px` | anneau de focus, à l'ambre |
| `--focus-decalage` | `2px` | décalage de l'anneau |
| `--defilement` | `8px` | largeur des barres de défilement, celle d'xterm.js comprise |

- Anneau de focus : `--focus-epaisseur` en `--action`, décalé de `--focus-decalage`, au
  clavier seulement (`:focus-visible`).
- Barres de défilement fines : `--defilement` de large, en `--bordure`.
- Sélection en `--selection` ; curseur de saisie en `--action`.

## Mouvement

| Variable | Valeur | Usage |
| --- | --- | --- |
| `--grise` | `0.55` | opacité d'une vue pendant un run (classe `.grise`) |
| `--fondu` | `150ms` | fondu d'opacité du grisé, dans les deux sens |

- Le passage au grisé est le seul mouvement de l'écran, avec le chrono : un fondu d'opacité
  de `--fondu`, sortie douce (`ease-out`).
- Sous `prefers-reduced-motion: reduce`, le fondu est coupé : le grisé s'applique d'un coup.
- Le grisé ne vise que les vues (3D, PNG). Le bandeau « en cours » posé dessus reste opaque,
  pour garder son contraste.

## Terminal

Thème d'xterm.js (`ui/terminal.js`), lu dans les variables de `ui/styles.css` à la création de
chaque terminal, sans aucune couleur littérale. `tests/jetons.rs` vérifie que `ui/terminal.js`
pose chaque option de ce tableau depuis son jeton.

| Option d'xterm.js | Jeton |
| --- | --- |
| `background` | `--panneau` |
| `scrollbarSliderBackground` | `--bordure` |
| `overviewRulerBorder` | `--bordure` |
| `foreground` | `--texte` |
| `cursor` | `--action` |
| `selectionBackground` | `--selection` |
| `red` | `--echec` |
| `green` | `--ok` |
| `yellow` | `--avert` |

- Les treize autres couleurs ANSI restent celles d'xterm.js, relevées par
  `minimumContrastRatio: 6` (le seuil de ce fichier).
- Police `--police-mono` à `--taille-texte`.
- Curseur sans clignotement (`cursorBlink: false`) : le grisé reste le seul mouvement.
- `screenReaderMode` coupé : la sortie ne se lit pas au lecteur d'écran.
- L'en-tête du terminal dit ce qui tourne en `--secondaire` ; la pastille ● d'une ligne de la
  liste, en `--texte`, a son mot « terminal ouvert » pour le lecteur d'écran.

## Fenêtre

Taille minimale 1100 × 480 (`tauri.conf.json`).
