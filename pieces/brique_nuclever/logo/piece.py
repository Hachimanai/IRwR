"""Logo Nuclever de `brique_nuclever`, pièce à part pour recevoir sa propre couleur.

Il garde les coordonnées de la brique et ne s'imprime pas seul : il ne pose donc pas sur Z = 0,
et `generer` en avertit, c'est voulu. Toutes ses cotes viennent de `brique_nuclever`.
"""

from build123d import Part

from pieces.brique_nuclever.brique.piece import logo


def construire() -> Part:
    return logo()
