// Déclare les commandes de l'appli : une commande absente de cette liste n'est pas appelable,
// et une commande listée ne l'est que par la permission `allow-<commande>` d'une capability.
const COMMANDES: &[&str] = &[];

fn main() {
    let manifeste = tauri_build::AppManifest::new().commands(COMMANDES);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifeste))
        .expect("tauri-build");
}
