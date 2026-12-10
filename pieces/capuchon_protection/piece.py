"""Capuchon arrière du cylindre d'une carabine Diana 36 : godet moleté chanfreiné, coiffé
d'un demi-dôme.

Le dôme et la jupe sont tronqués pour laisser passer le levier de sûreté : le dôme s'arrête
net sur un plan vertical un peu au-delà de l'axe, et la jupe s'ouvre en face, côté plat.

Reconstitué d'après une moitié cassée (l'autre est perdue), en la complétant par symétrie
par rapport au plan de cassure (plan XZ ici). Cotes mesurées au pied à coulisse sur la
moitié (voir NOTES.md).

Orientation d'impression : jupe ouverte sur le plateau, dôme en haut ; le dessus du godet
se fait en pont au-dessus de la jupe.
"""

from build123d import (
    Align,
    BuildPart,
    BuildSketch,
    Box,
    Cone,
    Cylinder,
    Locations,
    Mode,
    Part,
    Polygon,
    Pos,
    Solid,
    extrude,
    scale,
)
from math import cos, pi, sin, sqrt

from commun.jeux import jeu

MATERIAU = "PETG"

# Mesuré au pied à coulisse
DIAMETRE_EXTERIEUR = 35.0  # sommet du moletage
DIAMETRE_INTERIEUR_MESURE = 32.0
# Un alésage imprimé sort plus petit : on le rouvre du jeu « serré »
DIAMETRE_INTERIEUR = DIAMETRE_INTERIEUR_MESURE + jeu(MATERIAU, "serre")

# Mesuré au pied à coulisse sur la moitié (2026-10-18), numéros du schéma des cotes
HAUTEUR_TOTALE = 22.1  # 1 : bas de jupe -> sommet du dôme
HAUTEUR_GODET = 13.2  # 2 : bas de jupe -> dessus du plateau
EPAISSEUR_PLATEAU = 1.6  # 3
CHANFREIN = 0.8  # 4 : arête extérieure du haut du godet, à 45°
POSITION_TRONCATURE = 19.4 - DIAMETRE_EXTERIEUR / 2  # 5 : bord côté plat -> face du dôme
# Passage du levier de sûreté (dessins du 2026-10-18), centré sur la cassure, contre la
# face de troncature : d'abord un palier plat au niveau du plateau, puis un trou qui traverse
# dôme et plateau ; au-delà, l'arrière du dôme reste plein et ferme le passage.
LARGEUR_PASSAGE = 6.5  # 8
LONGUEUR_PALIER = 1.5  # 9 : depuis la face de troncature
LONGUEUR_TROU = 6.0  # 11 : après le palier
# 10 (9,0) : hauteur de la paroi du dôme au fond du trou, depuis le dessous du plateau ;
# conséquence des autres cotes, pas une constante
# Ouverture arrière, passage du levier : échancrure de la jupe côté plat, centrée sur la cassure
LARGEUR_OUVERTURE = 19.0  # 7
# 6 : mesurée 11,5, soit 0,1 sous le plateau ; on la monte jusqu'au plateau pour ne pas
# laisser une peau de 0,1 mm, qui ne s'imprime pas
HAUTEUR_OUVERTURE = HAUTEUR_GODET - EPAISSEUR_PLATEAU

# Moletage (hypothèse : l'original, plus fin, ne s'imprime pas en buse 0,4)
PAS_MOLETAGE = 1.2
PROFONDEUR_MOLETAGE = 0.4


def _profil_molete() -> list[tuple[float, float]]:
    rayon = DIAMETRE_EXTERIEUR / 2
    n = round(pi * DIAMETRE_EXTERIEUR / PAS_MOLETAGE)
    points = []
    for i in range(2 * n):
        r = rayon if i % 2 == 0 else rayon - PROFONDEUR_MOLETAGE
        a = pi * i / n
        points.append((r * cos(a), r * sin(a)))
    return points


def construire() -> Part:
    bas = (Align.CENTER, Align.CENTER, Align.MIN)
    rayon = DIAMETRE_EXTERIEUR / 2
    # Le dôme est centré sur l'axe, posé sur l'arête intérieure du chanfrein, puis tronqué
    # un peu au-delà du centre.
    rayon_dome = rayon - CHANFREIN
    # Le sommet du dôme restant est contre la face de troncature, au bord du passage
    hauteur_dome = (HAUTEUR_TOTALE - HAUTEUR_GODET) / sqrt(
        1 - (POSITION_TRONCATURE**2 + (LARGEUR_PASSAGE / 2) ** 2) / rayon_dome**2
    )

    with BuildPart() as godet:
        with BuildSketch():
            Polygon(*_profil_molete(), align=None)
        extrude(amount=HAUTEUR_GODET)
        with BuildPart(mode=Mode.INTERSECT):
            Cylinder(rayon + 1, HAUTEUR_GODET - CHANFREIN, align=bas)
            with Locations((0, 0, HAUTEUR_GODET - CHANFREIN)):
                Cone(rayon, rayon_dome, CHANFREIN, align=bas)
        Cylinder(
            DIAMETRE_INTERIEUR / 2,
            HAUTEUR_GODET - EPAISSEUR_PLATEAU,
            align=bas,
            mode=Mode.SUBTRACT,
        )
        with Locations((-rayon, 0, 0)):
            Box(
                2 * (rayon - DIAMETRE_INTERIEUR / 2) + 2,
                LARGEUR_OUVERTURE,
                HAUTEUR_OUVERTURE,
                align=bas,
                mode=Mode.SUBTRACT,
            )

    sommet = Pos(0, 0, HAUTEUR_GODET)
    ellipsoide = sommet * scale(
        Solid.make_sphere(1.0), by=(rayon_dome, rayon_dome, hauteur_dome)
    )
    cote_dome = sommet * Pos(POSITION_TRONCATURE, 0, 0) * Box(
        rayon_dome, 2 * rayon_dome, hauteur_dome, align=(Align.MIN, Align.CENTER, Align.MIN)
    )

    debut = Pos(POSITION_TRONCATURE, 0, 0)
    gauche = (Align.MIN, Align.CENTER, Align.MIN)
    palier = debut * Pos(0, 0, HAUTEUR_GODET) * Box(
        LONGUEUR_PALIER, LARGEUR_PASSAGE, hauteur_dome, align=gauche
    )
    trou = debut * Pos(LONGUEUR_PALIER, 0, 0) * Box(
        LONGUEUR_TROU, LARGEUR_PASSAGE, HAUTEUR_GODET + hauteur_dome, align=gauche
    )

    return godet.part + (ellipsoide & cote_dome) - palier - trou
