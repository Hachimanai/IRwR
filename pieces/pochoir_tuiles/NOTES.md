# Pochoir à tuiles

Pochoir de pâtisserie pour des tuiles rondes (tuiles aux amandes) : posé sur une toile de
cuisson, on remplit les trous de l'appareil à la spatule, on arase sur le dessus, on soulève
le pochoir, puis on enfourne. **Le pochoir ne va jamais au four.**

Référence montrée par l'utilisateur (2026-11-21) : short YouTube « Confection De Nos Tuiles
Aux Amandes » (https://youtube.com/shorts/thyTkdnDBWI). Seule la miniature a été vue : un
pochoir blanc à trous ronds en quinconce sur une toile, l'appareil étalé dedans. Aucune cote
n'en est tirée.

## Deux moitiés identiques

Le pochoir assemblé fait 250 × 375 mm : trop long pour le plateau (256 × 256). **Cette pièce
est une moitié ; l'imprimer deux fois.** Pour assembler, retourner l'une des deux (demi-tour
autour de son grand côté, le dessus passe dessous) et poser sa lèvre sur celle de l'autre :
les deux lèvres de 1 mm se superposent sur 6 mm, le dessus et le dessous restent affleurants.
Rien n'est collé : les moitiés se séparent pour le lavage.

Contrôlé sur la géométrie exacte (2026-12-10) : la moitié retournée ne recoupe pas l'autre,
et l'assemblage mesure 250 × 375 × 2 mm.

Après retournement, la rangée de trous contre le raccord fait face à la même rangée de
l'autre moitié, alignée trou pour trou (12 mm de matière entre elles) : le quinconce est
interrompu au milieu, c'est le prix de deux pièces identiques.

## Cotes

Pas d'interface avec une autre pièce : aucune cote mesurée. Choix de l'utilisateur
(2026-11-21) :

- pochoir assemblé de 250 × 375 mm, en deux plaques (d'abord demandé en 275 × 375, ramené à
  256 de large pour que deux moitiés suffisent, puis à 250 le 2026-12-10 : trop collé au
  bord du plateau ; même espacement des trous, rogné sur les côtés) ;
- trous de 60 mm (diamètre des tuiles) ;
- épaisseur de 2 mm (épaisseur des tuiles) ;
- quinconce, en acceptant un écart serré entre tuiles (environ 7 mm) ;
- geste : on remplit les trous, puis on soulève la plaque (pas d'emporte-pièce enfoncé dans
  une pâte, donc pas d'arête affûtée).

Motif dérivé dans `piece.py` : 3 rangées de 3 trous par moitié, 18 tuiles en tout. Entraxe de
72 mm dans une rangée, 56,75 mm entre rangées. Matière entre deux trous : 12 mm dans une
rangée, 7,2 mm en diagonale, 12 mm de part et d'autre du raccord.

## Hypothèses

- 250 mm de large : 3 mm de marge de chaque côté du plateau.
- Bord de 8 mm entre le bord extérieur (opposé au raccord) et les trous ; 5 mm seulement
  sur les côtés, conséquence de la largeur de 250 à espacement inchangé.
- Raccord : recouvrement de 6 mm, lèvres de 1 mm, 0,2 mm de jeu entre le bout d'une lèvre et
  l'épaulement de l'autre moitié, 3 mm de pleine épaisseur entre l'épaulement et les trous.
  Si l'assemblage force ou bâille, retoucher `JEU_RACCORD`.
- Trous à la cote nominale (60,0 mm), sans jeu : rien ne s'y ajuste. Un trou vertical sort
  un peu plus petit (environ 0,2 mm), sans effet sur des tuiles.
- Trous droits, sans chanfrein : dessous, la pâte fuserait sous le pochoir ; dessus, le bord
  des tuiles serait plus épais.
- Coins extérieurs arrondis à R6. Aucun chanfrein (retiré à la demande de l'utilisateur,
  2026-12-10 : il affaiblissait le bord d'une plaque de 2 mm) ; la patte d'éléphant est
  laissée à la compensation de Bambu Studio (« Elephant foot compensation »).
- **PLA** (choix de l'utilisateur, 2026-12-10, premier essai ; PETG conseillé). Le PLA est
  plus raide et se lisse mieux, mais se déforme vers 55 °C (eau de vaisselle chaude) et
  casse s'il est plié. Lavage à l'eau tiède, à la main. Si le pochoir se voile ou casse,
  passer au PETG (contact alimentaire, tient vers 75 °C).
- Une impression par dépôt de fil n'est jamais parfaitement lisse : les stries retiennent la
  pâte. Laver soigneusement, sécher, et remplacer le pochoir s'il se raye.
- Risque connu, accepté : avec 7,2 mm entre deux trous en diagonale, des tuiles qui
  s'étalent à la cuisson peuvent se toucher.

## Impression

PLA, à plat, **aucun support**, deux fois (une moitié par plateau). `generer` : 250 ×
190,3 × 2 mm, 43 cm³ par moitié, soit environ 53 g de PLA (106 g les deux). Aucun surplomb ;
paroi minimale de 1 mm : c'est la lèvre du raccord, voulue.

Projet Bambu Studio relu le 2026-12-10 à 17 h 11 (`pochoir.3mf`, non versionné) :

- profil de départ : 0.16mm High Quality @BBL X2D, plateau Textured PEI (seul disponible) ;
- filament : Bambu PLA Pure, extrudeur 1 (buse principale) ;
- processus modifié : **6 couches de fond** (avec les 6 de dessus, les 12 couches sont
  pleines), **4 parois**, **lissage du dessus seul** (« topmost », écartement 0,1 mm,
  débit 10 %, 30 mm/s), vitesse du dessus 100 mm/s, **aucune bordure** (la marge au bord
  du plateau n'est que de 3 mm) ;
- filament modifié, contre le gondolage : **plateau à 60 °C** (au lieu de 55),
  **ventilateur coupé sur les 3 premières couches** puis **40 %** (vitesse minimale ; le
  maximum, 100 %, ne joue que sous 100 s par couche, jamais atteint sur cette plaque) ;
- le reste par défaut : compensation de patte d'éléphant 0,15 mm, aucun support.

Porte et capot fermés pendant l'impression.

Épaisseur réelle : 0,2 + 11 × 0,16 = 1,96 mm. Les deux moitiés étant la même pièce, le
raccord reste affleurant.

Une moitié sur deux est retournée : sa face posée au plateau, grenée par le PEI texturé,
devient le dessus du pochoir. Le pochoir assemblé a donc un dessus lissé d'un côté du
raccord et grené de l'autre ; le grain retient un peu de pâte, brosser au lavage.

## Tirages

| Date | Matériau | Buse / couche | Remarques |
| --- | --- | --- | --- |
| 2026-12-10 | PLA Pure | 0,4 / 0,16 | un bord a rebiqué (plateau 55 °C, ventilateur 100 % ; processus probablement revenu au profil d'origine : pièce creuse, sans lissage). Réglages corrigés ci-dessus. |
| 2026-12-10 | PLA Pure | 0,4 / 0,16 | réglages ci-dessus ; pièce terminée, validée par l'utilisateur. |
