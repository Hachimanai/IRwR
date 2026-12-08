// Seul module qui parle au cœur Rust : les autres modules de l'écran passent par lui.
const tauri = window.__TAURI__;

// Appelle une commande Tauri exposée par le cœur ; rend sa réponse.
export function invoquer(commande, arguments_) {
  return tauri.core.invoke(commande, arguments_);
}

// Suit un événement poussé par le cœur (« affichage ») ; rend une promesse de la fonction
// qui arrête l'écoute.
export function ecouter(evenement, rappel) {
  return tauri.event.listen(evenement, (message) => rappel(message.payload));
}

// Adresse d'un fichier de out/ servi par le protocole asset ; `sortie` vient de l'atelier.
export function adresseDeSortie(sortie, relatif) {
  return tauri.core.convertFileSrc(`${sortie}/${relatif}`);
}
