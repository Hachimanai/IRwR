// Écran Établi : dessine l'atelier que pousse le cœur (commande `atelier`, événement
// `affichage`), sans déduire aucun état ; tout texte venu du cœur passe par textContent.
import { adresseDeSortie, ecouter, invoquer } from "./pont.js";
import * as vue3d from "./vue3d.js";

// Commande de la skill, copiée par « + Nouvelle pièce » pour être collée dans Claude.
const COPIE = "/nouvelle-piece";
// Durée de « copié ✓ » sur le bouton (7A), en ms.
const DUREE_COPIE = 2000;
// Hauteur de fenêtre, en px, sous laquelle la trace d'un ÉCHEC reste repliée (14A).
const HAUTEUR_TRACE = 520;
// Caractères gardés de la fin de out/<nom>.log.
const FIN_DU_JOURNAL = 65536;
const BANDEAUX = {
  "en cours": "en cours",
  "dernier réussi": "dernier rendu réussi, pas la version actuelle",
  "périmé": "périmé",
};
const FILIERES = { build123d: "build123d", blender: "Blender", deux: "deux sources" };
// États d'un run : pas d'âge du rendu, et Générer se lit « Relancer » (7A).
const RUN = ["en cours", "en attente"];
const ECHECS = ["ÉCHEC", "erreur d'usage"];

const $ = (id) => document.getElementById(id);

const ecran = {
  atelier: null,
  choisie: null,
  depliees: false,
  // Vue PNG ouverte en grand à la place de la 3D, par son nom (19A).
  grande: null,
  // Adresse d'un STL que la vue 3D n'a pas pu lire.
  stlIllisible: null,
  recu: false,
  // Préférences lues : l'atelier reçu avant elles attend, la pièce à rouvrir n'est pas connue.
  pret: false,
  // Par pièce : le dernier STL, les derniers PNG et les directions des vues reçus, gardés quand
  // le cœur envoie null.
  memoire: new Map(),
  // Pièce et état de la dernière trace dessinée, et journal déjà demandé.
  trace: "",
  journal: "",
  copie: null,
  // Vue fermée par le cœur pendant que la vue en grand avait le focus : il se rend une fois
  // l'écran redessiné.
  focusARendre: null,
};

// WebGL 2, seul accepté par three.js ; la toile de sonde rend aussitôt son contexte.
function sonderWebgl() {
  try {
    const contexte = document.createElement("canvas").getContext("webgl2");
    contexte?.getExtension("WEBGL_lose_context")?.loseContext();
    return Boolean(contexte);
  } catch {
    return false;
  }
}

// Vue 3D branchée dans sa zone ; faux sans WebGL : l'iso PNG la remplace (7A).
const webgl = sonderWebgl() && vue3d.brancher(document.querySelector(".contenu-3d"));

function piece() {
  return ecran.atelier?.pieces.find((p) => p.nom === ecran.choisie) ?? null;
}

// Un texte inchangé n'est pas réécrit : la région annoncée ne se répète pas.
function texte(element, valeur) {
  const nouveau = valeur ?? "";
  if (element.textContent !== nouveau) element.textContent = nouveau;
}

// Affiche un refus d'une commande ou d'une copie, tel quel.
function refuser(quoi) {
  return (erreur) => {
    texte($("refus"), `✗ ${quoi} : ${String(erreur)}`);
    $("refus").hidden = false;
  };
}

function retenir(atelier) {
  for (const p of atelier.pieces) {
    const garde = ecran.memoire.get(p.nom) ?? {
      stl: null,
      versionStl: "",
      vues: null,
      pngs: null,
      version: "",
    };
    const a = p.affichage;
    if (a.vue_3d === "vide") {
      garde.stl = null;
      garde.vues = null;
    } else {
      if (a.stl !== null) {
        garde.stl = a.stl;
        garde.versionStl = a.fin ?? "";
      }
      if (a.vues) garde.vues = a.vues;
    }
    if (a.vues_png === "vide") garde.pngs = null;
    else if (a.pngs !== null) {
      garde.pngs = a.pngs;
      garde.version = a.fin ?? "";
    }
    ecran.memoire.set(p.nom, garde);
  }
}

function appliquer(atelier) {
  ecran.atelier = atelier;
  retenir(atelier);
  if (!atelier.pieces.some((p) => p.nom === ecran.choisie)) {
    ecran.choisie = atelier.pieces[0]?.nom ?? null;
    ecran.grande = null;
  }
  dessiner();
}

function age(fin) {
  const secondes = Math.floor((Date.now() - Date.parse(fin)) / 1000);
  if (Number.isNaN(secondes)) return "";
  if (secondes < 1) return "à l'instant";
  if (secondes < 60) return `il y a ${secondes} s`;
  if (secondes < 3600) return `il y a ${Math.floor(secondes / 60)} min`;
  if (secondes < 86400) return `il y a ${Math.floor(secondes / 3600)} h`;
  return `il y a ${Math.floor(secondes / 86400)} j`;
}

function dessinerAge() {
  const a = piece()?.affichage;
  const montre = a?.fin && !RUN.includes(a.etat);
  texte(document.querySelector("#ligne-etat .age"), montre ? ` · ${age(a.fin)}` : "");
}

function dessiner() {
  dessinerListe();
  dessinerPiece();
}

function noterPreferences() {
  invoquer("noter_preferences", {
    preferences: { derniere_piece: ecran.choisie, vues_depliees: ecran.depliees },
  }).catch(refuser("préférences"));
}

function choisir(nom) {
  ecran.choisie = nom;
  ecran.grande = null;
  $("refus").hidden = true;
  dessiner();
  noterPreferences();
}

function ligneDePiece(nom) {
  const bouton = document.createElement("button");
  bouton.type = "button";
  bouton.className = "ligne-piece";
  bouton.dataset.nom = nom;
  const symbole = document.createElement("span");
  symbole.className = "symbole";
  symbole.setAttribute("aria-hidden", "true");
  const libelle = document.createElement("span");
  libelle.className = "nom";
  const mot = document.createElement("span");
  mot.className = "lecteur";
  bouton.append(symbole, libelle, mot);
  bouton.addEventListener("click", () => choisir(bouton.dataset.nom));
  const ligne = document.createElement("li");
  ligne.append(bouton);
  return ligne;
}

function dessinerListe() {
  const liste = $("liste");
  const pieces = ecran.atelier?.pieces ?? [];
  const noms = pieces.map((p) => p.nom);
  const presents = [...liste.querySelectorAll(".ligne-piece")].map((b) => b.dataset.nom);
  // Les boutons restent en place tant que les pièces ne changent pas : le focus ne saute pas.
  if (noms.join("/") !== presents.join("/")) {
    liste.replaceChildren(...noms.map(ligneDePiece));
  }
  for (const [i, bouton] of [...liste.querySelectorAll(".ligne-piece")].entries()) {
    const p = pieces[i];
    bouton.dataset.etat = p.affichage.etat;
    bouton.title = `${p.nom} · ${p.affichage.mot}`;
    bouton.setAttribute("aria-current", String(p.nom === ecran.choisie));
    texte(bouton.querySelector(".symbole"), p.affichage.symbole);
    texte(bouton.querySelector(".nom"), p.nom);
    texte(bouton.querySelector(".lecteur"), ` ${p.affichage.mot}`);
  }
  const ecartes = ecran.atelier?.ecartes ?? [];
  $("ecartes").hidden = ecartes.length === 0;
  $("ecartes").title = "nom de pièce invalide : minuscules, chiffres et _";
  texte($("ecartes"), `écartés : ${ecartes.join(", ")}`);
}

function dessinerPiece() {
  const p = piece();
  const a = p?.affichage;
  texte($("nom-piece"), p?.nom ?? "aucune pièce");
  $("nom-piece").title = p?.nom ?? "";
  texte($("filiere"), p ? `· ${FILIERES[p.filiere] ?? p.filiere}` : "");

  const ligne = $("ligne-etat");
  if (a) ligne.dataset.etat = a.etat;
  else delete ligne.dataset.etat;
  texte(ligne.querySelector(".symbole"), a?.symbole);
  texte(ligne.querySelector(".mot"), a?.mot);
  texte(ligne.querySelector(".detail"), a?.detail ? ` · ${a.detail}` : "");
  dessinerAge();

  $("arreter").hidden = !a?.arreter;
  $("generer").disabled = !p;
  texte($("generer"), a && RUN.includes(a.etat) ? "Relancer" : "Générer");
  const bambu = $("bambu");
  bambu.disabled = !p || !ecran.atelier.bambu || !p.export;
  bambu.title = !ecran.atelier?.bambu
    ? "Bambu Studio introuvable"
    : !p?.export
      ? "pas d'export"
      : `ouvre ${p.export}`;
  $("lancement").hidden = !p?.lancement;
  texte($("lancement"), p?.lancement ? `✗ lancement impossible : ${p.lancement}` : "");

  dessinerVue3d(p);
  dessinerVues(p);
  dessinerTrace(p);
  dessinerCotes(p);
  if (ecran.focusARendre) {
    rendreLeFocus(ecran.focusARendre);
    ecran.focusARendre = null;
  }
}

function bandeau(element, mot) {
  element.hidden = !mot;
  texte(element, mot ? BANDEAUX[mot] : "");
}

// Adresse d'un fichier de out/, marquée par la fin de son run : un nouveau rendu se relit.
function adresseVersionnee(chemin, version) {
  const adresse = adresseDeSortie(ecran.atelier.sortie, chemin);
  return `${adresse}?fin=${encodeURIComponent(version)}`;
}

function adressePng(garde, vue) {
  const chemin = garde?.pngs?.find((f) => f.endsWith(`/${vue}.png`));
  return chemin ? adresseVersionnee(chemin, garde.version) : null;
}

function poserImage(image, adresse) {
  image.hidden = !adresse;
  if (!adresse) image.removeAttribute("src");
  else if (image.getAttribute("src") !== adresse) image.src = adresse;
}

// Bandeau des vues PNG : en cours, ou périmé ; un ÉCHEC montre les PNG de son run, sans bandeau.
function bandeauDesVues(marque, montre) {
  return marque === "en cours" || (montre && marque === "périmé") ? marque : null;
}

// Vue PNG ouverte en grand, à la place de la 3D, avec la marque des vues PNG ; rend vrai si
// elle est ouverte. Sans son PNG, elle se ferme.
function dessinerEnGrand(p) {
  const garde = p ? ecran.memoire.get(p.nom) : null;
  const adresse = ecran.grande ? adressePng(garde, ecran.grande) : null;
  const vignette = adresse ? $("vues").querySelector(`[data-vue="${ecran.grande}"]`) : null;
  const vueGrande = $("zone-3d").querySelector(".grand");
  if (!adresse && ecran.grande) {
    const vue = ecran.grande;
    ecran.grande = null;
    if (vueGrande.contains(document.activeElement)) ecran.focusARendre = vue;
  }
  vueGrande.hidden = !adresse;
  const image = vueGrande.querySelector(".image-grand");
  poserImage(image, adresse);
  image.alt = vignette?.querySelector("img").alt ?? "";
  image.classList.toggle("grise", p?.affichage.vues_png === "en cours");
  texte(vueGrande.querySelector(".legende-grand"), vignette?.querySelector("figcaption").textContent);
  return Boolean(adresse);
}

// Zone 3D : le STL gardé de la pièce, sa marque et les messages de 7A. Sans WebGL, l'iso PNG
// la remplace, avec la marque et le bandeau des vues PNG, comme une vue ouverte en grand.
function dessinerVue3d(p) {
  const zone = $("zone-3d");
  const marque = p?.affichage.vue_3d ?? "vide";
  const marquePng = p?.affichage.vues_png ?? "vide";
  const garde = p ? ecran.memoire.get(p.nom) : null;
  zone.dataset.marque = marque;
  zone.dataset.stl = garde?.stl ?? "";
  const stl = garde?.stl ? adresseVersionnee(garde.stl, garde.versionStl) : null;
  if (webgl) {
    vue3d.montrer(p?.nom ?? null, stl, garde?.vues?.iso_avant_droite ?? null, (erreur) => {
      const illisible = erreur ? stl : null;
      if (ecran.stlIllisible === illisible) return;
      ecran.stlIllisible = illisible;
      dessinerVue3d(piece());
    });
  }
  const repli = webgl ? null : adressePng(garde, "iso_avant_droite");
  poserImage(zone.querySelector(".repli-iso"), repli);
  const montree = webgl ? marque : marquePng;
  zone.querySelector(".contenu-3d").classList.toggle("grise", montree === "en cours");
  const enGrand = dessinerEnGrand(p);

  const illisible = Boolean(stl) && stl === ecran.stlIllisible;
  const montre = Boolean(stl) && !illisible;
  let message = "";
  if (!p) message = "aucune pièce dans pieces/";
  else if (marque === "vide") message = "jamais générée";
  else if (!webgl) message = "vue 3D indisponible (WebGL)";
  else if (illisible) message = "STL illisible : régénérer";
  else if (!montre && marque !== "en cours") message = "pas de STL : régénérer";
  zone.querySelector(".message-3d").hidden = !message || enGrand;
  texte(zone.querySelector(".texte-3d"), message);
  zone.querySelector(".generer-3d").hidden = !p || marque !== "vide";
  $("recadrer").hidden = !webgl || !montre || enGrand;
  const bandeau3d = marque === "en cours" || (montre && marque !== "nette" && marque !== "vide");
  let mot = webgl ? (bandeau3d ? marque : null) : bandeauDesVues(montree, Boolean(repli));
  if (enGrand) mot = bandeauDesVues(marquePng, true);
  bandeau(zone.querySelector(".bandeau"), mot);
}

function dessinerVues(p) {
  const section = $("vues");
  const marque = p?.affichage.vues_png ?? "vide";
  const garde = p ? ecran.memoire.get(p.nom) : null;
  section.dataset.marque = marque;
  let montre = false;
  for (const figure of section.querySelectorAll(".vignette")) {
    // Seule l'image se grise : sa légende garde son contraste.
    const image = figure.querySelector("img");
    const adresse = adressePng(garde, figure.dataset.vue);
    montre ||= Boolean(adresse);
    image.classList.toggle("grise", marque === "en cours");
    poserImage(image, adresse);
    figure.hidden = !adresse || (figure.hasAttribute("data-secondaire") && !ecran.depliees);
    const ouvrir = figure.querySelector(".ouvrir");
    ouvrir.setAttribute("aria-pressed", String(figure.dataset.vue === ecran.grande));
  }
  bandeau(section.querySelector(".bandeau"), bandeauDesVues(marque, montre));
  const plus = $("plus-de-vues");
  plus.hidden = !montre;
  plus.setAttribute("aria-expanded", String(ecran.depliees));
  texte(plus, ecran.depliees ? "−6 vues" : "+6 vues");
}

function compte(n) {
  return n === 1 ? "1 écart" : `${n} écarts`;
}

function dessinerTrace(p) {
  const trace = $("trace");
  const a = p?.affichage;
  const visible = Boolean(a && (a.log || a.message || a.ecarts.length));
  trace.hidden = !visible;
  if (!visible) {
    ecran.trace = "";
    return;
  }
  const cle = `${p.nom}|${a.etat}|${a.fin ?? ""}`;
  if (cle !== ecran.trace) {
    ecran.trace = cle;
    ecran.journal = "";
    texte(trace.querySelector(".journal"), "");
    trace.open = ECHECS.includes(a.etat) && window.innerHeight >= HAUTEUR_TRACE;
  }
  const resume = a.ecarts.length ? `${compte(a.ecarts.length)} · trace` : "trace";
  texte(trace.querySelector(".resume"), resume);
  const message = trace.querySelector(".message");
  message.hidden = !a.message;
  texte(message, a.message);
  trace.querySelector(".ecarts").replaceChildren(
    ...a.ecarts.map((ecart) => {
      const ligne = document.createElement("li");
      ligne.dataset.etat = ecart.niveau;
      const niveau = document.createElement("span");
      niveau.className = "niveau";
      texte(niveau, ecart.niveau);
      ligne.append(niveau, document.createTextNode(` : ${ecart.message}`));
      return ligne;
    }),
  );
  lireJournal();
}

// Lit la fin de out/<nom>.log par le protocole asset, quand la trace est dépliée ; relue à
// chaque dépli.
function lireJournal() {
  const trace = $("trace");
  const p = piece();
  const log = p?.affichage.log;
  const journal = trace.querySelector(".journal");
  if (!trace.open || !log) {
    if (!log) texte(journal, "");
    return;
  }
  const cle = ecran.trace;
  if (ecran.journal === cle) return;
  ecran.journal = cle;
  fetch(adresseDeSortie(ecran.atelier.sortie, log), { cache: "no-store" })
    .then((reponse) => {
      if (!reponse.ok) throw new Error(`${reponse.status}`);
      return reponse.text();
    })
    .then(
      (lu) => ecran.trace === cle && texte(journal, lu.slice(-FIN_DU_JOURNAL)),
      (erreur) => ecran.trace === cle && texte(journal, `trace illisible : ${String(erreur)}`),
    );
}

function dessinerCotes(p) {
  const liste = $("cotes");
  if (!p?.cotes) {
    const vide = document.createElement("dd");
    texte(vide, p ? "cotes illisibles" : "");
    liste.replaceChildren(vide);
    return;
  }
  liste.replaceChildren(
    ...p.cotes.cotes.flatMap((cote) => {
      const nom = document.createElement("dt");
      texte(nom, cote.nom);
      const valeur = document.createElement("dd");
      texte(valeur, cote.texte);
      if (!cote.litterale) {
        valeur.className = "calculee";
        valeur.title = cote.texte;
      }
      return [nom, valeur];
    }),
  );
}

// Ouvre une vue PNG en grand à la place de la 3D, à sa taille réelle (19A).
function ouvrirEnGrand(vue) {
  ecran.grande = vue;
  dessinerPiece();
  // Chaque vue s'ouvre par son coin haut gauche, pas au défilement de la précédente.
  $("zone-3d").querySelector(".cadre-grand").scrollTo(0, 0);
  $("retour-3d").focus();
}

// Rend le focus à la vignette de la vue `vue` ; repliée ou sans PNG, à « +6 vues », sinon à
// Générer.
function rendreLeFocus(vue) {
  const candidats = [
    document.querySelector(`.vignette[data-vue="${vue}"] .ouvrir`),
    $("plus-de-vues"),
    $("generer"),
  ];
  candidats.find((element) => element?.offsetParent)?.focus();
}

// Revient à la 3D ; le focus retourne à la vignette qui avait ouvert la vue.
function fermerEnGrand() {
  const vue = ecran.grande;
  ecran.grande = null;
  dessinerPiece();
  rendreLeFocus(vue);
}

function generer() {
  const p = piece();
  if (!p) return;
  $("refus").hidden = true;
  invoquer("generer", { nom: p.nom }).catch(refuser("Générer"));
}

function brancher() {
  $("generer").addEventListener("click", generer);
  document.querySelector(".generer-3d").addEventListener("click", generer);
  $("arreter").addEventListener("click", () => {
    $("refus").hidden = true;
    invoquer("arreter", { nom: ecran.choisie }).catch(refuser("Arrêter"));
  });
  $("bambu").addEventListener("click", () => {
    $("refus").hidden = true;
    invoquer("ouvrir_bambu", { nom: ecran.choisie }).catch(refuser("Bambu Studio"));
  });
  const nouvelle = $("nouvelle");
  nouvelle.addEventListener("click", () => {
    // Sans presse-papiers (contexte non sûr), l'erreur passe aussi par le refus.
    Promise.resolve()
      .then(() => navigator.clipboard.writeText(COPIE))
      .then(() => {
        clearTimeout(ecran.copie);
        texte(nouvelle, "copié ✓");
        ecran.copie = setTimeout(() => texte(nouvelle, "+ Nouvelle pièce"), DUREE_COPIE);
      }, refuser("copie"));
  });
  $("recadrer").addEventListener("click", vue3d.recadrer);
  $("plus-de-vues").addEventListener("click", () => {
    ecran.depliees = !ecran.depliees;
    dessinerVues(piece());
    if (ecran.choisie) noterPreferences();
  });
  for (const figure of document.querySelectorAll(".vignette")) {
    figure.querySelector(".ouvrir").addEventListener("click", () => ouvrirEnGrand(figure.dataset.vue));
  }
  $("retour-3d").addEventListener("click", fermerEnGrand);
  document.addEventListener("keydown", (evenement) => {
    if (evenement.key === "Escape" && ecran.grande) {
      evenement.preventDefault();
      fermerEnGrand();
    }
  });
  $("trace").addEventListener("toggle", () => {
    ecran.journal = "";
    lireJournal();
  });
  setInterval(dessinerAge, 1000);
}

function recevoir(atelier) {
  if (!ecran.recu) {
    ecran.recu = true;
    invoquer("tracer_ecran", { etape: "recu" }).catch(refuser("trace"));
  }
  if (ecran.pret) appliquer(atelier);
  else ecran.atelier = atelier;
}

// Écoute d'abord, lit les préférences, puis demande l'atelier : un événement arrivé
// entre-temps l'emporte. Des préférences illisibles n'empêchent pas de dessiner.
async function demarrer() {
  brancher();
  try {
    await ecouter("affichage", recevoir);
    const preferences = await invoquer("preferences").catch((erreur) => {
      refuser("préférences")(erreur);
      return null;
    });
    ecran.depliees = preferences?.vues_depliees ?? false;
    if (preferences?.derniere_piece) ecran.choisie = preferences.derniere_piece;
    ecran.pret = true;
    invoquer("tracer_ecran", { etape: "ecoute" }).catch(refuser("trace"));
    const atelier = await invoquer("atelier");
    appliquer(ecran.recu ? ecran.atelier : atelier);
  } catch (erreur) {
    refuser("démarrage")(erreur);
  } finally {
    document.body.dataset.pret = "oui";
  }
}

demarrer();
