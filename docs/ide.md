# IDE de l'atelier

Une fenêtre pour travailler une pièce sans quitter des yeux ses vues : la liste des pièces,
les vues PNG et la vue 3D du STL rechargées à chaque run, l'état du rendu, les cotes
littérales éditables et le bouton Générer. La conversation avec Claude reste dans un vrai
terminal, sous la fenêtre. Règles de code : `ide/CLAUDE.md` ; contrat avec `generer` :
`.claude/rules/contrat.md`.

Maquettes : https://claude.ai/artifact/GcRG6x8f4BZDfBCbUzFRfz (écran D : disposition
retenue). Plan et décisions des revues du 2026-12-08 :
`~/.gstack/projects/Hachimanai-IRwR/ceo-plans/2026-12-08-ide-atelier-plan.md`.

## Jalons

| Jalon | Contenu |
| --- | --- |
| 1 | Onglet Établi : pièces et filière, vues PNG, vue 3D du STL (three.js), état du rendu, cotes littérales, Générer, régénération à l'enregistrement. Konsole, avec `claude` dedans, rangée sous la fenêtre par une règle de fenêtre KWin. |
| 2, conditionnel | Terminal intégré (xterm.js et un pont sur `portable-pty`), si les deux fenêtres gênent à l'usage, après un essai sous WebKitGTK (`TODOS.md`). |
| ensuite | Onglets Fiche (cotes du `NOTES.md` reliées aux constantes) et Tirages (saisie d'un tirage, lecture de l'éprouvette de jeux). Pas encore spécifiés. |

## Flux

```
  pieces/<nom>/piece.py|scene.py      commun/*.py, autres modules du dépôt importés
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
  appli : surveillance ─► etat ─► écran
          cotes ─► pieces/<nom>/piece.py (écriture vérifiée)
          dépendance modifiée ─► relance des pièces qui en dépendent
```

Les fichiers du dépôt restent la seule source de vérité : Claude et l'appli écrivent dans
`piece.py`, `generer` seul écrit l'état, l'appli relit.

## Modules Rust

| Module | Rôle |
| --- | --- |
| `inventaire` | les pièces et leur filière, même règle de nom que `generer` |
| `surveillance` | événements de fichiers sur les dossiers `pieces/`, `commun/` et `out/` |
| `etat` | lecture de `out/<nom>.json` ; « périmé » quand une empreinte diffère du fichier actuel |
| `runs` | lancement de `generer` en groupe de processus, annulation et relance, un run de l'appli à la fois, arrêt |
| `cotes` | lecture et réécriture vérifiée des lignes `NOM = nombre` ; seules les constantes avant le premier `def`, `class` ou décorateur sont éditables dans l'IDE |
| `affichage` | seule source de l'écran : ce que montre une pièce, déduit de son état, de son verrou et de la file des runs |
| `preferences` | dernière pièce affichée et choix d'affichage, dans `~/.config` ; illisibles, les défauts |

## États à l'écran

- **En cours** : la dernière vue 3D et les derniers PNG restent affichés, grisés, sous un
  bandeau.
- **ÉCHEC** : les PNG du run échoué, la vue 3D du dernier STL réussi avec le bandeau « dernier
  rendu réussi, pas la version actuelle », les écarts et la trace de `out/<nom>.log`.
- **Périmé** : la source ou une dépendance a changé depuis le dernier run.

## Poste

cargo (via `rustup`) et WebKitGTK 4.1 sont facultatifs : `init.sh` les signale sans
échouer. Le script de `ide/` construit l'appli, lance `cargo test` et l'ouvre. La règle de
fenêtre KWin qui range Konsole sous l'appli se décrit dans `docs/postes.md`.
