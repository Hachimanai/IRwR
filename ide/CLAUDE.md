# IDE de l'atelier (`ide/`)

Appli Tauri 2 : cœur Rust, écran HTML/JS. Elle montre les pièces, leurs vues et leur état,
réécrit les cotes littérales et lance `uv run generer <nom>`. La géométrie reste en Python :
l'appli n'en calcule aucune. Architecture et jalons : `docs/ide.md`.

Le squelette (tâche T7 du plan) n'existe pas encore : ce fichier fixe les règles décidées en
revue. Le compléter quand le code arrive, sans contredire ces règles.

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

- Le script de `ide/` (créé par T7) : construit, lance `cargo test`, puis l'appli.
- `cargo fmt --check` et `cargo clippy -- -D warnings`, sans avertissement.
- `rust-toolchain.toml` fixe la version de Rust ; `Cargo.lock` est versionné.
- `generer` ou un cas du contrat touché : `uv run pytest` en plus.
- Un passage dans l'écran (recette, capture) : Playwright ou Chrome, jamais le navigateur
  d'Orca. Recette de l'Établi sur `gachette`, `vase_torsade` et une pièce en ÉCHEC.
- cargo et WebKitGTK sont facultatifs : `init.sh` les signale sans échouer, et le travail de
  pièce ne dépend pas de l'appli.
