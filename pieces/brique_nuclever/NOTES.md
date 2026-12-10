# Brique Nuclever

Brique 2×4 type Lego à l'échelle 3, logo Nuclever en relief sur un grand flanc, dans une autre
couleur. Filière build123d (`piece.py`). Elle s'imprime couchée, logo vers le haut, à la demande
de l'utilisateur (2026-10-30). Mesuré par `generer` : 95,8 × 34,2 × 48,6 mm, 131 cm³
en plein, surplombs 9,4 cm² (Z 4,7 à 43,2 : tenons et logements). Six briques occupent environ
192 × 103 mm sur le plateau.

## S'assemble avec

- **`brique_nuclever_logo`** : le logo, à part pour sa couleur, aux mêmes coordonnées.
- **Les autres briques de la série** : chacun des 8 tenons ronds entre dans un logement rond du
  dessous, en face. Pas compatible avec de vrais Lego (échelle 3, pas de tubes).

## Cotes

Aucune cote mesurée : la forme vient des proportions Lego (pas 8, hauteur 9,6, tenon Ø 4,8 × 1,8)
multipliées par 3, l'échelle choisie par l'utilisateur pour tenir 6 briques par plateau.

Logo redessiné en traits à bouts ronds sur `photos/logo_nuclever.png` (164 × 57 px, sans
échelle) : proportions fidèles à l'œil, ce n'est pas le tracé officiel. Largeur 76 mm, trait
2,2 mm, relief 0,8 mm.

## Hypothèses

- 8 tenons gardés, pas 6 : le pas reste carré, les briques se décalent et se croisent.
- PLA. Jeu tenon/logement : `glissant` de `commun/jeux.py` (0,20 mm au diamètre), le tenon
  portant sur tout son tour ; valeur de départ non validée sur cette X2D, et tenons et logements
  sont à l'horizontale, moins précis qu'à la verticale. **Imprimer deux briques avant le plateau
  de six** et ajuster `JEU_TENON`.
- Lettres ancrées de 0,4 mm dans le flanc ; une barre de 1,6 × 0,6 mm, sous 0,4 mm de brique, les
  relie en un seul solide (contrat de `generer`). `generer` signale ces 0,4 et 0,6 mm comme parois
  minces : c'est une épaisseur de couches, voulue, portée par la brique.
- Relief de 0,8 mm : posées côte à côte par ce flanc, deux briques gardent cet écart.

## Impression

1. Charger `brique_nuclever.step` et `brique_nuclever_logo.step` ensemble dans Bambu Studio, comme
   un seul objet à plusieurs parties, pour que le logo reste en place. Garder la pose du fichier.
2. Attribuer un filament à chaque partie, puis dupliquer l'objet en 6. Buse 0,4, couches de 0,2.

Les deux couleurs ne partagent que les 1,0 mm d'ancrage et de barre (Z 46,8 à 47,8), soit environ
5 couches à 2 changements par couche ; le relief au-dessus reste d'une seule couleur.

**Supports : à activer, dans la matière de la pièce.** Tenons et logements sont des cylindres
ronds couchés : le dessous des 8 tenons doit être soutenu depuis le plateau (les marques tombent
sur la moitié basse), et le plafond des logements (Ø 14,6) aussi, sauf si un essai montre qu'il
tient en pont. Poncer les marques si l'emboîtement accroche.

## Tirages

| Date | Buse | Matériau | Résultat |
| --- | --- | --- | --- |
