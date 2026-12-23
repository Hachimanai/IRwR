// Zone du terminal de la pièce affichée : une instance xterm.js par terminal vivant, cachée hors de
// sa pièce ; en-tête, barre, repli et fermeture. L'état vient du champ `terminal` de l'affichage.
import { canal, invoquer } from "./pont.js";

// Historique gardé par terminal, en lignes.
const HISTORIQUE = 5000;
// Hauteur du terminal par défaut, en lignes, et la plus petite qu'il prend.
const HAUTEUR = 15;
const LIGNES_MIN = 6;
// Hauteur laissée au moins à la vue 3D, en px.
const VUE_3D_MIN = 160;

const $ = (id) => document.getElementById(id);

const zone = {
  // Par pièce : xterm, ajustement, élément, `enVol` jusqu'à la réponse de `terminal_ouvrir`,
  // `fini` après le lot de fin, `ferme` après une fermeture confirmée, dernière taille envoyée.
  instances: new Map(),
  // Pièces dont l'écran a vu la fin ou l'échec : pas de rattachement d'office tant que le cœur les
  // dit vivantes, un affichage en retard ne relance pas de programme.
  eteints: new Set(),
  // Hauteur choisie en lignes et repli choisi, communs à toutes les pièces.
  hauteur: HAUTEUR,
  replie: false,
  // Déplié malgré une hauteur choisie trop grande : il prend la plus grande qui tient.
  force: false,
  // Pièce dont la fermeture attend sa confirmation.
  confirmation: null,
  // Échec local (chargement d'xterm.js, rendu WebGL) et sa pièce, dit dans sa zone.
  alerte: null,
  modules: null,
  pieces: [],
  choisie: null,
  refuser: () => () => {},
  // Note les préférences ; `differee` : une fois les pas au clavier arrêtés.
  noter: () => {},
};

// Hauteur et repli choisis, notés dans preferences.json ; jamais le repli imposé par la fenêtre.
export function reglagesTerminal() {
  return { hauteur_terminal: zone.hauteur, terminal_replie: zone.replie };
}

// Reprend la hauteur et le repli notés ; une hauteur sous LIGNES_MIN vaut LIGNES_MIN.
export function retenirReglagesTerminal(preferences) {
  zone.hauteur = Math.max(LIGNES_MIN, preferences?.hauteur_terminal ?? HAUTEUR);
  zone.replie = preferences?.terminal_replie ?? false;
}

// Déplie le terminal avant l'enregistrement unique des préférences lors d'une création.
export function deplierTerminalSiReplie() {
  zone.replie = false;
}

function texte(element, valeur) {
  const nouveau = valeur ?? "";
  if (element.textContent !== nouveau) element.textContent = nouveau;
}

// Vu à l'écran : ni caché, ni retiré, ni invisible.
function visible(element) {
  return element.isConnected && element.offsetParent !== null && getComputedStyle(element).visibility === "visible";
}

function trouverSelection(pieces, nom) {
  for (const p of pieces) {
    if (p.nom === nom) return p;
    const sous = p.pieces?.find((s) => s.nom === nom);
    if (sous) return sous;
  }
  return null;
}

function cleDe(p) {
  return p?.cle_terminal ?? p?.nom ?? null;
}

function entreeRacine(cle) {
  return zone.pieces.find((p) => cleDe(p) === cle) ?? null;
}

function cleActive() {
  return cleDe(trouverSelection(zone.pieces, zone.choisie));
}

function piece() {
  const sel = trouverSelection(zone.pieces, zone.choisie);
  const cle = cleDe(sel);
  return (cle && entreeRacine(cle)) ?? sel ?? null;
}

// Couleur d'un jeton de styles.css, calculée par le navigateur dans la forme à virgules qu'xterm.js lit.
function couleur(jeton) {
  const sonde = $("sonde-terminal");
  sonde.style.color = `var(${jeton})`;
  return getComputedStyle(sonde).color;
}

function variable(jeton) {
  return getComputedStyle(document.documentElement).getPropertyValue(jeton).trim();
}

// Thème tiré des jetons : fond, texte, curseur, sélection, et les trois couleurs d'état.
function theme() {
  return {
    background: couleur("--panneau"),
    foreground: couleur("--texte"),
    cursor: couleur("--action"),
    selectionBackground: couleur("--selection"),
    red: couleur("--echec"),
    green: couleur("--ok"),
    yellow: couleur("--avert"),
    scrollbarSliderBackground: couleur("--bordure"),
    overviewRulerBorder: couleur("--bordure"),
  };
}

// xterm.js et ses greffons, chargés à la première ouverture, police mono comprise ; un échec se
// retente à l'ouverture suivante.
function charger() {
  zone.modules ??= Promise.all([
    import("./xterm/xterm.mjs"),
    import("./xterm/addon-fit.mjs"),
    import("./xterm/addon-webgl.mjs"),
    document.fonts.load(`${variable("--taille-texte")} ${variable("--police-mono")}`),
  ]).catch((erreur) => {
    zone.modules = null;
    throw erreur;
  });
  return zone.modules;
}

// Hauteur d'une ligne en px, lue sur un terminal monté.
function cellule() {
  for (const t of zone.instances.values()) {
    if (t.xterm?.rows) return t.element.querySelector(".xterm-screen").offsetHeight / t.xterm.rows;
  }
  return 0;
}

// Lignes qui tiennent en laissant 160 px à la vue 3D, mesurées sur la disposition actuelle.
function lignesPossibles() {
  const c = cellule();
  if (!c) return zone.hauteur;
  const corps = document.querySelector(".corps-terminal").offsetHeight;
  return Math.floor(($("zone-3d").offsetHeight + corps - VUE_3D_MIN) / c);
}

// Repli à l'écran : choisi, ou imposé quand la hauteur choisie ne tient pas.
function replie(possibles) {
  if (possibles < LIGNES_MIN) return true;
  return zone.replie || (!zone.force && zone.hauteur > possibles);
}

function lignes(possibles) {
  return Math.max(LIGNES_MIN, Math.min(zone.hauteur, possibles));
}

// Taille d'un terminal monté : colonnes de la zone, lignes de la hauteur commune ; envoyée au
// programme s'il tourne et s'affiche, à chaque changement.
function ajuster(t, rangs, envoyer) {
  const colonnes = t.fit.proposeDimensions()?.cols;
  if (!colonnes) return;
  if (colonnes !== t.xterm.cols || rangs !== t.xterm.rows) t.xterm.resize(colonnes, rangs);
  const taille = `${colonnes}×${rangs}`;
  if (!envoyer || !t.lance || t.fini || taille === t.taille) return;
  t.taille = taille;
  // Dans la file des frappes : les tailles arrivent dans l'ordre.
  t.file = t.file
    .then(() => invoquer("terminal_taille", { nom: t.nom, colonnes, lignes: rangs }))
    .catch(zone.refuser("terminal"));
}

// Une instance vivante pour chaque terminal vivant : une page neuve rattache les siens.
function rattacher() {
  for (const p of zone.pieces) {
    const cle = cleDe(p);
    if (!["agy", "shell"].includes(p.terminal.etat)) zone.eteints.delete(cle);
    else if (!zone.instances.has(cle) && !zone.eteints.has(cle)) ouvrirTerminal(cle, false);
  }
  // Une sortie finie dont la pièce a quitté la liste n'a plus de place.
  for (const t of zone.instances.values()) {
    if (t.fini && !zone.pieces.some((p) => cleDe(p) === t.nom)) retirer(t);
  }
}

// Dessine la zone de la pièce `choisie` d'après l'atelier reçu, résolue par `cle_terminal`.
export function dessinerTerminal(pieces, choisie) {
  zone.pieces = pieces;
  const cle = cleDe(trouverSelection(pieces, choisie));
  if (zone.confirmation !== cle) zone.confirmation = null;
  zone.choisie = choisie;
  rattacher();
  disposer();
}

function disposer() {
  const p = piece();
  const cle = cleDe(p);
  const section = $("terminal");
  const actif = document.activeElement;
  const avaitLeFocus = section.contains(actif);
  section.hidden = !p;
  section.setAttribute("aria-label", cle ? `terminal de ${cle}` : "terminal");
  const t = cle ? zone.instances.get(cle) : null;
  const etat = p?.terminal.etat ?? "aucun";
  const monte = Boolean(t?.xterm) && !t.enVol;
  const vivant = monte && !t.fini;
  const possibles = lignesPossibles();
  // Le repli imposé cesse quand la hauteur choisie tient ; un terminal qui a le focus rétrécit
  // au lieu de se replier.
  if (cellule() > 0 && zone.hauteur <= possibles) zone.force = false;
  else if (monte && t.element.contains(document.activeElement)) zone.force = true;
  const plie = replie(possibles);
  const rangs = lignes(possibles);
  section.classList.toggle("replie", plie);
  const confirme = Boolean(cle) && zone.confirmation === cle;
  for (const autre of zone.instances.values()) {
    autre.element?.classList.toggle("cache", !(autre === t && monte));
    // Pendant la question, Tab et Échap restent à l'en-tête.
    if (autre.element) autre.element.inert = confirme;
  }
  // Un terminal caché ou replié garde sa dernière taille.
  if (monte && !plie) ajuster(t, rangs, true);

  // Vivant pour le cœur sans instance ici (rattachement en échec) : seul « Fermer » l'arrête.
  const orphelin = !t && ["agy", "shell"].includes(etat);
  const ouvrir = $("ouvrir-terminal");
  const montrerOuvrir = Boolean(p) && !p.disparue && !vivant && !confirme;
  ouvrir.hidden = !montrerOuvrir;
  if (cle) texte(ouvrir, `Ouvrir le terminal de ${cle}`);
  let raison = null;
  if (t?.enVol || (!t && etat === "ouverture")) raison = "ouverture…";
  else if (!t && etat === "autre fenêtre") raison = p.terminal.message;
  ouvrir.setAttribute("aria-disabled", String(Boolean(raison)));
  texte($("raison-terminal"), montrerOuvrir ? raison : null);

  // En-tête : « terminal · <nom> », ce qui tourne et le message du cœur, sauf s'il est la raison.
  const titre = monte || Boolean(p?.disparue);
  const alerte = t?.alerte ?? (cle && zone.alerte?.nom === cle ? zone.alerte.texte : null);
  const coeur = raison === p?.terminal.message ? null : p?.terminal.message;
  // Vide, l'en-tête sort du flux sans quitter l'arbre d'accessibilité : sa région annonce ce qui y arrive.
  $("titre-terminal").hidden = confirme;
  $("titre-terminal").classList.toggle("vide", !titre && !coeur && !alerte);
  $("nom-terminal").hidden = !titre;
  if (cle) texte($("nom-terminal"), `terminal · ${cle}`);
  texte($("programme"), vivant && ["agy", "shell"].includes(etat) ? ` ${etat}` : "");
  texte($("message-terminal"), coeur ? `${titre ? " · " : ""}${coeur}` : "");
  $("message-terminal").hidden = !coeur;
  // Échec local : symbole, mot et couleur d'échec.
  texte($("alerte-terminal"), alerte ? `${titre || coeur ? " · " : ""}✗ ${alerte}` : "");
  $("alerte-terminal").hidden = !alerte;
  $("titre-terminal").title = $("titre-terminal").textContent.trim();

  $("replier").hidden = !monte || confirme;
  texte($("replier"), plie ? "Déplier" : "Replier");
  const bloque = possibles < LIGNES_MIN;
  $("replier").setAttribute("aria-disabled", String(plie && bloque));
  const trace = $("trace");
  const pourquoi = trace.open && !trace.hidden ? `replier la trace pour ${LIGNES_MIN} lignes` : `fenêtre trop basse pour ${LIGNES_MIN} lignes`;
  texte($("raison-replier"), plie && bloque && monte ? pourquoi : null);
  $("fermer-terminal").hidden = !(monte || orphelin) || confirme;
  // Barre : hauteur en lignes ; grisée, avec la raison de « Déplier », quand le repli s'impose.
  const barre = $("barre");
  barre.hidden = !monte || (plie && !bloque) || confirme;
  barre.setAttribute("aria-disabled", String(plie && bloque));
  barre.setAttribute("aria-valuemin", String(LIGNES_MIN));
  barre.setAttribute("aria-valuemax", String(Math.max(LIGNES_MIN, possibles)));
  barre.setAttribute("aria-valuenow", String(rangs));
  barre.setAttribute("aria-valuetext", plie ? "replié" : `${rangs} lignes`);

  $("confirmation").hidden = !confirme;
  for (const bouton of document.querySelectorAll(".confirmation-terminal")) bouton.hidden = !confirme;
  if (confirme) {
    const qui = etat === "shell" ? "le shell" : "agy";
    texte($("texte-confirmation"), `Fermer le terminal de ${cle} ? ${qui} s'arrête`);
  }
  $("confirmation").title = confirme ? $("texte-confirmation").textContent : "";

  // Un contrôle focalisé qui disparaît passe le focus au premier bouton visible de l'en-tête,
  // sinon à la pièce affichée de la liste.
  if (avaitLeFocus && !visible(actif)) {
    const suivant =
      [$("ouvrir-terminal"), $("replier"), $("fermer-terminal")].find(visible) ?? pieceDeLaListe();
    suivant?.focus();
  }
}

// La pièce affichée dans la liste, sinon la première.
function pieceDeLaListe() {
  return document.querySelector('.ligne-piece[aria-current="true"]') ?? document.querySelector(".ligne-piece");
}

// Ouvre le terminal de la clé racine de `nom`, ou rattache celui qui vit ; `demande` : à la
// demande de l'utilisateur, qui reçoit le focus.
export function ouvrirTerminal(nom = cleActive(), demande = true, { nouvelle = false } = {}) {
  const sel = trouverSelection(zone.pieces, nom);
  const cle = cleDe(sel) ?? nom;
  const avant = zone.instances.get(cle);
  if (!cle || (avant && !avant.fini)) return;
  const p = entreeRacine(cle) ?? sel;
  if (demande && (p?.disparue || ["ouverture", "autre fenêtre"].includes(p?.terminal.etat))) return;
  if (avant) retirer(avant);
  zone.eteints.delete(cle);
  const t = {
    nom: cle,
    rattachement: !demande,
    nouvelle,
    deplier: nouvelle,
    ecrit: false,
    enVol: true,
    lance: false,
    fini: false,
    ferme: false,
    taille: "",
  };
  zone.instances.set(cle, t);
  if (zone.alerte?.nom === cle) zone.alerte = null;
  disposer();
  charger()
    .then((modules) => monter(t, modules, demande))
    .catch((erreur) => abandonner(t, `terminal indisponible : ${String(erreur)}`));
}

// Retire l'instance `t`, montée ou non, et dit `alerte` dans la zone.
function abandonner(t, alerte) {
  if (zone.instances.get(t.nom) !== t) return;
  retirer(t);
  if (alerte) zone.alerte = { nom: t.nom, texte: alerte };
  else if (zone.alerte?.nom === t.nom) zone.alerte = null;
  disposer();
}

function retirer(t) {
  if (zone.instances.get(t.nom) === t) {
    zone.instances.delete(t.nom);
    zone.eteints.add(t.nom);
  }
  // Le contexte WebGL rendu tout de suite : le navigateur en tient peu, la vue 3D compte.
  const contextes = [...(t.element?.querySelectorAll("canvas") ?? [])].map((toile) => toile.getContext("webgl2"));
  t.xterm?.dispose();
  for (const contexte of contextes) contexte?.getExtension("WEBGL_lose_context")?.loseContext();
  t.element?.remove();
  if (!cellule()) zone.force = false;
}

// Rendu WebGL, seul admis par la CSP ; un contexte perdu reprend sur un greffon neuf, sinon
// l'xterm se cache et la zone le dit, le programme continue.
function rendre(t, WebglAddon) {
  const rendu = new WebglAddon();
  rendu.onContextLoss(() => {
    rendu.dispose();
    try {
      rendre(t, WebglAddon);
    } catch {
      t.element.classList.add("sans-rendu");
      t.alerte = "rendu WebGL perdu : sortie invisible";
      disposer();
    }
  });
  t.xterm.loadAddon(rendu);
}

function monter(t, [{ Terminal }, { FitAddon }, { WebglAddon }], demande) {
  if (zone.instances.get(t.nom) !== t) return;
  const { nom } = t;
  // Un rattachement ne lance rien : le terminal a pu finir pendant le chargement.
  const p = entreeRacine(nom);
  if (!demande && !["agy", "shell"].includes(p?.terminal.etat)) {
    abandonner(t, null);
    return;
  }
  t.element = document.createElement("div");
  t.element.className = "ecran-terminal cache";
  t.element.dataset.nom = nom;
  document.querySelector(".corps-terminal").append(t.element);
  t.xterm = new Terminal({
    cursorBlink: false,
    minimumContrastRatio: 6,
    scrollback: HISTORIQUE,
    screenReaderMode: false,
    fontFamily: variable("--police-mono"),
    fontSize: parseFloat(variable("--taille-texte")),
    theme: theme(),
    // Largeur de la barre de défilement.
    overviewRuler: { width: parseFloat(variable("--defilement")) },
    // Un lien OSC 8 ne s'ouvre pas : la fenêtre ne quitte pas l'écran.
    linkHandler: { activate() {} },
  });
  // Lu par le banc d'écran : le rendu WebGL ne met aucun texte dans le DOM.
  t.element.xterm = t.xterm;
  t.fit = new FitAddon();
  t.xterm.loadAddon(t.fit);
  // F6 reste à l'Établi ; une sortie finie, ou le bandeau de fermeture ouvert, laisse toutes les
  // touches à la page.
  t.xterm.attachCustomKeyEventHandler((evenement) => evenement.key !== "F6" && !t.fini && $("fermeture").hidden);
  t.xterm.open(t.element);
  t.xterm.textarea.setAttribute("aria-label", `saisie du terminal de ${nom}`);
  try {
    rendre(t, WebglAddon);
  } catch {
    abandonner(t, "terminal indisponible : rendu WebGL impossible");
    return;
  }
  const possibles = lignesPossibles();
  ajuster(t, lignes(possibles), false);
  t.taille = `${t.xterm.cols}×${t.xterm.rows}`;
  const ouvert = () => zone.instances.get(nom) === t;
  const ouverture = invoquer("terminal_ouvrir", {
    nom,
    canal: canal((octets) => {
      // La sortie d'une ouverture remplacée ou finie ne s'acquitte pas : elle compterait contre la
      // suivante, qui porte le même nom.
      if (!octets.length) finir(t);
      else if (ouvert() && !t.fini) {
        t.ecrit = true;
        t.xterm.write(octets, () => ouvert() && !t.fini && acquitter(nom, octets.length));
      }
    }),
    colonnes: t.xterm.cols,
    lignes: t.xterm.rows,
    rattacher: !demande,
    nouvelle: Boolean(t.nouvelle),
  });
  // Les frappes partent une à une, dans l'ordre, une fois le terminal ouvert.
  t.file = ouverture.catch(() => {});
  t.xterm.onData((saisie) => {
    t.file = t.file
      .then(() => ouvert() && !t.fini && invoquer("terminal_ecrire", { nom, texte: saisie }))
      .catch(zone.refuser("terminal"));
  });
  ouverture.then(
    () => {
      if (!ouvert() || t.fini) return;
      t.enVol = false;
      t.lance = true;
      if (t.deplier) {
        const possiblesApres = lignesPossibles();
        if (possiblesApres >= LIGNES_MIN && possiblesApres < zone.hauteur) zone.force = true;
        t.deplier = false;
      }
      disposer();
      const actif = document.activeElement;
      const libre =
        actif === document.body || $("terminal").contains(actif) || actif === $("ouvrir-terminal-3d");
      if (!demande || cleActive() !== nom || !$("fermeture").hidden || !libre) return;
      if ($("terminal").classList.contains("replie")) $("replier").focus();
      else t.xterm.focus();
    },
    (erreur) => {
      abandonner(t, "");
      zone.refuser("terminal")(erreur);
    },
  );
}

// Acquitte la sortie affichée : le cœur cesse de lire au-delà de 1 Mio non acquitté.
function acquitter(nom, octets) {
  invoquer("terminal_lu", { nom, octets }).catch(() => {});
}

// Fin du programme : la dernière sortie reste lisible jusqu'à « Fermer », sauf après une fermeture
// demandée ; le focus passe à l'en-tête.
function finir(t) {
  if (zone.instances.get(t.nom) !== t || t.fini) return;
  const dansXterm = Boolean(t.element?.contains(document.activeElement));
  const avaitLeFocus = $("terminal").contains(document.activeElement);
  t.fini = true;
  t.enVol = false;
  t.element?.classList.add("finie");
  if (t.xterm) {
    t.xterm.options.disableStdin = true;
    // Lecture seule : la tabulation va d'« Ouvrir » à « Fermer » sans s'y arrêter.
    t.xterm.textarea.tabIndex = -1;
    t.xterm.textarea.setAttribute("aria-readonly", "true");
  }
  // Fermé à la demande, ou rattachement sans terminal vivant (aucune sortie) : rien à relire.
  if (t.ferme || !t.xterm || (t.rattachement && !t.ecrit)) retirer(t);
  if (zone.confirmation === t.nom) zone.confirmation = null;
  disposer();
  const actif = document.activeElement;
  if (!avaitLeFocus || (!dansXterm && actif !== document.body && actif.offsetParent)) return;
  const suivant = [$("ouvrir-terminal"), $("fermer-terminal")].find((b) => !b.hidden) ?? pieceDeLaListe();
  suivant?.focus();
}

// « Fermer » : retire une sortie finie ; demande confirmation pour un programme qui tourne.
function fermer() {
  const cle = cleActive();
  const t = zone.instances.get(cle);
  if (t?.fini) {
    retirer(t);
    disposer();
    $("ouvrir-terminal").focus();
    return;
  }
  zone.confirmation = cle;
  disposer();
  $("annuler-terminal").focus();
}

function confirmer() {
  const nom = zone.confirmation;
  const t = zone.instances.get(nom);
  zone.confirmation = null;
  disposer();
  if (!nom) return;
  if (t) t.ferme = true;
  $("fermer-terminal").focus();
  invoquer("terminal_fermer", { nom }).catch((erreur) => {
    if (t) t.ferme = false;
    zone.refuser("terminal")(erreur);
  });
}

// Annule la confirmation de fermeture posée (Annuler, Échap).
export function annulerFermetureTerminal() {
  if (!zone.confirmation) return;
  zone.confirmation = null;
  disposer();
  $("fermer-terminal").focus();
}

function basculer() {
  if ($("replier").getAttribute("aria-disabled") === "true") return;
  const plie = $("terminal").classList.contains("replie");
  zone.replie = !plie;
  zone.force = plie;
  disposer();
  zone.noter(false);
}

// F6 hors du terminal : le terminal vivant et déplié de la pièce affichée, sinon le premier
// bouton visible de son en-tête (Ouvrir, Annuler, Déplier, Fermer).
export function allerAuTerminal() {
  const t = zone.instances.get(cleActive());
  // Vu à l'écran : ni replié, ni caché, ni sans rendu.
  if (t?.element && visible(t.element) && !t.enVol && !t.fini && !zone.confirmation) t.xterm.focus();
  else [$("ouvrir-terminal"), $("annuler-terminal"), $("replier"), $("fermer-terminal")].find(visible)?.focus();
}

// Hauteur choisie en lignes, entre 6 et `plafond` (ce qui laisse 160 px à la vue 3D).
function regler(voulu, plafond = Math.max(LIGNES_MIN, lignesPossibles())) {
  const hauteur = Math.max(LIGNES_MIN, Math.min(plafond, voulu));
  if (hauteur === zone.hauteur) return;
  zone.hauteur = hauteur;
  zone.force = false;
  disposer();
}

// ↑↓ sur la barre : une ligne de plus ou de moins que la hauteur affichée, sans effet aux bornes.
export function changerHauteur(pas) {
  const barre = $("barre");
  if (barre.hidden || barre.getAttribute("aria-disabled") === "true") return;
  const voulu = Number(barre.getAttribute("aria-valuenow")) + pas;
  if (voulu < LIGNES_MIN || voulu > Number(barre.getAttribute("aria-valuemax"))) return;
  regler(voulu);
  zone.noter(true);
}

// Barre glissée : la hauteur suit, en lignes, dans les bornes de `regler`.
function glisser(evenement) {
  const barre = $("barre");
  const c = cellule();
  if (!c || evenement.button !== 0 || barre.getAttribute("aria-disabled") === "true") return;
  evenement.preventDefault();
  barre.setPointerCapture(evenement.pointerId);
  const depart = evenement.clientY;
  const corps = document.querySelector(".corps-terminal").offsetHeight;
  const plafond = Math.max(LIGNES_MIN, lignesPossibles());
  const borner = (lignes) => Math.max(LIGNES_MIN, Math.min(plafond, lignes));
  const avant = { hauteur: zone.hauteur, force: zone.force };
  const depuis = borner(Math.round(corps / c));
  let voulu = depuis;
  const suivre = (mouvement) => {
    if (barre.getAttribute("aria-disabled") === "true") return;
    voulu = borner(Math.round((corps - (mouvement.clientY - depart)) / c));
    regler(voulu, plafond);
  };
  // La capture se perd au lâcher, à l'annulation comme quand la barre se cache. Lâchée sur sa
  // ligne de départ, elle garde la hauteur choisie.
  const lacher = () => {
    barre.removeEventListener("pointermove", suivre);
    barre.removeEventListener("lostpointercapture", lacher);
    if (voulu === depuis) {
      Object.assign(zone, avant);
      disposer();
    } else if (zone.hauteur !== avant.hauteur) zone.noter(false);
  };
  barre.addEventListener("pointermove", suivre);
  barre.addEventListener("lostpointercapture", lacher);
}

// Branche les contrôles de la zone ; `refuser` dit un refus du cœur dans la ligne des refus,
// `noter` note les préférences après un choix de hauteur ou de repli.
export function brancherTerminal(refuser, noter) {
  zone.refuser = refuser;
  zone.noter = noter;
  $("ouvrir-terminal").addEventListener("click", () => {
    if ($("ouvrir-terminal").getAttribute("aria-disabled") !== "true") ouvrirTerminal();
  });
  $("fermer-terminal").addEventListener("click", fermer);
  $("confirmer-terminal").addEventListener("click", confirmer);
  $("annuler-terminal").addEventListener("click", annulerFermetureTerminal);
  $("replier").addEventListener("click", basculer);
  $("barre").addEventListener("pointerdown", glisser);
  new ResizeObserver(disposer).observe($("zone-3d"));
}
