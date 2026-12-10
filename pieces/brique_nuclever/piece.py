"""Brique 2×4 type Lego à l'échelle 3, logo Nuclever en relief sur un grand flanc.

Elle s'imprime couchée, logo vers le haut : le dessous porte huit logements ronds, un par tenon.
Le logo est une pièce à part, `brique_nuclever_logo`, pour recevoir sa propre couleur dans Bambu
Studio : ses lettres, traits d'épaisseur constante à bouts ronds relevés sur
`photos/logo_nuclever.png`, s'ancrent dans le flanc et une barre cachée sous sa surface les relie
en un seul solide.
"""

from build123d import (
    Align,
    Axis,
    Box,
    BuildPart,
    BuildSketch,
    Circle,
    Cylinder,
    Edge,
    GeomType,
    Locations,
    Mode,
    Part,
    Plane,
    Pos,
    Rot,
    Vector,
    chamfer,
    extrude,
    trace,
)

from commun.jeux import jeu

MATERIAU = "PLA"
ECHELLE = 3  # par rapport à une brique Lego : pas de 8, hauteur de 9,6, tenon Ø 4,8 × 1,8
PAS = 8.0 * ECHELLE
TENONS_X = 4
TENONS_Y = 2
JEU_LATERAL = 0.1  # par côté, entre deux briques voisines
HAUTEUR = 9.6 * ECHELLE
DIAMETRE_TENON = 4.8 * ECHELLE
HAUTEUR_TENON = 1.8 * ECHELLE
JEU_TENON = jeu(MATERIAU, "glissant")  # au diamètre, entre un tenon et son logement
JEU_FOND = 0.6  # entre le bout du tenon et le fond de son logement
CHANFREIN_TENON = 0.6
CHANFREIN_ENTREE = 0.6
CHANFREIN_PLATEAU = 0.4  # patte d'éléphant

LARGEUR_LOGO = 76.0
RELIEF_LOGO = 0.8  # quatre couches de 0,2
ANCRAGE_LOGO = 0.4  # lettres dans le flanc, jusqu'à la barre : deux couches de 0,2
HAUTEUR_BARRE = 1.6
PROFONDEUR_BARRE = 0.6  # sous 0,4 de brique, invisible de l'extérieur

# Tracé du logo, en pixels de l'image agrandie 8 fois (Y vers le bas). Un trait est une suite
# de segments : deux points pour une droite, trois (début, milieu, fin) pour un arc.
EPAISSEUR_TRAIT_PX = 29
HAUT_X_PX = 207
BAS_PX = 319
MILIEU_X_PX = 262
GAUCHE_PX = 231
DROITE_PX = 1160
TIGE_R_PX = 1106  # la barre va de la tige du « n » à celle du « r »
HAUT_L_PX = 150
TRAITS_PX = [
    # « nu » : une seule ligne ondulée
    [
        [(231, BAS_PX), (231, 247)],
        [(231, 247), (271, HAUT_X_PX), (311, 247)],
        [(311, 247), (311, 278)],
        [(311, 278), (351, BAS_PX), (391, 278)],
        [(391, 278), (391, HAUT_X_PX)],
    ],
    # c
    [[(535, 221), (442, MILIEU_X_PX), (535, 305)]],
    # l
    [[(591, HAUT_L_PX), (591, BAS_PX)]],
    # e
    [
        [(650, MILIEU_X_PX), (743, MILIEU_X_PX)],
        [(743, MILIEU_X_PX), (697, HAUT_X_PX), (650, MILIEU_X_PX)],
        [(650, MILIEU_X_PX), (666, 303), (702, BAS_PX)],
        [(702, BAS_PX), (726, 316), (742, 306)],
    ],
    # v
    [[(800, HAUT_X_PX), (849, BAS_PX)], [(849, BAS_PX), (898, HAUT_X_PX)]],
    # e
    [
        [(960, MILIEU_X_PX), (1053, MILIEU_X_PX)],
        [(1053, MILIEU_X_PX), (1007, HAUT_X_PX), (960, MILIEU_X_PX)],
        [(960, MILIEU_X_PX), (976, 303), (1012, BAS_PX)],
        [(1012, BAS_PX), (1036, 316), (1052, 306)],
    ],
    # r
    [
        [(1106, BAS_PX), (1106, 212)],
        [(1106, 252), (1121, 219), (1160, 207)],
    ],
]

MM_PAR_PX = LARGEUR_LOGO / (DROITE_PX - GAUCHE_PX + EPAISSEUR_TRAIT_PX)
EPAISSEUR_TRAIT = EPAISSEUR_TRAIT_PX * MM_PAR_PX
LONGUEUR = TENONS_X * PAS - 2 * JEU_LATERAL
LARGEUR = TENONS_Y * PAS - 2 * JEU_LATERAL


def _mm(point: tuple[float, float]) -> Vector:
    """Passe du tracé en pixels au plan du flanc : logo centré sur le flanc, Y vers le haut."""
    x, y = point
    centre_x = (GAUCHE_PX + DROITE_PX) / 2
    centre_y = (HAUT_L_PX + BAS_PX) / 2
    return Vector((x - centre_x) * MM_PAR_PX, (centre_y - y) * MM_PAR_PX + HAUTEUR / 2)


def _coucher(forme: Part) -> Part:
    """Modélisée debout, tenons vers +Z : pose d'impression, flanc du logo vers le haut."""
    return Pos(0, 0, LARGEUR / 2) * Rot(X=-90) * forme


def _logo_debout() -> Part:
    flanc = Plane(origin=(0, -LARGEUR / 2, 0), x_dir=(1, 0, 0), z_dir=(0, -1, 0))
    with BuildPart() as resultat:
        with BuildSketch(flanc) as dessin:
            for trait in TRAITS_PX:
                for segment in trait:
                    points = [_mm(point) for point in segment]
                    arete = Edge.make_line(*points) if len(points) == 2 else Edge.make_three_point_arc(*points)
                    trace(arete, line_width=EPAISSEUR_TRAIT)
                    for point in (points[0], points[-1]):
                        with Locations(point):
                            Circle(EPAISSEUR_TRAIT / 2)
        extrude(dessin.sketch, amount=RELIEF_LOGO)
        extrude(dessin.sketch, amount=-ANCRAGE_LOGO)
        centre = _mm(((GAUCHE_PX + TIGE_R_PX) / 2, MILIEU_X_PX))
        with Locations((centre.X, -LARGEUR / 2 + ANCRAGE_LOGO + PROFONDEUR_BARRE / 2, centre.Y)):
            Box((TIGE_R_PX - GAUCHE_PX) * MM_PAR_PX, PROFONDEUR_BARRE, HAUTEUR_BARRE)
    return resultat.part


def logo() -> Part:
    return _coucher(_logo_debout())


def construire() -> Part:
    bas = (Align.CENTER, Align.CENTER, Align.MIN)
    centres = [
        ((i - (TENONS_X - 1) / 2) * PAS, (j - (TENONS_Y - 1) / 2) * PAS, 0)
        for i in range(TENONS_X)
        for j in range(TENONS_Y)
    ]
    with BuildPart() as brique:
        Box(LONGUEUR, LARGEUR, HAUTEUR, align=bas)
        chamfer(brique.faces().sort_by(Axis.Y)[-1].edges(), CHANFREIN_PLATEAU)
        with Locations(*centres):
            Cylinder(
                (DIAMETRE_TENON + JEU_TENON) / 2,
                HAUTEUR_TENON + JEU_FOND,
                align=bas,
                mode=Mode.SUBTRACT,
            )
        chamfer(brique.edges().group_by(Axis.Z)[0].filter_by(GeomType.CIRCLE), CHANFREIN_ENTREE)
        with Locations(*[(x, y, HAUTEUR) for x, y, _ in centres]):
            Cylinder(DIAMETRE_TENON / 2, HAUTEUR_TENON, align=bas)
        chamfer(brique.faces().group_by(Axis.Z)[-1].edges(), CHANFREIN_TENON)
    return _coucher(brique.part - _logo_debout())
