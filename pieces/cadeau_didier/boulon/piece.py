"""Boulon M8 à collerette, décoratif, dressé sous la cloche de `cadeau_didier`.

Imprimé tête en bas : le dessus de la tête sur le plateau, la collerette élargie en cône à 45°
pour éviter le surplomb, le filetage vers le haut. Son bout se colle dans `cadeau_didier/pion`.
"""

from math import sqrt

from bd_warehouse.thread import IsoThread
from build123d import Align, Axis, Cone, Cylinder, Part, Pos, RegularPolygon, chamfer, extrude

DIAMETRE = 8.0
PAS = 1.25
LONGUEUR = 25.0  # sous la collerette
SURPLAT = 13.0
HAUTEUR_HEXAGONE = 5.5
HAUTEUR_CONE = 2.0  # 45° : du surplat à la collerette
DIAMETRE_COLLERETTE = 17.0
EPAISSEUR_COLLERETTE = 1.0
CHANFREIN_TETE = 0.6
CHANFREIN_BOUT = 1.0  # à 45°, plus profond que le filet : il le coupe comme sur une vraie vis

BAS = (Align.CENTER, Align.CENTER, Align.MIN)


def construire() -> Part:
    # Prolongé sous le cône : ses coins s'y fondent, sans replat visible
    hexagone = extrude(RegularPolygon(SURPLAT / sqrt(3), 6), HAUTEUR_HEXAGONE + HAUTEUR_CONE)
    hexagone = chamfer(hexagone.edges().group_by(Axis.Z)[0], CHANFREIN_TETE)
    z = HAUTEUR_HEXAGONE
    r_col = DIAMETRE_COLLERETTE / 2
    cone = Pos(0, 0, z) * Cone(r_col - HAUTEUR_CONE, r_col, HAUTEUR_CONE, align=BAS)
    z += HAUTEUR_CONE
    collerette = Pos(0, 0, z) * Cylinder(r_col, EPAISSEUR_COLLERETTE, align=BAS)
    z += EPAISSEUR_COLLERETTE

    filets = IsoThread(
        major_diameter=DIAMETRE,
        pitch=PAS,
        length=LONGUEUR,
        external=True,
        end_finishes=("square", "square"),
    )
    tige = Cylinder(filets.min_radius, LONGUEUR, align=BAS)
    # Filets et tige face contre face : sans tolérance, la fusion échoue
    vis = Part(children=[tige.fuse(*filets.solids(), tol=1e-3)])
    r = DIAMETRE / 2
    gabarit = Cylinder(r, LONGUEUR - CHANFREIN_BOUT, align=BAS) + Pos(
        0, 0, LONGUEUR - CHANFREIN_BOUT
    ) * Cone(r, r - CHANFREIN_BOUT, CHANFREIN_BOUT, align=BAS)
    vis &= gabarit
    return hexagone + cone + collerette + Pos(0, 0, z) * vis
