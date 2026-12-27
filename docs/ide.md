# IDE de l'atelier

Une fenêtre pour travailler une pièce ou un lot sans quitter des yeux ses vues : la liste
dépliable des pièces et lots, la vue 3D du STL (ou combinée d'un lot) et les vues PNG
rechargées à chaque run, l'état du rendu, les cotes littérales éditables, Générer et
l'ouverture dans Bambu Studio (pièce seule ou lot complet). La conversation avec l'agent a lieu
dans le terminal du projet, sous ses vues : un seul `agy` par dossier racine `pieces/<nom>/`
(partagé entre ébauche, pièce seule ou lot et ses sous-pièces). Règles de code : `ide/AGENTS.md` ;
contrat avec `generer` : `.agents/rules/contrat.md`.

Maquettes : https://claude.ai/artifact/GcRG6x8f4BZDfBCbUzFRfz (écran D : disposition
retenue). Plan et décisions des revues du 2026-12-08 :
`~/.gstack/projects/Hachimanai-IRwR/ceo-plans/2026-12-08-ide-atelier-plan.md`.

## Jalons

| Jalon | Contenu |
| --- | --- |
| 1 | Onglet Établi : pièces et filière, vue 3D du STL (three.js), vues PNG, état du rendu, cotes littérales, Générer et Arrêter, régénération à l'enregistrement, bouton Bambu Studio, clavier, dernière pièce rouverte. Agent dans une Konsole à part, rangée sous la fenêtre par une règle de fenêtre KWin (facultative depuis le jalon 2). |
| 2 | Terminal intégré, un par pièce : xterm.js et un pseudo-terminal tenu par le cœur (`libc`), `agy` lancé sur la conversation de la pièce, puis le shell ; ouverture à la demande, pastille ● dans la liste, hauteur et repli communs notés dans les préférences, fermeture confirmée du terminal et de la fenêtre, F6. Voir « Terminal de la pièce » ; plan : `docs/designs/terminal-par-piece.md` ; essai : « Essai du terminal intégré ». |
| ensuite | Clic 3D vers le prompt du terminal (`TODOS.md`). Onglets Fiche (cotes du `NOTES.md` reliées aux constantes) et Tirages (saisie d'un tirage, lecture de l'éprouvette de jeux). Pas encore spécifiés. |

## Flux

```
    pieces/<nom>/piece.py|scene.py      modules de pieces/ et commun/ importés
          │                                   │
   agy (terminal) ─► uv run generer <nom> ◄──┴── appli (runs)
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

Terminal d'une pièce (`terminal`, `ui/terminal.js`) :

```
  frappe ─► xterm.js ─► terminal_ecrire ─► fil écrivain ─► maître du PTY ─► agy, puis shell
  agy ─► PTY ─► fil lecteur (lots de 16 ms) ─► Channel du terminal ─► xterm.write
          ─► terminal_lu (acquitté) ; plus de 1 Mio non acquitté : lecture en pause
  zone ajustée ─► terminal_taille ─► PTY (SIGWINCH)
  vie du terminal (ouverture, agy ─► shell, fin) ─► affichage() : champ terminal par pièce
```

Les fichiers du dépôt restent la seule source de vérité : l'agent et l'appli écrivent dans
la source de la pièce, `generer` seul écrit l'état, l'appli relit. L'écran ne choisit rien de
ce que lance le terminal : il donne le nom, la taille, les frappes et les octets affichés.

## Modules Rust

| Module | Rôle |
| --- | --- |
| `inventaire` | les entrées racine de `pieces/` (`Ebauche`, `Piece`, `Lot`, `Hybride`), `IdPiece` (1 ou 2 segments) et `creer_piece(nom)` (ébauche `NOTES.md`) |
| `surveillance` | événements de fichiers sur `pieces/`, `commun/` et `out/` (2 niveaux filtrés sur `.json`/`.lock` dans `out/`) |
| `etat` | lecture de `out/<id>.json` (version 1 seule) et sonde du verrou ; « périmé » quand une empreinte diffère du fichier actuel |
| `runs` | lancement de `generer` en groupe de processus, file des runs (un run de l'appli à la fois, y compris enfilage/arrêt d'un lot), annulation et relance, Arrêter (jamais le groupe du chef d'un terminal vivant), journal des runs |
| `affichage` | seule source de l'écran : ce que montre chaque entrée (ébauche, pièce, lot agrégé par `affichage::lot`, sous-pièce ou hybride), `vues` du lot et état du terminal (`terminal` : `etat`, `message`, `pastille`) ; `commandes` y joint la clé racine `cle_terminal` |
| `cotes` | lecture et réécriture vérifiée des lignes `NOM = nombre` d'une pièce ou sous-pièce ; seules les constantes avant le premier `def`, `class` ou décorateur sont éditables dans l'IDE |
| `preferences` | dernière cible affichée (`derniere_piece`), lots dépliés (`lots_deplies`), disposition 3D de lot (`mode_lot_3d` : `plateau` ou `origine`), dépli « +6 vues », hauteur (`hauteur_terminal`, en lignes) et repli (`terminal_replie`) du terminal communs, dans `preferences.json` du dossier de configuration de l'appli (`~/.config/fr.irwr.atelier/`) ; illisibles, les défauts |
| `bambu` | Bambu Studio trouvé au démarrage, et les exports à lui ouvrir validés dans `out/<id>/` (1 pour une pièce, N pour un lot) |
| `terminal` | le terminal d'un dossier racine `<nom>` : pseudo-terminal, `agy` sur la conversation du projet puis le shell, registre `sessions.json`, sortie par lots retenue sans acquittement, fermeture au groupe, verrou d'une seule fenêtre à terminaux, `PATH` du shell interactif |

## Écran

| Fichier de `ide/ui/` | Rôle |
| --- | --- |
| `pont.js` | seul module qui parle au cœur : commandes, événements « affichage » et « fermeture », canal de sortie d'un terminal, adresse des fichiers de `out/` |
| `etabli.js` | l'Établi : liste des pièces, ligne d'état (chrono, Arrêter), zone 3D, vues PNG, trace, cotes, en-tête (Générer, Bambu Studio), bandeau de fermeture de la fenêtre, clavier |
| `terminal.js` | zone du terminal de la pièce affichée : une instance xterm.js par terminal, en-tête, barre, repli, fermeture confirmée |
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
- **Vue 3D d'un lot** : charge les STL disponibles en parallèle (`Promise.allSettled`, bandeau
  `chargement…`, tolérance aux STL manquants ou illisibles). Mode **Plateau** par défaut
  (rangées équilibrées à 10 mm sur Z = 0) avec bascule **Origine** (coordonnées brutes des
  STL, globale aux lots via `mode_lot_3d`). Au survol, les arêtes passent en `--texte` et la
  légende en bas à gauche nomme la sous-pièce ; un clic simple (différé de 300 ms pour laisser
  passer le double-clic `recadrer`) ouvre la sous-pièce. Sans WebGL 2, un message renvoie vers
  les sous-pièces et leurs PNG.
- **Colonne droite d'un lot** : liste plate utilitaire des sous-pièces (état, dimensions,
  volume ou écart), sans vignettes PNG.
- **Sans WebGL 2** (sondé au démarrage) : sur une pièce seule ou sous-pièce, la zone 3D montre
  la vue PNG `iso_avant_droite`, avec la marque des vues PNG.

**Vues PNG** : les quatre principales ; « +6 vues » déplie les six autres, chargées seulement
une fois dépliées (choix gardé dans les préférences). Une vignette s'ouvre en grand à la place
de la 3D ; « ← 3D » ou Échap y revient (Échap focalisé sur la ligne d'état pendant un run
arrête d'abord le run).

**Schémas** (`pieces/<racine>/schemas/`) : les images régulières (`.png`, `.jpg`, `.jpeg`,
`.webp`, `.svg`, hors liens symboliques et fichiers cachés) sont partagées entre une racine
(ébauche, pièce, lot ou hybride) et ses sous-pièces, servies par le protocole `asset:` (portée
non récursive ouverte par dossier `schemas/` existant) et rechargées automatiquement quand leur
taille ou date change. Sur une ébauche qui possède au moins un schéma, la zone centrale
affiche directement le premier schéma en mode ajusté, avec bascule `100 %` / `Ajuster` ; sur
une pièce, un lot ou une sous-pièce, la section `Schémas` de la colonne droite liste les
vignettes ouvrables en grand à la place de la 3D (`← 3D` ou Échap revient à la 3D).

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
- **Run de terminal** (lancé hors de l'appli : par `agy` ou le shell du terminal d'une
  pièce, ou dans un autre terminal ; D21) : même bouton. L'appli lit `groupe` dans l'état
  « en cours » et ne le signale que si l'état est « en cours », le verrou tenu, et le groupe
  supérieur à 1, différent du sien et d'aucun chef de terminal vivant de l'appli (`agy` ou
  le shell d'une pièce), au premier signal comme au SIGKILL. L'état se relit après la sonde, la garde se
  relit avant le SIGKILL. Refus affichés : « aucun run en cours », « le run est déjà fini
  (verrou libre) », « groupe de processus <n> refusé ». Dans le terminal, `generer` écrit
  « generer : interrompu » et sort en 130.
- **En attente derrière un run de terminal** : Arrêter retire le run demandé par l'appli et
  arrête le run du terminal. Si la garde refuse ce dernier, le premier clic n'affiche rien,
  puisque le retrait a réussi ; un second clic affiche le refus.
- **Risque accepté** : ce groupe est celui de la commande du terminal. Un `generer` lancé
  sans contrôle de tâches (`sh init.sh`, `make`) partage le groupe de son lanceur, qui est
  coupé avec lui. L'outil `run_command` d'`agy` lance chaque commande dans sa propre session :
  Arrêter coupe cette commande, jamais `agy`, dont la garde refuse de toute façon le groupe.

## Terminal de la pièce

Sous la pièce et la colonne vues et cotes ; la liste garde toute la hauteur. Thème et police :
`ide/DESIGN.md`, « Terminal ».

- **Nouvelle pièce dans l'Établi** : le bouton `+ Nouvelle pièce` remplace son libellé par un
  mini-formulaire inline demandant uniquement le **nom** (sans sélecteur de filière : `agy`
  conseille la filière et le découpage pièce seule vs lot). `creer_piece` crée l'ébauche
  `pieces/<nom>/NOTES.md` (`# <nom>`), sélectionne l'ébauche et ouvre son terminal (ou laisse
  le focus sur sa ligne si `terminaux.lock` est tenu par une autre fenêtre). `agy` sans
  `--no-server` ne déclenche pas le hook `SessionStart` avec les variables du terminal quand un
  serveur CLI partagé tourne ; l'amorce de création passe donc `--no-server -i "/nouvelle-piece"`.
  La même session et le même PTY survivent ensuite au passage de l'ébauche en pièce seule ou en
  lot et à la navigation entre le lot et ses sous-pièces (`cle_terminal` = nom racine `<nom>`).
- **Ouverture, à la demande** : ni la sélection d'une pièce, ni ↑↓ dans la liste, ni le
  démarrage n'ouvrent de terminal. La zone d'une pièce sans terminal montre « Ouvrir le
  terminal de <nom> » (Entrée ou clic). `terminal_ouvrir` lance celui d'une pièce de
  l'inventaire à la taille de sa zone, ou rattache au nouvel écran celui qui vit (page
  rechargée) sans rien lancer. Pas de plafond ; la pastille ● de la liste (« terminal ouvert »
  au lecteur d'écran) marque ceux qui vivent. Une instance xterm.js par terminal, cachée hors
  de sa pièce, reçoit sa sortie (historique de 5 000 lignes).
- **Programmes**, choisis par Rust, dossier = racine du dépôt :
  `agy --conversation <id>` si une conversation est notée pour la pièce dans `sessions.json`
  (`~/.config/fr.irwr.atelier/sessions.json`), `agy --no-server -i "/nouvelle-piece"` à
  l'ouverture initiale d'une pièce créée dans l'Établi (`--no-server` garantit que le hook
  `SessionStart` reçoit `IRWR_PIECE` et `IRWR_SESSIONS` même si un serveur CLI partagé tourne),
  sinon `agy` nu. Au premier message d'une
  session neuve, le hook `SessionStart` (`.agents/hooks.json` →
  `.agents/hooks/session_start.py`) y enregistre l'identifiant de conversation et injecte le
  contexte de la pièce (`pieces/<nom>/`). Une conversation supprimée côté disque affiche un
  avertissement d'`agy` puis ouvre simplement une session neuve. `agy` sorti, le shell
  de l'utilisateur (`$SHELL -i`, sinon celui de `passwd`) prend le même terminal ; sa sortie
  finit le terminal.
- **Environnement** : celui de l'appli sans `ANTIGRAVITY_*`, avec
  `TERM=xterm-256color`, `COLORTERM=truecolor`, `AGY_CLI_GRAPHICS=off`, `AGY_CLI_OSC94=off`,
  `IRWR_PIECE=<nom>`, `IRWR_SESSIONS=<chemin>` et le `PATH` du shell
  interactif, capté une fois au démarrage (5 s au plus, sous `setsid`, entrée nulle, entre deux
  marques) et recapté à l'ouverture suivante s'il a échoué. `agy` s'y cherche à chaque
  ouverture (`docs/postes.md`).
- **États** : `affichage()` les donne par pièce (champ `terminal` : `etat`, `message`,
  `pastille`) ; les messages vont dans l'en-tête, jamais dans la sortie.

  | État | Zone | En-tête | Liste |
  | --- | --- | --- | --- |
  | aucun | « Ouvrir le terminal de <nom> » | — | — |
  | ouverture (capture du `PATH`) | le même bouton, grisé, « ouverture… » | — | — |
  | agy | xterm | agy | ● |
  | shell (agy sorti) | xterm, sortie d'agy gardée au-dessus | shell | ● |
  | agy introuvable | xterm (shell) | shell · agy introuvable via <shell> : voir docs/postes.md | ● |
  | PATH du shell non lu (5 s dépassées, sortie sans marques, shell non lancé) | xterm (shell) | shell · agy introuvable : PATH de <shell> non lu : voir docs/postes.md | ● |
  | agy qui ne démarre pas | xterm (shell) | shell · agy non lancé : <erreur> | ● |
  | fini (shell sorti, programme non lancé) | dernière sortie en lecture seule, « Ouvrir le terminal de <nom> » (terminal neuf) et « Fermer » (retire la sortie, sans confirmation) | le message du cœur, s'il y en a un (« <programme> non lancé : <erreur> ») | — |
  | autre fenêtre | bouton grisé, focalisable, « terminaux ouverts dans une autre fenêtre » (ou « verrou des terminaux impossible : … ») | — | — |
  | pièce disparue | xterm gardé, ni Générer ni « Ouvrir » : seul « Fermer » l'arrête ; un run en cours garde Arrêter (`generer` faux dans `affichage`) | … · pièce disparue | ligne « pièce disparue », après l'inventaire, et ● |

- **Fermer un terminal** : toujours confirmé dans l'en-tête, « Fermer le terminal de <nom> ?
  agy s'arrête » (« le shell » s'il tourne seul), [Fermer] [Annuler] ; le focus va sur
  Annuler, Échap annule. `terminal_fermer` envoie au groupe du programme SIGHUP, SIGTERM
  0,5 s après, SIGKILL à 2 s ; le shell ne prend pas la suite.
- **Hauteur et repli** : une hauteur en lignes (15 par défaut, 6 au moins) et un repli, communs
  à toutes les pièces, notés dans `preferences.json`. La barre se glisse, ou se règle par ↑↓
  une fois focalisée (`role="separator"`, valeurs en lignes). Le terminal s'affiche replié tant
  que sa hauteur ne laisse pas 160 px à la vue 3D (fenêtre de 1100 × 480), sauf s'il a le
  focus : il rétrécit alors à la plus grande hauteur qui tient, tant que 6 lignes tiennent.
  Replié ainsi, « Déplier » prend cette même hauteur, sinon il est grisé avec sa raison.
  Ce repli imposé ne se note pas. Replié, le terminal se réduit à son en-tête et garde sa taille.
- **Sortie retenue** : l'écran acquitte ce qu'il a affiché par `terminal_lu` ; au-delà de
  1 Mio non acquitté, le cœur cesse de lire le terminal et reprend sous 256 Kio (`yes`, gros
  `cat`).
- **Une seule fenêtre à terminaux** : un `flock` sur `terminaux.lock` du dossier de
  configuration, tenu toute la vie de l'appli ; une seconde instance n'ouvre aucun terminal.
- **Clavier** : ordre de tabulation vues et cotes, barre, boutons de l'en-tête du terminal,
  terminal, puis l'en-tête de l'Établi. Dans un terminal vivant, toutes les touches vont au
  programme (Tab, Échap, flèches, Ctrl+Entrée), sauf F6. Dans la zone du terminal (xterm,
  barre, boutons de son en-tête), F6 revient à la pièce affichée de la liste ; hors de la
  zone, F6 va au terminal vivant et déplié de la pièce affichée, sinon au premier bouton
  visible de son en-tête. Une sortie finie, ou le bandeau de fermeture ouvert, rend les touches à l'Établi.

## Fermeture de la fenêtre

Fermer la fenêtre demande toujours confirmation : `main.rs` retient la fermeture, et l'écran
montre sous l'en-tête un bandeau (`role="alertdialog"`) « Quitter l'atelier ? 2 terminaux
tournent : ils s'arrêtent. » (sans terminal : « Quitter l'atelier ? ») avec [Quitter] [Annuler].
Le focus va sur Annuler, Échap annule ; une seconde demande pendant le bandeau ne change rien.

- L'écran accuse le bandeau par `fermeture_montree` ; sans accusé sous 3 s, l'appli sort comme
  sur un signal.
- `quitter` arrête les terminaux (même escalade que Fermer) et les runs, attend la fin des
  terminaux 3 s au plus, puis sort.
- Un signal de fermeture (Ctrl+C, `kill`, SIGHUP) ferme sans bandeau, faute d'écran pour le
  demander.

## Banc d'écran

`uv run pytest tests/ecran` sert `ide/ui/` en statique, avec la CSP de `tauri.conf.json`, à
Playwright Python 1.64.0. Un bouchon remplace `window.__TAURI__` et rend les sorties de
référence que `cargo test` écrit dans `tests/fixtures/contrat/` : aucun état recalculé en JS.
Il porte un faux terminal : il garde le canal que chaque `terminal_ouvrir` lui passe, le test y
écrit la sortie (`bouchon.sortir`), et chaque appel (frappes, tailles, fermetures,
acquittements) se journalise pour le test.

| Fichier de `tests/ecran/` | Couvre |
| --- | --- |
| `test_ecran.py` | chargement de la page avec le bouchon (CSP, région « pièce »), réponses du pont, requête distante et erreur de page qui font échouer le test |
| `test_etabli.py` | chaque état et marque, les mises en page selon la taille de fenêtre, contraste, texte non fiable posé en texte ; la zone du terminal : états, en-tête, sortie gardée d'une pièce à l'autre, fin, repli, hauteur notée, rattachement, échec du rendu WebGL |
| `test_vues.py` | caméra de départ, gardée ou remise, « recadrer », repli sans WebGL, « +6 vues », vue en grand |
| `test_clavier.py` | table focus × touche, ordre de tabulation, régions nommées, Arrêter (run de l'appli et de terminal), chrono, champ de cote, annonces ; F6, barre au clavier, touches laissées au terminal, bandeau de fermeture de la fenêtre |

Le banc essaie le WebKit de Playwright, le plus proche du WebKitGTK de Tauri, puis Chromium,
et écrit au résumé de pytest lequel a tourné (`navigateur : …`). Sur Arch, c'est
Chromium : le WebKit de Playwright ne démarre pas, il lui manque des bibliothèques système
attendues sous leur nom Ubuntu, dont ICU 74 (`libicu74`) ; le résumé en donne la liste. Sans
navigateur qui démarre, le banc est sauté : il ne prouve alors rien.

Hors du banc : le rendu réel sous le WebKitGTK de Tauri, et les recettes dans la vraie appli
(`gachette`, `vase_torsade`, une pièce en ÉCHEC, un terminal ouvert puis fermé), faites à la
main.

### Non vérifié

- La relecture toutes les 2 s d'une surveillance incomplète n'a pas de test de bout en bout :
  la permission qui coupe la surveillance d'un dossier vide aussi l'instantané des sources, et
  n'importe quelle relecture déclenche alors la demande. Les tests prouvent le passage en repli
  (`en_repli`, surveillance incomplète).
- La croix de la vraie fenêtre (fermeture retenue, puis bandeau) : le banc prouve l'écran et
  `cargo test` le cœur, pas l'événement du gestionnaire de fenêtres.
- Un vrai F6 à travers GTK : seule une touche simulée dans la page a été vue.

## Essai du terminal intégré (2026-12-15)

Verdict : **continuer** (approche B du plan), les trois seuils D3 tenus dans la vraie fenêtre
(Tauri 2.13, WebKitGTK 2.54.4, build release, poste principal). Code de l'essai, gardé comme base
du jalon 2 : `ide/src/terminal.rs`, commandes `terminal_ouvrir`, `terminal_ecrire`,
`terminal_taille`, zone minimale sous la pièce dans `ui/etabli.js` (devenue `ui/terminal.js`),
xterm.js dans `ui/xterm/`.

| Seuil D3 | Mesuré | Tenu |
| --- | --- | --- |
| frappe p95 ≤ 50 ms sur 200 touches (écho du shell) | p95 34 ms (p50 28, max 37) | oui |
| 20 000 lignes en ≤ 2 s | 92 ms, puis 66 ms | oui |
| aucun gel > 200 ms (écart entre deux images) | 57 ms, puis 47 ms | oui |
| CSP sans relâchement, ou un relâchement nommé | `'unsafe-inline'` dans `style-src-elem` seul | oui (q005) |

- Mesures rejouées sur le code livré, frappes en file une à une : shell `bash -i`. Premier
  passage, avant la file : frappe p95 34 ms (p50 27, max 36), 20 000 lignes en 110 ms puis
  80 ms, écart 71 puis 59 ms.
- Écho de `claude` relevé au premier passage, même méthode : p95 35 ms (p50 28, max 45) ; pas
  rejoué.
- Konsole sur le même fichier : `cat` rend la main en 114 ms, puis 89 ms (durée de `cat`, pas
  du rendu ; la frappe n'y est pas mesurée, faute de saisie simulée hors de la page).
- Rafraîchissement de la fenêtre : 62 à 63 images par seconde au repos, avant comme après.

**CSP retenue** : celle d'avant plus `style-src-elem 'self' 'unsafe-inline'`, avec le rendu WebGL
d'xterm.js (`addon-webgl`). Dans la vraie fenêtre (écoute de `securitypolicyviolation`) : CSP
inchangée, 10 balises `<style>` refusées ; CSP retenue, aucune violation, rendu en trois toiles
WebGL et aucune ligne DOM. Le rendu DOM demanderait `'unsafe-inline'` dans `style-src` (attributs
`style`, vu sous Chromium) : il n'est pas retenu. `script-src` ne bouge pas.

**xterm.js** : `@xterm/xterm` 6.0.0, la première version livrée en ESM (`.mjs`), avec
`addon-fit` 0.11.0 et `addon-webgl` 0.19.0 (`ui/xterm/SOURCES.md`). `freezePrototype` fait
échouer une affectation `toString` de chacun des deux modules à leur évaluation : une ligne
retouchée par fichier, décrite dans `SOURCES.md`. API relues dans la copie, toutes présentes :
`attachCustomKeyEventHandler`, `minimumContrastRatio`, `screenReaderMode`, `cursorBlink`,
`linkHandler`, `input()`, `onWriteParsed`, `onRender`.

### Relevés

- `claude` 2.1.347, binaire natif (`claude.exe`, ELF) installé sous fnm : il démarre sans `node`
  dans le `PATH`.
- `--session-id <uuid v8>`, `--name <nom>` et `--append-system-prompt` acceptés ensemble : la
  barre de `claude` montre la session nommée `gachette`.
- `--session-id` sur un UUID déjà pris : code de sortie 1, texte exact
  `Error: Session ID <uuid> is already in use.`, même quand plus aucun `claude` ne tient la
  session (elle existe sur disque).
- `--resume <uuid inconnu>` : code de sortie 1, `No conversation found with session ID: <uuid>`,
  sans sélecteur.
- `PATH` capté (`<shell> -i -c`, entrée nulle, sous `setsid`, entre deux marques) :
  - fish (shell de `passwd`) : `~/.local/state/fnm_multishells/<pid>_<horodatage>/bin` en tête,
    puis `~/go/bin`, `~/.local/bin`, `/opt/rocm/bin`, `/usr/local/bin:/usr/bin:/bin` ; `claude`
    y est trouvé ;
  - bash (sans fnm dans ses fichiers de démarrage) : `/usr/local/bin:/usr/bin:/bin`, `claude`
    introuvable ;
  - le dossier fnm est propre à chaque shell (lien vers `fnm/aliases/default`) et fnm efface
    les anciens : chaque dossier absolu du `PATH` est rendu à son chemin réel
    (`fnm/node-versions/v24.22.1/installation/bin`), qui survit au shell. Un changement de
    version par défaut de fnm ne se voit qu'au redémarrage de l'appli ;
  - une entrée relative (`.`, vide, `node_modules/.bin`) reste telle quelle et `claude` ne s'y
    cherche jamais : seuls les dossiers absolus comptent ;
  - la lecture s'arrête au délai, même si un démon lancé par les fichiers de démarrage garde
    la sortie du shell ouverte.
- Lancée depuis l'entrée de menu (`irwr-atelier.desktop`, environnement de la session), l'appli
  ouvre un terminal où `claude` démarre. L'environnement de la session porte
  `CLAUDE_CODE_TMPDIR`, que le filtre `CLAUDE_CODE_*` retire au `claude` du terminal.
- Terminal fermé (SIGHUP, puis SIGTERM 0,5 s après, puis SIGKILL 2 s après, au groupe de
  `claude`) pendant un `sleep 600` lancé par le mode `!` de `claude` : aucun processus ne
  reste. L'outil Bash lance chaque commande dans **sa propre session** (`zsh -c …` chef de
  session, le `sleep` dans son groupe) : le signal au groupe ne l'atteint pas, c'est `claude`
  qui l'arrête en recevant SIGHUP. Un SIGKILL direct à `claude` le laisserait. Aucun serveur
  MCP local ne tournait (configuration du poste).
- Groupes : `claude` est chef de sa session (PID = PGID = SID) ; un `uv run generer gachette`
  lancé par son outil Bash a écrit le groupe 1505249 dans `out/gachette.json`, différent de
  celui de `claude` (1504379) : Arrêter ce run ne vise pas `claude`.
- Fermer l'appli ferme le maître : les shells encore ouverts dans les terminaux reçoivent SIGHUP
  et sortent, aucun ne reste.
- Lien OSC 8 : un clic simulé sur le lien appelle bien `linkHandler.activate` (vérifié avec un
  gestionnaire témoin) ; avec le gestionnaire inerte de l'écran, la page ne bouge pas.
- F6 : une touche F6 simulée dans le terminal remonte au `document` et n'est pas envoyée au
  programme (`attachCustomKeyEventHandler`). Le passage d'un vrai F6 à travers GTK n'est pas
  vérifié : il demande une frappe réelle.
- Rechargement en release : `location.reload()` recharge la page ; `terminal_ouvrir` rattache le
  terminal vivant et une frappe revient en écho. Rien ne se redessine au rattachement tant que
  la taille ne change pas (le noyau n'envoie SIGWINCH qu'à un vrai changement) : le
  rattachement pose une taille d'une ligne de moins, puis la vraie, pour forcer ce redessin.
- Frappe simulée : un `KeyboardEvent` `keydown` posé sur la zone de saisie d'xterm.js atteint
  `onData` dans WebKitGTK ; `input()` n'a pas servi.

### Rejouer les mesures

Banc temporaire, retiré de la branche : une commande `mesure(texte)` qui écrit
`ide : mesure <texte>` sur stderr, un module de page importé à la fin de `demarrer`, et une
variable d'environnement qui fait lancer le shell au lieu de `claude` pour une pièce. Appli en
release, lancée depuis la racine du dépôt avec `SHELL=/bin/bash`, sans `CLAUDECODE` ni
`CLAUDE_*` ; la release embarque `ui/` : toucher `src/main.rs` avant de la reconstruire.

1. Fichier de 20 000 lignes tiré d'une transcription Claude Code (`~/.claude/projects/…/*.jsonl` :
   textes et entrées d'outils, coupés à 160 colonnes, dernière ligne `FIN-DE-LA-MESURE`), hors du
   dépôt.
2. Images par seconde : `requestAnimationFrame` compté pendant 1 s (62 : pas besoin de focus).
3. Frappe : 200 touches, une toutes les 30 à 70 ms, chacune un `keydown` simulé sur
   `xterm.textarea` ; délai de la touche au premier `onRender` qui suit l'`onWriteParsed` de
   l'écho ; Ctrl+U toutes les 40 touches. Dans le shell, puis dans `claude`.
4. Défilement : `clear`, puis `cat <fichier>` envoyé par `input()` ; durée jusqu'au premier
   `onRender` après l'analyse de `FIN-DE-LA-MESURE`, et plus long écart entre deux
   `requestAnimationFrame` sur cette durée.
5. Processus : `! uv run generer gachette`, puis `! sleep 600` tapés dans `claude` ; un script
   relève l'arbre (`ps -o pid,ppid,pgid,sid`), envoie SIGHUP, SIGTERM et SIGKILL au groupe de
   `claude`, puis liste les restants.
6. Konsole : `konsole --separate --nofork -e bash --norc -c "time cat <fichier>"`, deux fois.

## Poste

cargo (via `rustup`), WebKitGTK 4.1 et `agy` sont facultatifs : `init.sh` les signale
sans échouer. `sh ide/ide.sh` construit l'appli, lance `cargo test` et l'ouvre ; `--test` vérifie
sans l'ouvrir. `sh ide/ouvrir.sh` l'ouvre sans tests, après une recompilation en release si
le code a changé ; une erreur de compilation s'affiche aussi en notification. `cargo test` lance un vrai `generer` : uv et l'environnement synchronisé sont
requis. `agy` se cherche dans le `PATH` du shell interactif, et la règle de fenêtre KWin,
facultative, range une Konsole sous l'appli : `docs/postes.md`.
