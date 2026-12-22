// Écran Établi : dessine l'atelier que pousse le cœur (commande `atelier`, événement
// `affichage`), sans déduire aucun état ; tout texte venu du cœur passe par textContent.
import { adresseDeSortie, ecouter, invoquer } from "./pont.js";
import {
  allerAuTerminal,
  annulerFermetureTerminal,
  brancherTerminal,
  changerHauteur,
  deplierTerminalSiReplie,
  dessinerTerminal,
  ouvrirTerminal,
  reglagesTerminal,
  retenirReglagesTerminal,
} from "./terminal.js";
import * as vue3d from "./vue3d.js";

// Motif et borne des noms de pièce, alignés sur `inventaire::nom_valide` et `inventaire::NOM_MAX`.
const NOM_PIECE = /^[a-z][a-z0-9_]*$/;
const NOM_MAX = 64;
// Hauteur de fenêtre, en px, sous laquelle la trace d'un ÉCHEC reste repliée.
const HAUTEUR_TRACE = 520;
// Caractères gardés de la fin de out/<nom>.log.
const FIN_DU_JOURNAL = 65536;
// Durée du ✓ à droite d'un champ de cote après une écriture réussie, en ms.
const DUREE_COCHE = 1000;
// Pause après le dernier pas de ↑↓ avant de noter la pièce affichée, en ms.
const DELAI_DE_NOTE = 300;
// Début du refus d'`ecrire_cote` quand le fichier a changé depuis sa lecture : le champ se relit.
const MODIFIE_AILLEURS = "modifié ailleurs";
const FILIERES = { build123d: "build123d", blender: "Blender", deux: "deux sources" };

const $ = (id) => document.getElementById(id);

const ecran = {
  atelier: null,
  revision: 0,
  choisie: null,
  // Dernière pièce notée, gardée quand la pièce affichée a disparu de l'inventaire.
  notee: null,
  depliees: false,
  // Vue PNG ouverte en grand à la place de la 3D, par son nom.
  grande: null,
  // Adresse d'un STL que la vue 3D n'a pas pu lire.
  stlIllisible: null,
  recu: false,
  // Préférences lues : l'atelier reçu avant elles attend, la pièce à rouvrir n'est pas connue.
  pret: false,
  // Par pièce : le STL et les PNG (en `blob:`) que l'écran a vraiment chargés, et les directions
  // des vues ; montrés quand le cœur envoie null.
  memoire: new Map(),
  // Pièce et état de la dernière trace dessinée, et journal déjà demandé.
  trace: "",
  journal: "",
  formulaire: { ouvert: false, enVol: false, touche: false, erreur: "" },
  // Vue fermée par le cœur pendant que la vue en grand avait le focus : il se rend une fois
  // l'écran redessiné.
  focusARendre: null,
  // Note des préférences attendue après les pas de ↑↓.
  noteDifferee: null,
  // Écriture envoyée par la sortie d'un champ de cote depuis le dernier appui de souris.
  ecritureALaSortie: null,
  // Les écritures de cote partent une à une, chacune sur l'empreinte laissée par la précédente.
  fileEcritures: Promise.resolve(),
  // Demandes d'écriture qui attendent leur tour dans la file.
  demandesEnFile: new Set(),
  // Élément qui avait le focus avant le bandeau de fermeture : Annuler le lui rend.
  focusAvantFermeture: null,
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

// Vue 3D branchée dans sa zone ; faux sans WebGL : l'iso PNG la remplace.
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

// La mémoire de la pièce `nom` : STL chargé (chemin et jeton), PNG chargés par vue, directions.
function memoireDe(nom) {
  if (!ecran.memoire.has(nom)) {
    ecran.memoire.set(nom, { stl: null, pngs: new Map(), jetonPngs: null, vues: null });
  }
  return ecran.memoire.get(nom);
}

// Sous la marque `vide`, la mémoire de la pièce s'efface ; les PNG gardés sont ceux du dernier run
// qui en a rendu.
function retenir(atelier) {
  for (const p of atelier.pieces) {
    const garde = memoireDe(p.nom);
    const a = p.affichage;
    if (a.vue_3d === "vide") {
      garde.stl = null;
      garde.vues = null;
    } else if (a.vues) {
      garde.vues = a.vues;
    }
    if (a.vues_png === "vide" || (a.pngs !== null && a.jeton !== garde.jetonPngs)) {
      oublierPngs(garde);
      garde.jetonPngs = a.vues_png === "vide" ? null : a.jeton;
    }
  }
}

function appliquer(atelier) {
  const revision = atelier.revision ?? 0;
  if (revision < ecran.revision) return;
  ecran.revision = revision;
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

// Temps écoulé depuis `debut`, en minutes et secondes : « 1:05 ».
function chrono(debut) {
  const secondes = Math.max(0, Math.floor((Date.now() - Date.parse(debut)) / 1000));
  if (Number.isNaN(secondes)) return "";
  return `${Math.floor(secondes / 60)}:${String(secondes % 60).padStart(2, "0")}`;
}

// Hors de la région annoncée : le chrono d'un run, sinon l'âge du rendu.
function dessinerAge() {
  const a = piece()?.affichage;
  let valeur = "";
  if (a?.chrono) valeur = chrono(a.chrono);
  else if (a?.age) valeur = age(a.age);
  const element = document.querySelector("#ligne-etat .age");
  element.classList.toggle("chiffres", Boolean(a?.chrono));
  texte(element, valeur ? ` · ${valeur}` : "");
}

function dessiner() {
  dessinerListe();
  dessinerPiece();
  dessinerTerminal(ecran.atelier?.pieces ?? [], ecran.choisie);
}


// Pièce à noter : l'affichée ; disparue, hors de l'inventaire, la dernière notée si elle y est encore.
function pieceANoter() {
  if (!piece()?.disparue) return ecran.choisie;
  const presente = ecran.atelier?.pieces.some((p) => p.nom === ecran.notee && !p.disparue);
  return presente ? ecran.notee : null;
}

// Note les préférences, tout de suite ou, `differee`, après 300 ms sans nouvel appel.
function noterPreferences(differee = false) {
  clearTimeout(ecran.noteDifferee);
  if (differee) {
    ecran.noteDifferee = setTimeout(noterPreferences, DELAI_DE_NOTE);
    return;
  }
  ecran.notee = pieceANoter();
  invoquer("noter_preferences", {
    preferences: { derniere_piece: ecran.notee, vues_depliees: ecran.depliees, ...reglagesTerminal() },
  }).catch(refuser("préférences"));
}

// Affiche la pièce `nom` et la note, tout de suite ou, en parcourant la liste, une fois le
// parcours arrêté. Une pièce disparue ne se note pas.
function choisir(nom, differee = false) {
  ecran.choisie = nom;
  ecran.grande = null;
  $("refus").hidden = true;
  dessiner();
  if (!piece()?.disparue) noterPreferences(differee);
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
  const disparue = document.createElement("span");
  disparue.className = "disparue";
  const pastille = document.createElement("span");
  pastille.className = "pastille";
  pastille.setAttribute("aria-hidden", "true");
  pastille.textContent = "●";
  bouton.append(symbole, libelle, disparue, pastille, mot);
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
    bouton.title = [p.nom, p.disparue && p.terminal.message, p.affichage.mot].filter(Boolean).join(" · ");
    bouton.setAttribute("aria-current", String(p.nom === ecran.choisie));
    // Un seul arrêt de tabulation pour la liste : la pièce affichée ; ↑↓ passent aux autres.
    bouton.tabIndex = p.nom === ecran.choisie ? 0 : -1;
    texte(bouton.querySelector(".symbole"), p.affichage.symbole);
    texte(bouton.querySelector(".nom"), p.nom);
    // Pièce disparue : le message du cœur, en clair ; terminal vivant : ● et son mot.
    texte(bouton.querySelector(".disparue"), p.disparue ? p.terminal.message : "");
    bouton.querySelector(".pastille").hidden = !p.terminal.pastille;
    texte(
      bouton.querySelector(".lecteur"),
      ` ${p.affichage.mot}${p.terminal.pastille ? ", terminal ouvert" : ""}`,
    );
  }
  const ecartes = ecran.atelier?.ecartes ?? [];
  $("ecartes").hidden = ecartes.length === 0;
  $("ecartes").title = "nom de pièce invalide : minuscules, chiffres et _";
  texte($("ecartes"), `écartés : ${ecartes.join(", ")}`);
  if (ecran.formulaire.ouvert && !ecran.formulaire.enVol) mettreAJourFormulaire();
}

function validerNom(nom) {
  if (!nom) return { valide: false, message: ecran.formulaire.touche ? "nom requis" : "" };
  if (nom.length > NOM_MAX) return { valide: false, message: `${NOM_MAX} caractères au plus` };
  if (!NOM_PIECE.test(nom)) return { valide: false, message: "minuscules, chiffres et _" };
  const existante = ecran.atelier?.pieces.find((p) => p.nom === nom);
  if (existante) {
    return {
      valide: false,
      message: existante.disparue ? "un terminal porte encore ce nom" : "déjà existante",
    };
  }
  return { valide: true, message: "" };
}

function mettreAJourFormulaire() {
  const champ = $("nom-nouvelle");
  const { valide, message } = validerNom(champ.value);
  const erreur = ecran.formulaire.erreur || message;
  const alerte = $("erreur-nouvelle");
  texte(alerte, erreur);
  alerte.hidden = !erreur;
  if (erreur) champ.setAttribute("aria-invalid", "true");
  else champ.removeAttribute("aria-invalid");
  $("creer-nouvelle").setAttribute("aria-disabled", String(ecran.formulaire.enVol || !valide));
  $("annuler-nouvelle").setAttribute("aria-disabled", String(ecran.formulaire.enVol));
}

function verrouillerFormulaire(enVol) {
  ecran.formulaire.enVol = enVol;
  const champ = $("nom-nouvelle");
  const formulaire = $("formulaire-nouvelle");
  if (enVol && formulaire.contains(document.activeElement)) $("creer-nouvelle").focus();
  champ.disabled = enVol;
  for (const radio of formulaire.querySelectorAll('input[name="filiere-nouvelle"]')) {
    radio.disabled = enVol;
  }
  $("creer-nouvelle").setAttribute("aria-disabled", String(enVol || !validerNom(champ.value).valide));
  $("annuler-nouvelle").setAttribute("aria-disabled", String(enVol));
}

function ouvrirFormulaire() {
  ecran.formulaire.ouvert = true;
  ecran.formulaire.enVol = false;
  ecran.formulaire.touche = false;
  ecran.formulaire.erreur = "";
  const champ = $("nom-nouvelle");
  champ.value = "";
  champ.disabled = false;
  const defaut = document.querySelector('input[name="filiere-nouvelle"][value="build123d"]');
  if (defaut) defaut.checked = true;
  for (const radio of $("formulaire-nouvelle").querySelectorAll('input[name="filiere-nouvelle"]')) {
    radio.disabled = false;
  }
  $("nouvelle").hidden = true;
  $("formulaire-nouvelle").hidden = false;
  mettreAJourFormulaire();
  champ.focus();
}

function fermerFormulaire(rendreFocus = true) {
  if (ecran.formulaire.enVol) return;
  const formulaire = $("formulaire-nouvelle");
  if (formulaire.contains(document.activeElement)) document.activeElement.blur();
  ecran.formulaire.ouvert = false;
  ecran.formulaire.touche = false;
  ecran.formulaire.erreur = "";
  formulaire.hidden = true;
  $("nouvelle").hidden = false;
  if (rendreFocus && $("fermeture").hidden) $("nouvelle").focus();
}

function soumettreFormulaire() {
  if (ecran.formulaire.enVol) return;
  ecran.formulaire.touche = true;
  ecran.formulaire.erreur = "";
  const nom = $("nom-nouvelle").value;
  if (!validerNom(nom).valide) {
    mettreAJourFormulaire();
    return;
  }
  const filiere =
    document.querySelector('input[name="filiere-nouvelle"]:checked')?.value ?? "build123d";
  verrouillerFormulaire(true);
  invoquer("creer_piece", { nom, filiere }).then(
    (atelier) => {
      ecran.formulaire.enVol = false;
      fermerFormulaire(false);
      if ((atelier.revision ?? 0) > ecran.revision) {
        ecran.revision = atelier.revision ?? 0;
        ecran.atelier = atelier;
        retenir(atelier);
      }
      const presente = ecran.atelier?.pieces.find((p) => p.nom === nom) ?? null;
      const autreFenetre = presente?.terminal.etat === "autre fenêtre";
      if (presente) {
        ecran.choisie = nom;
        ecran.grande = null;
        $("refus").hidden = true;
        if (!autreFenetre) deplierTerminalSiReplie();
        noterPreferences();
      }
      dessiner();
      if (!presente) return;
      if (autreFenetre) {
        if ($("fermeture").hidden) {
          document.querySelector(`.ligne-piece[data-nom="${nom}"]`)?.focus();
        }
      } else {
        ouvrirTerminal(nom, true, { nouvelle: true });
      }
    },
    (erreur) => {
      ecran.formulaire.erreur = String(erreur);
      verrouillerFormulaire(false);
      mettreAJourFormulaire();
      if ($("fermeture").hidden) $("nom-nouvelle").focus();
    },
  );
}

function dessinerPiece() {
  const p = piece();
  const a = p?.affichage;
  texte($("nom-piece"), p?.nom ?? "aucune pièce");
  $("nom-piece").title = p?.nom ?? "";
  texte($("filiere"), p?.filiere ? `· ${FILIERES[p.filiere] ?? p.filiere}` : "");

  const ligne = $("ligne-etat");
  if (a) ligne.dataset.etat = a.etat;
  else delete ligne.dataset.etat;
  texte(ligne.querySelector(".nom-annonce"), p ? `${p.nom} : ` : "");
  texte(ligne.querySelector(".symbole"), a?.symbole);
  texte(ligne.querySelector(".mot"), a?.mot);
  texte(ligne.querySelector(".detail"), a?.detail ? ` · ${a.detail}` : "");
  dessinerAge();

  // Arrêter caché sous le focus : le focus passe à la ligne d'état.
  if (!a?.arreter && document.activeElement === $("arreter")) ligne.focus();
  $("arreter").hidden = !a?.arreter;
  $("generer").disabled = !a?.generer;
  texte($("generer"), a?.relancer ? "Relancer" : "Générer");
  // Grisé mais focalisable : sa raison se lit au clavier par aria-describedby.
  const raison = !ecran.atelier?.bambu
    ? "Bambu Studio introuvable"
    : !p?.export
      ? "pas d'export"
      : null;
  $("bambu").setAttribute("aria-disabled", String(Boolean(raison)));
  $("bambu").title = raison ?? `ouvre ${p.export}`;
  texte($("raison-bambu"), raison);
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

// Pose le bandeau `b` décidé par le cœur sur une vue montrée, ou même vide s'il le dit.
function bandeau(element, b, montre) {
  const mot = b && (b.meme_vide || montre) ? b.texte : "";
  element.hidden = !mot;
  texte(element, mot);
}

// Adresse d'un fichier de out/, marquée par le jeton de son run : un nouveau rendu se relit.
function adresseVersionnee(chemin, jeton) {
  const adresse = adresseDeSortie(ecran.atelier.sortie, chemin);
  return `${adresse}?jeton=${encodeURIComponent(jeton ?? "")}`;
}

// STL à montrer (chemin et jeton) : celui du dernier rendu, sinon le dernier chargé.
function stlMontre(p) {
  const a = p?.affichage;
  if (!a || a.vue_3d === "vide") return null;
  if (a.stl) return { chemin: a.stl, jeton: a.jeton };
  return ecran.memoire.get(p.nom)?.stl ?? null;
}

// Adresse du PNG de la vue `vue` : celui du dernier rendu, sinon le dernier chargé.
function adressePng(p, vue) {
  const a = p?.affichage;
  if (!a || a.vues_png === "vide") return null;
  if (!a.pngs) return ecran.memoire.get(p.nom)?.pngs.get(vue) ?? null;
  const chemin = a.pngs.find((f) => f.endsWith(`/${vue}.png`));
  return chemin ? adresseVersionnee(chemin, a.jeton) : null;
}

// Montre le PNG `adresse` de la vue `vue` de la pièce `nom` ; chargé, il entre en mémoire.
function poserImage(image, adresse, nom = "", vue = "") {
  image.hidden = !adresse;
  image.dataset.pngPiece = nom;
  image.dataset.pngVue = vue;
  if (!adresse) image.removeAttribute("src");
  else if (image.getAttribute("src") !== adresse) image.src = adresse;
}

// Libère les PNG gardés de la pièce : leurs URL `blob:` ne servent plus.
function oublierPngs(garde) {
  for (const adresse of garde.pngs.values()) URL.revokeObjectURL(adresse);
  garde.pngs.clear();
}

// Un PNG chargé du dernier rendu est gardé en mémoire (`blob:`) : il reste montrable quand un run
// vide out/<nom>/, quel que soit le cache de la webview.
async function noterPng(image) {
  const { pngPiece: nom, pngVue: vue } = image.dataset;
  const adresse = image.getAttribute("src");
  if (!nom || !vue || !adresse) return;
  const garde = memoireDe(nom);
  const jeton = garde.jetonPngs;
  if (!adresse.endsWith(`?jeton=${encodeURIComponent(jeton ?? "")}`)) return;
  let contenu;
  try {
    const reponse = await fetch(adresse);
    if (!reponse.ok) return;
    contenu = await reponse.blob();
  } catch {
    return;
  }
  // Un autre rendu arrivé pendant la lecture : ce PNG n'est plus le dernier.
  if (garde.jetonPngs !== jeton) return;
  const ancienne = garde.pngs.get(vue);
  garde.pngs.set(vue, URL.createObjectURL(contenu));
  if (ancienne) URL.revokeObjectURL(ancienne);
}

// Vue PNG ouverte en grand, à la place de la 3D, avec la marque des vues PNG ; rend vrai si
// elle est ouverte. Sans son PNG, elle se ferme.
function dessinerEnGrand(p) {
  const adresse = ecran.grande ? adressePng(p, ecran.grande) : null;
  const vignette = adresse ? $("vues").querySelector(`[data-vue="${ecran.grande}"]`) : null;
  const vueGrande = $("zone-3d").querySelector(".grand");
  if (!adresse && ecran.grande) {
    const vue = ecran.grande;
    ecran.grande = null;
    if (vueGrande.contains(document.activeElement)) ecran.focusARendre = vue;
  }
  vueGrande.hidden = !adresse;
  const image = vueGrande.querySelector(".image-grand");
  poserImage(image, adresse, p?.nom, ecran.grande);
  image.alt = vignette?.querySelector("img").alt ?? "";
  image.classList.toggle("grise", p?.affichage.vues_png === "en cours");
  texte(vueGrande.querySelector(".legende-grand"), vignette?.querySelector("figcaption").textContent);
  return Boolean(adresse);
}

// Zone 3D : le STL de la pièce, sa marque et ses messages ; sans WebGL, l'iso PNG la remplace,
// marquée comme une vue PNG en grand.
function dessinerVue3d(p) {
  const zone = $("zone-3d");
  const a = p?.affichage;
  const marque = a?.vue_3d ?? "vide";
  const marquePng = a?.vues_png ?? "vide";
  const garde = p ? ecran.memoire.get(p.nom) : null;
  const montre3d = stlMontre(p);
  zone.dataset.marque = marque;
  zone.dataset.stl = montre3d?.chemin ?? "";
  const stl = montre3d ? adresseVersionnee(montre3d.chemin, montre3d.jeton) : null;
  if (webgl) {
    vue3d.montrer(p?.nom ?? null, stl, garde?.vues?.iso_avant_droite ?? null, (erreur) => {
      // Seul un STL que la vue 3D a lu se remontre quand un run vide out/<nom>/.
      if (!erreur && p) memoireDe(p.nom).stl = montre3d;
      const illisible = erreur ? stl : null;
      if (ecran.stlIllisible === illisible) return;
      ecran.stlIllisible = illisible;
      dessinerVue3d(piece());
    });
  }
  const repli = webgl ? null : adressePng(p, "iso_avant_droite");
  poserImage(zone.querySelector(".repli-iso"), repli, p?.nom, "iso_avant_droite");
  const montree = webgl ? marque : marquePng;
  zone.querySelector(".contenu-3d").classList.toggle("grise", montree === "en cours");
  const enGrand = dessinerEnGrand(p);

  const illisible = Boolean(stl) && stl === ecran.stlIllisible;
  const montre = Boolean(stl) && !illisible;
  let message = "";
  if (!p) message = "aucune pièce dans pieces/";
  else if (marque === "vide") message = "jamais générée";
  else if (!webgl) message = "vue 3D indisponible (WebGL)";
  else if (illisible) message = a.generer ? "STL illisible : régénérer" : "STL illisible";
  else if (!montre && marque !== "en cours") message = a.generer ? "pas de STL : régénérer" : "pas de STL";
  zone.querySelector(".message-3d").hidden = !message || enGrand;
  texte(zone.querySelector(".texte-3d"), message);
  zone.querySelector(".generer-3d").hidden = !a?.generer || marque !== "vide";
  $("recadrer").hidden = !webgl || !montre || enGrand;
  if (enGrand) bandeau(zone.querySelector(".bandeau"), a?.bandeau_png, true);
  else if (webgl) bandeau(zone.querySelector(".bandeau"), a?.bandeau_3d, montre);
  else bandeau(zone.querySelector(".bandeau"), a?.bandeau_png, Boolean(repli));
}

function dessinerVues(p) {
  const section = $("vues");
  const marque = p?.affichage.vues_png ?? "vide";
  section.dataset.marque = marque;
  let montre = false;
  for (const figure of section.querySelectorAll(".vignette")) {
    // Seule l'image se grise : sa légende garde son contraste.
    const image = figure.querySelector("img");
    const adresse = adressePng(p, figure.dataset.vue);
    const depliee = !figure.hasAttribute("data-secondaire") || ecran.depliees;
    montre ||= Boolean(adresse);
    image.classList.toggle("grise", marque === "en cours");
    // Une vue repliée ne se charge pas.
    poserImage(image, depliee ? adresse : null, p?.nom, figure.dataset.vue);
    figure.hidden = !adresse || !depliee;
    const ouvrir = figure.querySelector(".ouvrir");
    ouvrir.setAttribute("aria-pressed", String(figure.dataset.vue === ecran.grande));
  }
  bandeau(section.querySelector(".bandeau"), p?.affichage.bandeau_png, montre);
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
  const cle = `${p.nom}|${a.etat}|${a.jeton ?? ""}`;
  if (cle !== ecran.trace) {
    ecran.trace = cle;
    ecran.journal = "";
    texte(trace.querySelector(".journal"), "");
    trace.open = a.trace_ouverte && window.innerHeight >= HAUTEUR_TRACE;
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

// Champ d'une cote littérale : écrit à Entrée ou à la sortie du champ, remis par Échap.
function champDeCote(rang) {
  const nom = document.createElement("dt");
  const etiquette = document.createElement("label");
  etiquette.htmlFor = `cote-${rang}`;
  nom.append(etiquette);
  const valeur = document.createElement("dd");
  const champ = document.createElement("input");
  champ.id = `cote-${rang}`;
  champ.className = "champ-cote";
  champ.type = "text";
  champ.inputMode = "decimal";
  champ.autocomplete = "off";
  champ.spellcheck = false;
  champ.title = "Entrée : écrire · Échap : remettre";
  champ.setAttribute("aria-describedby", `retour-${rang}`);
  const retour = document.createElement("span");
  retour.id = `retour-${rang}`;
  retour.className = "retour-cote";
  retour.setAttribute("aria-live", "polite");
  champ.addEventListener("input", () => {
    // La lecture vue au début de la saisie : l'écriture la redemande telle quelle.
    if (!champ.depart) {
      const p = piece();
      champ.depart = { nom: p.nom, empreinte: p.cotes.empreinte };
    }
    champ.removeAttribute("aria-invalid");
    poserRetour(retour, "");
  });
  champ.addEventListener("blur", () => {
    // Quitté pendant son écriture : Générer attend la réponse de celle-ci.
    ecran.ecritureALaSortie = ecrireCote(champ, true) ?? (champ.enVol ? champ.ecriture : null);
  });
  valeur.append(champ, retour);
  return [nom, valeur];
}

function calculee() {
  const nom = document.createElement("dt");
  const valeur = document.createElement("dd");
  valeur.className = "calculee";
  return [nom, valeur];
}

// Saisies en cours des champs de la liste, par constante, avec le champ qui a le focus.
function saisiesEnCours(liste) {
  const saisies = new Map();
  for (const champ of liste.querySelectorAll(".champ-cote")) {
    if (!champ.depart) continue;
    saisies.set(champ.cote.nom, {
      valeur: champ.value,
      depart: champ.depart,
      refusee: champ.getAttribute("aria-invalid") === "true",
      raison: champ.nextElementSibling.textContent,
      enVol: Boolean(champ.enVol),
      aReprendre: Boolean(champ.aReprendre),
      focus: document.activeElement === champ,
    });
  }
  return saisies;
}

// Les cotes restent en place tant que la pièce et ses constantes ne changent pas ; une liste
// refaite pour la même pièce garde les saisies en cours.
function dessinerCotes(p) {
  const liste = $("cotes");
  if (!p?.cotes) {
    const vide = document.createElement("dd");
    texte(vide, p ? "cotes illisibles" : "");
    liste.replaceChildren(vide);
    liste.dataset.cle = "";
    return;
  }
  const cotes = p.cotes.cotes;
  const cle = [p.nom, ...cotes.map((c) => `${c.nom}:${c.ligne}:${c.litterale}`)].join("/");
  let saisies = new Map();
  if (liste.dataset.cle !== cle) {
    if (liste.dataset.piece === p.nom) {
      saisies = saisiesEnCours(liste);
      // Les saisies passent aux nouveaux champs : retiré, l'ancien n'écrit rien en perdant le focus.
      for (const ancien of liste.querySelectorAll(".champ-cote")) ancien.depart = null;
    }
    liste.dataset.cle = cle;
    liste.dataset.piece = p.nom;
    liste.replaceChildren(...cotes.flatMap((c, rang) => (c.litterale ? champDeCote(rang) : calculee())));
  }
  const termes = liste.querySelectorAll("dt");
  const valeurs = liste.querySelectorAll("dd");
  for (const [rang, cote] of cotes.entries()) {
    const etiquette = termes[rang].querySelector("label") ?? termes[rang];
    texte(etiquette, cote.nom);
    const champ = valeurs[rang].querySelector(".champ-cote");
    if (!champ) {
      // Constante calculée : son expression, en gris et en infobulle, non éditable.
      texte(valeurs[rang], cote.texte);
      valeurs[rang].title = cote.texte;
      continue;
    }
    champ.cote = cote;
    const saisie = saisies.get(cote.nom);
    if (saisie) {
      champ.value = saisie.valeur;
      champ.depart = saisie.depart;
      if (saisie.refusee) {
        champ.setAttribute("aria-invalid", "true");
        poserRetour(champ.nextElementSibling, saisie.raison);
      }
      if (saisie.focus) champ.focus();
      // Tapée pendant une écriture du champ remplacé, déjà quittée ou validée : elle part à sa
      // suite.
      if (saisie.enVol && (!saisie.focus || saisie.aReprendre)) ecrireCote(champ, !saisie.focus);
    } else if (!champ.depart && !champ.enVol && champ.value !== cote.texte) {
      champ.value = cote.texte;
    }
  }
}

// Un champ modifié : une saisie commencée dont la valeur n'est plus celle du fichier.
function modifie(champ) {
  return Boolean(champ.depart) && champ.value !== champ.cote.texte;
}

// Le retour à droite d'un champ : un message, ou le ✓ quand `coche` est vrai.
function poserRetour(retour, message, coche = false) {
  clearTimeout(retour.minuterie);
  if (!coche) {
    texte(retour, message);
    return;
  }
  const symbole = document.createElement("span");
  symbole.setAttribute("aria-hidden", "true");
  symbole.textContent = "✓";
  const lu = document.createElement("span");
  lu.className = "lecteur";
  lu.textContent = "écrite";
  retour.replaceChildren(symbole, lu);
  retour.minuterie = setTimeout(() => retour.replaceChildren(), DUREE_COCHE);
}

// Remet la valeur du fichier, sans rien écrire.
function remettre(champ) {
  champ.depart = null;
  champ.value = champ.cote.texte;
  champ.removeAttribute("aria-invalid");
  poserRetour(champ.nextElementSibling, "");
}

// Écrit la saisie d'un champ ; la surveillance relance. Une saisie refusée repart par Entrée ou
// une frappe, pas à la sortie. Rend la promesse de l'écriture, ou null.
function ecrireCote(champ, sortie = false) {
  const depart = champ.depart;
  if (!depart) return null;
  if (champ.enVol) {
    // Entrée pendant l'écriture : la nouvelle saisie part dès la réponse.
    if (!sortie) champ.aReprendre = true;
    return null;
  }
  if (sortie && champ.getAttribute("aria-invalid") === "true") return null;
  const retour = champ.nextElementSibling;
  const demande = {
    nom: depart.nom,
    constante: champ.cote.nom,
    ligne: champ.cote.ligne,
    empreinte: depart.empreinte,
    saisie: champ.value,
  };
  // Une frappe pendant l'écriture ouvre une nouvelle saisie.
  champ.depart = null;
  champ.enVol = true;
  champ.aReprendre = false;
  const reprendre = () => {
    const reprise = champ.aReprendre || document.activeElement !== champ;
    champ.aReprendre = false;
    return reprise ? ecrireCote(champ, document.activeElement !== champ) : null;
  };
  ecran.demandesEnFile.add(demande);
  const envoi = ecran.fileEcritures.then(() => {
    ecran.demandesEnFile.delete(demande);
    return invoquer("ecrire_cote", demande);
  });
  ecran.fileEcritures = envoi.catch(() => {});
  champ.ecriture = envoi.then(
    (reponse) => {
      champ.enVol = false;
      // La lecture, les saisies et les demandes en file parties du fichier d'avant suivent
      // l'empreinte écrite, sans attendre l'événement.
      for (const attente of ecran.demandesEnFile) {
        if (attente.nom === demande.nom && attente.empreinte === demande.empreinte) {
          attente.empreinte = reponse.empreinte;
        }
      }
      const lecture = ecran.atelier.pieces.find((p) => p.nom === demande.nom)?.cotes;
      if (lecture?.empreinte === demande.empreinte) lecture.empreinte = reponse.empreinte;
      for (const autre of document.querySelectorAll(".champ-cote")) {
        if (autre.depart?.nom === demande.nom && autre.depart.empreinte === demande.empreinte) {
          autre.depart.empreinte = reponse.empreinte;
        }
      }
      if (champ.depart) return reprendre();
      if (reponse.ecriture === "écrite") {
        poserRetour(retour, "", true);
      } else if (champ.value === demande.saisie) {
        champ.value = champ.cote.texte;
      }
      return reponse.ecriture;
    },
    (refus) => {
      champ.enVol = false;
      const message = String(refus);
      if (!champ.isConnected) {
        // Le champ a quitté l'écran (autre pièce) : le refus va à la ligne des refus.
        refuser(`${demande.nom}, cote ${demande.constante}`)(refus);
      } else if (message.startsWith(MODIFIE_AILLEURS)) {
        // Rien écrit : le champ reprend la valeur du fichier, relue par l'événement suivant.
        remettre(champ);
        poserRetour(retour, message);
      } else if (champ.depart) {
        return reprendre();
      } else if (champ.value === demande.saisie) {
        // L'empreinte de la demande, recalée dans la file, reste celle du fichier.
        champ.depart = { ...depart, empreinte: demande.empreinte };
        champ.setAttribute("aria-invalid", "true");
        poserRetour(retour, message);
      }
      return null;
    },
  );
  return champ.ecriture;
}

// Générer une fois l'écriture `ecriture` faite : une cote écrite relance déjà le rendu,
// une cote inchangée non ; une saisie refusée ou reprise reste à l'écran sans run.
function genererApres(ecriture) {
  const nom = piece()?.nom;
  if (!ecriture) {
    generer(nom);
    return;
  }
  ecriture.then((resultat) => {
    if (resultat === "inchangée") generer(nom);
  });
}

// Ouvre une vue PNG en grand à la place de la 3D, à sa taille réelle.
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

// Lance le rendu de la pièce `nom`, par défaut celle affichée.
function generer(nom = piece()?.nom) {
  if (!ecran.atelier?.pieces.find((p) => p.nom === nom)?.affichage.generer) return;
  $("refus").hidden = true;
  invoquer("generer", { nom }).catch(refuser("Générer"));
}

function arreter() {
  $("refus").hidden = true;
  invoquer("arreter", { nom: ecran.choisie }).catch(refuser("Arrêter"));
}

// Passe à la pièce voisine dans la liste (↑↓), qui s'affiche et garde le focus.
function voisine(bouton, pas) {
  const boutons = [...$("liste").querySelectorAll(".ligne-piece")];
  const suivant = boutons[boutons.indexOf(bouton) + pas];
  if (!suivant) return;
  choisir(suivant.dataset.nom, true);
  suivant.focus();
}

// Fenêtre fermée : le bandeau montre le texte du cœur à la première demande, et chaque demande
// est accusée, pour que le cœur ne ferme pas d'office.
function demanderFermeture({ demande, message }) {
  const bandeau = $("fermeture");
  if (bandeau.hidden) {
    ecran.focusAvantFermeture = document.activeElement;
    texte($("texte-fermeture"), message);
    bandeau.hidden = false;
    $("annuler-fermeture").focus();
  }
  invoquer("fermeture_montree", { demande }).catch(refuser("fermeture"));
}

// Annule le bandeau ; le focus revient où il était, sinon sur la liste si l'élément a disparu.
function annulerFermeture() {
  $("fermeture").hidden = true;
  const avant = ecran.focusAvantFermeture;
  ecran.focusAvantFermeture = null;
  const choisie = [...$("liste").querySelectorAll(".ligne-piece")].find(
    (bouton) => bouton.dataset.nom === ecran.choisie,
  );
  // Un élément caché ou retiré ne prend pas le focus : le suivant le reçoit.
  for (const element of [avant, choisie]) {
    element?.focus();
    if (element && document.activeElement === element) return;
  }
}

// Quitter : le cœur arrête terminaux et runs, puis ferme ; le bandeau ne répond plus d'ici là.
function quitter() {
  $("quitter").disabled = true;
  $("annuler-fermeture").disabled = true;
  invoquer("quitter").catch((erreur) => {
    $("quitter").disabled = false;
    $("annuler-fermeture").disabled = false;
    refuser("Quitter")(erreur);
  });
}

// Seul gestionnaire clavier de l'écran ; chaque touche agit selon le focus.
function clavier(evenement) {
  const cible = document.activeElement;
  const { key, ctrlKey } = evenement;
  // Toutes les touches d'un terminal vivant sont au programme qui y tourne, sauf F6 ; bandeau de
  // fermeture ouvert, elles reviennent à l'Établi.
  if (cible?.closest(".ecran-terminal:not(.finie)") && $("fermeture").hidden && key !== "F6") return;
  const champ = cible?.classList.contains("champ-cote") ? cible : null;
  const dansFormulaire = Boolean(cible?.closest("#formulaire-nouvelle"));
  if (key === "Escape" && !$("fermeture").hidden) {
    if (!$("annuler-fermeture").disabled) annulerFermeture();
  } else if (key === "F6") {
    // F6 passe de la zone du terminal à la pièce affichée de la liste, et de partout ailleurs au
    // terminal ; bandeau de fermeture ouvert, il y ramène. Tenue enfoncée, elle n'agit qu'une fois.
    const bandeau = !$("fermeture").hidden;
    if (evenement.repeat || (bandeau && $("annuler-fermeture").disabled)) {
      evenement.preventDefault();
      return;
    }
    if (bandeau) $("annuler-fermeture").focus();
    else if (cible?.closest("#terminal")) document.querySelector('.ligne-piece[aria-current="true"]')?.focus();
    else allerAuTerminal();
  } else if ((key === "ArrowUp" || key === "ArrowDown") && cible?.id === "barre") {
    changerHauteur(key === "ArrowUp" ? 1 : -1);
  } else if (key === "Escape" && cible?.closest(".tete-terminal") && !$("confirmation").hidden) {
    annulerFermetureTerminal();
  } else if (dansFormulaire && key === "Enter" && ctrlKey) {
    // Intercepte Ctrl+Entrée dans le formulaire sans lancer Générer sur la pièce courante.
  } else if (dansFormulaire && key === "Enter") {
    if (cible === $("annuler-nouvelle")) {
      if (!ecran.formulaire.enVol) fermerFormulaire();
    } else if (!ecran.formulaire.enVol && !evenement.repeat) {
      soumettreFormulaire();
    }
  } else if (dansFormulaire && key === "Escape") {
    if (!ecran.formulaire.enVol) fermerFormulaire();
  } else if (key === "Enter" && ctrlKey) {
    // Dans un champ modifié ou en cours d'écriture, un seul run, de la valeur affichée.
    // Tenue enfoncée, la touche n'agit qu'une fois.
    if (!evenement.repeat && champ?.enVol) {
      // Une saisie reprise pendant l'écriture part à la réponse, puis le rendu suit.
      if (champ.depart) champ.aReprendre = true;
      genererApres(champ.ecriture);
    }
    else if (!evenement.repeat && champ && modifie(champ)) genererApres(ecrireCote(champ));
    else if (!evenement.repeat) generer();
  } else if (key === "Enter" && champ) {
    ecrireCote(champ);
  } else if (key === "Escape" && champ) {
    remettre(champ);
  } else if (key === "Escape" && cible?.closest(".ligne") && piece()?.affichage.arreter) {
    arreter();
  } else if (key === "Escape" && ecran.grande) {
    fermerEnGrand();
  } else if ((key === "ArrowDown" || key === "ArrowUp") && cible?.classList.contains("ligne-piece")) {
    voisine(cible, key === "ArrowDown" ? 1 : -1);
  } else {
    return;
  }
  evenement.preventDefault();
}

// Générer à la souris : un clic qui quitte un champ de cote modifié écrit la cote, et un seul run
// part, comme Ctrl+Entrée ; un double-clic ne relance pas.
function brancherGenerer(bouton) {
  bouton.addEventListener("mousedown", () => {
    ecran.ecritureALaSortie = null;
  });
  bouton.addEventListener("click", (evenement) => {
    const ecriture = evenement.detail > 0 ? ecran.ecritureALaSortie : null;
    ecran.ecritureALaSortie = null;
    if (evenement.detail > 1) return;
    genererApres(ecriture);
  });
}

function brancher() {
  brancherGenerer($("generer"));
  brancherGenerer(document.querySelector(".generer-3d"));
  $("arreter").addEventListener("click", arreter);
  $("bambu").addEventListener("click", () => {
    if ($("bambu").getAttribute("aria-disabled") === "true") return;
    $("refus").hidden = true;
    invoquer("ouvrir_bambu", { nom: ecran.choisie }).catch(refuser("Bambu Studio"));
  });
  $("nouvelle").addEventListener("click", ouvrirFormulaire);
  $("nom-nouvelle").addEventListener("input", () => {
    ecran.formulaire.touche = true;
    ecran.formulaire.erreur = "";
    mettreAJourFormulaire();
  });
  $("creer-nouvelle").addEventListener("click", () => {
    if (!ecran.formulaire.enVol && $("creer-nouvelle").getAttribute("aria-disabled") !== "true") {
      soumettreFormulaire();
    }
  });
  $("annuler-nouvelle").addEventListener("click", () => {
    if (!ecran.formulaire.enVol) fermerFormulaire();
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
  $("quitter").addEventListener("click", quitter);
  $("annuler-fermeture").addEventListener("click", annulerFermeture);
  brancherTerminal(refuser, noterPreferences);
  for (const image of document.querySelectorAll(".vignette img, .image-grand, .repli-iso")) {
    image.addEventListener("load", () => noterPng(image));
  }
  document.addEventListener("keydown", clavier);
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
  else if (!ecran.atelier || (atelier.revision ?? 0) >= (ecran.atelier.revision ?? 0)) {
    ecran.atelier = atelier;
  }
}

// Écoute d'abord, lit les préférences, puis demande l'atelier : un événement arrivé
// entre-temps l'emporte. Des préférences illisibles n'empêchent pas de dessiner.
async function demarrer() {
  brancher();
  try {
    await ecouter("affichage", recevoir);
    await ecouter("fermeture", demanderFermeture);
    const preferences = await invoquer("preferences").catch((erreur) => {
      refuser("préférences")(erreur);
      return null;
    });
    ecran.depliees = preferences?.vues_depliees ?? false;
    retenirReglagesTerminal(preferences);
    ecran.notee = preferences?.derniere_piece ?? null;
    if (ecran.notee) ecran.choisie = ecran.notee;
    ecran.pret = true;
    invoquer("tracer_ecran", { etape: "ecoute" }).catch(refuser("trace"));
    const atelier = await invoquer("atelier");
    const initial =
      ecran.recu && (ecran.atelier?.revision ?? 0) >= (atelier.revision ?? 0)
        ? ecran.atelier
        : atelier;
    appliquer(initial);
  } catch (erreur) {
    refuser("démarrage")(erreur);
  } finally {
    document.body.dataset.pret = "oui";
  }
}

demarrer();
