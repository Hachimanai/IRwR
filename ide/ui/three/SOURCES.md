# three.js copié

- Version : r187 (`REVISION = '187'`), tag `r187` de https://github.com/mrdoob/three.js
- Licence : MIT, `LICENSE` (copie du `LICENSE` du dépôt au même tag).
- Pour : la vue 3D du STL (lot de la vue 3D), sans Node ni outil de construction.

| Fichier | Source au tag `r187` | sha256 de l'original | sha256 de la copie |
| --- | --- | --- | --- |
| `three.module.js` | `build/three.module.js` | `104f56145899722094556490d787aae0617cc2fc3382f31df02d724ea1aee341` | identique |
| `three.core.js` | `build/three.core.js` | `613e370f76638fdef83926642bf256dc9615684922de1ce1f63a8583e5d78578` | identique |
| `STLLoader.js` | `examples/jsm/loaders/STLLoader.js` | `a07441b8cd812faf8049741fe5e95373b19547e4038694753dfec26fe230a7eb` | `5dc2e3c6b77bb6199fa13c261234bede72508ae5c3dcdcad7cc5002e53d53319` |
| `OrbitControls.js` | `examples/jsm/controls/OrbitControls.js` | `e7fca2fe9e7670a828af9b28084669a5909445b7f36f1f26cee9bf8f2961c32c` | `a747d56dd959510407777f1800792b2b52c0a435980fd6e40caf303d8a674b9e` |
| `LICENSE` | `LICENSE` | `8b378ebe60e2fe500158cb0ac71cb5e8b7d92953c2abcc63a0eb90499653b5bc` | identique |

## Seule modification

Dans `STLLoader.js` et `OrbitControls.js`, la ligne `} from 'three';` devient
`} from './three.module.js';`. Le spécifieur nu `three` demanderait une importmap, donc un
script en ligne, que la CSP (`script-src 'self'`) refuse. Rien d'autre ne change.

## Mettre à jour

Reprendre les cinq fichiers au nouveau tag, refaire la modification ci-dessus, puis mettre à
jour ce tableau (`sha256sum`).
