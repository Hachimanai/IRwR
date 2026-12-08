---
paths:
  - "atelier/generer.py"
  - "atelier/blender_scene.py"
  - "atelier/controles.py"
  - "tests/test_generer.py"
  - "tests/fixtures/contrat/**"
  - "docs/generer.md"
  - "ide/src/**/*.rs"
---

# Contrat entre `generer` et l'IDE

`generer` (Python) et l'appli de `ide/` (Rust) partagent des règles recopiées dans les deux
langages : la règle de nom de pièce (`NOM`, `FICHIERS` dans `atelier/generer.py`), les noms
d'état (`ECHEC`, `AVERTISSEMENT` dans `atelier/controles.py`), la grammaire d'une cote
littérale, et la forme de `out/<nom>.json`. Une dérive ne casse aucun test d'un seul côté :
l'appli lit de travers, en silence.

Mis en place par les tâches T2 à T6 du plan de l'IDE. Tant qu'elles ne sont pas livrées,
`out/<nom>.json`, `out/<nom>.lock`, `out/<nom>.log` et `tests/fixtures/contrat/` n'existent pas.

## Règles

- `out/<nom>.json` n'a qu'un écrivain : `generer`. Il l'écrit au début (« en cours ») puis à
  la fin, par renommage, et en dernier, avant de relâcher le verrou `out/<nom>.lock`. L'appli
  le lit et ne l'écrit jamais.
- Le schéma de `out/<nom>.json` porte un numéro de version. Changer sa forme, c'est changer ce
  numéro, et l'appli refuse une version qu'elle ne connaît pas au lieu de la deviner.
- Un changement du contrat se fait **en un seul commit** : `atelier/generer.py`, le code Rust
  qui le lit, `tests/fixtures/contrat/` et `docs/generer.md`.
- Un cas nouveau (nom valide ou non, fichier de cotes et sa réécriture attendue, fichier
  d'état d'exemple) va dans `tests/fixtures/contrat/`, jamais dans les tests d'un seul
  langage : `pytest` et `cargo test` lisent les mêmes cas.
- Un fichier d'état d'exemple par état possible : en cours, OK, AVERTISSEMENT, ÉCHEC, erreur
  d'usage. `pytest` vérifie qu'un vrai run de `generer` produit la même forme.

## Vérifier

- `uv run pytest` (lancé aussi par `sh init.sh`) : côté Python, attrape une dérive même sur
  un poste sans cargo.
- Le script de `ide/` (`cargo test`) : côté Rust. Le lancer dès qu'on touche au contrat,
  même depuis le côté Python.
