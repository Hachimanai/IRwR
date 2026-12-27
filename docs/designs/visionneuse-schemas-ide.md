# Visionneuse de schémas dans l'IDE de l'atelier

## ELI5

Quand on conçoit une pièce avec `agy` dans l'IDE, l'agent dessine maintenant des schémas cotés dans `pieces/<nom>/schemas/` (comme `pieces/boite_bambulab_spool/schemas/schema_cotes.png`). Aujourd'hui, l'IDE ne sait pas les montrer : il faut sortir de la fenêtre pour ouvrir l'image ailleurs pendant qu'on tape les cotes dans le terminal en bas.

On ajoute une visionneuse de schémas directement dans l'Établi. Le cœur Rust liste les images de `pieces/<racine>/schemas/` (partagées entre un lot et ses sous-pièces, comme le terminal) et ouvre uniquement ces dossiers `schemas/` au protocole `asset:` de Tauri. La surveillance de fichiers existante voit déjà toute création ou mise à jour dans `pieces/`, donc un schéma créé ou retouché par `agy` apparaît et se recharge tout seul.

Sur une ébauche (pas encore de 3D), le premier schéma s'affiche tout de suite au centre, ajusté à la zone au-dessus du terminal, pour lire les numéros de cotes sans quitter le clavier. Sur une pièce, un lot ou une sous-pièce, les schémas apparaissent en vignettes dans la colonne de droite (`Schémas`), et un clic les ouvre en grand au centre, comme les vues PNG, avec une bascule `Ajuster` / `100 %` et `← 3D` (ou `Échap`) pour revenir. S'il n'y a aucun schéma dans le dossier, rien ne change à l'écran.

## Before → after

- **Avant :** `pieces/<nom>/schemas/*.png` est invisible dans l'IDE. Sur une ébauche (`boite_bambulab_spool`), la zone centrale n'affiche qu'un texte « En conception… » et la colonne de droite est vide. Il faut ouvrir un visualiseur externe pour lire les cotes du schéma tout en répondant dans le terminal intégré.
- **Après :** dès qu'un fichier image existe dans `pieces/<racine>/schemas/`, il remonte dans `Atelier` avec un jeton de version (`taille-mtime`). Sur une ébauche, il s'affiche immédiatement au centre au-dessus du terminal ; sur une pièce, un lot ou une sous-pièce, il apparaît en vignette dans la section `Schémas` de la colonne de droite et s'ouvre en grand au centre au clic, avec zoom `Ajuster` / `100 %` et rechargement automatique si `agy` le régénère.

## Why it matters

Le schéma coté est le support principal du dialogue `/nouvelle-piece` : l'utilisateur doit regarder les cotes numérotées et répondre dans le terminal en dessous en un seul aller-retour. Le garder dans la fenêtre de l'IDE supprime le changement de fenêtre pendant la conception et garde la référence accessible ensuite sur la pièce ou le lot finalisé.

## What caused this work

La mise à jour récente de `.agents/skills/nouvelle-piece/SKILL.md` et `docs/contrat-piece.md` a déplacé les schémas cotés du dossier scratch vers `pieces/<nom>/schemas/` (versionnés avec la pièce ou à la racine du lot), avec un premier cas réel dans `pieces/boite_bambulab_spool/schemas/schema_cotes.png`.

## Big decisions

1. **Affichage sur une ébauche qui possède un schéma :**
   - **Choix retenu (d1a, recommandé) :** afficher automatiquement le schéma dans la zone centrale (`#zone-3d`) dès qu'il en existe au moins un, et lister les vignettes dans `#schemas` à droite (pour basculer s'il y en a plusieurs).
   - **Alternative (d1b) :** garder le message « En conception… » au centre et ne montrer que des vignettes cliquables à droite.
   - **Pourquoi :** sur une ébauche, il n'y a ni 3D ni vues PNG ; afficher le schéma tout de suite au-dessus du terminal évite un clic à chaque création de schéma par `agy`.

2. **Zoom dans la visionneuse de schéma :**
   - **Choix retenu (d2a, recommandé) :** mode `Ajuster` (`object-fit: contain` dans `.cadre-grand`) par défaut pour voir tout le schéma d'un coup au-dessus du terminal, avec un bouton bascule `100 %` / `Ajuster` pour passer à taille réelle avec défilement.
   - **Alternative (d2b) :** taille réelle (`100 %`) fixe comme les vues PNG générées, sans bouton de zoom.
   - **Pourquoi :** les figures matplotlib sortent souvent à 1500–2500 px ; à 100 % fixe au-dessus du terminal, on ne voit qu'un coin du schéma.

3. **Accès aux fichiers de `schemas/` depuis la webview :**
   - **Choix retenu (d3a, recommandé) :** autoriser dynamiquement chaque dossier réel `pieces/<racine>/schemas/` (non récursif, sans suivre de lien symbolique) dans `asset_protocol_scope()`, avec un champ `pieces_dir` dans `Atelier` (symétrique de `sortie`).
   - **Alternative (d3b) :** autoriser tout `<racine>/pieces/` au démarrage (plus simple de quelques lignes, mais expose aussi les `.py`, `NOTES.md` et archives au protocole `asset:`).
   - **Alternative (d3c) :** nouvelle commande Tauri `lire_schema` renvoyant les octets (nécessite `build.rs`, `capabilities/`, `PERMISSIONS_ADMISES` et gestion manuelle `blob:`).
   - **Pourquoi :** `d3a` garde la surface exposée au strict minimum (`schemas/` seul, non récursif), ne touche ni à la CSP ni aux capabilities, et réutilise exactement le mécanisme `asset://` des PNG.

4. **Formats d'images reconnus dans `schemas/` :**
   - **Choix retenu (d4a, recommandé) :** `.png`, `.jpg`, `.jpeg`, `.webp`, `.svg` (insensible à la casse), fichiers réguliers non cachés, hors liens symboliques, triés par nom.
   - **Alternative (d4b) :** `.png` seul.
   - **Pourquoi :** aucun coût supplémentaire, et supporte aussi bien matplotlib (PNG/SVG) qu'un croquis JPEG/WebP déposé par l'utilisateur ; un SVG chargé via `<img>` n'exécute aucun script.

## Implementation plan

Le problème est que les schémas placés dans `pieces/<nom>/schemas/` ne sont ni remontés par le cœur Rust ni affichables dans l'Établi. L'idée est de lire `pieces/<racine>/schemas/` dans `inventaire`, d'ouvrir ces seuls dossiers au protocole `asset:` dans `commandes`, et de réutiliser la zone `.grand` et la grille `.vignette` existantes dans `etabli.js` pour afficher les schémas (automatiquement au centre sur une ébauche, à la demande depuis la colonne droite sur une pièce ou un lot). On ajoute un petit lecteur pur de schémas en Rust, une section `#schemas` dans la colonne droite et un bouton de zoom `Ajuster` / `100 %` dans `.tete-grand` ; aucune dépendance, aucune commande Tauri et aucun jeton CSS nouveau ne sont nécessaires. Rien n'est à supprimer.

### Flux de données

```
  pieces/<racine>/schemas/*.{png,jpg,jpeg,webp,svg}
        │
        ├── surveillance.rs (watch récursif de pieces/ déjà en place -> Cible::Sources)
        │       └─► commandes::veiller() ─► runs.sources_changees() [ignore non-.py]
        │                                ─► commandes::rafraichir()
        │
        ├── inventaire::schemas_de(racine, cle_racine)
        │       vérifie symlink_metadata sur pieces/, <racine>/, schemas/ et chaque fichier
        │       renvoie Vec<Schema { nom, chemin, jeton: "<taille>-<mtime_ns>" }>
        │
        ├── commandes::photographier() -> Atelier { sortie, pieces_dir, pieces: [PieceAffichee { schemas, ... }] }
        │   commandes::autoriser_schemas() -> app.asset_protocol_scope().allow_directory(dossier, false)
        │       (mémorisé dans Ecran.schemas_autorises pour ne l'appeler qu'une fois par dossier)
        │
        └── événement "affichage" / commande "atelier"
                ─► ui/pont.js : adresseDePiece(pieces_dir, chemin) -> convertFileSrc
                ─► ui/etabli.js :
                      • colonne droite : section #schemas (cachée si vide), vignettes cliquables
                      • ébauche + schemas.length > 0 : affiche directement le schéma actif dans #zone-3d (.grand)
                      • pièce / lot / sous-pièce / hybride : clic vignette -> ouvre .grand (← 3D / Échap revient)
                      • .tete-grand : bouton #zoom-grand (« 100 % » / « Ajuster ») pour les schémas
```

### Fichiers touchés

1. **`ide/src/inventaire.rs`**
   - Ajouter `pub struct Schema { pub nom: String, pub chemin: String, pub jeton: String }` (`Serialize`, `PartialEq`, `Eq`, `Clone`, `Debug`).
     - `nom` : nom du fichier (ex. `schema_cotes.png`).
     - `chemin` : chemin relatif à `pieces/` (ex. `boite_bambulab_spool/schemas/schema_cotes.png`).
     - `jeton` : `"{taille}-{secs}-{nanos}"` tiré de `symlink_metadata` (rechargement garanti si `agy` écrase le fichier en place).
   - Ajouter `pub fn schemas_de(racine: &Path, nom_racine: &str) -> Vec<Schema>` :
     - Valide `nom_valide(nom_racine)`.
     - Vérifie `verifier_dossier_reel` sur `pieces/`, `pieces/<nom_racine>/` et `pieces/<nom_racine>/schemas/` (sans suivre de lien symbolique).
     - Lit les entrées régulières (pas de symlink, pas de fichier caché `.`, extension dans `png|jpg|jpeg|webp|svg` en minuscules), triées par `nom`.

2. **`ide/src/commandes.rs`**
   - Ajouter `pub pieces_dir: String` à `Atelier` (chemin absolu de `<racine>/pieces`, comme `sortie` pour `out/`).
   - Ajouter `pub schemas: Vec<Schema>` à `PieceAffichee` : rempli avec `inventaire::schemas_de(racine, &nom)` pour `Ebauche`, `Piece`, `Hybride`, `Lot` et partagé avec chaque sous-pièce du lot (`cle_terminal = lot`), vide pour une pièce disparue.
   - Ajouter `schemas_autorises: BTreeSet<PathBuf>` à `Ecran` et un helper `autoriser_schemas(app, racine, atelier, autorises)` appelé dans `preparer` et dans `rafraichir` (après `photographier`) : pour chaque dossier `pieces/<racine>/schemas` contenant au moins un schéma (vérifié réel), appelle `app.asset_protocol_scope().allow_directory(&dossier, false)` s'il n'est pas déjà dans `autorises`.
   - Mettre à jour `tests/fixtures/contrat/atelier.json` (régénéré / aligné par `cargo test`).

3. **`ide/ui/pont.js`**
   - Ajouter `adresseDePiece(piecesDir, relatif)` -> `tauri.core.convertFileSrc(\`${piecesDir}/${relatif}\`)` (ou factoriser avec `adresseDeSortie` en 1 ligne).

4. **`ide/ui/index.html`** et **`ide/ui/styles.css`**
   - Dans `.tete-grand` : ajouter `<button id="zoom-grand" class="bouton" type="button" hidden>100 %</button>` (et garder `#retour-3d` masqué automatiquement sur une ébauche puisqu'il n'y a pas de 3D derrière).
   - Dans `aside.colonne` : ajouter `<section id="schemas" class="schemas" aria-label="schémas" hidden><h2 id="titre-schemas" class="intitule">Schémas</h2><div id="grille-schemas" class="grille"></div></section>`.
   - Dans `styles.css` :
     - `.cadre-grand.ajuste` : centrage flex, `overflow: hidden` ; `.cadre-grand.ajuste .image-grand` : `max-width: 100%; max-height: 100%; object-fit: contain;`.
     - `.schemas` : même rythme que `.vues` (`display: flex; flex-direction: column; gap: 8px;`), réutilise `.grille` et `.vignette`.
     - `.vignette figcaption` : `overflow: hidden; text-overflow: ellipsis; white-space: nowrap;` (évite qu'un long nom de schéma casse la grille).
     - Aucune nouvelle variable CSS ni couleur littérale (conforme à `DESIGN.md` et `tests/jetons.rs`).

5. **`ide/ui/etabli.js`**
   - État dans `ecran` :
     - `grandType`: `null | "vue" | "schema"` (ou `grande: { type: "vue" | "schema", cle: string } | null`)
     - `zoomSchema`: `"ajuste" | "reel"` (défaut `"ajuste"`).
   - `adresseSchema(schema)` : `${adresseDePiece(ecran.atelier.pieces_dir, schema.chemin)}?jeton=${encodeURIComponent(schema.jeton)}`.
   - `dessinerSchemas(p)` :
     - Si `!p?.schemas?.length`, cache `#schemas` et sort.
     - Sinon affiche `#schemas`, met à jour `#titre-schemas` (`Schémas` ou `Schémas (N)`), reconstruit `#grille-schemas` uniquement si la liste des noms change (préserve le focus clavier), met à jour `src` quand `jeton` change, marque `aria-pressed` sur le schéma ouvert, et `figcaption` = nom du fichier sans extension (nom complet en `title`).
   - `dessinerColonne(p)` : appelle `dessinerSchemas(p)` pour **tous** les genres (`ebauche`, `piece`, `lot`, `sous-piece`, `hybride`) — la section reste cachée si `p.schemas` est vide.
   - `dessinerEnGrand(p)` :
     - Cas 1 : `estEbauche(p) && p.schemas.length > 0` → affiche automatiquement le schéma sélectionné (sinon le premier `p.schemas[0]`), cache `#retour-3d` (pas de 3D derrière), affiche `#zoom-grand`, applique `.ajuste` selon `ecran.zoomSchema`, cache `.message-3d` (le terminal reste accessible en bas).
     - Cas 2 : `ecran.grande?.type === "schema"` sur pièce/lot/sous-pièce/hybride → affiche le schéma choisi (ou ferme proprement et rend le focus si le fichier a été supprimé), montre `#retour-3d` (`← 3D`) et `#zoom-grand`, sans bandeau de vue PNG (un schéma n'est pas « périmé » par un run `generer`).
     - Cas 3 : `ecran.grande?.type === "vue"` → comportement actuel inchangé (taille réelle, `#zoom-grand` caché, bandeau des vues PNG).
   - **Erreur d'image illisible / corrompue** : gestionnaire `error` sur `.image-grand` qui affiche un message clair (`Schéma illisible : <nom>`) au lieu d'une icône cassée, réinitialisé au changement de `src`/jeton.
   - **Clavier** : `Échap` ferme la vue en grand sur pièce/lot/sous-pièce et rend le focus à la vignette du schéma (sur ébauche avec schéma auto-affiché, `Échap` ne ferme rien car il n'y a pas de 3D derrière).

6. **Tests et documentation**
   - **Rust (`ide/src/inventaire.rs`, `ide/src/commandes.rs`)** :
     - `schemas_de` : trie par nom, filtre extensions et fichiers cachés, refuse symlink sur `schemas/` et sur un fichier interne, change de `jeton` quand un fichier est réécrit.
     - `photographier` : remonte `schemas` sur ébauche, pièce, lot et sous-pièces ; vide sans `schemas/` ou sur pièce disparue.
     - `autoriser_schemas` : ouvre le protocole asset pour `pieces/<nom>/schemas/` existant et créé après démarrage, refuse `pieces/<nom>/piece.py` hors portée.
   - **Banc d'écran Playwright (`tests/ecran/`)** :
     - `conftest.py` et `banc.py` : ajouter `PIECES_DIR` (aligné sur `ENVELOPPE["pieces_dir"]`) et `vu.schemas` dans `Ecran` / route `http://asset.localhost/`, + paramètre `schemas=` dans `piece()`, `ebauche()`, `lot()`.
     - Nouveaux tests dans `test_vues.py` (ou `test_etabli.py`) :
       - ébauche avec schéma → affiché automatiquement au centre en mode ajusté, `#retour-3d` caché, bascule `100 %` / `Ajuster` ;
       - ébauche sans schéma → message « En conception… » inchangé, `#schemas` caché ;
       - pièce / lot avec schémas → section `Schémas` à droite, clic ouvre en grand, `Échap` / `← 3D` revient à la 3D et rend le focus à la vignette ;
       - mise à jour du jeton → `src` rechargé ; suppression du schéma ouvert → retour propre à la 3D sans erreur JS.
   - **Docs** : courte mise à jour dans `docs/ide.md` et `ide/AGENTS.md` (portée asset incluant `pieces/<racine>/schemas/`).

### Cas d'échec gérés

- Dossier `schemas/` absent, vide ou sans image reconnue → section `#schemas` cachée, comportement actuel strictement inchangé.
- Lien symbolique sur `pieces/`, `pieces/<nom>/`, `schemas/` ou un fichier à l'intérieur → ignoré par `schemas_de`, jamais ajouté à `asset_protocol_scope`.
- Fichier image corrompu ou supprimé pendant l'affichage → message clair dans la zone si erreur de chargement, fermeture propre et restitution du focus si le fichier disparaît au rafraîchissement suivant.
- Schéma écrasé en place par `agy` → `surveillance` déclenche `rafraichir()`, le `jeton` change, `Atelier` est réémis et `?jeton=...` force le rechargement dans la webview.
- Fenêtre étroite (`1100 × 480`) ou terminal déplié → `.cadre-grand.ajuste` redimensionne le schéma proprement dans l'espace restant sans casser la mise en page.

### Alternatives

- **Onglet dédié « Fiche » ou fenêtre séparée** : rejeté. Le besoin immédiat est de voir le schéma *en même temps* que le terminal (et sur une pièce, à côté de la 3D/des cotes) sans introduire une nouvelle navigation d'onglets non spécifiée dans `docs/ide.md`.
- **Visionneuse pan/zoom à la molette (canvas/CSS transform)** : rejeté pour YAGNI. Le couple `Ajuster` (voir tout) + `100 %` (défilement natif) couvre 95 % des usages en ~15 lignes de CSS/JS, sans conflit clavier/molette ni dette de code.
- **Inclure aussi `pieces/<nom>/photos/`** : non demandé ; laissé hors périmètre (facile à étendre plus tard si besoin).

### Trade-offs

- La structure de `Atelier` gagne un champ (`pieces_dir`) et `PieceAffichee` un champ (`schemas`), ce qui demande une mise à jour de `tests/fixtures/contrat/atelier.json` et des constructeurs du banc Python (`tests/ecran/banc.py`).
- Sur une ébauche ayant un schéma, le bouton central `#ouvrir-terminal-3d` est remplacé par le schéma ; l'utilisateur ouvre le terminal via le bouton `Ouvrir le terminal de <nom>` de la barre terminal juste en dessous (déjà présent en permanence).

### What can't be undone

Nothing: lecture seule des fichiers images de `pieces/<racine>/schemas/` dans la fenêtre locale de l'IDE ; aucun fichier du dépôt n'est écrit ni modifié, et un revert remet exactement l'état précédent.

### What's still uncertain

Nothing: la surveillance récursive de `pieces/` (`surveillance.rs`), l'exclusion des fichiers non-`.py` des relances automatiques (`runs.rs`), le protocole `asset:` et la vue `.grand` (`etabli.js`) ont tous été vérifiés dans le code.

### Day one

| Action | Fréquence | Source | Fonctionnalité | Chemin | Premier build | Vérification |
| --- | --- | --- | --- | --- | --- | --- |
| Ouvrir une ébauche contenant un schéma (`boite_bambulab_spool`) | À chaque nouvelle pièce | `pieces/<nom>/schemas/*.png` | Affichage automatique du schéma au centre au-dessus du terminal | Établi → liste → ébauche → `#zone-3d .grand` | Build local (`sh ide/ide.sh`) | Test Playwright ébauche avec schéma + ouverture réelle sur `boite_bambulab_spool` |
| Basculer entre `Ajuster` et `100 %` pour lire une cote fine | Plusieurs fois par conception | `.image-grand` | Bouton `#zoom-grand` dans `.tete-grand` | `#zone-3d .grand` → `#zoom-grand` | Build local (`sh ide/ide.sh`) | Test Playwright bascule `.ajuste` et libellé du bouton |
| Consulter un schéma sur une pièce ou un lot déjà généré | Occasionnel (reprise de cotes) | `pieces/<racine>/schemas/*` | Section `#schemas` en colonne droite + ouverture en grand + retour `← 3D` / `Échap` | Colonne droite `#schemas` → vignette → `#zone-3d .grand` → `#retour-3d` | Build local (`sh ide/ide.sh`) | Test Playwright pièce/lot avec schémas et retour clavier `Échap` |
| Voir un schéma créé ou mis à jour en direct par `agy` | Pendant `/nouvelle-piece` | `surveillance.rs` → `rafraichir()` | Rechargement automatique via `?jeton=<taille>-<mtime>` et portée `asset:` à chaud | `pieces/<nom>/schemas/` → événement `affichage` → `<img>` | Build local (`sh ide/ide.sh`) | Test Rust `autoriser_schemas` à chaud + test Playwright changement de jeton |

## Review record
