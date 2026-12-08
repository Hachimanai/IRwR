# IDE de l'atelier (`ide/`)

Appli Tauri 2 : cœur Rust, écran HTML/JS. Elle montre les pièces, leurs vues et leur état,
réécrit les cotes littérales et lance `uv run generer <nom>`. La géométrie reste en Python :
l'appli n'en calcule aucune. Architecture et jalons : `docs/ide.md`.

Ce fichier fixe les règles décidées en revue. Le compléter quand le code arrive, sans
contredire ces règles.

## Organisation

| Chemin | Rôle |
| --- | --- |
| `src/lib.rs` | modules purs, testés par `cargo test` sans le runtime Tauri : `racine_du_depot`, puis un module par lot (`inventaire`, `etat`, `affichage`, `surveillance`, `runs`, `cotes`, `preferences`) |
| `src/main.rs` | colle Tauri : racine du dépôt, fenêtre, trace de chargement ; les commandes iront dans `src/commandes.rs` |
| `build.rs` | `COMMANDES` : la liste des commandes Tauri appelables |
| `capabilities/` | permissions de la fenêtre `main` |
| `tauri.conf.json` | fenêtre (minimum 1100 × 480), CSP, `frontendDist: "ui"`, `withGlobalTauri` |
| `ui/` | écran servi tel quel : `index.html`, `styles.css`, `pont.js`, modules ES |
| `ui/three/`, `ui/fonts/` | copies de three.js et des polices ; version, licence et sha256 dans leur `SOURCES.md` |
| `DESIGN.md` | seule source des jetons de design |
| `tests/` | garde-fous de la configuration (`configuration.rs`) et des jetons (`jetons.rs`) |
| `ide.sh` | construit, teste et lance ; `--test` sans lancer |

- **Racine du dépôt** : premier ancêtre du dossier courant qui contient `pieces/` et
  `atelier/generer.py` (`racine_du_depot`). Sans elle, l'appli refuse de démarrer (code 1).
- **Trace de démarrage**, sur stderr : `ide : dépôt <racine>`, puis
  `ide : page chargée tauri://localhost/ (servie par ui/)` quand la fenêtre a chargé l'écran
  (« absente de ui/ » si le fichier manque).
- `target/` et `gen/` (schémas produits par `tauri-build`) ne se versionnent pas.

## À retenir

- **Principes de conception** (KISS, YAGNI, SOLID) : `docs/principes-code.md`.
- **Contrat avec `generer`** : `.claude/rules/contrat.md`. `out/<nom>.json` se lit, ne s'écrit
  jamais ici. Une règle recopiée de Python se teste sur `tests/fixtures/contrat/`.
- **Pas de Node** : ni `package.json` ni outil de construction. JS et CSS servis tels quels ;
  three.js copié dans `ide/`, avec sa version et sa licence.
- **Sécurité Tauri** :
  - CSP sans aucune origine distante ;
  - permissions (capabilities) limitées au dépôt ;
  - une seule commande écrit, et seulement dans `pieces/<nom>/piece.py` ou `scene.py` ;
  - `<nom>` validé par la règle de nom avant tout usage ;
  - `uv` lancé directement, jamais à travers un shell.
- **Commandes Tauri** : une commande n'est appelable que si elle figure dans `COMMANDES`
  (`build.rs`) **et** que sa permission `allow-<commande>` est accordée dans `capabilities/`.
  Le lot qui l'ajoute pose les deux, l'ajoute à `PERMISSIONS_ADMISES`
  (`tests/configuration.rs`) et la teste. Vérifié dans la fenêtre réelle : une commande listée
  sans permission est refusée (« not allowed »), une commande hors de la liste aussi
  (« Command not found »), et les plugins du cœur (`event.listen`…) sont refusés tant que leur
  permission `core:*` n'est pas accordée.
- **Écran** : le JS ne parle à Rust que par `ui/pont.js`, seul module qui touche
  `window.__TAURI__`. Aucun script, style ni gestionnaire d'événement en ligne dans le HTML :
  la CSP les refuse. Couleurs, polices et tailles de texte : seulement les variables de
  `ui/styles.css`, recopiées de `DESIGN.md`.
- **three.js** : s'importe par chemin relatif (`./three/three.module.js`) ; les modules
  d'exemple copiés importent `./three.module.js` au lieu du nom nu `three`, qui demanderait une
  importmap en ligne (`ui/three/SOURCES.md`).
- **Runs** :
  - `generer` tourne dans son propre groupe de processus (`process_group(0)`) ;
  - l'arrêt envoie SIGTERM puis SIGKILL au groupe entier : tuer le seul PID laisse Blender
    rendre jusqu'à 600 s ;
  - un seul run à la fois par pièce. Un enregistrement en plein run annule le run et le
    relance, et les enregistrements rapprochés se regroupent.
- **Surveillance** (`notify`) :
  - surveiller les dossiers `pieces/`, `commun/` et `out/`, pas les fichiers : une sauvegarde
    par fichier temporaire puis renommage échapperait à une surveillance de fichier ;
  - pendant « en cours », ignorer `out/<nom>/` et ne relire qu'à l'état final.
- **Cotes** :
  - ne se réécrivent que les lignes `NOM = nombre` en tête de fichier, en gardant le
    commentaire de la ligne ;
  - l'écriture est vérifiée : si le fichier a changé depuis sa lecture, refus « modifié
    ailleurs », sans écraser ;
  - une valeur identique n'écrit rien ;
  - les cotes calculées s'affichent en lecture seule.
- **Noms en français**, comme le Python du dépôt (`inventaire`, `etat`, `cotes`, `runs`).

## Vérifier avant de conclure

- `sh ide/ide.sh --test` : build, `cargo test`, `cargo fmt --check` et
  `cargo clippy --all-targets -- -D warnings`, sans lancer l'appli. `sh ide/ide.sh` construit,
  lance `cargo test`, puis l'appli.
- `rust-toolchain.toml` fixe la version de Rust ; `Cargo.lock` est versionné.
- `generer` ou un cas du contrat touché : `uv run pytest` en plus.
- Un passage dans l'écran (recette, capture) : Playwright ou Chrome, jamais le navigateur
  d'Orca. Recette de l'Établi sur `gachette`, `vase_torsade` et une pièce en ÉCHEC.
- cargo et WebKitGTK sont facultatifs : `init.sh` les signale sans échouer, et le travail de
  pièce ne dépend pas de l'appli.
