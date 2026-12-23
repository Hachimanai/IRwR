# `uv run generer`

`uv run generer <cible>` accepte une pièce seule (`<nom>`), une sous-pièce d'un lot
(`<lot>/<piece>`) ou un lot entier (`<lot>`). Pour chaque pièce générée : contrôles, dix vues
PNG, puis les exports dans `out/<id>/` en miroir de `pieces/` (`out/<nom>/<nom>.step|stl|blend`
pour une pièce seule ; `out/<lot>/<piece>/<piece>.step|stl|blend` pour une sous-pièce).

`uv run generer <lot>` génère chaque sous-pièce du lot par ordre alphabétique dans un
sous-processus Python isolé (appelant `atelier.generer.main` avec la même racine et le même
dossier de sortie) appartenant au même groupe de
processus : chaque sous-pièce repart d'un `sys.modules` vierge pour relever exactement ses
dépendances, et un signal (Ctrl+C, SIGTERM, ou Arrêter dans l'IDE) coupe tout le lot. Si une
sous-pièce sort en ÉCHEC ou erreur d'usage, la boucle continue les suivantes, affiche le bilan
du lot et rend le premier code non nul (0 si toutes réussissent) ; sur SIGINT/SIGTERM, elle
s'arrête aussitôt en code 130.

`uv run generer` sans argument ouvre un menu dans un terminal (pièces seules, `<lot> (tout le
lot)` et `<lot>/<piece>` ; flèches, frappe pour filtrer, Entrée pour générer, Échap ou Ctrl-C
pour annuler) ; hors terminal, il affiche la liste plate triée des identifiants canoniques
(`<nom>`, `<lot>/<piece>`). Quand le filtre ne correspond à rien, la liste se vide et Entrée
reste sans effet. Un dossier de `pieces/` (ou un sous-dossier pièce d'un lot) au nom non
conforme est écarté et signalé ; les dossiers à profondeur ≥ 3 sont ignorés.

## Codes de sortie

0 pièce ou lot exporté (ou liste affichée), 1 la pièce échoue (contrôle en ÉCHEC ou exception dans
`construire()`, Blender planté ou bloqué plus de 600 s), 2 erreur d'usage (nom ou identifiant
inconnu ou invalide, ébauche sans source, dossier hybride mélangeant source racine et
sous-dossiers pièces, `construire()` absent, `piece.py` et `scene.py` dans le même dossier,
Blender introuvable ou `BLENDER` invalide), 130 menu quitté sans choix (annulation, collage) ou
run interrompu (Ctrl+C, SIGTERM).

`out/<id>/` est vidé à chaque run : après un échec il ne contient que les PNG, jamais un
export d'une version précédente. Sur une ébauche ou un dossier hybride, `generer` sort en
code 2 avant de prendre un verrou ou d'écrire dans `out/`.

Ctrl+C et SIGTERM arrêtent un run de la même façon : « generer : interrompu » sur stderr,
état « interrompu », code 130. Seul le premier signal compte : `uv run` relaie au processus le
signal qu'il a reçu de son groupe, et les suivants sont ignorés jusqu'à la sortie. Ce
chemin ne vaut qu'une fois le nom résolu : un SIGTERM reçu avant (démarrage de Python,
imports) arrête `generer` sans état ni message, code 143.

## Verrou, état et trace : le contrat avec l'IDE

Une fois l'identifiant résolu (`<id>` = `<nom>` ou `<lot>/<piece>`, pièce connue, une seule
filière), `generer` écrit trois fichiers à côté du dossier de la pièce, dans `out/` (en créant
`out/<lot>/` si besoin, ou dans le dossier `sortie` de `main()`, celui des tests) :

```
out/<id>.lock   verrou flock, ouvert en écriture, jamais supprimé
out/<id>.log    stdout et stderr du run, remplacé à chaque run
out/<id>.json   état du run : « en cours » au début, puis l'état final
```

Ordre d'un run : verrou pris, `.log` ouvert, état « en cours », contrôle de Blender, génération,
`.log` fermé, état final, verrou relâché. Un nom invalide ou inconnu, deux arguments ou deux
filières sortent avant : code 2, aucun de ces fichiers.

- **Un run à la fois par pièce.** Si le verrou est tenu, le second run écrit « generer : <nom>
  est déjà en cours de génération, attente… » sur stderr et attend. Il ne touche ni à l'état ni
  au `.log` du premier : le `.log` ne s'ouvre qu'une fois le verrou pris. Arrêté pendant
  l'attente, il sort en 130 sans rien écrire.
- **Lire l'état.** `out/<nom>.json` s'écrit d'un coup (fichier temporaire puis renommage) : on
  ne lit jamais un fichier à moitié écrit. Il est toujours en UTF-8 : un texte qui n'y entre pas
  (chemin ou variable d'environnement hors UTF-8) s'y écrit « ? », et `\udcff` dans le `.log`
  et au terminal. Un `kill -9` laisse « en cours » sur disque et le verrou libre : « en cours »
  avec un verrou libre veut dire run interrompu. Un lecteur sonde le verrou sans le prendre
  longtemps (`flock` non bloquant).
- **Limite du `.log`.** Seul ce qui passe par `sys.stdout` et `sys.stderr` de Python y est
  recopié. Ce qu'écrit directement le code C (OCCT, sous build123d) va au terminal seulement.
  La sortie de Blender, elle, est captée et résumée par `generer` en cas d'échec. Un terminal
  fermé en cours de route (tuyau cassé) n'arrête pas le run : le `.log` et l'état s'écrivent. Un
  `.log` qui ne s'écrit plus (disque plein) ne l'arrête pas non plus : l'état final s'écrit.
- **Arrêt.** Un signal agit au retour de l'appel C en cours : un long calcul OCCT retarde
  l'arrêt. Un signal reçu pendant l'écriture de l'état final laisse « en cours » et le verrou
  libre, donc « interrompu » à la lecture, comme un `kill -9`.

### `out/<id>.json`, version 1

Les mêmes champs dans tous les états, `null` quand ils n'ont pas de valeur. Un exemple par état
dans `tests/fixtures/contrat/etats/` ; changer cette forme, c'est relever `version`
(`.agents/rules/contrat.md`).

| Champ | Contenu |
| --- | --- |
| `version` | `1` |
| `etat` | `en cours`, `OK`, `AVERTISSEMENT`, `ÉCHEC`, `erreur d'usage`, `interrompu` |
| `code` | code de sortie : `null` en cours, puis 0, 1, 2 ou 130 |
| `debut`, `fin` | ISO 8601 avec fuseau, à la seconde ; `fin` est `null` en cours |
| `groupe` | groupe de processus du run (`os.getpgid(0)`), pour l'arrêter en entier |
| `empreintes` | chemin relatif à la racine du dépôt → sha256 : la source, puis ses dépendances triées (voir plus bas) ; « en cours » : la source seule |
| `log` | le `.log`, relatif au dossier de l'état (`<id>.log`, ex. `cadeau_didier/boulon.log`) |
| `message` | le message de `generer` sur un ÉCHEC ou une erreur d'usage, sans « generer : ÉCHEC — », sinon `null` |
| `ecarts` | `[{niveau, message}]`, les écarts des contrôles |
| `dimensions`, `volume` | `[x, y, z]` en mm et volume en mm³, `null` sans pièce mesurée ; une mesure non finie (maillage dégénéré) vaut `null` |
| `fichiers` | PNG et exports écrits, relatifs au dossier de l'état (`<id>/face.png`, `<id>/<feuille>.step`) |
| `vues` | `{vue: [direction, haut]}` tiré de `VUES` (`atelier/rendu.py`) ; `null` en cours |

Champs qui peuvent valoir `null`, et les seuls : `code`, `fin` et `vues` (en cours) ; `message`
(hors ÉCHEC et erreur d'usage) ; `dimensions` et `volume` quand aucune pièce n'est mesurée (en
cours, erreur d'usage, interrompu, ÉCHEC par exception ou par Blender), ainsi qu'un élément de
`dimensions` non fini. `empreintes`, `ecarts` et `fichiers` peuvent être vides. Trois exemples
d'ÉCHEC : `echec.json` (contrôle), `echec_exception.json` et `echec_source_disparue.json` (source
effacée pendant l'attente du verrou, `empreintes` vide).

Dépendances : les fichiers de `pieces/` et de `commun/` que la pièce importe pendant son
chargement et `construire()`, directement ou par un autre module (`pieces/range_epice/kit.py`,
`commun/jeux.py`, `commun/__init__.py`), dans les deux filières. Chacun est haché quand il est
trouvé, avant que son code s'exécute (un module déjà chargé avant le run : à son premier import
par la pièce) : un fichier enregistré pendant le run garde l'empreinte de la version exécutée.
Seuls les fichiers de `pieces/` et `commun/` sont lus pour être hachés. Un import qui échoue
(erreur de syntaxe dans `commun/jeux.py`) reste listé : c'est sa correction qui rendra la vue
juste. Hors du relevé : `atelier/`, `.venv/`, le Python de Blender.

Limites du relevé :
- un fichier de données lu par la pièce (un `.3mf`) n'y figure pas, ni un module déjà chargé
  qu'elle prend par `importlib.import_module` ;
- les imports propres à un module que l'atelier charge avant la pièce (`commun/__init__.py`,
  `commun/imprimante.py`) ne sont pas vus ; `commun/imprimante.py` n'importe aujourd'hui rien du
  dépôt ;
- appelé plusieurs fois dans un même processus (les tests), `main()` ne revoit pas non plus les
  imports des modules chargés par un run précédent : seul `uv run generer`, processus neuf, relève
  tout le reste ;
- un Blender qui plante, bloqué ou interrompu, ne rend pas de réponse : la source seule.

`code` et `etat` vont ensemble : 0 donne `OK` ou `AVERTISSEMENT` (au moins un écart
AVERTISSEMENT), 1 `ÉCHEC`, 2 `erreur d'usage`, 130 `interrompu`. Une exception inattendue
sous verrou, `sys.exit()` dans `construire()` compris, donne `ÉCHEC`, code 1, avec sa trace dans
le `.log`.

## Lire les vues PNG

Les PNG se rendent avant l'export, même sur une pièce en ÉCHEC, et c'est voulu : ils servent à
voir pourquoi la génération a échoué. Les lire avant de corriger. Un rendu qui échoue lui-même
ne bloque rien : `generer` écrit « rendu impossible » sur stderr et poursuit.

- build123d : arêtes vues en trait noir, cachées en tirets gris. Blender : rendu ombré, seule
  la silhouette est tracée, un ressaut vu de face ne se lit qu'à l'ombrage (ouvrir les vues
  `iso_*` ou le `.blend` en cas de doute).
- Toujours les quatre vues principales, `iso_avant_droite`, `dessus`, `face`, `droite`. Les
  autres s'ouvrent quand un détail ne se lit pas bien sur les principales : `dessous`,
  `arriere`, `gauche`, ou une des trois autres isométriques, `iso_avant_gauche`,
  `iso_arriere_droite`, `iso_arriere_gauche`, prises d'en haut depuis chaque coin (avant = -Y,
  droite = +X, côtés de la pièce). Aller chercher la ou les vues qui tranchent, pas les dix
  d'office.
- Hors `iso_*`, chaque vue porte un cadre gradué en mm dans les coordonnées de la pièce : une
  position lue sur l'image se compare aux constantes de `piece.py` ou `scene.py`. Le titre
  donne les axes ; `dessous`, `arriere` et `gauche` sont des vues miroir, leur axe horizontal
  décroît vers la droite. Un axe trop court pour deux graduations porte ses deux extrémités,
  écrites `a .. b` dans le sens de l'image.

## Contrôles

ÉCHEC (pas d'export) : pas un `Part`, aucun solide, plusieurs solides, géométrie invalide,
volume nul, dépassement du volume de la buse principale. AVERTISSEMENT (export quand même) :
pièce non posée sur Z = 0. X et Y se comparent triés : la pièce peut tourner de 90° sur le
plateau.

Imprimabilité, les deux filières, jamais bloquante : une ligne `imprimabilité` donne la
surface en surplomb au-delà de 45° de la verticale (faces posées sur le plateau exclues, ponts
compris) et sa plage de Z, puis l'épaisseur de paroi mesurée par 2000 rayons tirés vers
l'intérieur de la surface (minimum, 5e centile, part sous 0,8 mm). AVERTISSEMENT quand plus de
1 % de la surface est sous 0,8 mm (deux largeurs de buse). Le minimum descend souvent à
0,15 mm sur un bord arrondi ou un filet : c'est la part sous 0,8 mm qui compte. Comparer la
ligne au `NOTES.md` : un surplomb mesuré avec « aucun support » écrit doit être un pont ou un
chanfrein voulu, sinon le dire. Paramètres en tête de `atelier/imprimabilite.py`.

Filière Blender, ÉCHEC en plus : pas un objet MESH, aucune face, plusieurs parties disjointes,
maillage non étanche (arêtes non manifold), normales incohérentes, volume nul ou négatif
(normales tournées vers l'intérieur), STL exporté différent du maillage contrôlé. Limites : une
pièce creuse (cavité fermée) compte comme deux parties ; les auto-intersections ne sont pas
détectées.
