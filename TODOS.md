# TODOS

## IDE de l'atelier

### Avant / après entre deux rendus

**What:** Garder le dernier rendu réussi de chaque pièce hors du dépôt, et le montrer en fantôme dans la vue 3D, avec l'écart de dimensions et de volume.

**Why:** Vérifier d'un coup d'œil ce qu'une passe de Claude a changé dans la forme, et rien d'autre.

**Context:** Reporté à la revue CEO du 2026-12-08 (question D6). `generer` vide `out/<nom>/` à chaque run : l'appli doit tenir sa propre copie (STL et dimensions lues dans `out/<nom>.json`), sans toucher à `generer`. Il n'y a pas de fantôme après un ÉCHEC, faute de STL. S'appuie sur la vue 3D du jalon 1 (E2). Plan : `~/.gstack/projects/Hachimanai-IRwR/ceo-plans/2026-12-08-ide-atelier-plan.md`.

**Effort:** S (humain M)
**Priority:** P3
**Depends on:** jalon 1 de l'IDE (vue 3D, fichier d'état `out/<nom>.json`)

### Photo de référence superposée à la vue graduée

**What:** Dans la Fiche, poser une photo de l'original en transparence sur une vue graduée : l'échelle se cale en cliquant deux points d'une distance connue, l'origine en un clic.

**Why:** Voir où le modèle s'écarte de l'original sur une pièce reproduite d'après photo ; aujourd'hui, `ECHELLE_X` et `ECHELLE_Y` de `pieces/gachette/piece.py` se calent à la main.

**Context:** Reporté à la revue CEO du 2026-12-08 (question D7). Les photos de gachette sont archivées dans `pieces/gachette/photos.tar` (voir `docs/images.md`). Une photo prise de biais fausse l'échelle. Les PNG gradués en mm (`atelier/rendu.py`) servent de fond.

**Effort:** M (humain L)
**Priority:** P3
**Depends on:** écran Fiche de l'IDE

### Essai du terminal intégré sous WebKitGTK

**What:** Avant d'engager le jalon 2, brancher xterm.js sur portable-pty dans une appli Tauri 2 minimale et faire défiler une sortie de Claude Code.

**Why:** Le jalon 2 repose sur une hypothèse jamais vérifiée : un terminal fluide dans le moteur web de Tauri sous Linux (WebKitGTK, GTK 3).

**Context:** Noté à la revue d'ingénierie du 2026-12-08 (question D19). Le jalon 1 se fait sans terminal, avec une Konsole rangée par KWin (D2) ; le jalon 2 n'a lieu que si les deux fenêtres gênent à l'usage. cargo 1.100.1 et WebKitGTK 4.1 (2.54.4) sont installés sur le poste principal depuis le 2026-12-08. Mesurer le défilement et la latence de frappe, comparer à Konsole.

**Effort:** S (humain M)
**Priority:** P3
**Depends on:** jalon 1 de l'IDE

### Clic 3D vers le prompt du terminal

**What:** Un clic sur la pièce dans la vue 3D colle dans le prompt du terminal de la pièce le point touché et l'orientation de la surface (« face +X, point (12.0, 4.5, 12.0) mm »), sans Entrée.

**Why:** Montrer une face à Claude au lieu de la décrire en mots.

**Pros:** Le geste le plus neuf du terminal par pièce ; son contrat est déjà écrit et relu.

**Cons:** Une exception écrite à « l'appli ne calcule aucune géométrie » (lire un point et une normale du maillage) ; un délai de 300 ms sur chaque clic simple pour le distinguer du double-clic qui recadre.

**Context:** Reporté à la revue CEO du 2026-12-14 (D1) : il ne sert que si l'essai du terminal intégré et l'étape 2 tiennent, et un usage réel de l'étape 2 dira quel texte coller (point, face, arête). Contrat complet dans la section « Clic 3D » de `docs/designs/terminal-par-piece.md` : geste, description tirée du STL, collage par `paste()` sans `\r` ni `\n`, cas sans terminal vivant, tests du banc. Point de départ : `ide/ui/vue3d.js` (`dblclick` → `recadrer`).

**Effort:** S (humain M)
**Priority:** P3
**Depends on:** étape 2 du terminal par pièce, en usage réel

## Completed
