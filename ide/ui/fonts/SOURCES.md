# Polices copiées

Servies par `ui/styles.css` en `@font-face`, sans aucune origine distante.

## Inter

- Version : 4.1, archive `Inter-4.1.zip` de https://github.com/rsms/inter/releases/tag/v4.1
  (sha256 de l'archive : `9883fdd4a49d4fb66bd8177ba6625ef9a64aa45899767dde3d36aa425756b11e`).
- Licence : SIL Open Font License 1.1, `LICENSE-Inter.txt` (`LICENSE.txt` de l'archive).

| Fichier | Dans l'archive | sha256 |
| --- | --- | --- |
| `Inter-Regular.woff2` | `web/Inter-Regular.woff2` | `e06f6b1bc553aaea4e4668023ed0ab0a147129c3107f511bc7d03d361b0ae085` |
| `Inter-SemiBold.woff2` | `web/Inter-SemiBold.woff2` | `5cb7103e4e605989afebc03d989c79201e54b21b5183db33981f70db9178a301` |
| `LICENSE-Inter.txt` | `LICENSE.txt` | `262481e844521b326f5ecd053e59b98c8b2da78c8ee1bdbb6e8174305e54935a` |

## JetBrains Mono

- Version : 2.304, archive `JetBrainsMono-2.304.zip` de
  https://github.com/JetBrains/JetBrainsMono/releases/tag/v2.304
  (sha256 de l'archive : `6f6376c6ed2960ea8a963cd7387ec9d76e3f629125bc33d1fdcd7eb7012f7bbf`).
- Licence : SIL Open Font License 1.1, `LICENSE-JetBrainsMono.txt` (`OFL.txt` de l'archive).

| Fichier | Dans l'archive | sha256 |
| --- | --- | --- |
| `JetBrainsMono-Regular.woff2` | `fonts/webfonts/JetBrainsMono-Regular.woff2` | `a9cb1cd82332b23a47e3a1239d25d13c86d16c4220695e34b243effa999f45f2` |
| `LICENSE-JetBrainsMono.txt` | `OFL.txt` | `30f0c136e3c88e422d0791acd97238870f9054a9729bc34cf2ff0d4ed8cac4ad` |

## Jeu de caractères

Fichiers tels que publiés, jeu complet : les deux archives officielles ne proposent pas de
sous-ensemble latin.

Symboles d'état ✓ ! ✗ ↻ … △ ○ ■ ? ● : tous présents dans les deux fichiers Inter ;
JetBrains Mono les a tous sauf ↻ (relevé sur la table `cmap` avec fontTools).
