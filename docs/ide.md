# IDE de l'atelier

Une fenêtre pour travailler une pièce sans quitter des yeux ses vues : la liste des pièces,
la vue 3D du STL et les vues PNG rechargées à chaque run, l'état du rendu, les cotes
littérales éditables, Générer et l'ouverture dans Bambu Studio. La conversation avec Claude
reste dans un vrai terminal, sous la fenêtre. Règles de code : `ide/CLAUDE.md` ; contrat avec
`generer` : `.claude/rules/contrat.md`.

Maquettes : https://claude.ai/artifact/GcRG6x8f4BZDfBCbUzFRfz (écran D : disposition
retenue). Plan et décisions des revues du 2026-12-08 :
`~/.gstack/projects/Hachimanai-IRwR/ceo-plans/2026-12-08-ide-atelier-plan.md`.

## Jalons

| Jalon | Contenu |
| --- | --- |
| 1 | Onglet Établi : pièces et filière, vue 3D du STL (three.js), vues PNG, état du rendu, cotes littérales, Générer et Arrêter, régénération à l'enregistrement, bouton Bambu Studio, clavier, dernière pièce rouverte. Konsole, avec `claude` dedans, rangée sous la fenêtre par une règle de fenêtre KWin. |
| 2, conditionnel | Terminal intégré (xterm.js et un pont sur `portable-pty`), si les deux fenêtres gênent à l'usage, après un essai sous WebKitGTK (`TODOS.md`). |
| ensuite | Onglets Fiche (cotes du `NOTES.md` reliées aux constantes) et Tirages (saisie d'un tirage, lecture de l'éprouvette de jeux). Pas encore spécifiés. |

## Flux

```
  pieces/<nom>/piece.py|scene.py      modules de pieces/ et commun/ importés
          │                                   │
  Claude (Konsole) ─► uv run generer <nom> ◄──┴── appli (runs)
                          │
          verrou out/<nom>.lock ─ un second run attend
          out/<nom>.json « en cours », avec l'empreinte de la source seule
          sortie recopiée dans out/<nom>.log
          out/<nom>/ vidé puis rempli : PNG, STL, STEP ou .blend
          out/<nom>.json final (empreintes de la source et des dépendances), par renommage,
          puis verrou relâché
                          │
  appli : surveillance ─► etat, sonde du verrou, file des runs ─► affichage()
          ─► événement « affichage » ─► ui/pont.js ─► ui/etabli.js, ui/vue3d.js
          champ de cote ─► ecrire_cote ─► pieces/<nom>/piece.py|scene.py (écriture vérifiée)
          source ou dépendance enregistrée ─► relance des pièces qui en dépendent
```

Les fichiers du dépôt restent la seule source de vérité : Claude et l'appli écrivent dans
la source de la pièce, `generer` seul écrit l'état, l'appli relit.

## Modules Rust

| Module | Rôle |
| --- | --- |
| `inventaire` | les pièces et leur filière, même règle de nom que `generer` |
| `surveillance` | événements de fichiers sur les dossiers `pieces/`, `commun/` et `out/` |
| `etat` | lecture de `out/<nom>.json` (version 1 seule) et sonde du verrou ; « périmé » quand une empreinte diffère du fichier actuel |
| `runs` | lancement de `generer` en groupe de processus, file des runs (un run de l'appli à la fois), annulation et relance, Arrêter, journal des runs |
| `affichage` | seule source de l'écran : ce que montre une pièce, déduit de son état, de son verrou et de sa demande dans la file des runs |
| `cotes` | lecture et réécriture vérifiée des lignes `NOM = nombre` ; seules les constantes avant le premier `def`, `class` ou décorateur sont éditables dans l'IDE |
| `preferences` | dernière pièce affichée et dépli « +6 vues », dans `preferences.json` du dossier de configuration de l'appli (`~/.config/fr.irwr.atelier/`) ; illisibles, les défauts |
| `bambu` | Bambu Studio trouvé au démarrage, et l'export à lui ouvrir validé dans `out/<nom>/` |

## Écran

| Fichier de `ide/ui/` | Rôle |
| --- | --- |
| `pont.js` | seul module qui parle au cœur : commandes, événement « affichage », adresse des fichiers de `out/` |
| `etabli.js` | l'Établi : liste des pièces, ligne d'état (chrono, Arrêter), zone 3D, vues PNG, trace, cotes, en-tête (Générer, Bambu Studio), clavier |
| `vue3d.js` | vue 3D du STL |

L'écran dessine ce que le cœur lui envoie et n'en déduit aucun état. L'affichage reste sur la
pièce choisie ; la liste montre le symbole d'état de chaque pièce, ↻ compris pour celle qu'un
enregistrement relance ailleurs.

**Vue 3D** (`vue3d.js`, three.js) : Z de la pièce vers le haut, plateau à Z = 0 en carrés de
10 mm, caméra orthographique comme les PNG, arêtes vives soulignées ; rendue seulement quand
quelque chose change.

- **Caméra** : départ à l'angle `vues.iso_avant_droite` de l'état (direction et haut écrits
  par `generer`), cadrée sur la pièce. La même pièce rechargée garde la caméra ; une autre
  pièce repart de l'angle de départ ; double-clic ou « recadrer » y revient.
- **Géométrie gardée par pièce** : le dernier STL lu de chaque pièce reste en mémoire.
  `generer` vide `out/<nom>/` à chaque run : revenir sur une pièce en cours ou en ÉCHEC
  remontre sa géométrie sans relire un fichier qui n'existe plus.
- **Lumière liée à la vue** : une lumière d'ambiance et une lampe portée par la caméra ; la
  pièce reste éclairée du même côté de l'écran quand on la fait tourner.
- **Sans WebGL 2** (sondé au démarrage) : la zone 3D montre la vue PNG `iso_avant_droite`, avec
  la marque des vues PNG.

**Vues PNG** : les quatre principales ; « +6 vues » déplie les six autres, chargées seulement
une fois dépliées (choix gardé dans les préférences). Une vignette s'ouvre en grand à la place
de la 3D ; « ← 3D » ou Échap y revient (Échap focalisé sur la ligne d'état pendant un run
arrête d'abord le run).

## États à l'écran

`affichage()` (module `affichage`) décide seul, par pièce, de l'état montré et de la marque de
chaque vue. Un symbole et un mot, jamais la couleur seule :

| État | Quand | Vue 3D | Vues PNG |
| --- | --- | --- | --- |
| ○ jamais généré | aucun `out/<nom>.json` | vide | vides |
| ↻ en cours | run de l'appli, ou « en cours » sur disque avec le verrou tenu ; « terminal » quand le run n'est pas de l'appli. Chrono dès que l'état « en cours » du run est écrit, verrou tenu (absent le temps qu'un run remplacé s'annule), et Arrêter | grisée sous « en cours » | grisées |
| … en attente | run demandé, derrière un autre run de l'appli ou derrière un run de terminal (« terminal », Arrêter possible) | grisée | grisées |
| ✓ OK | état final OK, empreintes à jour | nette | nettes |
| ! AVERTISSEMENT | état final AVERTISSEMENT, le nombre d'écarts | nette | nettes |
| ✗ ÉCHEC | état final ÉCHEC : message, écarts et trace de `out/<nom>.log`. Reste ÉCHEC si la source change ensuite | dernier STL réussi, « dernier rendu réussi, pas la version actuelle » | PNG du run échoué, marqués périmés si la source a changé |
| ✗ erreur d'usage | état final erreur d'usage, avec le message de `generer` | comme ÉCHEC | comme ÉCHEC |
| ■ interrompu | état « interrompu », « en cours » sur disque avec le verrou libre (run tué par `kill -9`), ou Arrêter | marquée périmée | nettes |
| △ périmé | OK ou AVERTISSEMENT dont la source ou une dépendance a changé : le nom des fichiers changés | marquée périmée | marquées périmées |
| ? état illisible | `out/<nom>.json` illisible, incomplet ou d'une version inconnue : la raison | dernière montrée gardée, sans marque | dernières montrées gardées, sans marque |

- **Vues d'un ÉCHEC ou d'un interrompu** : `generer` vide `out/<nom>/` en début de run ; la
  3D d'un ÉCHEC, et la 3D et les PNG d'un interrompu, sont ceux que l'écran a chargés et gardés
  en mémoire depuis l'ouverture de l'appli. Une pièce jamais affichée, ou des vues restées
  repliées, n'en ont pas ; après un redémarrage non plus : la 3D dit « pas de STL : régénérer ».
- **Relance** : un run annulé parce qu'un autre le remplace (enregistrement, Générer pendant
  un run) n'est jamais montré « interrompu » : l'écran reste « ↻ en cours ». En cours ou en
  attente, Générer devient « Relancer ». Un enregistrement ne relance pas une pièce dont un
  run de terminal a déjà rendu la version courante (état final, source hachée, empreintes à
  jour).
- **Bambu Studio cherché** au démarrage, sans retenir la fenêtre : grisé « Bambu Studio
  introuvable » le temps de la recherche.
- **Lancement impossible** : un run qui ne part pas (« uv introuvable ») ou qui sort sans écrire
  son état s'affiche « ✗ lancement impossible : <raison> » sous la ligne d'état.
- **Bambu Studio** : ouvre l'export de la pièce affichée, `.step` (build123d) ou `.stl`
  (Blender), seulement en OK, AVERTISSEMENT ou périmé. Grisé, il reste focalisable et dit
  pourquoi : « Bambu Studio introuvable » ou « pas d'export ».

## Arrêter

Le bouton paraît pendant un run, sur la ligne d'état. Échap, le focus sur la ligne d'état,
arrête aussi, sans confirmation.

- **Run de l'appli** : SIGTERM au groupe de processus de `generer`, SIGKILL 2 s plus tard s'il
  n'est pas sorti. L'écran montre « ■ interrompu » pendant l'arrêt. `generer` écrit l'état
  « interrompu » et sort en 130 s'il tenait déjà le verrou ; arrêté avant (démarrage, attente
  d'un autre run), il sort sans écrire d'état, et l'écran revient au dernier état sur disque.
  Le prochain enregistrement ou Générer relance.
- **Run de terminal** (lancé par Claude dans Konsole, D21) : même bouton. L'appli lit `groupe`
  dans l'état « en cours » et ne le signale que si l'état est « en cours », le verrou tenu, et
  le groupe supérieur à 1 et différent du sien. L'état se relit après la sonde, la garde se
  relit avant le SIGKILL. Refus affichés : « aucun run en cours », « le run est déjà fini
  (verrou libre) », « groupe de processus <n> refusé ». Dans le terminal, `generer` écrit
  « generer : interrompu » et sort en 130.
- **En attente derrière un run de terminal** : Arrêter retire le run demandé par l'appli et
  arrête le run du terminal. Si la garde refuse ce dernier, le premier clic n'affiche rien,
  puisque le retrait a réussi ; un second clic affiche le refus.
- **Risque accepté** : ce groupe est celui de la commande du terminal. Un `generer` lancé
  sans contrôle de tâches (`sh init.sh`, `make`, outil Bash d'un agent) partage le groupe de
  son lanceur, qui est coupé avec lui.

## Banc d'écran

`uv run pytest tests/ecran` sert `ide/ui/` en statique, avec la CSP de `tauri.conf.json`, à
Playwright Python 1.64.0. Un bouchon remplace `window.__TAURI__` et rend les sorties de
référence que `cargo test` écrit dans `tests/fixtures/contrat/` : aucun état recalculé en JS.

| Fichier de `tests/ecran/` | Couvre |
| --- | --- |
| `test_ecran.py` | chargement de la page avec le bouchon (CSP, région « pièce »), réponses du pont, requête distante et erreur de page qui font échouer le test |
| `test_etabli.py` | chaque état et marque, les mises en page selon la taille de fenêtre, contraste, texte non fiable posé en texte |
| `test_vues.py` | caméra de départ, gardée ou remise, « recadrer », repli sans WebGL, « +6 vues », vue en grand |
| `test_clavier.py` | table focus × touche, ordre de tabulation, régions nommées, Arrêter (run de l'appli et de terminal), chrono, champ de cote, annonces |

Le banc essaie le WebKit de Playwright, le plus proche du WebKitGTK de Tauri, puis Chromium,
et écrit au résumé de pytest lequel a tourné (`navigateur : …`). Sur Arch, c'est
Chromium : le WebKit de Playwright ne démarre pas, il lui manque des bibliothèques système
attendues sous leur nom Ubuntu, dont ICU 74 (`libicu74`) ; le résumé en donne la liste. Sans
navigateur qui démarre, le banc est sauté : il ne prouve alors rien.

Hors du banc : le rendu réel sous le WebKitGTK de Tauri, et les recettes dans la vraie appli
(`gachette`, `vase_torsade`, une pièce en ÉCHEC), faites à la main.

### Non vérifié

- La relecture toutes les 2 s d'une surveillance incomplète n'a pas de test de bout en bout :
  la permission qui coupe la surveillance d'un dossier vide aussi l'instantané des sources, et
  n'importe quelle relecture déclenche alors la demande. Les tests prouvent le passage en repli
  (`en_repli`, surveillance incomplète).

## Poste

cargo (via `rustup`) et WebKitGTK 4.1 sont facultatifs : `init.sh` les signale sans
échouer. `sh ide/ide.sh` construit l'appli, lance `cargo test` et l'ouvre ; `--test` vérifie
sans l'ouvrir. `sh ide/ouvrir.sh` l'ouvre sans tests, après une recompilation en release si
le code a changé ; une erreur de compilation s'affiche aussi en notification. `cargo test` lance un vrai `generer` : uv et l'environnement synchronisé sont
requis. La règle de fenêtre KWin qui range Konsole sous l'appli se décrit dans
`docs/postes.md`.
