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

// Canal de sortie d'un terminal : chaque lot d'octets arrive à `rappel` en Uint8Array (tableau
// sous 1 Kio, ArrayBuffer au-delà).
export function canal(rappel) {
  const sortie = new tauri.core.Channel();
  sortie.onmessage = (octets) =>
    rappel(octets instanceof ArrayBuffer ? new Uint8Array(octets) : Uint8Array.from(octets));
  return sortie;
}
