"""Corps de bonde d'évier : cuvette évasée à rebord plat ; sous la cuvette, quatre plaques
radiales portent un moyeu taraudé, percé au bout. Vues de l'intérieur de la cuvette, les
plaques font les rayons.

Reproduit d'après une pièce cassée, cotes au pied à coulisse (voir NOTES.md). La géométrie
s'écrit à l'endroit (moyeu en bas, rebord en haut) puis se retourne : à l'impression, le
dessus du rebord est posé sur le plateau.
"""

from bd_warehouse.thread import IsoThread
from build123d import (
    Align,
    Axis,
    Box,
    BuildPart,
    BuildSketch,
    Cylinder,
    Part,
    Plane,
    Polygon,
    Pos,
    Rot,
    extrude,
    fillet,
    revolve,
)

from commun.jeux import jeu

MATERIAU = "PETG"  # eau chaude et détergents

# Mesuré au pied à coulisse (plan de mesure du 2026-10-21, numéros du plan)
DIAMETRE_REBORD = 62.0  # 1
DIAMETRE_INTERIEUR_HAUT = 42.0  # 2 : intérieur de la cuvette, au ras du rebord
HAUTEUR_TOTALE = 32.6  # 3 : dessus du rebord -> bout du moyeu
PROFONDEUR_CUVETTE = 14.0  # 4 : dessus du rebord -> fond des fenêtres
PROFONDEUR_MOYEU = 19.0  # 5 et 6 : dessus du rebord -> haut du moyeu et des plaques
DIAMETRE_BAS_CUVETTE = 35.0  # 7 : extérieur, au bas de la cuvette
EPAISSEUR_PAROI = 2.0  # 8
EPAISSEUR_REBORD = 2.0  # 9
DIAMETRE_MOYEU = 17.0  # 10
DIAMETRE_TROU = 4.8  # 11 : passage de la vis qui serre le siphon
PROFONDEUR_TARAUDAGE = 10.5  # 13 : haut du moyeu -> fond
LARGEUR_PLAQUE = 9.0  # 15 : radiale, du moyeu au bord extérieur
DEPASSEMENT_MOYEU = 1.3  # 16 : bout du moyeu au-delà du bout des plaques
CHANFREIN_PLAQUE_R = 3.7  # 17 : coin extérieur du bout des plaques
CHANFREIN_PLAQUE_Z = 4.0  # 18
EPAISSEUR_PLAQUE = 3.4  # 19
RAYON_FENETRE = 3.0  # 20 : congés en U au fond des fenêtres (estimé)
NOMBRE_PLAQUES = 4  # 21
# Vis de la bonde (bouchon), sans tête : elle se visse dans le moyeu, le bouchon posé sur
# le haut du moyeu
DIAMETRE_VIS = 13.0  # V1
PAS_VIS = 10 / 6  # V3 : 6 filets sur 10 mm, à confirmer

# Hypothèses (voir NOTES.md)
JEU_FILETAGE = jeu(MATERIAU, "libre")  # au diamètre, entre le filet imprimé et la vis
# Entre le haut du moyeu et la cuvette, la plaque n'est plus qu'un montant contre le bord
# extérieur (photo retournee.jpg)
LARGEUR_MONTANT = 4.0
RAYON_SOUS_REBORD = 4.0  # évasement entre la cuvette et le rebord
CHANFREIN_REBORD = 0.6  # arête du dessus du rebord, posée sur le plateau

# Repères en Z, pièce à l'endroit, bout du moyeu sur Z = 0
Z_REBORD = HAUTEUR_TOTALE
Z_FOND = HAUTEUR_TOTALE - PROFONDEUR_CUVETTE  # fond des fenêtres, bas de la cuvette
Z_HAUT_MOYEU = HAUTEUR_TOTALE - PROFONDEUR_MOYEU
Z_FOND_MOYEU = Z_HAUT_MOYEU - PROFONDEUR_TARAUDAGE
Z_BOUT_PLAQUES = DEPASSEMENT_MOYEU


def _revolution(points: list[tuple[float, float]]) -> Part:
    with BuildPart() as p:
        with BuildSketch(Plane.XZ):
            Polygon(*points, align=None)
        revolve(axis=Axis.Z)
    return p.part


def _cuvette() -> Part:
    """Cuvette et rebord par révolution : paroi d'épaisseur constante en horizontale, tronc
    de cône entre le rebord et le fond, évasée sous le rebord."""
    r_int_haut = DIAMETRE_INTERIEUR_HAUT / 2
    r_ext_bas = DIAMETRE_BAS_CUVETTE / 2
    r_int_bas = r_ext_bas - EPAISSEUR_PAROI
    pente = (r_int_haut - r_int_bas) / PROFONDEUR_CUVETTE  # dr / dz
    z_sous_rebord = Z_REBORD - EPAISSEUR_REBORD
    r_ext_sous_rebord = r_ext_bas + pente * (z_sous_rebord - Z_FOND)
    r_rebord = DIAMETRE_REBORD / 2
    c = CHANFREIN_REBORD
    cuvette = _revolution(
        [
            (r_int_bas, Z_FOND),
            (r_ext_bas, Z_FOND),
            (r_ext_sous_rebord, z_sous_rebord),
            (r_rebord, z_sous_rebord),
            (r_rebord, Z_REBORD - c),
            (r_rebord - c, Z_REBORD),
            (r_int_haut + c, Z_REBORD),
            (r_int_haut, Z_REBORD - c),
        ]
    )
    # Le coin rentrant sous le rebord : le plus petit cercle à cette hauteur
    sous_rebord = (
        cuvette.edges().filter_by_position(Axis.Z, z_sous_rebord, z_sous_rebord).sort_by(Axis.X)
    )
    coin = min(sous_rebord, key=lambda e: e.radius)
    return fillet(coin, RAYON_SOUS_REBORD)


def _plaque() -> Part:
    """Une plaque dans le plan XZ, en L : pleine de l'axe au bord extérieur le long du
    moyeu, coin extérieur du bout chanfreiné, puis un montant contre le bord extérieur
    jusqu'à la cuvette."""
    r_ext = DIAMETRE_MOYEU / 2 + LARGEUR_PLAQUE  # 17,5 : à fleur du bas de la cuvette
    r_montant = r_ext - LARGEUR_MONTANT
    profil = [
        (0, Z_BOUT_PLAQUES),
        (r_ext - CHANFREIN_PLAQUE_R, Z_BOUT_PLAQUES),
        (r_ext, Z_BOUT_PLAQUES + CHANFREIN_PLAQUE_Z),
        (r_ext, Z_FOND),
        (r_montant, Z_FOND),
        (r_montant, Z_HAUT_MOYEU),
        (0, Z_HAUT_MOYEU),
    ]
    with BuildPart() as p:
        with BuildSketch(Plane.XZ):
            Polygon(*profil, align=None)
        extrude(amount=EPAISSEUR_PLAQUE / 2, both=True)
    return p.part


def _conges_plaque() -> Part:
    """Les deux congés d'une plaque du plan XZ avec le dessous de la cuvette, sur la
    largeur de la paroi : un carré de côté RAYON_FENETRE moins un cylindre radial."""
    r_debut = DIAMETRE_BAS_CUVETTE / 2 - EPAISSEUR_PAROI
    r_fin = DIAMETRE_MOYEU / 2 + LARGEUR_PLAQUE
    r = RAYON_FENETRE
    longueur = r_fin - r_debut
    conges = Part()
    for cote in (1, -1):
        y = cote * (EPAISSEUR_PLAQUE / 2 + r / 2)
        coin = Pos(r_debut + longueur / 2, y, Z_FOND - r / 2) * Box(longueur, r, r)
        axe = Pos(r_debut + longueur / 2, cote * (EPAISSEUR_PLAQUE / 2 + r), Z_FOND - r)
        conges += coin - axe * Rot(0, 90, 0) * Cylinder(r, longueur + 1)
    return conges


def construire() -> Part:
    bas = (Align.CENTER, Align.CENTER, Align.MIN)
    piece = _cuvette() + Cylinder(DIAMETRE_MOYEU / 2, Z_HAUT_MOYEU, align=bas)
    for i in range(NOMBRE_PLAQUES):
        piece += Rot(0, 0, 45 + 360 * i / NOMBRE_PLAQUES) * _plaque()
    # Congés en U au fond des fenêtres, rapportés : le fillet d'OCC échoue sur ces arêtes
    for i in range(NOMBRE_PLAQUES):
        piece += Rot(0, 0, 45 + 360 * i / NOMBRE_PLAQUES) * _conges_plaque()

    # Taraudage : alésage au diamètre de fond de filet, filets rapportés à l'intérieur
    d_majeur = DIAMETRE_VIS + JEU_FILETAGE
    piece -= Pos(0, 0, Z_FOND_MOYEU) * Cylinder(
        d_majeur / 2, PROFONDEUR_TARAUDAGE + 1, align=bas
    )
    piece -= Cylinder(DIAMETRE_TROU / 2, Z_HAUT_MOYEU, align=bas)
    filets = IsoThread(
        major_diameter=d_majeur,
        pitch=PAS_VIS,
        length=PROFONDEUR_TARAUDAGE,
        external=False,
        end_finishes=("square", "chamfer"),
    )
    # Les filets touchent l'alésage face contre face : sans tolérance, la fusion échoue
    # (seuls les filets restent)
    filets = Pos(0, 0, Z_FOND_MOYEU) * filets
    piece = Part(children=[piece.fuse(*filets.solids(), tol=1e-3)])

    # Retournée : le dessus du rebord sur le plateau
    return Pos(0, 0, HAUTEUR_TOTALE) * Rot(180, 0, 0) * piece
