// Bouchon de window.__TAURI__ : rend telles quelles les réponses préparées par le banc, note
// chaque appel et pousse les événements émis par le test, sans calculer aucun état.
(() => {
  const bouchon = window.__BOUCHON__;
  const ecouteurs = new Map();
  let suivant = 1;
  bouchon.appels = [];
  // Réponses des commandes de `bouchon.retenir`, gardées jusqu'à `bouchon.relacher()`, dans
  // l'ordre des appels : une demande « en vol » se voit.
  const retenues = [];
  bouchon.relacher = () => retenues.shift()?.();

  // Réponse préparée de `commande`, lue au moment de répondre.
  function repondre(commande) {
    if (Object.hasOwn(bouchon.refus ?? {}, commande)) {
      return Promise.reject(bouchon.refus[commande]);
    }
    if (!Object.hasOwn(bouchon.reponses, commande)) {
      return Promise.reject(`Command ${commande} not found`);
    }
    return Promise.resolve(structuredClone(bouchon.reponses[commande]));
  }

  // Pousse `payload` aux écouteurs de `evenement`, comme l'événement « affichage » du cœur.
  bouchon.emettre = (evenement, payload) => {
    for (const rappel of ecouteurs.get(evenement)?.values() ?? []) {
      rappel({ event: evenement, id: 0, payload });
    }
  };

  // Faux Channel de Tauri : le rappel vit dans un champ privé, l'appel noté ne garde que `id`.
  class Channel {
    #rappel = () => {};
    constructor() {
      this.id = suivant++;
    }
    set onmessage(rappel) {
      this.#rappel = rappel;
    }
    get onmessage() {
      return this.#rappel;
    }
  }

  // Faux terminal : chaque `terminal_ouvrir` garde son canal, par pièce et dans l'ordre ; le test
  // en écrit la sortie par `bouchon.sortir`.
  bouchon.canaux = {};
  // Envoie `texte` au canal `rang` (le dernier par défaut) de la pièce `nom`, en tableau d'octets
  // comme un petit lot de Tauri ; un texte vide est le lot de fin.
  bouchon.sortir = (nom, texte, rang = -1) => {
    bouchon.canaux[nom].at(rang).onmessage(Array.from(new TextEncoder().encode(texte)));
  };
  function ouvrirTerminal({ nom, canal }) {
    (bouchon.canaux[nom] ??= []).push(canal);
  }

  window.__TAURI__ = {
    core: {
      Channel,
      invoke(commande, arguments_ = {}) {
        bouchon.appels.push({ commande, arguments: structuredClone(arguments_) });
        if (commande === "terminal_ouvrir") ouvrirTerminal(arguments_);
        if (!(bouchon.retenir ?? []).includes(commande)) return repondre(commande);
        return new Promise((fin) => retenues.push(() => fin(repondre(commande))));
      },
      // Forme http://asset.localhost de Tauri (hors Linux) : Chromium ne charge pas le schéma
      // asset:, et le banc sert ces adresses par sa route.
      convertFileSrc(chemin, protocole = "asset") {
        return `http://${protocole}.localhost/${encodeURIComponent(chemin)}`;
      },
    },
    event: {
      listen(evenement, rappel) {
        const id = suivant++;
        if (!ecouteurs.has(evenement)) ecouteurs.set(evenement, new Map());
        ecouteurs.get(evenement).set(id, rappel);
        return Promise.resolve(() => ecouteurs.get(evenement).delete(id));
      },
    },
  };
})();
