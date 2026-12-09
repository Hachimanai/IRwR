// Bouchon de window.__TAURI__ pour le banc d'écran : rend telles quelles les réponses préparées
// par le banc (window.__BOUCHON__.reponses), note chaque appel et pousse les événements émis par
// le test. Il ne calcule aucun état.
(() => {
  const bouchon = window.__BOUCHON__;
  const ecouteurs = new Map();
  let suivant = 1;
  bouchon.appels = [];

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
        if (!Object.hasOwn(bouchon.reponses, commande)) {
          return Promise.reject(`Command ${commande} not found`);
        }
        return Promise.resolve(structuredClone(bouchon.reponses[commande]));
      },
      // Même forme que Tauri sous Linux.
      convertFileSrc(chemin, protocole = "asset") {
        return `${protocole}://localhost/${encodeURIComponent(chemin)}`;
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
