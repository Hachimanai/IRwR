# Améliorer l'outil

Règles pour toucher à `atelier/`, `commun/`, `tests/` et `init.sh`, c'est-à-dire à ce qui
contrôle, rend et exporte les pièces. Pour écrire une pièce, voir plutôt `CLAUDE.md` et
`docs/contrat-piece.md` ; pour l'IDE, `ide/CLAUDE.md`.

## Code

- Principes de conception (KISS, YAGNI, SOLID) : `docs/principes-code.md`.
- Python 3.11 à 3.14, géré par uv. Identifiants, messages et docstrings en français, comme le
  reste du dépôt.
- Les seuils et paramètres sont des constantes nommées en tête de module, avec leur unité ou
  leur source en commentaire (`atelier/imprimabilite.py`).
- Un commentaire dit à quoi sert le code ou son sens métier, en 30 mots au plus ; jamais
  l'histoire du changement (elle va dans le commit).
- Messages à l'utilisateur sur stderr, préfixés par la commande (`generer : …`). Les codes de
  sortie de `generer` sont fixes : 0, 1 (la pièce échoue), 2 (usage), 130 (annulé). Un cas
  nouveau reprend cette table, et `docs/generer.md` la décrit.
- Une mesure ou un rendu qui échoue se signale (« rendu impossible », « imprimabilité non
  mesurée ») ; il ne vaut jamais contrôle passé.
- Code exécuté dans Blender (`atelier/blender_scene.py`) : seulement `bpy`, `bmesh`,
  `mathutils` et la bibliothèque standard ; ni numpy, ni OCP, ni build123d. Un module de
  l'atelier écrit en bibliothèque standard seule y est admis (`atelier/dependances.py`). Une mesure faite
  dans les deux filières garde les mêmes paramètres et le même résumé
  (`PARAMETRES`, `resumer`).
- Un comportement visible de `generer` qui change met à jour `docs/generer.md`, et le
  `README.md` s'il en montre un exemple.
- Toucher à `generer` ou à `controles` peut toucher au contrat avec l'IDE :
  `.claude/rules/contrat.md`.

## Pièges connus

- **questionary** : avec le filtre de recherche, Entrée rend l'élément pointé quoi qu'on ait
  tapé (filtre sans résultat, lettres accentuées, collage, frappe en avance). `_preparer`
  dans `atelier/generer.py` le corrige ; ses tests passent par `create_pipe_input` et
  `create_app_session` de prompt_toolkit.
- **Pillow** : `ImageFont.load_default` n'a ni lettres accentuées ni flèches, et aucun test ne
  le voit (le test voit la chaîne, pas les glyphes). Libellés des PNG en ASCII, ou lire l'image.
- **build123d, projection** : `project_to_viewport` rend des arêtes centrées sur le point
  visé, pas dans les coordonnées de la pièce ; les vues depuis -Z, +Y et -X sont en miroir.
  Les droites reviennent en BSPLINE : détecter une droite par longueur vraie contre corde
  (`GCPnts_AbscissaPoint`), jamais par échantillonnage grossier.
- **`out/<nom>/` vidé à chaque run** : le verrou `out/<nom>.lock` sérialise les runs d'une
  pièce, mais un lecteur externe voit le dossier vide en plein run. Il passe par le verrou et
  le fichier d'état.
- **Blender lancé par `generer`** : un SIGKILL à `generer` seul laisse Blender tourner jusqu'à
  600 s ; un superviseur signale tout le groupe de processus (champ `groupe` de l'état).
- **Signaux** : SIGTERM et SIGINT ne servent qu'une fois (`uv run` les relaie en double), et
  agissent au retour de l'appel C en cours : un long calcul OCCT retarde l'arrêt.

## Tests

- `uv run pytest` : toute la suite. Un dépôt jetable (`Depot`, `tests/conftest.py`) sert
  aux tests de `generer`, jamais `pieces/` ni `out/` du vrai dépôt.
- Les tests qui lancent le vrai Blender sont sautés quand il manque : le dire, ne pas conclure
  sur une suite partielle.
- `tests/ecran/` : banc d'écran de l'IDE (Playwright, voir `ide/CLAUDE.md`), sauté sans
  navigateur qui démarre ; le dire de même.
- Les noms des vues sont figés par les tests : renommer une vue est un changement voulu, qui
  met à jour les tests et `docs/generer.md`.
- Après un changement de rendu, générer une pièce de chaque filière et lire ses PNG.

## Dépendances et commits

- Dépendance changée : `uv lock`, committer `pyproject.toml` et `uv.lock` ensemble, puis
  `sh init.sh` en entier.
- Commit : une seule ligne conventional commit en anglais, verbe à l'infinitif, sans corps ni
  trailer : `git commit -m "<type>(<scope>): <sujet>"`.
