# Cadeau Didier — « Kit de secours Ducati »

Socle de présentation : une cloche en verre posée sur un collier, un boulon M8 rouge dressé
sur un pion noir dessous, et en façade « KIT DE SECOURS DUCATI / À consommer en cas de panne de
Yamaha » en blanc. Filière build123d. Inspiré de `photos/inspiration.jpg`, une image générée par
IA : proportions seulement, aucune cote.

Mesuré par `generer` : 100 × 80 × 60 mm (collier compris), 401 cm³ en plein. Avec la cloche,
l'ensemble fait environ 140 mm de haut.

## Pièces et couleurs

| Pièce | Couleur | Pose d'impression | Changement de filament |
| --- | --- | --- | --- |
| `cadeau_didier/socle` | noir puis rouge | debout | à Z = 26,0 mm (`HAUTEUR_BANDEAU`) |
| `cadeau_didier/plaque_haut` | rouge, texte blanc | à plat, texte en haut | à Z = 2,0 mm |
| `cadeau_didier/plaque_bas` | noir, texte blanc | à plat, texte en haut | à Z = 2,0 mm |
| `cadeau_didier/pion` | noir | à plat | aucun |
| `cadeau_didier/boulon` | rouge | tête en bas | aucun |

Changement de filament : dans Bambu Studio, glissière des couches, clic droit sur la couche → «
Changer de filament » (une seule buse, l'AMS fait le reste).

## Assemblage

1. Coller les plaques dans les logements de la face avant (colle cyano ou néoprène), haut du
   texte vers le haut. Elles affleurent, le texte dépasse de 0,8 mm.
2. Encoller le dessous du pion, le poser au centre du collier et le coiffer de la cloche : elle
   le centre. Laisser prendre cloche en place, sans colle sur le bord du pion.
3. Coller le boulon dans le trou du pion (8 mm de profondeur).

## Cotes

| Cote | Valeur | Origine |
| --- | --- | --- |
| Cloche, Ø extérieur au bord | 46,0 | mesure de l'utilisateur, pied à coulisse |
| Cloche, Ø intérieur au bord | 44,7 | idem (verre de 0,65 mm) |
| Cloche, hauteur | 80,5 | idem |

## Hypothèses

- PLA. Bord de la cloche plat (non confirmé : un rebord ou un évasement changerait le collier).
- Jeu cloche : 0,6 mm au diamètre (`JEU_CLOCHE`), au collier comme au pion : une seule mesure,
  et le verre n'est jamais rond. Collier Ø int 46,6. Pion : 0,6 mm de plus (`JEU_PION`), le
  verre est ovale, Ø 43,5.
- Texte de l'image, repris tel quel. Polices Noto Sans Black Italic (titre) et Bold (phrase),
  licence OFL, copiées dans `polices/` pour que la pièce ne dépende pas des polices du poste.
- Boulon dessiné, pas tiré de `bd_warehouse` : M8 × 1,25 × 25, surplat 13, collerette Ø 17. Le
  `HexHeadWithFlangeScrew` sortait en 20 solides, et sa collerette surplombait la tête une fois
  imprimé tête en bas ; ici elle s'évase en cône à 45°. Pas d'empreinte six-pans dans la tête,
  contrairement à l'image.
- Socle plein (le remplissage du trancheur suffit). Toutes les arêtes du dessus en R 6, devant
  comme derrière, et angles verticaux R 6 à l'avant, R 10 à l'arrière.
- Face avant inclinée de 14° vers l'arrière au-dessus du pli (`INCLINAISON_HAUT`), en pupitre :
  la plaque haute y est collée de biais, la plaque basse reste verticale. Le pli est à la limite
  de couleur, remontée à 26 mm pour raccourcir la pente. Le sommet recule de 6,5 mm.
  Pas de surplomb : la face recule en montant.
- Collier centré sur le plat du dessus, pas sur le socle : 2,6 mm en arrière du centre, 3,1 mm de
  plat devant et derrière lui (2026-12-17, choix de l'utilisateur). Un `assert` refuse un angle
  ou un rayon qui le ferait déborder du plat.
- Plaques de 75 mm de large (socle de 100), à la demande de l'utilisateur (2026-12-17).
- Plaques ajustées au texte, en gardant les tailles de police (2026-12-17, à la demande de
  l'utilisateur) : 1 mm de marge autour du texte (`MARGE_TEXTE`). Logements de 18 et 15 mm de
  haut, centrés dans leur bande ; plaques de 17,7 et 14,7 mm.
- Jeu plaque/logement : `libre` (0,30 mm sur la largeur et la hauteur).

## Imprimabilité

- Socle : surplombs aux plafonds des logements (2 mm de profondeur), ils tiennent sans support.
- Boulon : `generer` signale des parois minces (min 0,17 mm) : ce sont les crêtes du filet M8,
  voulues ; buse 0,4 suffisante (filetage à partir de M5).
- Plaque basse : 6 % de la surface sous 0,8 mm (texte de 5,5 mm) ; buse 0,4 en mode Arachne.
  Si les lettres sortent pâteuses, passer cette plaque en buse 0,2.

**Supports : aucun**, sur toutes les pièces.

## Tirages

| Date | Pièce | Buse | Matériau | Résultat |
| --- | --- | --- | --- | --- |
