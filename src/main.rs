// PhoneLink : couplage telephone Android <-> PC Windows.
// - Reseau : protocole de type KDE Connect (TLS sur le LAN) avec l'application Android PhoneLink (dossier android/) :
//   notifications, SMS, appels, batterie, presse-papiers, ecran du telephone (H.264) et controle a la souris.
// - ADB + scrcpy : methode alternative pour les telephones sans l'application.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod adb;
mod adbman;
mod audio;
mod config;
mod http;
mod i18n;
mod net;
mod protocol;
mod screen;
mod state;
mod theme;
mod tls;
mod ui;

use eframe::egui;
use std::sync::{Arc, Mutex};

/// Associe le processus a l'AppUserModelID "PhoneLink" : Windows affiche alors les
/// notifications au nom de "PhoneLink" (et non PowerShell) et regroupe la fenetre sous ce nom.
#[cfg(windows)]
fn register_app_id() {
    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
    }
    let id: Vec<u16> = state::APP_ID.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

fn main() -> eframe::Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    #[cfg(windows)]
    register_app_id();

    let mut cfg = config::Config::load();
    // Langue : choix manuel, sinon langue de Windows.
    let lang = i18n::Lang::from_code(&cfg.language).unwrap_or_else(i18n::system_lang);
    i18n::set(lang);
    // Aligne la case "demarrer avec Windows" sur l'etat reel du registre.
    cfg.start_with_windows = config::startup::is_enabled();
    // Verifie des le lancement que la configuration peut etre ecrite (antivirus...).
    cfg.save();
    let identity = match config::Identity::load_or_create(&cfg.device_id) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("Impossible de creer le certificat : {e}");
            std::process::exit(1);
        }
    };
    let cfg = Arc::new(Mutex::new(cfg));
    let shared = state::new_shared();
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
    adbman::spawn(cfg.clone(), shared.clone());

    {
        let cfg = cfg.clone();
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("reseau".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .expect("runtime tokio");
                rt.block_on(net::run(cfg, identity, shared, cmd_rx));
            })
            .expect("thread reseau");
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PhoneLink")
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([820.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        "PhoneLink",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            state::set_repaint_ctx(cc.egui_ctx.clone());
            Ok(Box::new(ui::PhoneApp::new(cfg, shared, cmd_tx)))
        }),
    )
}
