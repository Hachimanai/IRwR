// Seul module qui parle au cœur Rust : les autres modules de l'écran passent par lui.
const tauri = window.__TAURI__;

// Appelle une commande Tauri exposée par le cœur ; rend sa réponse.
export function invoquer(commande, arguments_) {
  return tauri.core.invoke(commande, arguments_);
}
