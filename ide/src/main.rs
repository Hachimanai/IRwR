//! Colle Tauri : trouve le dépôt, ouvre la fenêtre, trace le chargement de l'écran, fait
//! confirmer la fermeture de la fenêtre et arrête les terminaux et les runs de l'appli à sa
//! fermeture.

mod commandes;

use ide::runs::{Commande, Journal};
use std::sync::atomic::{AtomicI32, Ordering};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};

/// Vrai pour une adresse de l'écran embarqué : la fenêtre ne navigue nulle part ailleurs.
fn adresse_de_l_ecran(url: &tauri::Url) -> bool {
    url.scheme() == "tauri" && url.host_str() == Some("localhost")
}

/// Signaux qui ferment l'appli : Ctrl+C, `kill`, terminal fermé.
const FERMETURE: [i32; 3] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP];

/// Bout d'écriture du tube que réveille le gestionnaire de signal.
static TUBE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn sur_signal(signal: libc::c_int) {
    let octet = u8::try_from(signal).unwrap_or(0);
    // SAFETY : write est permis dans un gestionnaire de signal ; le tube reste ouvert.
    unsafe { libc::write(TUBE.load(Ordering::Relaxed), (&raw const octet).cast(), 1) };
}

/// Un signal de fermeture ferme l'appli sans bandeau : ses terminaux et ses runs s'arrêtent.
/// Un gestionnaire, pas un masque : un run lancé hériterait du masque et n'entendrait plus SIGTERM.
fn fermer_sur_signal(app: AppHandle) {
    let mut tube = [0; 2];
    // SAFETY : `tube` a la place des deux descripteurs ; fermés à l'exec d'un run.
    if unsafe { libc::pipe2(tube.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        eprintln!(
            "ide : signaux de fermeture non suivis : {}",
            std::io::Error::last_os_error()
        );
        return;
    }
    TUBE.store(tube[1], Ordering::Relaxed);
    let lecture = tube[0];
    let lance = std::thread::Builder::new()
        .name("signaux".to_owned())
        .spawn(move || {
            let mut octet = 0u8;
            // SAFETY : lit un octet dans `octet`, depuis le tube ouvert plus haut.
            if unsafe { libc::read(lecture, (&raw mut octet).cast(), 1) } == 1 {
                eprintln!("ide : signal {octet} reçu, fermeture");
                app.exit(0);
            }
        });
    if let Err(erreur) = lance {
        eprintln!("ide : signaux de fermeture non suivis : {erreur}");
        return;
    }
    for signal in FERMETURE {
        let gestionnaire = sur_signal as extern "C" fn(libc::c_int);
        // SAFETY : le gestionnaire n'appelle que write, sûr dans un gestionnaire de signal.
        unsafe { libc::signal(signal, gestionnaire as libc::sighandler_t) };
    }
}

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn g_set_prgname(prgname: *const libc::c_char);
}

fn main() {
    #[cfg(target_os = "linux")]
    // SAFETY : chaîne C statique pour que GTK émette `fr.irwr.atelier` comme app_id Wayland.
    unsafe {
        g_set_prgname(c"fr.irwr.atelier".as_ptr());
    }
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

    let app = tauri::Builder::default()
        .plugin(garde)
        .invoke_handler(tauri::generate_handler![
            commandes::atelier,
            commandes::creer_piece,
            commandes::generer,
            commandes::arreter,
            commandes::ecrire_cote,
            commandes::preferences,
            commandes::noter_preferences,
            commandes::ouvrir_bambu,
            commandes::tracer_ecran,
            commandes::terminal_ouvrir,
            commandes::terminal_ecrire,
            commandes::terminal_taille,
            commandes::terminal_fermer,
            commandes::terminal_lu,
            commandes::quitter,
            commandes::fermeture_montree
        ])
        .on_window_event(|fenetre, evenement| {
            if let WindowEvent::CloseRequested { api, .. } = evenement {
                api.prevent_close();
                commandes::retenir_la_fermeture(fenetre.app_handle());
            }
        })
        .setup(move |app| {
            let reglage = commandes::Reglage {
                commande: Commande::generer(),
                journal: app
                    .path()
                    .app_log_dir()
                    .ok()
                    .map(|dossier| Journal(dossier.join("runs.log"))),
                preferences: app
                    .path()
                    .app_config_dir()
                    .ok()
                    .map(|dossier| dossier.join(ide::preferences::FICHIER)),
                chercher_bambu: Box::new(|| {
                    ide::bambu::trouver(std::env::var_os("PATH").as_deref())
                }),
                shell: ide::terminal::shell(),
                sessions: app
                    .path()
                    .app_config_dir()
                    .ok()
                    .map(|dossier| dossier.join(ide::terminal::SESSIONS)),
                verrou: app
                    .path()
                    .app_config_dir()
                    .ok()
                    .map(|dossier| dossier.join("terminaux.lock")),
                quitter: {
                    let app = app.handle().clone();
                    Box::new(move || app.exit(0))
                },
            };
            Ok(commandes::preparer(app.handle(), &racine, reglage)?)
        })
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
        .build(tauri::generate_context!())
        .expect("démarrage de Tauri");
    fermer_sur_signal(app.handle().clone());
    app.run(|app, evenement| {
        if let RunEvent::Exit = evenement {
            commandes::fermer(app);
        }
    });
}
