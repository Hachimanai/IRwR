// Écran Établi : dessine l'atelier que pousse le cœur (commande `atelier`, événement
// `affichage`), sans déduire aucun état ; tout texte venu du cœur passe par textContent.
import { adresseDePiece, adresseDeSortie, ecouter, invoquer } from "./pont.js";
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
  // Noms racines des lots dépliés dans la liste et disposition 3D globale des lots.
  lotsDeplies: new Set(),
  modeLot3d: "plateau",
  // État courant du chargement 3D combiné du lot sélectionné et pièce survolée en 3D.
  lot3d: { nom: null, enChargement: false, affichees: 0, illisibles: 0 },
  survolLot: null,
  // Vue PNG ou schéma ouvert en grand à la place de la 3D : { type: "vue" | "schema", nom }.
  grande: null,
  // Mode d'affichage d'un schéma en grand : ajusté à la zone ou taille réelle (100 %).
  zoomSchema: "ajuste",
  // Adresse d'un schéma en grand dont le chargement a échoué.
  grandIllisible: null,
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

function toutesLesPieces(atelier = ecran.atelier) {
  const liste = [];
  for (const p of atelier?.pieces ?? []) {
    liste.push(p);
    for (const s of p.pieces ?? []) liste.push(s);
  }
  return liste;
}

function trouverPiece(nom, atelier = ecran.atelier) {
  if (!nom) return null;
  for (const p of atelier?.pieces ?? []) {
    if (p.nom === nom) return p;
    const sous = p.pieces?.find((s) => s.nom === nom);
    if (sous) return sous;
  }
  return null;
}

function parentDe(nom, atelier = ecran.atelier) {
  if (!nom) return null;
  for (const p of atelier?.pieces ?? []) {
    if (p.pieces?.some((s) => s.nom === nom)) return p;
  }
  return null;
}

function estLot(p) {
  return p?.genre === "lot";
}

function estEbauche(p) {
  return p?.genre === "ebauche";
}

function estHybride(p) {
  return p?.genre === "hybride";
}

function piece() {
  return trouverPiece(ecran.choisie);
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

// Sous la marque `vide`, la mémoire de la pièce s'efface ; les entrées retirées sont purgées.
function retenir(atelier) {
  const toutes = toutesLesPieces(atelier);
  const presentes = new Set(toutes.map((p) => p.nom));
  for (const [nom, garde] of [...ecran.memoire.entries()]) {
    if (presentes.has(nom)) continue;
    oublierPngs(garde);
    ecran.memoire.delete(nom);
    if (webgl) vue3d.oublierPiece(nom);
  }
  for (const p of toutes) {
    const garde = memoireDe(p.nom);
    const a = p.affichage;
    if (estLot(p) && webgl) vue3d.oublierPiece(p.nom);
    if (a.vue_3d === "vide") {
      garde.stl = null;
      garde.vues = null;
      if (webgl) vue3d.oublierPiece(p.nom);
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
  if (!trouverPiece(ecran.choisie, atelier)) {
    ecran.choisie = atelier.pieces[0]?.nom ?? null;
    ecran.grande = null;
  }
  const parent = parentDe(ecran.choisie, atelier);
  if (parent) ecran.lotsDeplies.add(parent.nom);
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
  const presente = trouverPiece(ecran.notee);
  return presente && !presente.disparue ? ecran.notee : null;
}

// Lots dépliés présents dans l'atelier, triés pour un enregistrement stable.
function lotsDepliesANoter() {
  const presents = new Set(
    (ecran.atelier?.pieces ?? []).filter(estLot).map((p) => p.nom),
  );
  return [...ecran.lotsDeplies].filter((nom) => presents.has(nom)).sort();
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
    preferences: {
      derniere_piece: ecran.notee,
      vues_depliees: ecran.depliees,
      ...reglagesTerminal(),
      lots_deplies: lotsDepliesANoter(),
      mode_lot_3d: ecran.modeLot3d,
    },
  }).catch(refuser("préférences"));
}

// Affiche la pièce `nom` et la note, tout de suite ou, en parcourant la liste, une fois le
// parcours arrêté. Une pièce disparue ne se note pas.
function choisir(nom, differee = false) {
  ecran.choisie = nom;
  ecran.grande = null;
  ecran.survolLot = null;
  $("refus").hidden = true;
  dessiner();
  if (!piece()?.disparue) noterPreferences(differee);
}

// Ouvre une sous-pièce (depuis la vue 3D ou le panneau droit) en dépliant son lot parent.
function ouvrirSousPiece(nom) {
  const parent = parentDe(nom);
  if (parent) ecran.lotsDeplies.add(parent.nom);
  choisir(nom);
}

function boutonDeListe(nom) {
  return [...$("liste").querySelectorAll(".ligne-piece")].find((b) => b.dataset.nom === nom) ?? null;
}

// Déplie ou replie un lot ; si une de ses sous-pièces était sélectionnée, la sélection et le
// focus reviennent sur le lot parent.
function basculerLot(lotNom, etatVoulu = !ecran.lotsDeplies.has(lotNom)) {
  const etait = ecran.lotsDeplies.has(lotNom);
  if (etatVoulu === etait) return;
  let rendreAuParent = false;
  if (etatVoulu) {
    ecran.lotsDeplies.add(lotNom);
  } else {
    ecran.lotsDeplies.delete(lotNom);
    if (parentDe(ecran.choisie)?.nom === lotNom) {
      rendreAuParent = $("liste").contains(document.activeElement);
      ecran.choisie = lotNom;
      ecran.grande = null;
      ecran.survolLot = null;
      $("refus").hidden = true;
    }
  }
  dessiner();
  if (rendreAuParent) boutonDeListe(lotNom)?.focus();
  noterPreferences();
}

function boutonDePiece(nom, { lot = false, sousPiece = false } = {}) {
  const bouton = document.createElement("button");
  bouton.type = "button";
  bouton.className = sousPiece ? "ligne-piece sous-piece" : "ligne-piece";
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
  if (lot) {
    const compteLot = document.createElement("span");
    compteLot.className = "compte-lot";
    bouton.append(symbole, libelle, compteLot, disparue, pastille, mot);
  } else {
    bouton.append(symbole, libelle, disparue, pastille, mot);
  }
  bouton.addEventListener("click", () => choisir(bouton.dataset.nom));
  return bouton;
}

function ligneDePiece(p) {
  if (!estLot(p)) {
    const ligne = document.createElement("li");
    ligne.append(boutonDePiece(p.nom));
    return ligne;
  }
  const item = document.createElement("li");
  item.className = "item-lot";
  item.dataset.lot = p.nom;
  const rangee = document.createElement("div");
  rangee.className = "rangee-lot";
  const bascule = document.createElement("button");
  bascule.type = "button";
  bascule.className = "bascule-lot";
  bascule.tabIndex = -1;
  bascule.setAttribute("aria-controls", `sous-${p.nom}`);
  bascule.addEventListener("click", () => basculerLot(p.nom));
  const bouton = boutonDePiece(p.nom, { lot: true });
  rangee.append(bascule, bouton);
  const sousListe = document.createElement("ul");
  sousListe.id = `sous-${p.nom}`;
  sousListe.className = "sous-liste";
  for (const s of p.pieces ?? []) {
    const sousItem = document.createElement("li");
    sousItem.append(boutonDePiece(s.nom, { sousPiece: true }));
    sousListe.append(sousItem);
  }
  item.append(rangee, sousListe);
  return item;
}

// Clé de structure de l'arbre séparée par NUL (genre et sous-pièces).
function cleStructureListe(pieces) {
  const morceaux = [];
  for (const p of pieces) {
    morceaux.push(`${p.genre ?? "piece"}\0${p.nom}`);
    if (estLot(p)) {
      for (const s of p.pieces ?? []) morceaux.push(`sous\0${s.nom}`);
    }
  }
  return morceaux.join("\0");
}

// Clé complète de rendu de la liste séparée par NUL (genre, dépli et sous-pièces).
function cleRenduListe(pieces) {
  const morceaux = [];
  for (const p of pieces) {
    const deplie = estLot(p) && ecran.lotsDeplies.has(p.nom) ? "1" : "0";
    morceaux.push(`${p.genre ?? "piece"}\0${p.nom}\0${deplie}`);
    if (estLot(p)) {
      for (const s of p.pieces ?? []) morceaux.push(`sous\0${s.nom}`);
    }
  }
  return morceaux.join("\0");
}

function mettreAJourBoutonListe(bouton, p, { estEnfant = false } = {}) {
  const libelle = estEnfant ? (p.libelle ?? p.nom) : p.nom;
  bouton.dataset.etat = p.affichage.etat;
  bouton.title = [p.nom, p.disparue && p.terminal.message, p.affichage.mot].filter(Boolean).join(" · ");
  bouton.setAttribute("aria-current", String(p.nom === ecran.choisie));
  // Un seul arrêt de tabulation pour la liste : la pièce affichée ; ↑↓ passent aux autres.
  bouton.tabIndex = p.nom === ecran.choisie ? 0 : -1;
  texte(bouton.querySelector(".symbole"), p.affichage.symbole);
  const elNom = bouton.querySelector(".nom");
  texte(elNom, libelle);
  elNom.title = libelle;
  // Pièce disparue : le message du cœur, en clair ; terminal vivant : ● sur la racine seule.
  texte(bouton.querySelector(".disparue"), p.disparue ? p.terminal.message : "");
  const montrePastille = !estEnfant && Boolean(p.terminal.pastille);
  bouton.querySelector(".pastille").hidden = !montrePastille;
  texte(
    bouton.querySelector(".lecteur"),
    ` ${p.affichage.mot}${montrePastille ? ", terminal ouvert" : ""}`,
  );
}

function dessinerListe() {
  const liste = $("liste");
  const pieces = ecran.atelier?.pieces ?? [];
  const structure = cleStructureListe(pieces);
  // Les boutons restent en place tant que la structure ne change pas : le focus ne saute pas.
  if (liste.dataset.structure !== structure) {
    const focusNom = document.activeElement?.closest?.("#liste .ligne-piece")?.dataset.nom ?? null;
    liste.dataset.structure = structure;
    liste.replaceChildren(...pieces.map(ligneDePiece));
    if (focusNom) {
      const cible = boutonDeListe(focusNom);
      if (cible && !cible.closest("[hidden]")) cible.focus();
    }
  }
  liste.dataset.cle = cleRenduListe(pieces);
  const items = [...liste.children];
  for (const [i, p] of pieces.entries()) {
    const item = items[i];
    if (!estLot(p)) {
      mettreAJourBoutonListe(item.querySelector(".ligne-piece"), p);
      continue;
    }
    const deplie = ecran.lotsDeplies.has(p.nom);
    const bascule = item.querySelector(".bascule-lot");
    const bouton = item.querySelector(".rangee-lot .ligne-piece");
    const sousListe = item.querySelector(".sous-liste");
    bascule.setAttribute("aria-expanded", String(deplie));
    bascule.setAttribute("aria-label", `${deplie ? "Replier" : "Déplier"} ${p.nom}`);
    texte(bascule, deplie ? "▾" : "▸");
    bouton.setAttribute("aria-expanded", String(deplie));
    mettreAJourBoutonListe(bouton, p);
    const compteLot = bouton.querySelector(".compte-lot");
    compteLot.hidden = deplie;
    texte(compteLot, deplie ? "" : `(${p.pieces.length})`);
    sousListe.hidden = !deplie;
    const sousBoutons = [...sousListe.querySelectorAll(".ligne-piece")];
    for (const [j, s] of p.pieces.entries()) {
      mettreAJourBoutonListe(sousBoutons[j], s, { estEnfant: true });
    }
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
  verrouillerFormulaire(true);
  invoquer("creer_piece", { nom }).then(
    (atelier) => {
      ecran.formulaire.enVol = false;
      fermerFormulaire(false);
      if ((atelier.revision ?? 0) > ecran.revision) {
        ecran.revision = atelier.revision ?? 0;
        ecran.atelier = atelier;
        retenir(atelier);
      }
      const presente = trouverPiece(nom);
      const autreFenetre = presente?.terminal.etat === "autre fenêtre";
      if (presente) {
        ecran.choisie = nom;
        ecran.grande = null;
        ecran.survolLot = null;
        $("refus").hidden = true;
        if (!autreFenetre) deplierTerminalSiReplie();
        noterPreferences();
      }
      dessiner();
      if (!presente) return;
      if (autreFenetre) {
        if ($("fermeture").hidden) {
          boutonDeListe(nom)?.focus();
        }
      } else {
        ouvrirTerminal(presente.cle_terminal ?? nom, true, { nouvelle: true });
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
  const parent = p ? parentDe(p.nom) : null;
  const nomAffiche = !p
    ? "aucune pièce"
    : parent
      ? `${parent.nom} / ${p.libelle ?? p.nom}`
      : p.nom;
  texte($("nom-piece"), nomAffiche);
  $("nom-piece").title = p?.nom ?? "";
  let badge = "";
  if (estLot(p)) {
    const n = p.pieces.length;
    badge = `· lot · ${n} ${n === 1 ? "pièce" : "pièces"}`;
  } else if (estEbauche(p)) {
    badge = "· ébauche";
  } else if (estHybride(p)) {
    badge = "· hybride";
  } else if (p?.filiere) {
    badge = `· ${FILIERES[p.filiere] ?? p.filiere}`;
  }
  texte($("filiere"), badge);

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
  const libelleGenerer = estLot(p)
    ? a?.relancer
      ? "Relancer le lot"
      : "Générer le lot"
    : a?.relancer
      ? "Relancer"
      : "Générer";
  texte($("generer"), libelleGenerer);
  const libelleBambu = estLot(p) && p.pieces.length ? `Bambu Studio (${p.pieces.length})` : "Bambu Studio";
  texte($("bambu"), libelleBambu);
  // Grisé mais focalisable : sa raison se lit au clavier par aria-describedby.
  const exportsDisponibles = p?.exports?.length ? p.exports : p?.export ? [p.export] : [];
  const raison = !ecran.atelier?.bambu
    ? "Bambu Studio introuvable"
    : p?.raison_bambu !== undefined && p?.raison_bambu !== null
      ? p.raison_bambu
      : !exportsDisponibles.length
        ? "pas d'export"
        : null;
  $("bambu").setAttribute("aria-disabled", String(Boolean(raison)));
  const infobulleBambu =
    raison ??
    (estLot(p)
      ? `ouvre ${exportsDisponibles.length} exports`
      : `ouvre ${p?.export ?? exportsDisponibles[0]}`);
  $("bambu").title = infobulleBambu;
  texte($("raison-bambu"), raison);
  $("lancement").hidden = !p?.lancement;
  texte($("lancement"), p?.lancement ? `✗ lancement impossible : ${p.lancement}` : "");

  dessinerVue3d(p);
  dessinerColonne(p);
  dessinerTrace(p);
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

// Adresse d'un schéma de pieces/<racine>/schemas/, marquée par son jeton.
function adresseSchema(schema) {
  const base = ecran.atelier?.pieces_dir;
  if (!base || !schema?.chemin) return null;
  return `${adresseDePiece(base, schema.chemin)}?jeton=${encodeURIComponent(schema.jeton ?? "")}`;
}

function libelleSchema(nom) {
  return nom.replace(/\.[^.]+$/, "") || nom;
}

// Schéma actif dans la visionneuse : celui choisi par clic, ou le premier sur une ébauche.
function schemaActif(p) {
  const schemas = p?.schemas ?? [];
  if (!schemas.length) return null;
  if (ecran.grande?.type === "schema") {
    const trouve = schemas.find((s) => s.nom === ecran.grande.nom);
    if (trouve) return trouve;
  }
  return estEbauche(p) ? schemas[0] : null;
}

// Vue PNG ou schéma ouvert en grand, à la place de la 3D ; rend vrai si la visionneuse est
// ouverte. Sans son image, elle se ferme.
function dessinerEnGrand(p) {
  const vueGrande = $("zone-3d").querySelector(".grand");
  const cadre = vueGrande.querySelector(".cadre-grand");
  const image = vueGrande.querySelector(".image-grand");
  const erreurGrand = $("erreur-grand");
  const zoom = $("zoom-grand");
  const retour = $("retour-3d");
  const legende = vueGrande.querySelector(".legende-grand");

  const schema = schemaActif(p);
  if (schema) {
    const adresse = adresseSchema(schema);
    const autoEbauche = estEbauche(p);
    const ajuste = ecran.zoomSchema !== "reel";
    vueGrande.hidden = false;
    retour.hidden = autoEbauche;
    zoom.hidden = false;
    texte(zoom, ajuste ? "100 %" : "Ajuster");
    zoom.setAttribute("aria-pressed", String(!ajuste));
    cadre.classList.toggle("ajuste", ajuste);
    const illisible = Boolean(adresse) && ecran.grandIllisible === adresse;
    poserImage(image, adresse);
    image.hidden = !adresse || illisible;
    image.alt = `schéma ${libelleSchema(schema.nom)}`;
    image.classList.remove("grise");
    erreurGrand.hidden = !illisible;
    texte(erreurGrand, illisible ? `Schéma illisible : ${schema.nom}` : "");
    texte(legende, libelleSchema(schema.nom));
    legende.title = schema.nom;
    return true;
  }

  const vueNom = ecran.grande?.type === "vue" ? ecran.grande.nom : null;
  const adresse = vueNom ? adressePng(p, vueNom) : null;
  const vignette = adresse ? $("vues").querySelector(`[data-vue="${vueNom}"]`) : null;
  if (!adresse && ecran.grande) {
    const ancienne = ecran.grande;
    ecran.grande = null;
    if (vueGrande.contains(document.activeElement)) ecran.focusARendre = ancienne;
  }
  vueGrande.hidden = !adresse;
  retour.hidden = false;
  zoom.hidden = true;
  cadre.classList.remove("ajuste");
  erreurGrand.hidden = true;
  texte(erreurGrand, "");
  poserImage(image, adresse, p?.nom, vueNom ?? "");
  image.alt = vignette?.querySelector("img").alt ?? "";
  image.classList.toggle("grise", p?.affichage.vues_png === "en cours");
  texte(legende, vignette?.querySelector("figcaption").textContent);
  legende.title = "";
  return Boolean(adresse);
}

function mettreAJourLegendeSurvol() {
  const legende = $("legende-survol");
  const enGrand = !$("zone-3d").querySelector(".grand").hidden;
  const visible = Boolean(ecran.survolLot) && estLot(piece()) && !enGrand;
  legende.hidden = !visible;
  texte(legende, visible ? ecran.survolLot : "");
}

function mettreAJourZoneLot(p) {
  const zone = $("zone-3d");
  const a = p.affichage;
  const enGrand = !zone.querySelector(".grand").hidden;
  const { enChargement, affichees, illisibles } = ecran.lot3d;
  const total = p.pieces.length;
  let message = "";
  if (!enChargement && affichees === 0) {
    if (illisibles > 0) message = a.generer ? "STL illisible : régénérer" : "STL illisible";
    else if (a.vue_3d !== "en cours") message = "Aucun STL généré pour ce lot";
  }
  zone.querySelector(".message-3d").hidden = !message || enGrand;
  texte(zone.querySelector(".texte-3d"), message);
  const btnGen = zone.querySelector(".generer-3d");
  texte(btnGen, "Générer le lot");
  btnGen.hidden = !a.generer || enChargement || affichees > 0 || a.vue_3d === "en cours";
  const montrerControles = webgl && affichees > 0 && !enGrand;
  $("mode-lot-3d").hidden = !montrerControles;
  $("mode-plateau").setAttribute("aria-pressed", String(ecran.modeLot3d === "plateau"));
  $("mode-origine").setAttribute("aria-pressed", String(ecran.modeLot3d === "origine"));
  $("recadrer").hidden = !montrerControles;

  let texteBandeau = "";
  if (enGrand && ecran.grande?.type === "schema") {
    texteBandeau = "";
  } else if (enChargement) {
    texteBandeau = "chargement…";
  } else if (affichees > 0) {
    const morceaux = [];
    if (a.bandeau_3d) morceaux.push(a.bandeau_3d.texte);
    if (affichees < total) morceaux.push(`${affichees}/${total} pièces affichées`);
    if (illisibles > 0) morceaux.push(`${illisibles} STL illisible(s)`);
    texteBandeau = morceaux.join(" · ");
  } else if (a.bandeau_3d?.meme_vide) {
    texteBandeau = a.bandeau_3d.texte;
  }
  const elBandeau = zone.querySelector(".bandeau");
  elBandeau.hidden = !texteBandeau;
  texte(elBandeau, texteBandeau);
  mettreAJourLegendeSurvol();
}

// Zone 3D : pièce seule, vue combinée de lot, état contextuel d'ébauche ou conflit hybride.
function dessinerVue3d(p) {
  const zone = $("zone-3d");
  const a = p?.affichage;
  const enGrand = dessinerEnGrand(p);
  zone.classList.toggle("en-grand", enGrand);
  const btnOuvrirTerm = $("ouvrir-terminal-3d");
  const raisonTerm3d = $("raison-terminal-3d");

  if (estEbauche(p)) {
    zone.dataset.marque = a.vue_3d;
    zone.dataset.stl = "";
    zone.querySelector(".contenu-3d").classList.remove("grise");
    poserImage(zone.querySelector(".repli-iso"), null);
    if (webgl) vue3d.montrer(p.nom, null, null, () => {});
    ecran.survolLot = null;
    $("mode-lot-3d").hidden = true;
    $("recadrer").hidden = true;
    $("legende-survol").hidden = true;
    zone.querySelector(".generer-3d").hidden = true;
    const ouvert = ["agy", "shell"].includes(p.terminal.etat);
    const raisonTerm =
      p.terminal.etat === "ouverture"
        ? "ouverture…"
        : p.terminal.etat === "autre fenêtre"
          ? p.terminal.message
          : null;
    zone.querySelector(".message-3d").hidden = enGrand;
    texte(
      zone.querySelector(".texte-3d"),
      ouvert
        ? "En conception — décrire la pièce ou le lot dans le terminal agy ci-dessous"
        : "En conception — ouvrir le terminal agy pour choisir la filière et créer la pièce ou le lot",
    );
    btnOuvrirTerm.hidden = ouvert || enGrand;
    btnOuvrirTerm.setAttribute("aria-disabled", String(Boolean(raisonTerm)));
    btnOuvrirTerm.title = raisonTerm ?? "";
    raisonTerm3d.hidden = ouvert || enGrand || !raisonTerm;
    texte(raisonTerm3d, !ouvert && !enGrand ? raisonTerm : "");
    bandeau(zone.querySelector(".bandeau"), null, false);
    return;
  }

  if (estHybride(p)) {
    zone.dataset.marque = a.vue_3d;
    zone.dataset.stl = "";
    zone.querySelector(".contenu-3d").classList.remove("grise");
    poserImage(zone.querySelector(".repli-iso"), null);
    if (webgl) vue3d.montrer(p.nom, null, null, () => {});
    ecran.survolLot = null;
    $("mode-lot-3d").hidden = true;
    $("recadrer").hidden = true;
    $("legende-survol").hidden = true;
    zone.querySelector(".generer-3d").hidden = true;
    btnOuvrirTerm.hidden = true;
    raisonTerm3d.hidden = true;
    zone.querySelector(".message-3d").hidden = enGrand;
    texte(zone.querySelector(".texte-3d"), a.message ?? "dossier hybride");
    bandeau(zone.querySelector(".bandeau"), null, false);
    return;
  }

  btnOuvrirTerm.hidden = true;
  raisonTerm3d.hidden = true;

  if (estLot(p)) {
    poserImage(zone.querySelector(".repli-iso"), null);
    const entrees = [];
    for (const s of p.pieces) {
      const montre = stlMontre(s);
      if (montre) {
        entrees.push({
          nom: s.nom,
          libelle: s.libelle ?? s.nom,
          montre,
          adresse: adresseVersionnee(montre.chemin, montre.jeton),
        });
      }
    }
    zone.dataset.marque = a.vue_3d;
    zone.dataset.stl = entrees.map((e) => e.montre.chemin).join(",");
    zone.querySelector(".contenu-3d").classList.toggle("grise", a.vue_3d === "en cours");
    if (!webgl) {
      ecran.survolLot = null;
      $("mode-lot-3d").hidden = true;
      $("recadrer").hidden = true;
      $("legende-survol").hidden = true;
      zone.querySelector(".message-3d").hidden = false;
      texte(
        zone.querySelector(".texte-3d"),
        "Vue 3D combinée indisponible sans WebGL 2 — ouvrir une pièce du lot pour ses vues PNG",
      );
      const btnGen = zone.querySelector(".generer-3d");
      texte(btnGen, "Générer le lot");
      btnGen.hidden = !a.generer || a.vue_3d !== "vide";
      bandeau(zone.querySelector(".bandeau"), a.bandeau_3d, false);
      return;
    }
    if (ecran.lot3d.nom !== p.nom) {
      ecran.lot3d = { nom: p.nom, enChargement: false, affichees: 0, illisibles: 0 };
      ecran.survolLot = null;
    }
    const iso =
      a.vues?.iso_avant_droite ??
      ecran.memoire.get(p.nom)?.vues?.iso_avant_droite ??
      p.pieces.map((s) => ecran.memoire.get(s.nom)?.vues?.iso_avant_droite).find(Boolean) ??
      null;
    vue3d.montrerLot(p.nom, entrees, ecran.modeLot3d, iso, {
      quandCharge(charges) {
        for (const e of charges) memoireDe(e.nom).stl = e.montre;
      },
      quandEtat(etat) {
        const courant = piece();
        if (!estLot(courant) || courant.nom !== p.nom) return;
        const avant = ecran.lot3d;
        if (
          avant.nom === p.nom &&
          avant.enChargement === etat.enChargement &&
          avant.affichees === etat.affichees &&
          avant.illisibles === etat.illisibles
        ) {
          return;
        }
        ecran.lot3d = { nom: p.nom, ...etat };
        mettreAJourZoneLot(courant);
      },
      quandCliquer: ouvrirSousPiece,
      quandSurvol(libelle) {
        ecran.survolLot = libelle;
        mettreAJourLegendeSurvol();
      },
    });
    mettreAJourZoneLot(p);
    return;
  }

  ecran.survolLot = null;
  $("mode-lot-3d").hidden = true;
  $("legende-survol").hidden = true;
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
  const btnGen = zone.querySelector(".generer-3d");
  texte(btnGen, "Générer");
  btnGen.hidden = !a?.generer || marque !== "vide";
  $("recadrer").hidden = !webgl || !montre || enGrand;
  if (enGrand) {
    bandeau(zone.querySelector(".bandeau"), ecran.grande?.type === "vue" ? a?.bandeau_png : null, true);
  }
  else if (webgl) bandeau(zone.querySelector(".bandeau"), a?.bandeau_3d, montre);
  else bandeau(zone.querySelector(".bandeau"), a?.bandeau_png, Boolean(repli));
}

function resumeDimensions(a) {
  const dims = a.dimensions;
  if (!Array.isArray(dims) || dims.length !== 3 || !dims.every((v) => typeof v === "number")) {
    return null;
  }
  const cotes = dims.map((v) => Number(v.toFixed(1))).join(" × ");
  const vol = typeof a.volume === "number" ? ` · ${(a.volume / 1000).toFixed(1)} cm³` : "";
  return `${cotes} mm${vol}`;
}

function itemDePieceDuLot(nom) {
  const item = document.createElement("li");
  item.className = "item-piece-lot";
  const bouton = document.createElement("button");
  bouton.type = "button";
  bouton.className = "ligne-piece-lot";
  bouton.dataset.nom = nom;
  const entete = document.createElement("span");
  entete.className = "entete-piece-lot";
  const symbole = document.createElement("span");
  symbole.className = "symbole";
  symbole.setAttribute("aria-hidden", "true");
  const libelle = document.createElement("span");
  libelle.className = "nom-piece-lot";
  const lecteur = document.createElement("span");
  lecteur.className = "lecteur";
  entete.append(symbole, libelle, lecteur);
  const meta = document.createElement("span");
  meta.className = "meta-piece-lot";
  bouton.append(entete, meta);
  bouton.addEventListener("click", () => ouvrirSousPiece(bouton.dataset.nom));
  item.append(bouton);
  return item;
}

function dessinerPiecesDuLot(p) {
  texte($("titre-pieces-lot"), `Pièces du lot (${p.pieces.length})`);
  const liste = $("liste-pieces-lot");
  const structure = [p.nom, ...p.pieces.map((s) => s.nom)].join("\0");
  if (liste.dataset.structure !== structure) {
    const focusNom =
      document.activeElement?.closest?.("#liste-pieces-lot .ligne-piece-lot")?.dataset.nom ?? null;
    liste.dataset.structure = structure;
    liste.replaceChildren(...p.pieces.map((s) => itemDePieceDuLot(s.nom)));
    if (focusNom) {
      const cible = [...liste.querySelectorAll(".ligne-piece-lot")].find(
        (b) => b.dataset.nom === focusNom,
      );
      cible?.focus();
    }
  }
  const boutons = [...liste.querySelectorAll(".ligne-piece-lot")];
  for (const [i, s] of p.pieces.entries()) {
    const a = s.affichage;
    const bouton = boutons[i];
    bouton.dataset.etat = a.etat;
    texte(bouton.querySelector(".symbole"), a.symbole);
    texte(bouton.querySelector(".nom-piece-lot"), s.libelle ?? s.nom);
    texte(bouton.querySelector(".lecteur"), ` ${a.mot}`);
    const meta = bouton.querySelector(".meta-piece-lot");
    const enEchec = ["ÉCHEC", "erreur d'usage", "illisible"].includes(a.etat);
    const dims = !enEchec ? resumeDimensions(a) : null;
    meta.className = dims ? "meta-piece-lot chiffres" : "meta-piece-lot";
    const texteMeta = enEchec
      ? [a.mot, a.message || a.ecarts?.[0]?.message || a.detail].filter(Boolean).join(" · ")
      : dims || a.detail || a.mot;
    texte(meta, texteMeta);
  }
}

function vignetteDeSchema(schema) {
  const figure = document.createElement("figure");
  figure.className = "vue vignette";
  figure.dataset.schema = schema.nom;
  const bouton = document.createElement("button");
  bouton.className = "ouvrir";
  bouton.type = "button";
  bouton.title = "ouvrir en grand";
  const image = document.createElement("img");
  image.alt = `schéma ${libelleSchema(schema.nom)}`;
  bouton.append(image);
  bouton.addEventListener("click", () => ouvrirSchema(schema.nom));
  const legende = document.createElement("figcaption");
  figure.append(bouton, legende);
  return figure;
}

function dessinerSchemas(p) {
  const section = $("schemas");
  const schemas = p?.schemas ?? [];
  section.hidden = schemas.length === 0;
  if (!schemas.length) return;
  texte($("titre-schemas"), schemas.length > 1 ? `Schémas (${schemas.length})` : "Schémas");
  const grille = $("grille-schemas");
  const structure = [p.nom, ...schemas.map((s) => s.nom)].join("\0");
  if (grille.dataset.structure !== structure) {
    const focusNom =
      document.activeElement?.closest?.("#grille-schemas .vignette")?.dataset.schema ?? null;
    grille.dataset.structure = structure;
    grille.replaceChildren(...schemas.map(vignetteDeSchema));
    if (focusNom) {
      const cible = [...grille.querySelectorAll(".vignette")].find(
        (f) => f.dataset.schema === focusNom,
      );
      cible?.querySelector(".ouvrir")?.focus();
    }
  }
  const actif = schemaActif(p);
  const figures = [...grille.querySelectorAll(".vignette")];
  for (const [i, schema] of schemas.entries()) {
    const figure = figures[i];
    const image = figure.querySelector("img");
    poserImage(image, adresseSchema(schema));
    const bouton = figure.querySelector(".ouvrir");
    bouton.setAttribute("aria-pressed", String(actif?.nom === schema.nom));
    const legende = figure.querySelector("figcaption");
    texte(legende, libelleSchema(schema.nom));
    legende.title = schema.nom;
  }
}

function dessinerColonne(p) {
  const cotes = document.querySelector(".cotes");
  if (estLot(p)) {
    $("vues").hidden = true;
    cotes.hidden = true;
    $("message-colonne").hidden = true;
    $("pieces-lot").hidden = false;
    dessinerPiecesDuLot(p);
    dessinerSchemas(p);
    return;
  }
  if (estEbauche(p)) {
    $("vues").hidden = true;
    cotes.hidden = true;
    $("pieces-lot").hidden = true;
    $("message-colonne").hidden = true;
    dessinerSchemas(p);
    return;
  }
  if (estHybride(p)) {
    $("vues").hidden = true;
    cotes.hidden = true;
    $("pieces-lot").hidden = true;
    $("message-colonne").hidden = false;
    texte($("texte-colonne"), p.affichage.message ?? "dossier hybride");
    dessinerSchemas(p);
    return;
  }
  $("vues").hidden = false;
  cotes.hidden = false;
  $("pieces-lot").hidden = true;
  $("message-colonne").hidden = true;
  dessinerVues(p);
  dessinerCotes(p);
  dessinerSchemas(p);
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
    ouvrir.setAttribute(
      "aria-pressed",
      String(ecran.grande?.type === "vue" && figure.dataset.vue === ecran.grande.nom),
    );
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
      const lecture = trouverPiece(demande.nom)?.cotes;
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
  ecran.grande = { type: "vue", nom: vue };
  dessinerPiece();
  // Chaque vue s'ouvre par son coin haut gauche, pas au défilement de la précédente.
  $("zone-3d").querySelector(".cadre-grand").scrollTo(0, 0);
  $("retour-3d").focus();
}

// Ouvre un schéma en grand dans la zone centrale.
function ouvrirSchema(nom) {
  ecran.grande = { type: "schema", nom };
  ecran.grandIllisible = null;
  dessinerPiece();
  $("zone-3d").querySelector(".cadre-grand").scrollTo(0, 0);
  if (!$("retour-3d").hidden) $("retour-3d").focus();
  else $("zoom-grand").focus();
}

function basculerZoomSchema() {
  ecran.zoomSchema = ecran.zoomSchema === "reel" ? "ajuste" : "reel";
  dessinerPiece();
  $("zone-3d").querySelector(".cadre-grand").scrollTo(0, 0);
}

// Rend le focus à la vignette qui avait ouvert la vue ou le schéma ; sinon à un contrôle voisin.
function rendreLeFocus(ancienne) {
  const candidats =
    ancienne?.type === "schema"
      ? [
          [...document.querySelectorAll("#grille-schemas .vignette")].find(
            (f) => f.dataset.schema === ancienne.nom,
          )?.querySelector(".ouvrir"),
          $("generer"),
          boutonDeListe(ecran.choisie),
        ]
      : [
          ancienne?.nom
            ? document.querySelector(`.vignette[data-vue="${ancienne.nom}"] .ouvrir`)
            : null,
          $("plus-de-vues"),
          $("generer"),
        ];
  candidats.find((element) => element?.offsetParent)?.focus();
}

// Revient à la 3D ; le focus retourne à la vignette qui avait ouvert la vue ou le schéma.
function fermerEnGrand() {
  const ancienne = ecran.grande;
  ecran.grande = null;
  dessinerPiece();
  rendreLeFocus(ancienne);
}

// Lance le rendu de la pièce ou du lot `nom`, par défaut la sélection courante.
function generer(nom = piece()?.nom) {
  if (!trouverPiece(nom)?.affichage.generer) return;
  $("refus").hidden = true;
  invoquer("generer", { nom }).catch(refuser("Générer"));
}

function arreter() {
  $("refus").hidden = true;
  invoquer("arreter", { nom: ecran.choisie }).catch(refuser("Arrêter"));
}

// Passe à la pièce voisine visible dans la liste (↑↓), qui s'affiche et garde le focus.
function voisine(bouton, pas) {
  const boutons = [...$("liste").querySelectorAll(".ligne-piece")].filter(
    (b) => !b.closest("[hidden]"),
  );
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
  } else if (key === "Escape" && ecran.grande && !estEbauche(piece())) {
    fermerEnGrand();
  } else if ((key === "ArrowDown" || key === "ArrowUp") && cible?.classList.contains("ligne-piece")) {
    voisine(cible, key === "ArrowDown" ? 1 : -1);
  } else if (key === "ArrowRight" && cible?.classList.contains("ligne-piece")) {
    const p = trouverPiece(cible.dataset.nom);
    if (estLot(p) && !ecran.lotsDeplies.has(p.nom)) basculerLot(p.nom, true);
  } else if (key === "ArrowLeft" && cible?.classList.contains("ligne-piece")) {
    const p = trouverPiece(cible.dataset.nom);
    if (estLot(p) && ecran.lotsDeplies.has(p.nom)) {
      basculerLot(p.nom, false);
    } else {
      const parent = parentDe(cible.dataset.nom);
      if (parent) {
        choisir(parent.nom, true);
        boutonDeListe(parent.nom)?.focus();
      }
    }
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

function choisirModeLot3d(mode) {
  if (mode !== "plateau" && mode !== "origine") return;
  if (ecran.modeLot3d === mode) return;
  ecran.modeLot3d = mode;
  dessinerVue3d(piece());
  noterPreferences();
}

function brancher() {
  brancherGenerer($("generer"));
  brancherGenerer(document.querySelector(".generer-3d"));
  $("ouvrir-terminal-3d").addEventListener("click", () => {
    const p = piece();
    if (!p || $("ouvrir-terminal-3d").getAttribute("aria-disabled") === "true") return;
    ouvrirTerminal(p.cle_terminal ?? p.nom, true);
  });
  $("mode-plateau").addEventListener("click", () => choisirModeLot3d("plateau"));
  $("mode-origine").addEventListener("click", () => choisirModeLot3d("origine"));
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
  $("zoom-grand").addEventListener("click", basculerZoomSchema);
  $("quitter").addEventListener("click", quitter);
  $("annuler-fermeture").addEventListener("click", annulerFermeture);
  brancherTerminal(refuser, noterPreferences);
  for (const image of document.querySelectorAll(".vignette img, .image-grand, .repli-iso")) {
    image.addEventListener("load", () => noterPng(image));
  }
  const imageGrande = $("zone-3d").querySelector(".image-grand");
  imageGrande.addEventListener("load", () => {
    if (ecran.grandIllisible && ecran.grandIllisible === imageGrande.getAttribute("src")) {
      ecran.grandIllisible = null;
      dessinerEnGrand(piece());
    }
  });
  imageGrande.addEventListener("error", () => {
    const adresse = imageGrande.getAttribute("src");
    if (!adresse || !schemaActif(piece()) || ecran.grandIllisible === adresse) return;
    ecran.grandIllisible = adresse;
    dessinerEnGrand(piece());
  });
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
    ecran.lotsDeplies = new Set(preferences?.lots_deplies ?? []);
    ecran.modeLot3d = preferences?.mode_lot_3d === "origine" ? "origine" : "plateau";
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
