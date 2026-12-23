---
trigger: glob
description: "Contrat partagé entre generer (Python) et l'IDE (Rust) : noms et identifiants de pièce/lot, états, cotes littérales, verrou, log et schéma out/<id>.json."
globs: "atelier/generer.py, atelier/blender_scene.py, atelier/controles.py, atelier/dependances.py, tests/test_generer.py, tests/test_contrat.py, tests/test_cotes.py, tests/fixtures/contrat/**, tests/ecran/**, docs/generer.md, ide/src/**/*.rs"
---

# Contrat entre `generer` et l'IDE

`generer` (Python) et l'appli de `ide/` (Rust) partagent des règles recopiées dans les deux
langages : la règle de nom de segment et d'identifiant canonique (`<nom>` ou `<lot>/<piece>`,
≤ 64 car. par segment, `NOM`, `FICHIERS` dans `atelier/generer.py`), la détection des lots,
ébauches et dossiers hybrides, les dossiers des dépendances (`DOSSIERS_DEPENDANCES`), les noms
d'état (`ECHEC`, `AVERTISSEMENT` dans `atelier/controles.py` ; `EN_COURS`, `OK`, `INTERROMPU`,
`ERREUR_USAGE` dans `atelier/generer.py`), la grammaire d'une cote
littérale, et la forme de `out/<id>.json`. Une dérive ne casse aucun test d'un seul côté :
l'appli lit de travers, en silence.

Côté Python, `generer` écrit en miroir dans `out/` : `out/<id>.lock`, `out/<id>.json` (version 1)
et `out/<id>.log` (`<id>` = `<nom>` ou `<lot>/<piece>`),
décrits dans `docs/generer.md` ; `tests/fixtures/contrat/` porte les exemples d'état, les noms
de segment et identifiants (`noms.json` : `valides`/`invalides` et `ids_valides`/`ids_invalides`)
et les cotes (`cotes.json`, vérifié contre `ast` par `tests/test_cotes.py`). Le
lecteur Rust est `ide/src/etat.rs` (règle de nom et `IdPiece` : `ide/src/inventaire.rs` ; cotes :
`ide/src/cotes.rs`) ; il lit les mêmes exemples, et `tests/fixtures/contrat/affichage/` garde les sorties de référence
d'`affichage()` ; `preferences/`, `ecrire_cote/` et `atelier.json` gardent celles des commandes
`preferences`, `ecrire_cote` et `atelier`, `terminal/` l'état du terminal de chaque cas et
`fermeture.json` les textes du bandeau de fermeture, lues par le banc d'écran (`tests/ecran/`).

## Règles

- `out/<id>.json` (`<nom>` ou `<lot>/<piece>`) n'a qu'un écrivain : `generer`. Il l'écrit au
  début (« en cours ») puis à la fin, par renommage, et en dernier, avant de relâcher le verrou
  `out/<id>.lock`. L'appli le lit et ne l'écrit jamais.
- Le schéma de `out/<nom>.json` porte un numéro de version. Changer sa forme, c'est changer ce
  numéro, et l'appli refuse une version qu'elle ne connaît pas au lieu de la deviner.
- Un changement du contrat se fait **en un seul commit** : `atelier/generer.py`, le code Rust
  qui le lit, `tests/fixtures/contrat/` et `docs/generer.md`.
- Un cas nouveau (nom valide ou non, fichier de cotes et sa réécriture attendue, fichier
  d'état d'exemple) va dans `tests/fixtures/contrat/`, jamais dans les tests d'un seul
  langage : `pytest` et `cargo test` lisent les mêmes cas.
- Un fichier d'état d'exemple au moins par état possible, dans `tests/fixtures/contrat/etats/` :
  `en_cours.json`, `ok.json`, `avertissement.json`, `erreur_usage.json`, `interrompu.json`, et
  trois ÉCHEC (`echec.json`, `echec_exception.json`, `echec_source_disparue.json`). `pytest`
  vérifie qu'un vrai run de `generer` produit la même forme.

## `out/<id>.json`, version 1

Quatorze champs, tous présents dans chaque état, dans cet ordre : `version`, `etat`, `code`,
`debut`, `fin`, `groupe`, `empreintes`, `log`, `message`, `ecarts`, `dimensions`, `volume`,
`fichiers`, `vues` (`CHAMPS` dans `ide/src/etat.rs`). Leur contenu et les seuls champs qui
peuvent valoir `null` : `docs/generer.md`. Valeurs de `etat` : `en cours`, `OK`,
`AVERTISSEMENT`, `ÉCHEC`, `erreur d'usage`, `interrompu` ; `code` va avec : `null` en cours,
0 pour OK et AVERTISSEMENT, 1 ÉCHEC, 2 erreur d'usage, 130 interrompu.

Le lecteur Rust refuse, au lieu de deviner, et l'écran montre « ? état illisible » avec la
raison :
- une autre `version` que `1`, un champ manquant ou inconnu ;
- un chemin hors du contrat : `log` autre que `<id>.log`, un fichier hors de `<id>/`, une
  empreinte hors de `pieces/` ou `commun/`, ou avec `..`.

## Verrou et `.log`

- `out/<id>.lock` : `generer` l'ouvre en écriture (après avoir créé `out/<lot>/` si besoin) et
  le prend (`flock`), ne le supprime jamais. Sa fermeture, même par un `kill -9`, donne
  l'événement de fichier qui fait relire l'appli.
- L'appli le sonde sans le créer : ouvert en lecture seule et sans attente, pris en partagé
  (`try_lock_shared`) puis relâché. Absent ou illisible, il compte comme libre.
- « en cours » sur disque avec un verrou libre se lit « interrompu » : le run a été tué avant
  d'écrire son état final.
- `groupe` (le groupe de processus du run) sert à Arrêter un run de terminal, sous la garde
  décrite dans `docs/ide.md` (« Arrêter »).
- `out/<nom>.log` s'ouvre après la prise du verrou, et il est remplacé à chaque run. L'écran
  en montre la trace, dépliée d'office sur un ÉCHEC ou une erreur d'usage quand la fenêtre
  a au moins 520 px de haut ; `log` le nomme, relatif à `out/`.

## Vérifier

- `uv run pytest` (lancé aussi par `sh init.sh`) : côté Python, attrape une dérive même sur
  un poste sans cargo.
- Le script de `ide/` (`cargo test`) : côté Rust. Le lancer dès qu'on touche au contrat,
  même depuis le côté Python.
