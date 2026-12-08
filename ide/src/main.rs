//! Colle Tauri : trouve le dépôt, ouvre la fenêtre et trace le chargement de l'écran.

use tauri::Manager;
use tauri::webview::PageLoadEvent;

fn main() {
    let courant = std::env::current_dir().expect("dossier courant illisible");
    let Some(racine) = ide::racine_du_depot(&courant) else {
        eprintln!(
            "ide : aucun dépôt de l'atelier (pieces/ et atelier/generer.py) au-dessus de {}",
            courant.display()
        );
        std::process::exit(1);
    };
    eprintln!("ide : dépôt {}", racine.display());

    tauri::Builder::default()
        .on_page_load(|webview, charge| {
            if !matches!(charge.event(), PageLoadEvent::Finished) {
                return;
            }
            let url = charge.url();
            let servi = webview
                .app_handle()
                .asset_resolver()
                .get(url.path().to_owned())
                .is_some();
            let source = if servi {
                "servie par ui/"
            } else {
                "absente de ui/"
            };
            eprintln!("ide : page chargée {url} ({source})");
        })
        .run(tauri::generate_context!())
        .expect("démarrage de Tauri");
}
