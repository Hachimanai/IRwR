"""Plaque haute du socle `cadeau_didier` : fond rouge, titre blanc en relief.

Imprimée à plat, texte vers le haut ; changement de filament à 2,0 mm. Cotes du logement et
construction dans `cadeau_didier`.
"""

from build123d import Part

from pieces.cadeau_didier.socle.piece import Z_BAS_LOGEMENT_HAUT, Z_HAUT_LOGEMENT_HAUT, plaque

POLICE = "NotoSans-BlackItalic.ttf"
TAILLE_LIGNE_1 = 8.0
TAILLE_LIGNE_2 = 11.0


def construire() -> Part:
    return plaque(
        Z_BAS_LOGEMENT_HAUT,
        Z_HAUT_LOGEMENT_HAUT,
        [("KIT DE SECOURS", POLICE, TAILLE_LIGNE_1), ("DUCATI", POLICE, TAILLE_LIGNE_2)],
    )
