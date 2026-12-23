"""Socle du « Kit de secours Ducati » : un collier reçoit la cloche en verre posée à l'envers.

Il s'imprime debout, bandeau noir en bas et dessus rouge, par un changement de filament à
`HAUTEUR_BANDEAU`. La face avant porte deux logements pour les plaques de texte
(`cadeau_didier/plaque_haut` et `cadeau_didier/plaque_bas`), qui s'impriment à plat et se collent.
`plaque()` les construit toutes les deux.
"""

from math import cos, radians, sin, tan
from pathlib import Path

from build123d import (
    Align,
    Axis,
    Box,
    Cylinder,
    Part,
    Plane,
    Polygon,
    Pos,
    Rot,
    Text,
    chamfer,
    extrude,
    fillet,
)

from commun.jeux import jeu

MATERIAU = "PLA"

# Cloche en verre, mesurée au pied à coulisse (une mesure par cote)
CLOCHE_D_EXT = 46.0
CLOCHE_D_INT = 44.7
JEU_CLOCHE = 0.6  # au diamètre, large : le verre n'est jamais rond

LARGEUR = 100.0  # X
PROFONDEUR = 80.0  # Y
HAUTEUR = 52.0
HAUTEUR_BANDEAU = 26.0  # changement noir → rouge, dans Bambu Studio, et pli de la face avant
RAYON_ANGLES_ARRIERE = 10.0  # angles verticaux arrière
RAYON_DESSUS = 6.0  # arêtes du dessus et angles avant : même rayon devant et derrière, collier centré
CHANFREIN_PLATEAU = 0.6  # patte d'éléphant
INCLINAISON_HAUT = 14.0  # degrés : la face avant recule au-dessus du bandeau, en pupitre

PAROI_COLLIER = 5.0
HAUTEUR_COLLIER = 8.0
CHANFREIN_COLLIER = 1.0

# Logements des plaques, dans la face avant
LARGEUR_LOGEMENT = 75.0
PROFONDEUR_LOGEMENT = 2.0  # = épaisseur de plaque : elle affleure
RAYON_LOGEMENT = 2.0
# Hauteurs ajustées aux blocs de texte des plaques (15,6 et 12,3 mm) + MARGE_TEXTE + JEU_PLAQUE
HAUTEUR_LOGEMENT_HAUT = 18.0
HAUTEUR_LOGEMENT_BAS = 15.0
# Logements centrés dans leur bande ; le haut mesuré le long de la face inclinée, depuis le pli
RECUL_HAUT = (HAUTEUR - HAUTEUR_BANDEAU) * tan(radians(INCLINAISON_HAUT))  # du sommet de la face
TANGENTE_DESSUS = RAYON_DESSUS * tan(radians(45 - INCLINAISON_HAUT / 2))  # emprise de l'arrondi avant
LONGUEUR_PENTE = (HAUTEUR - HAUTEUR_BANDEAU) / cos(radians(INCLINAISON_HAUT))
MILIEU_HAUT = HAUTEUR_BANDEAU + (LONGUEUR_PENTE - TANGENTE_DESSUS) / 2
MILIEU_BAS = (CHANFREIN_PLATEAU + HAUTEUR_BANDEAU) / 2
Z_BAS_LOGEMENT_HAUT = MILIEU_HAUT - HAUTEUR_LOGEMENT_HAUT / 2
Z_HAUT_LOGEMENT_HAUT = MILIEU_HAUT + HAUTEUR_LOGEMENT_HAUT / 2
Z_BAS_LOGEMENT_BAS = MILIEU_BAS - HAUTEUR_LOGEMENT_BAS / 2
Z_HAUT_LOGEMENT_BAS = MILIEU_BAS + HAUTEUR_LOGEMENT_BAS / 2

# Plaques
JEU_PLAQUE = jeu(MATERIAU, "libre")  # sur la largeur et la hauteur du logement
RELIEF_TEXTE = 0.8  # quatre couches de 0,2, changement de filament à l'épaisseur de plaque
MARGE_TEXTE = 1.0  # entre le texte et le bord de la plaque
INTERLIGNE = 1.6  # entre deux lignes de texte
CHANFREIN_PLAQUE = 0.4

POLICES = Path(__file__).parents[1] / "polices"

BAS = (Align.CENTER, Align.CENTER, Align.MIN)


def construire() -> Part:
    # Profil de côté (Y, Z) extrudé sur la largeur : face avant droite, puis inclinée au-dessus du pli
    recul = RECUL_HAUT
    y0 = -PROFONDEUR / 2
    profil = Polygon(
        (y0, 0), (-y0, 0), (-y0, HAUTEUR), (y0 + recul, HAUTEUR), (y0, HAUTEUR_BANDEAU), align=None
    )
    corps = extrude(Plane.YZ.offset(-LARGEUR / 2) * profil, LARGEUR)
    angles = corps.edges().filter_by(Axis.Z)
    corps = fillet(angles.filter_by(lambda e: e.center().Y > 0), RAYON_ANGLES_ARRIERE)
    avant = corps.edges().filter_by(lambda e: abs(e.center().X) > LARGEUR / 2 - 1e-3 and e.center().Y < y0 + recul)
    # Angles avant et dessus en une passe : les trois arrondis se raccordent sans bourrelet au coin
    corps = fillet(avant + corps.edges().group_by(Axis.Z)[-1], RAYON_DESSUS)
    corps = chamfer(corps.edges().group_by(Axis.Z)[0], CHANFREIN_PLATEAU)

    r_int = (CLOCHE_D_EXT + JEU_CLOCHE) / 2
    # Collier centré sur le plat du dessus, entre les arrondis avant et arrière
    plat_avant, plat_arriere = y0 + recul + TANGENTE_DESSUS, -y0 - RAYON_DESSUS
    marge = (plat_arriere - plat_avant) / 2 - r_int - PAROI_COLLIER
    assert marge > 0, f"collier plus large que le plat du dessus ({marge:.2f})"
    centre = Pos(0, (plat_avant + plat_arriere) / 2, HAUTEUR)
    collier = centre * Cylinder(r_int + PAROI_COLLIER, HAUTEUR_COLLIER, align=BAS)
    collier = chamfer(collier.edges().group_by(Axis.Z)[-1], CHANFREIN_COLLIER)
    collier -= centre * Cylinder(r_int, HAUTEUR_COLLIER, align=BAS)
    piece = corps + collier

    def logement(z_bas: float, z_haut: float) -> Part:
        boite = Box(LARGEUR_LOGEMENT, 2 * PROFONDEUR_LOGEMENT, z_haut - z_bas)
        return fillet(boite.edges().filter_by(Axis.Y), RAYON_LOGEMENT)

    piece -= Pos(0, y0, (Z_BAS_LOGEMENT_BAS + Z_HAUT_LOGEMENT_BAS) / 2) * logement(
        Z_BAS_LOGEMENT_BAS, Z_HAUT_LOGEMENT_BAS
    )
    # Logement haut posé sur la face inclinée, à sa distance du pli
    a = radians(INCLINAISON_HAUT)
    s = (Z_BAS_LOGEMENT_HAUT + Z_HAUT_LOGEMENT_HAUT) / 2 - HAUTEUR_BANDEAU
    piece -= (
        Pos(0, y0 + s * sin(a), HAUTEUR_BANDEAU + s * cos(a))
        * Rot(X=-INCLINAISON_HAUT)
        * logement(Z_BAS_LOGEMENT_HAUT, Z_HAUT_LOGEMENT_HAUT)
    )
    return piece


def plaque(z_bas: float, z_haut: float, lignes: list[tuple[str, str, float]]) -> Part:
    """Plaque du logement [z_bas, z_haut], posée à plat, texte en relief vers le haut.

    `lignes` : (texte, fichier de police dans `polices/`, taille en mm), de haut en bas.
    """
    largeur = LARGEUR_LOGEMENT - JEU_PLAQUE
    hauteur = z_haut - z_bas - JEU_PLAQUE
    fond = Box(largeur, hauteur, PROFONDEUR_LOGEMENT, align=BAS)
    fond = fillet(fond.edges().filter_by(Axis.Z), RAYON_LOGEMENT - JEU_PLAQUE / 2)
    fond = chamfer(fond.edges().group_by(Axis.Z)[0], CHANFREIN_PLAQUE)

    # Lignes empilées par leur boîte englobante, puis le bloc centré sur la plaque
    textes = [Text(t, taille, font_path=str(POLICES / police)) for t, police, taille in lignes]
    hauteurs = [t.bounding_box().size.Y for t in textes]
    y = (sum(hauteurs) + INTERLIGNE * (len(textes) - 1)) / 2
    bloc = []
    for texte, h in zip(textes, hauteurs):
        boite = texte.bounding_box()
        bloc.append(Pos(-boite.center().X, y - h / 2 - boite.center().Y) * texte)
        y -= h + INTERLIGNE
    relief = Pos(0, 0, PROFONDEUR_LOGEMENT) * extrude(sum(bloc[1:], bloc[0]), RELIEF_TEXTE)

    taille = relief.bounding_box().size
    assert taille.X <= largeur - 2 * MARGE_TEXTE, f"texte trop large : {taille.X:.1f} mm"
    assert taille.Y <= hauteur - 2 * MARGE_TEXTE, f"texte trop haut : {taille.Y:.1f} mm"
    return fond + relief

