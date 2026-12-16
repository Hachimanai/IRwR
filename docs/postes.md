# Deux postes

Sur un poste neuf : installer `uv` et Blender 4.2 ou plus (`sudo pacman -S uv blender`, ou
désigner l'exécutable de Blender par la variable `BLENDER`), cloner, puis `sh init.sh`. Le script n'installe
rien au niveau système et échoue en listant tout outil manquant ; sinon il synchronise
l'environnement, génère `eprouvette_jeux` (build123d) et `vase_torsade` (Blender), puis lance
`uv run pytest`. Bambu Studio est facultatif (seulement pour trancher et imprimer :
`flatpak install flathub com.bambulab.BambuStudio`) ; `init.sh` signale s'il manque.
Ensuite `git pull` avant de travailler ; relancer `sh init.sh` dès que `pyproject.toml`,
`uv.lock` ou `init.sh` a changé.

`uv sync --locked` refuse un `uv.lock` qui ne correspond plus à `pyproject.toml` : après un
changement de dépendance, `uv lock` puis committer les deux fichiers ensemble.

## IDE de l'atelier (facultatif)

L'appli de `ide/` demande cargo et WebKitGTK 4.1, et son terminal de pièce lance Claude Code
(`claude`) ; `init.sh` les signale sans échouer, et le travail de pièce s'en passe.

- **Rust** : `sudo pacman -S rustup`, puis `rustup default stable`. La version exacte est
  fixée par `ide/rust-toolchain.toml` (avec rustfmt et clippy) : rustup la télécharge au
  premier `cargo` lancé dans `ide/`.
- **WebKitGTK 4.1** : `sudo pacman -S webkit2gtk-4.1`.
- **Construire et ouvrir** : `sh ide/ide.sh` (construit, `cargo test`, puis l'appli) ;
  `sh ide/ide.sh --test` vérifie sans ouvrir (`cargo build --locked`, `cargo test --locked`,
  `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`). Le premier build
  télécharge les crates de `ide/Cargo.lock`, que `--locked` interdit de modifier.
- **Menu du bureau** : `sh ide/ouvrir.sh --menu`, une fois par poste, écrit l'entrée
  « Atelier IRwR » (`~/.local/share/applications/irwr-atelier.desktop`) avec le chemin du
  clone. Elle lance `ide/ouvrir.sh` : recompilation en release si le code a changé, sans
  tests. À relancer si le dépôt change de dossier.
- **Claude Code** (`claude`) : le terminal de chaque pièce le lance, sur la session de la
  pièce ; documentation et installation : https://code.claude.com/docs. Au démarrage, l'appli
  interroge le shell interactif de l'utilisateur (`$SHELL -i`, sinon le shell de `passwd`,
  5 s au plus) et en retient le `PATH` ; chaque ouverture de terminal y cherche `claude`, qui
  doit y être, même quand l'appli part de l'entrée de menu (sur le poste principal, fnm l'y
  pose depuis la configuration de fish). Sinon le terminal ouvre ce shell seul et dit
  « claude introuvable via <shell> : voir docs/postes.md ». Une capture en échec se refait à
  l'ouverture suivante ; réussie, le `PATH` capté ne change plus jusqu'au redémarrage de
  l'appli. `init.sh`
  ne regarde que son propre `PATH` : son « claude trouvé » ou « introuvable » peut différer de
  ce que voit le terminal.
- **`cargo test` lance un vrai `generer`** (`ide/tests/generer.rs`) : uv et l'environnement du
  dépôt synchronisé (`sh init.sh`) sont requis. Sans Blender, le test qui arrête un vrai run
  Blender (`ide/tests/runs.rs`) rend la main sans rien vérifier et compte comme passé : il
  écrit « sauté : Blender introuvable » sur sa sortie d'erreur, que `cargo test` ne montre que
  sur un test en échec.
- **Banc d'écran** (`tests/ecran/`, dans `uv run pytest`) : Playwright 1.64.0 ouvre `ide/ui/`
  dans WebKit, sinon Chromium, et dit au résumé de pytest lequel a tourné. Sans navigateur qui
  démarre, le banc est sauté et `init.sh` le signale ; l'installer :
  `uv run playwright install chromium`. Le WebKit de Playwright demande ICU 74, absente d'Arch :
  il est écarté au profit de Chromium.

### Konsole sous l'appli (KWin, facultatif)

La conversation avec Claude a lieu dans le terminal de chaque pièce, dans la fenêtre de
l'appli. Cette règle de fenêtre KWin ne sert plus qu'à garder une Konsole rangée sous l'appli,
pour qui en veut une ; elle se pose une fois par poste :

1. Paramètres système → Gestion des fenêtres → Règles de fenêtre → Ajouter.
2. Konsole ouverte, « Détecter les propriétés de la fenêtre », puis cliquer dans Konsole : le
   détecteur remplit la classe de fenêtre. Garder le titre de la fenêtre en critère si la règle
   ne doit viser que la Konsole de l'atelier.
3. Ajouter les propriétés « Position » et « Taille », en « Appliquer initialement » : toute la
   largeur de l'écran, la bande du bas.
4. Faire de même pour la fenêtre de l'appli (titre « Établi »), sur la bande du haut ; sa
   taille minimale est de 1100 × 480.
