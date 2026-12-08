//! Colle Tauri : trouve le dépôt, ouvre la fenêtre et trace le chargement de l'écran.

mod commandes;

use tauri::Manager;
use tauri::webview::PageLoadEvent;

/// Vrai pour une adresse de l'écran embarqué : la fenêtre ne navigue nulle part ailleurs.
fn adresse_de_l_ecran(url: &tauri::Url) -> bool {
    url.scheme() == "tauri" && url.host_str() == Some("localhost")
}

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

    let garde = tauri::plugin::Builder::<tauri::Wry>::new("navigation")
        .on_navigation(|_, url| {
            let admise = adresse_de_l_ecran(url);
            if !admise {
                eprintln!("ide : navigation refusée vers {url}");
            }
            admise
        })
        .build();

    tauri::Builder::default()
        .plugin(garde)
        .invoke_handler(tauri::generate_handler![commandes::atelier])
        .setup(move |app| Ok(commandes::preparer(app.handle(), &racine)?))
        .on_page_load(|webview, charge| {
            if !matches!(charge.event(), PageLoadEvent::Finished) {
                return;
            }
            let url = charge.url();
            let servi = adresse_de_l_ecran(url)
                && webview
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
