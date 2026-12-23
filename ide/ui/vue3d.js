// Vue 3D du STL : Z vers le haut, plateau à Z = 0 en carrés de 10 mm, caméra orthographique
// comme les PNG, rendue seulement sur changement.
import * as THREE from "./three/three.module.js";
import { OrbitControls } from "./three/OrbitControls.js";
import { STLLoader } from "./three/STLLoader.js";

// Côté d'un carré du plateau, en mm.
const CARREAU = 10;
// Carrés de plateau ajoutés de chaque côté de l'emprise de la pièce.
const DEBORD = 2;
// Le cadrage laisse ce jeu autour de la pièce.
const MARGE = 1.15;
// Au-delà de cet angle entre deux faces, en degrés, l'arête est soulignée.
const ARETE_VIVE = 30;
// Espacement entre deux pièces d'un lot en mode Plateau, en mm.
const ESPACEMENT_LOT = 10;
// Délai avant ouverture d'une sous-pièce cliquée en 3D, pour distinguer un double-clic, en ms.
const DELAI_CLIC_LOT = 300;
// Déplacement maximal du pointeur pour considérer un clic 3D plutôt qu'une rotation, en px.
const SEUIL_GLISSER = 4;
// Borne physique maximale des coordonnées d'un STL accepté, en mm.
const COORD_MAX = 1e5;
// Nombre maximal de divisions du plateau gradué pour éviter une allocation excessive.
const SUBDIVISIONS_MAX = 500;

const vue = {
  conteneur: null,
  rendu: null,
  scene: null,
  camera: null,
  controles: null,
  // Demi-hauteur du cadre de la caméra au zoom 1, en mm.
  demi: 1,
  piece: null,
  adresse: null,
  // Clé du dernier lot affiché (nom, mode et adresses) et mode 3D courant.
  cleLot: null,
  modeLot: null,
  // Direction et haut de départ de la pièce montrée : `vues.iso_avant_droite` de son état.
  iso: null,
  maillage: null,
  // Maillages interactifs du lot affiché et maillage actuellement survolé.
  maillagesLot: [],
  survole: null,
  rayon: new THREE.Raycaster(),
  departPointeur: null,
  minuteurClic: null,
  quandCliquer: null,
  quandSurvol: null,
  plateau: null,
  boite: null,
  // Par pièce, la géométrie du dernier STL lu et son adresse : generer vide out/<nom>/ à
  // chaque run, le fichier peut ne plus exister quand on revient sur la pièce.
  gardes: new Map(),
  // Caméra à remettre au départ dès que la pièce est posée : la pièce a changé.
  depart: false,
  // Numéro du dernier chargement demandé : un chargement dépassé est ignoré.
  demande: 0,
};

function couleur(variable) {
  return getComputedStyle(document.documentElement).getPropertyValue(variable).trim();
}

function rendre() {
  if (vue.rendu) vue.rendu.render(vue.scene, vue.camera);
}

function cadrer() {
  const { clientWidth: largeur, clientHeight: hauteur } = vue.conteneur;
  if (!largeur || !hauteur) return;
  const rapport = largeur / hauteur;
  vue.camera.left = -vue.demi * rapport;
  vue.camera.right = vue.demi * rapport;
  vue.camera.top = vue.demi;
  vue.camera.bottom = -vue.demi;
  vue.camera.updateProjectionMatrix();
}

function redimensionner() {
  const { clientWidth: largeur, clientHeight: hauteur } = vue.conteneur;
  if (!largeur || !hauteur) return;
  vue.rendu.setSize(largeur, hauteur, false);
  cadrer();
  rendre();
}

// Les contrôles retiennent le haut de la caméra à leur création : un autre haut les recrée.
function controler(haut) {
  const vecteur = new THREE.Vector3(...haut).normalize();
  if (vue.controles && vue.camera.up.equals(vecteur)) return;
  const cible = vue.controles?.target.clone() ?? new THREE.Vector3();
  vue.controles?.dispose();
  vue.camera.up.copy(vecteur);
  vue.controles = new OrbitControls(vue.camera, vue.rendu.domElement);
  vue.controles.target.copy(cible);
  vue.controles.addEventListener("change", rendre);
}

// Recule la caméra sur son axe et règle ses plans de coupe : pièce et plateau tiennent entre eux,
// où que soit la cible ; l'image orthographique n'en change pas.
function eloigner() {
  const centre = vue.boite.getCenter(new THREE.Vector3());
  const rayon = vue.boite.getSize(new THREE.Vector3()).length() / 2;
  const cible = vue.controles.target;
  const recul = rayon * 4 + vue.plateau.userData.cote + cible.distanceTo(centre);
  const regard = vue.camera.position.clone().sub(cible).normalize();
  vue.camera.position.copy(cible).addScaledVector(regard, recul);
  vue.camera.near = 0.1;
  vue.camera.far = recul * 2;
  vue.camera.updateProjectionMatrix();
}

// Place la caméra à l'angle de départ, cadrée sur la pièce ; rend faux sans pièce ou sans angle.
export function recadrer() {
  if (!vue.boite || !vue.iso) return false;
  const [direction, haut] = vue.iso;
  controler(haut);
  const centre = vue.boite.getCenter(new THREE.Vector3());
  vue.controles.target.copy(centre);
  vue.camera.position.copy(centre).add(new THREE.Vector3(...direction));
  eloigner();
  vue.camera.zoom = 1;
  vue.camera.lookAt(centre);
  vue.camera.updateMatrixWorld();
  // Emprise de la boîte vue de la caméra : le cadre la contient dans les deux sens.
  const inverse = vue.camera.matrixWorldInverse;
  let demiLargeur = 0;
  let demiHauteur = 0;
  for (const x of [vue.boite.min.x, vue.boite.max.x]) {
    for (const y of [vue.boite.min.y, vue.boite.max.y]) {
      for (const z of [vue.boite.min.z, vue.boite.max.z]) {
        const coin = new THREE.Vector3(x, y, z).applyMatrix4(inverse);
        demiLargeur = Math.max(demiLargeur, Math.abs(coin.x));
        demiHauteur = Math.max(demiHauteur, Math.abs(coin.y));
      }
    }
  }
  const { clientWidth: largeur, clientHeight: hauteur } = vue.conteneur;
  const rapport = largeur && hauteur ? largeur / hauteur : 1;
  vue.demi = Math.max(demiHauteur, demiLargeur / rapport, 1) * MARGE;
  cadrer();
  vue.controles.update();
  rendre();
  return true;
}

// Plateau sous l'emprise de la pièce : lignes sur les multiples de 10 mm, à Z = 0.
function poserPlateau(boite) {
  const carreaux = (min, max) => [Math.floor(min / CARREAU), Math.ceil(max / CARREAU)];
  const [x0, x1] = carreaux(boite.min.x, boite.max.x);
  const [y0, y1] = carreaux(boite.min.y, boite.max.y);
  // Nombre pair de carrés, centré sur un multiple de 10 mm : chaque ligne tombe sur un multiple.
  const demi = Math.max(x1 - x0, y1 - y0, 2) / 2 + DEBORD;
  const carreauxCote = Math.ceil(demi) * 2;
  const cote = carreauxCote * CARREAU;
  const n = Math.min(carreauxCote, SUBDIVISIONS_MAX);
  const centreX = Math.round((x0 + x1) / 2) * CARREAU;
  const centreY = Math.round((y0 + y1) / 2) * CARREAU;
  const groupe = new THREE.Group();
  const fond = new THREE.Mesh(
    new THREE.PlaneGeometry(cote, cote),
    new THREE.MeshBasicMaterial({ color: couleur("--panneau") }),
  );
  fond.position.z = -0.05;
  const trait = couleur("--secondaire");
  const lignes = new THREE.GridHelper(cote, n, trait, trait);
  // Traits fins et discrets : le plateau se lit sans prendre le pas sur la pièce.
  lignes.material.transparent = true;
  lignes.material.opacity = 0.35;
  // GridHelper est dans le plan XZ : on le couche dans XY.
  lignes.rotation.x = Math.PI / 2;
  lignes.position.z = -0.02;
  groupe.add(fond, lignes);
  groupe.position.set(centreX, centreY, 0);
  groupe.userData.cote = cote;
  return groupe;
}

function annulerClic() {
  if (vue.minuteurClic === null) return;
  clearTimeout(vue.minuteurClic);
  vue.minuteurClic = null;
}

function poserSurvol(cible) {
  if (cible === vue.survole) return;
  if (vue.survole) vue.survole.userData.aretes.material.color.set(couleur("--fond"));
  vue.survole = cible;
  if (cible) {
    cible.userData.aretes.material.color.set(couleur("--texte"));
    if (vue.rendu) vue.rendu.domElement.style.cursor = "pointer";
    vue.quandSurvol?.(cible.userData.libelle);
  } else {
    if (vue.rendu) vue.rendu.domElement.style.cursor = "";
    vue.quandSurvol?.(null);
  }
  rendre();
}

function sousPointeur(evenement) {
  if (!vue.maillagesLot.length || !vue.camera || !vue.rendu) return null;
  const cadre = vue.rendu.domElement.getBoundingClientRect();
  if (!cadre.width || !cadre.height) return null;
  const x = ((evenement.clientX - cadre.left) / cadre.width) * 2 - 1;
  const y = -((evenement.clientY - cadre.top) / cadre.height) * 2 + 1;
  vue.rayon.setFromCamera({ x, y }, vue.camera);
  return vue.rayon.intersectObjects(vue.maillagesLot, false)[0]?.object ?? null;
}

// Retire de la scène la pièce et son plateau ; les géométries de la pièce, gardées par pièce,
// restent.
function vider() {
  annulerClic();
  poserSurvol(null);
  vue.maillage?.traverse((o) => o.material?.dispose());
  vue.plateau?.traverse((o) => {
    o.geometry?.dispose();
    o.material?.dispose();
  });
  vue.scene.remove(...[vue.maillage, vue.plateau].filter(Boolean));
  vue.maillage = null;
  vue.maillagesLot = [];
  vue.plateau = null;
  vue.boite = null;
  delete vue.conteneur.dataset.chargee;
  delete vue.conteneur.dataset.modeLot;
}

export function oublierPiece(piece) {
  const garde = vue.gardes.get(piece);
  garde?.geometrie.dispose();
  garde?.aretes.dispose();
  vue.gardes.delete(piece);
}

// Lit un STL : normales recalculées depuis l'ordre des sommets (certains STL les écrivent
// nulles), boîte et arêtes vives calculées une fois ; rejette un STL à 0 triangle.
function preparer(geometrie, adresse) {
  geometrie.computeVertexNormals();
  geometrie.computeBoundingBox();
  const b = geometrie.boundingBox;
  const bornes = b ? [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z] : [];
  if (!b || !bornes.every((v) => Number.isFinite(v) && Math.abs(v) <= COORD_MAX)) {
    geometrie.dispose();
    throw new Error("STL vide");
  }
  return { adresse, geometrie, aretes: new THREE.EdgesGeometry(geometrie, ARETE_VIVE) };
}

function creerMaillage(garde) {
  const matiere = new THREE.MeshStandardMaterial({
    color: couleur("--secondaire"),
    roughness: 1,
    metalness: 0,
    // Recule les faces : les arêtes vives se dessinent par-dessus.
    polygonOffset: true,
    polygonOffsetFactor: 1,
    polygonOffsetUnits: 1,
  });
  const maillage = new THREE.Mesh(garde.geometrie, matiere);
  const aretes = new THREE.LineSegments(
    garde.aretes,
    new THREE.LineBasicMaterial({ color: couleur("--fond") }),
  );
  maillage.add(aretes);
  return { maillage, aretes };
}

function poser(garde) {
  vider();
  const { maillage } = creerMaillage(garde);
  vue.maillage = maillage;
  vue.boite = garde.geometrie.boundingBox.clone();
  vue.plateau = poserPlateau(vue.boite);
  vue.scene.add(vue.plateau, maillage);
  vue.adresse = garde.adresse;
  vue.conteneur.dataset.chargee = garde.adresse;
  if (vue.depart && recadrer()) {
    vue.depart = false;
  } else {
    eloigner();
    rendre();
  }
}

// Calcule la position de chaque pièce du lot sans muter les géométries gardées.
function positionsDuLot(reussis, mode) {
  if (mode === "origine") return reussis.map(() => [0, 0, 0]);
  const colonnes = Math.ceil(Math.sqrt(reussis.length));
  const rangees = [];
  for (let i = 0; i < reussis.length; i += colonnes) {
    rangees.push(reussis.slice(i, i + colonnes));
  }
  const tailles = (item) => {
    const b = item.garde.geometrie.boundingBox;
    return { b, dx: b.max.x - b.min.x, dy: b.max.y - b.min.y };
  };
  const metas = rangees.map((rangee) => {
    const mesurees = rangee.map(tailles);
    const largeur =
      mesurees.reduce((s, m) => s + m.dx, 0) + ESPACEMENT_LOT * Math.max(0, mesurees.length - 1);
    const profondeur = mesurees.reduce((s, m) => Math.max(s, m.dy), 0);
    return { mesurees, largeur, profondeur };
  });
  const profondeurTotale =
    metas.reduce((s, r) => s + r.profondeur, 0) + ESPACEMENT_LOT * Math.max(0, metas.length - 1);
  const positions = [];
  let y = -profondeurTotale / 2;
  for (const rangee of metas) {
    let x = -rangee.largeur / 2;
    for (const m of rangee.mesurees) {
      const decalageY = y + (rangee.profondeur - m.dy) / 2;
      positions.push([x - m.b.min.x, decalageY - m.b.min.y, -m.b.min.z]);
      x += m.dx + ESPACEMENT_LOT;
    }
    y += rangee.profondeur + ESPACEMENT_LOT;
  }
  return positions;
}

function poserLot(reussis, mode) {
  vider();
  const groupe = new THREE.Group();
  const boite = new THREE.Box3();
  const positions = positionsDuLot(reussis, mode);
  const maillages = [];
  for (const [i, { entree, garde }] of reussis.entries()) {
    const { maillage, aretes } = creerMaillage(garde);
    const [px, py, pz] = positions[i];
    maillage.position.set(px, py, pz);
    const boiteMonde = garde.geometrie.boundingBox.clone().translate(maillage.position);
    boite.union(boiteMonde);
    maillage.userData = { nom: entree.nom, libelle: entree.libelle, aretes, boite: boiteMonde };
    groupe.add(maillage);
    maillages.push(maillage);
  }
  vue.maillage = groupe;
  vue.maillagesLot = maillages;
  vue.boite = boite;
  vue.plateau = poserPlateau(vue.boite);
  vue.scene.add(vue.plateau, groupe);
  vue.conteneur.dataset.chargee = reussis.map((r) => r.garde.adresse).join("\n");
  vue.conteneur.dataset.modeLot = mode;
  if (vue.depart && recadrer()) {
    vue.depart = false;
  } else {
    eloigner();
    rendre();
  }
}

// Charge un STL via STLLoader en promesse.
function chargerStl(adresse) {
  return new Promise((resoudre, rejeter) => {
    new STLLoader().load(adresse, resoudre, undefined, rejeter);
  });
}

// Crée la vue dans `conteneur` ; rend faux si le contexte WebGL ne se crée pas.
export function brancher(conteneur) {
  try {
    vue.rendu = new THREE.WebGLRenderer({ antialias: true, alpha: true });
  } catch {
    return false;
  }
  vue.conteneur = conteneur;
  vue.rendu.setPixelRatio(window.devicePixelRatio);
  vue.rendu.domElement.className = "toile-3d";
  conteneur.prepend(vue.rendu.domElement);
  vue.scene = new THREE.Scene();
  vue.camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0.1, 1000);
  // Vue de dessus tant qu'aucun angle de départ n'est connu : la direction reste définie.
  vue.camera.position.set(0, 0, 1);
  // Lumière d'ambiance, et une lumière portée par la caméra, cible comprise : elle éclaire
  // toujours depuis le même côté de la vue, où que soit la pièce.
  vue.scene.add(new THREE.HemisphereLight(0xffffff, couleur("--fond"), 1.6));
  const lampe = new THREE.DirectionalLight(0xffffff, 1.4);
  lampe.position.set(-0.2, 0.5, 1);
  vue.camera.add(lampe, lampe.target);
  vue.scene.add(vue.camera);
  controler([0, 0, 1]);
  const toile = vue.rendu.domElement;
  toile.addEventListener("dblclick", () => {
    annulerClic();
    recadrer();
  });
  toile.addEventListener("pointerdown", (evenement) => {
    if (evenement.button === 0) {
      vue.departPointeur = { x: evenement.clientX, y: evenement.clientY };
    }
  });
  toile.addEventListener("pointermove", (evenement) => {
    if (!vue.maillagesLot.length) return;
    if (evenement.buttons !== 0) {
      poserSurvol(null);
      return;
    }
    poserSurvol(sousPointeur(evenement));
  });
  toile.addEventListener("pointerleave", () => poserSurvol(null));
  toile.addEventListener("click", (evenement) => {
    if (evenement.detail > 1) {
      annulerClic();
      return;
    }
    if (!vue.maillagesLot.length) return;
    const depart = vue.departPointeur;
    vue.departPointeur = null;
    if (
      depart &&
      Math.hypot(evenement.clientX - depart.x, evenement.clientY - depart.y) >= SEUIL_GLISSER
    ) {
      return;
    }
    const cible = sousPointeur(evenement);
    if (!cible) return;
    annulerClic();
    const nom = cible.userData.nom;
    vue.minuteurClic = setTimeout(() => {
      vue.minuteurClic = null;
      vue.quandCliquer?.(nom);
    }, DELAI_CLIC_LOT);
  });
  new ResizeObserver(redimensionner).observe(conteneur);
  return true;
}

// Montre le STL `adresse` de `piece`, `iso` = [direction, haut] de départ ; même pièce, la caméra
// reste. `quandLu` reçoit null une fois posé, sinon l'erreur.
export function montrer(piece, adresse, iso, quandLu) {
  if (!vue.rendu) return;
  annulerClic();
  const etaitLot = vue.cleLot !== null;
  vue.cleLot = null;
  vue.modeLot = null;
  vue.quandCliquer = null;
  vue.quandSurvol = null;
  if (piece !== vue.piece || etaitLot) {
    // L'ancienne pièce ne reste pas affichée sous le nom de la nouvelle pendant sa lecture.
    vue.piece = piece;
    vue.depart = true;
    vue.adresse = null;
    vider();
    rendre();
  }
  vue.iso = iso;
  if (!adresse) {
    // Marque vide : la pièce n'a plus de rendu, sa géométrie gardée part avec.
    oublierPiece(piece);
    vue.adresse = null;
    vue.demande++;
    vider();
    rendre();
    return;
  }
  if (adresse === vue.adresse) {
    if (vue.depart && recadrer()) vue.depart = false;
    return;
  }
  const garde = vue.gardes.get(piece);
  if (garde?.adresse === adresse) {
    vue.demande++;
    poser(garde);
    quandLu(null);
    return;
  }
  vue.adresse = adresse;
  const demande = ++vue.demande;
  new STLLoader().load(
    adresse,
    (geometrie) => {
      if (demande !== vue.demande) {
        geometrie.dispose();
        return;
      }
      let lue;
      try {
        lue = preparer(geometrie, adresse);
      } catch (erreur) {
        vider();
        rendre();
        quandLu(erreur);
        return;
      }
      oublierPiece(piece);
      vue.gardes.set(piece, lue);
      poser(lue);
      quandLu(null);
    },
    undefined,
    (erreur) => {
      if (demande !== vue.demande) return;
      vider();
      rendre();
      quandLu(erreur);
    },
  );
}

// Montre la vue combinée d'un lot : charge les STL disponibles en parallèle, tolère les STL
// illisibles, dispose en Plateau ou Origine sans muter les géométries gardées.
export function montrerLot(lotNom, entrees, mode, iso, rappels = {}) {
  if (!vue.rendu) return;
  annulerClic();
  vue.quandCliquer = rappels.quandCliquer ?? null;
  vue.quandSurvol = rappels.quandSurvol ?? null;
  const cle = `${lotNom}\0${mode}\0${entrees.map((e) => `${e.nom}\0${e.adresse}`).join("\0")}`;
  vue.iso = iso;
  if (cle === vue.cleLot) {
    if (vue.depart && recadrer()) vue.depart = false;
    return;
  }
  const memeLot = lotNom === vue.piece && vue.modeLot !== null;
  const changementMode = memeLot && vue.modeLot !== mode;
  vue.piece = lotNom;
  vue.adresse = null;
  vue.cleLot = cle;
  vue.modeLot = mode;
  if (!memeLot || changementMode) vue.depart = true;
  if (!memeLot) {
    vider();
    rendre();
  }
  const demande = ++vue.demande;
  if (!entrees.length) {
    vider();
    rendre();
    rappels.quandEtat?.({ enChargement: false, affichees: 0, illisibles: 0 });
    return;
  }
  const aCharger = entrees.some((e) => vue.gardes.get(e.nom)?.adresse !== e.adresse);
  if (!aCharger) {
    const reussis = entrees.map((entree) => ({ entree, garde: vue.gardes.get(entree.nom) }));
    rappels.quandCharge?.(entrees);
    poserLot(reussis, mode);
    rappels.quandEtat?.({ enChargement: false, affichees: reussis.length, illisibles: 0 });
    return;
  }
  rappels.quandEtat?.({ enChargement: true, affichees: 0, illisibles: 0 });
  const lectures = entrees.map((entree) => {
    const garde = vue.gardes.get(entree.nom);
    if (garde?.adresse === entree.adresse) {
      return Promise.resolve({ entree, garde, neuf: false });
    }
    return chargerStl(entree.adresse).then((geometrie) => {
      const lue = preparer(geometrie, entree.adresse);
      return { entree, garde: lue, neuf: true };
    });
  });
  Promise.allSettled(lectures).then((resultats) => {
    if (demande !== vue.demande) {
      for (const r of resultats) {
        if (r.status === "fulfilled" && r.value.neuf) {
          r.value.garde.geometrie.dispose();
          r.value.garde.aretes.dispose();
        }
      }
      return;
    }
    const reussis = [];
    let illisibles = 0;
    for (const r of resultats) {
      if (r.status === "fulfilled") {
        const { entree, garde, neuf } = r.value;
        if (neuf) {
          oublierPiece(entree.nom);
          vue.gardes.set(entree.nom, garde);
        }
        reussis.push({ entree, garde });
      } else {
        illisibles++;
      }
    }
    if (reussis.length) {
      rappels.quandCharge?.(reussis.map((r) => r.entree));
      poserLot(reussis, mode);
    } else {
      vider();
      rendre();
    }
    rappels.quandEtat?.({
      enChargement: false,
      affichees: reussis.length,
      illisibles,
    });
  });
}

// Maillages placés dans la vue 3D du lot : lus par le banc d'écran.
export function piecesLot() {
  const cadre = vue.rendu?.domElement.getBoundingClientRect();
  return vue.maillagesLot.map((m) => {
    const centre = m.userData.boite.getCenter(new THREE.Vector3()).project(vue.camera);
    const ecran = cadre
      ? [
          cadre.left + ((centre.x + 1) / 2) * cadre.width,
          cadre.top + ((1 - centre.y) / 2) * cadre.height,
        ]
      : null;
    return {
      nom: m.userData.nom,
      libelle: m.userData.libelle,
      position: m.position.toArray(),
      boite: {
        min: m.userData.boite.min.toArray(),
        max: m.userData.boite.max.toArray(),
      },
      geometrieMin: m.geometry.boundingBox.min.toArray(),
      aretesCouleur: `#${m.userData.aretes.material.color.getHexString()}`,
      ecran,
      survolee: m === vue.survole,
    };
  });
}

// Direction de regard (de la cible vers la caméra, normée), haut, zoom et cible de la caméra,
// plans de coupe : lus par le banc d'écran.
export function camera() {
  if (!vue.camera) return null;
  const regard = vue.camera.position.clone().sub(vue.controles.target).normalize();
  return {
    direction: regard.toArray(),
    haut: vue.camera.up.toArray(),
    zoom: vue.camera.zoom,
    cible: vue.controles.target.toArray(),
    loin: vue.camera.far,
    recul: vue.camera.position.distanceTo(vue.controles.target),
  };
}
