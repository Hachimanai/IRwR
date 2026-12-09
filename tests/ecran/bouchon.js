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

  window.__TAURI__ = {
    core: {
      invoke(commande, arguments_ = {}) {
        bouchon.appels.push({ commande, arguments: structuredClone(arguments_) });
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
