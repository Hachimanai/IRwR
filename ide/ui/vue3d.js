// Vue 3D du STL d'une pièce : Z vers le haut, plateau à Z = 0 en carrés de 10 mm, caméra
// orthographique comme les vues PNG, rendue seulement quand quelque chose change.
import * as THREE from "./three/three.module.js";
import { OrbitControls } from "./three/OrbitControls.js";
import { STLLoader } from "./three/STLLoader.js";

// Côté d'un carré du plateau, en mm (18A).
const CARREAU = 10;
// Carrés de plateau ajoutés de chaque côté de l'emprise de la pièce.
const DEBORD = 2;
// Le cadrage laisse ce jeu autour de la pièce.
const MARGE = 1.15;
// Au-delà de cet angle entre deux faces, en degrés, l'arête est soulignée.
const ARETE_VIVE = 30;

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
  // Direction et haut de départ de la pièce montrée : `vues.iso_avant_droite` de son état.
  iso: null,
  maillage: null,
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

// Recule la caméra sur sa direction de regard et règle ses plans de coupe : la pièce et le
// plateau tiennent entre eux, où que soit la cible. En orthographique, l'image n'en change pas.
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
  const n = Math.ceil(demi) * 2;
  const cote = n * CARREAU;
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

// Retire de la scène la pièce et son plateau ; les géométries de la pièce, gardées par pièce,
// restent.
function vider() {
  vue.maillage?.traverse((o) => o.material.dispose());
  vue.plateau?.traverse((o) => {
    o.geometry?.dispose();
    o.material?.dispose();
  });
  vue.scene.remove(...[vue.maillage, vue.plateau].filter(Boolean));
  vue.maillage = null;
  vue.plateau = null;
  vue.boite = null;
  delete vue.conteneur.dataset.chargee;
}

function oublier(piece) {
  const garde = vue.gardes.get(piece);
  garde?.geometrie.dispose();
  garde?.aretes.dispose();
  vue.gardes.delete(piece);
}

// Lit un STL : normales recalculées depuis l'ordre des sommets (certains STL les écrivent
// nulles), boîte et arêtes vives calculées une fois.
function preparer(geometrie, adresse) {
  geometrie.computeVertexNormals();
  geometrie.computeBoundingBox();
  return { adresse, geometrie, aretes: new THREE.EdgesGeometry(geometrie, ARETE_VIVE) };
}

function poser(garde) {
  vider();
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
  maillage.add(
    new THREE.LineSegments(garde.aretes, new THREE.LineBasicMaterial({ color: couleur("--fond") })),
  );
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
  vue.rendu.domElement.addEventListener("dblclick", recadrer);
  new ResizeObserver(redimensionner).observe(conteneur);
  return true;
}

// Montre le STL à `adresse` pour la pièce `piece`, avec `iso` = [direction, haut] de départ.
// Même pièce : la caméra reste où l'utilisateur l'a mise. Autre pièce : retour au départ.
// `quandLu` reçoit null quand le STL est posé, l'erreur quand il est illisible.
export function montrer(piece, adresse, iso, quandLu) {
  if (!vue.rendu) return;
  if (piece !== vue.piece) {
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
    oublier(piece);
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
      oublier(piece);
      const lue = preparer(geometrie, adresse);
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
