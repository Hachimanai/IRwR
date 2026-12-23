"""Plaque basse du socle `cadeau_didier` : fond noir, phrase blanche en relief.

Imprimée à plat, texte vers le haut ; changement de filament à 2,0 mm. Cotes du logement et
construction dans `cadeau_didier`.
"""

from build123d import Part

from pieces.cadeau_didier.socle.piece import Z_BAS_LOGEMENT_BAS, Z_HAUT_LOGEMENT_BAS, plaque

POLICE = "NotoSans-Bold.ttf"
TAILLE = 5.5


def construire() -> Part:
    return plaque(
        Z_BAS_LOGEMENT_BAS,
        Z_HAUT_LOGEMENT_BAS,
        [("À consommer en cas", POLICE, TAILLE), ("de panne de Yamaha", POLICE, TAILLE)],
    )
