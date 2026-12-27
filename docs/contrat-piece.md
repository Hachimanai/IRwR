# Contrat d'une pièce

## Les deux filières

- `piece.py` expose `construire() -> Part` (build123d) ; `scene.py` expose `construire()` qui
  rend l'objet Blender maillé (type MESH) à imprimer. Sans effet de bord à l'import.
- Unités en mm (Blender : 1 unité = 1 mm), Z vers le haut, pièce posée sur Z = 0 dans son
  orientation d'impression.
- Une pièce = un seul solide. Un assemblage ou un ensemble multi-couleurs s'écrit en **lot** :
  un dossier racine `pieces/<lot>/` contenant un sous-dossier par solide
  (`pieces/<lot>/<piece>/piece.py` ou `scene.py`), sans `piece.py` ni `scene.py` à la racine du
  lot (un dossier hybride est refusé). Les ressources partagées (`NOTES.md`, `photos/`,
  `schemas/`, `polices/`, module commun) vivent à la racine `pieces/<lot>/`.
- Un dossier racine `pieces/<nom>/` sans source (`piece.py`/`scene.py` ni sous-dossier pièce)
  mais contenant `NOTES.md` est une **ébauche** reconnue par l'IDE ; `NOTES.md` est requis pour
  qu'un dossier vide soit reconnu comme ébauche (pour une pièce ou un lot, il documente le
  projet sans être exigé par `generer`).
- `<nom>` (et chaque segment de `<lot>/<piece>`) : minuscules, chiffres et `_`, en commençant
  par une lettre, 64 caractères au plus. Profondeur maximale : 2 niveaux.
- Les cotes se nomment en constantes en tête de fichier, jamais en dur dans la géométrie.
  Seules les constantes avant le premier `def` (ou `class`, ou décorateur) sont éditables dans
  l'IDE : `NOM = nombre` sur une ligne, NOM en majuscules ; une expression y reste en lecture
  seule.
- Les briques communes viennent de `commun/` : `visserie` (perçages M2 à M5, passage et
  lamage), `jeux` (ajustements par matériau), `imprimante` (volumes).
- Filetages et quincaillerie, filière build123d seulement : `bd_warehouse` (installé).
  `bd_warehouse.thread` pour les filetages réels (`IsoThread`, extérieur ou intérieur,
  `TrapezoidalThread`) ; `bd_warehouse.fastener` pour les vis, écrous, rondelles et les trous
  calés sur une vis (`ClearanceHole`, `TapHole`, `ThreadedHole`). Un filetage extérieur ne
  porte que les filets : l'unir à un cylindre de rayon `min_radius` pour faire la tige. Prévoir
  0,1 à 0,2 mm de jeu au rayon entre pièces imprimées, et pas de filetage imprimé sous M5 en
  buse 0,4 (sous M4 en buse 0,2).
- `pieces/<nom>/NOTES.md` accompagne chaque projet (pièce seule, lot ou ébauche ; une
  sous-pièce peut aussi avoir son propre `NOTES.md`) : cotes mesurées et leur origine, ce avec
  quoi la pièce s'assemble, hypothèses, supports (aucun, ou où les activer ou peindre dans
  Bambu Studio) et le tableau « Tirages » (résultat de chaque impression).

## Bonnes pratiques

- `construire()` est déterministe : rien qui dépende de l'heure, du hasard, de l'environnement
  ou du dossier courant. Deux runs donnent la même pièce.
- Ne jamais relire un export de `out/` comme entrée : il se régénère, et il est vidé à chaque
  run. Une pièce qui reprend les cotes d'une autre les importe ou les recopie (en le disant).
- Une cote se vérifie sur la géométrie exacte (`Part`, BREP), jamais sur le STL ou une vue :
  un maillage approche les courbes, un diamètre lu entre deux facettes est faux.
- Une mesure qui échoue n'est pas une réussite : « rendu impossible », « imprimabilité non
  mesurée » ou un test sauté se signalent, ils ne valent pas contrôle passé.
- Une pièce du commerce (vis, écrou, roulement) vient de `bd_warehouse` avant tout gabarit
  dessiné à la main ; l'hypothèse se note dans `NOTES.md`.

## Propre à `scene.py` (Blender)

- Il tourne dans le Python de Blender (4.2 au moins), lancé en arrière-plan sur une scène
  vide : seuls `bpy`, `bmesh`, `mathutils` et la bibliothèque standard. `commun.jeux` et
  `commun.imprimante` s'importent, `commun.visserie` non (il dépend de build123d).
- Les modificateurs de l'objet rendu sont appliqués avant contrôle et export. Les autres objets
  de la scène (outils de booléen) ne sont ni exportés ni rendus.
- Blender est cherché par la variable `BLENDER`, sinon `blender` dans le PATH. Exemple :
  `pieces/vase_torsade`.
