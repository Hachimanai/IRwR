# Principes de conception du code

Valent pour tout le code du dépôt (Python, Rust, JS) : `atelier/`, `commun/`, `tests/`, `ide/`.
Les conventions propres à chaque partie restent dans `docs/regles-outil.md` et `ide/CLAUDE.md`.

## L'ordre : KISS et YAGNI d'abord

Par défaut, on écrit la solution la plus simple qui marche. Un principe SOLID n'entre en jeu
que lorsque son symptôme apparaît vraiment, dans le code qu'on est en train d'écrire. Il ne
justifie jamais une abstraction « au cas où ».

- **KISS** : une fonction plutôt qu'une classe, un `if` plutôt qu'un registre, une donnée
  simple (dict, struct, enum) plutôt qu'une hiérarchie. Si un relecteur doit ouvrir trois
  fichiers pour suivre un appel, c'est trop compliqué.
- **YAGNI** : rien pour un besoin qui n'existe pas encore. Une abstraction (trait, `Protocol`,
  interface, paramètre de configuration) attend sa deuxième implémentation réelle ; un double
  de test compte comme une implémentation.

Dans ce dépôt, cela donne :

- les deux filières se départagent par un `if` dans `generer`, sans mécanisme d'extension :
  il n'y en a que deux ;
- l'IDE recopie en Rust les règles du contrat au lieu de partager une bibliothèque avec
  Python : les cas communs de `tests/fixtures/contrat/` gardent les deux en phase ;
- pas de Node ni de framework côté écran : des modules JS servis tels quels.

## SOLID, comme outils de pensée

Chaque principe se lit en deux temps : ce qu'il n'est pas, puis la phrase qui signale qu'il
est en jeu. Les exemples viennent du code existant.

**Responsabilité unique**
- N'est pas compter les changements, mais identifier qui a l'autorité de les demander.
- Phrase qui l'appelle : « Ce code me rend nerveux parce que trop de monde pourrait me
  demander de le changer. »
- Exemple : chaque module répond à une source de demandes. `imprimabilite.py` change quand
  les règles d'impression changent (buse, surplombs, parois), `rendu.py` quand la façon de lire
  les vues change, `controles.py` quand le contrat d'une pièce change (un seul solide, posé
  sur le plateau), et `commun/imprimante.py` quand l'imprimante change. `generer.py` les orchestre et ne change qu'avec l'usage de la commande.

**Ouvert / fermé**
- N'est pas « ne jamais modifier le code », mais protéger le code stable des changements
  fréquents.
- Phrase qui l'appelle : « Je devrais pouvoir étendre ce comportement sans rouvrir du code
  déjà validé. »
- Exemple : un contrôle nouveau rend un `Ecart` de plus depuis `controles.py`, et
  `_conclure` n'a pas à changer pour l'afficher ni pour bloquer l'export.

**Substitution de Liskov**
- N'est pas une question de syntaxe d'héritage, mais de compatibilité de comportement.
- Phrase qui l'appelle : « Si je dois connaître le type concret, la substitution est cassée. »
- Exemple : `controler` (build123d) et `controler_maillage` (Blender) rendent tous deux une
  liste d'`Ecart`, et `_conclure` les traite sans savoir de quelle filière ils viennent. De
  même, `resumer` lit les mesures des deux filières, prises avec les mêmes `PARAMETRES`.

**Ségrégation des interfaces**
- N'est pas multiplier les interfaces pour le principe, mais éviter d'imposer à un client ce
  dont il ne se sert pas.
- Phrase qui l'appelle : « Cette interface m'oblige à fournir des choses qui ne me servent
  pas. »
- Exemple : `_controler_boite(dimensions, z_min)` ne reçoit que deux valeurs, ni le `Part` ni
  le dict des mesures, et c'est pour cela que les deux filières peuvent l'appeler.

**Inversion des dépendances**
- N'est pas mettre des abstractions partout, mais protéger la logique métier des détails
  d'implémentation.
- Phrase qui l'appelle : « Ma logique centrale ne devrait pas savoir comment le monde
  extérieur fonctionne. »
- Exemples : `_conclure` décide d'exporter ou non, mais reçoit l'export sous la forme d'une
  fonction `exporter`. `main(argv, racine, sortie)` reçoit ses chemins en paramètres, ce qui
  permet aux tests de passer par un dépôt jetable.

## Par langage

- **Python** : des fonctions et des données simples. Si une abstraction devient nécessaire,
  un `Protocol` plutôt qu'une classe abstraite ; jamais d'`isinstance` pour choisir un
  comportement entre deux implémentations (c'est Liskov qui casse).
- **Rust** : un `enum` pour un ensemble fermé (états d'une pièce, filières), un `match`
  exhaustif pour le parcourir. Un trait n'apparaît qu'avec sa deuxième implémentation (le
  double de test compris). Les fonctions qui décident prennent des valeurs (`&str`, structs)
  plutôt que des chemins ou des handles, quand cela ne complique rien.
- **JS** : des modules ES et des fonctions, sans classe ni état global superflu. L'écran
  affiche ce que lui envoie le cœur Rust et ne recalcule pas les règles du contrat.

Le code de `ide/` n'existe pas encore : ces lignes Rust et JS sont des principes, pas une
architecture. Les décisions d'architecture de l'IDE sont dans `docs/ide.md`.

## Pour une pièce

Une pièce (`piece.py`, `scene.py`) est un script, pas une bibliothèque : seuls KISS et YAGNI
s'y appliquent. On garde des cotes en constantes, une construction lisible de haut en bas, et
aucune classe ni aucun paramètre pour une variante que personne n'a demandée. Ce qui sert à
plusieurs pièces va dans `commun/`, dès la deuxième pièce qui en a besoin.
