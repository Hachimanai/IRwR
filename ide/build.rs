// Commandes de l'appli : une commande listée n'est appelable que par la permission
// `allow-<commande>` d'une capability. Vide, la liste ne filtre rien : toute commande écrite
// doit y figurer (tests/configuration.rs).
const COMMANDES: &[&str] = &[
    "atelier",
    "creer_piece",
    "generer",
    "arreter",
    "ecrire_cote",
    "preferences",
    "noter_preferences",
    "ouvrir_bambu",
    "tracer_ecran",
    "terminal_ouvrir",
    "terminal_ecrire",
    "terminal_taille",
    "terminal_fermer",
    "terminal_lu",
    "quitter",
    "fermeture_montree",
];

fn main() {
    let manifeste = tauri_build::AppManifest::new().commands(COMMANDES);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifeste))
        .expect("tauri-build");
}
