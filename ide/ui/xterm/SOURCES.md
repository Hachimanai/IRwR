# xterm.js copié

- Versions : `@xterm/xterm` 6.0.0, `@xterm/addon-fit` 0.11.0, `@xterm/addon-webgl` 0.19.0,
  paquets du registre npm (https://registry.npmjs.org/@xterm/xterm/-/xterm-6.0.0.tgz, et de même
  pour les deux greffons).
- Licence : MIT, `LICENSE` (xterm.js), `LICENSE-addon-fit`, `LICENSE-addon-webgl` (copies des
  `LICENSE` de chaque paquet).
- Pour : le terminal d'une pièce, en modules ESM (`.mjs`), sans Node ni outil de construction.

| Fichier | Source dans le paquet | sha256 de l'original | sha256 de la copie |
| --- | --- | --- | --- |
| `xterm.mjs` | `@xterm/xterm` `lib/xterm.mjs` | `b336ec65a086c056d4804b3d4c2347da5663d3f23c3f25be866467bd8857ad59` | `710b00cb0c23c6895023d85f2c3850324e675cef49542e30f11322d46adfa3ff` |
| `xterm.css` | `@xterm/xterm` `css/xterm.css` | `854a7c0fb70e8b1a083c16797ab827299fb18744f5ad34f227b48337e33293c6` | identique |
| `addon-fit.mjs` | `@xterm/addon-fit` `lib/addon-fit.mjs` | `2d87e1bddc73be9111de8beee5370c3bb7aac9c94e18e6f245f02ca741ef1769` | identique |
| `addon-webgl.mjs` | `@xterm/addon-webgl` `lib/addon-webgl.mjs` | `5ac2cbbb8a861ba99176eda0ee91f10c08de32d091e3488edf699ad111131ebb` | `58d5cd67027edc50250dc6004a76a8fcb6a99a60560098992529eae6d73af65e` |
| `LICENSE` | `@xterm/xterm` `LICENSE` | `b569f629d00f2626a8100df2a1798210535621e42164dfd426a6fe5aac7b0ccd` | identique |
| `LICENSE-addon-fit` | `@xterm/addon-fit` `LICENSE` | `e256f01188af527e4d06d21d06fbf785ae9c50d4b328bf03cbe0ba7f0aa4228f` | identique |
| `LICENSE-addon-webgl` | `@xterm/addon-webgl` `LICENSE` | `21b975c39532001d431dc3b2c29fbff691d83f370833a66b54698bda290fde0e` | identique |

Les cartes de source (`.map`) ne sont pas copiées.

## Seule modification

Dans `xterm.mjs` et `addon-webgl.mjs`, l'unique affectation `toString` de l'espace de noms
`KeyCode` (`o.toString=s` dans `xterm.mjs`, `r.toString=i` dans `addon-webgl.mjs`) devient
`Object.defineProperty(o,"toString",{value:s,writable:true,configurable:true})` (mêmes lettres
que l'original). La fenêtre gèle `Object.prototype` (`freezePrototype`) : l'affectation
lèverait une erreur à l'évaluation du module. Rien d'autre ne change.

## Mettre à jour

Reprendre les fichiers des nouveaux paquets, vérifier qu'une seule affectation `.toString=`
reste par fichier, refaire la modification ci-dessus, puis mettre à jour ce tableau
(`sha256sum`).
