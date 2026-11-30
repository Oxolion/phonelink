//! Gestionnaire ADB en arriere-plan :
//! - surveille les appareils ADB et choisit automatiquement le telephone actif ;
//! - realise l'association sans fil par QR code (Android 11+) ;
//! - se reconnecte tout seul au telephone deja associe (decouverte mDNS).

use crate::adb::{self, MdnsService};
use crate::config::Config;
use crate::state::{self, PairState, SharedState};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn spawn(cfg: Arc<Mutex<Config>>, shared: SharedState) {
    std::thread::Builder::new()
        .name("adb".into())
        .spawn(move || {
            let mut last_auto = Instant::now() - Duration::from_secs(60);
            loop {
                tick(&cfg, &shared, &mut last_auto);
                let pairing = state::lock(&shared).adb_pair.as_ref().map(|p| !p.done).unwrap_or(false);
                std::thread::sleep(Duration::from_millis(if pairing { 1500 } else { 3000 }));
            }
        })
        .expect("thread adb");
}

fn set_pair_status(shared: &SharedState, status: impl Into<String>, done: bool) {
    let mut st = state::lock(shared);
    if let Some(p) = st.adb_pair.as_mut() {
        p.status = status.into();
        p.done = done;
    }
    drop(st);
    state::repaint();
}

fn host(addr: &str) -> &str {
    addr.rsplit_once(':').map(|(h, _)| h).unwrap_or(addr)
}

fn connect_from_mdns(adb: &Path, services: &[MdnsService], only_host: Option<&str>) -> bool {
    let mut ok = false;
    for s in services.iter().filter(|s| !s.pairing) {
        if only_host.map(|h| host(&s.addr) == h).unwrap_or(true) && adb::connect(adb, &s.addr).is_ok() {
            ok = true;
        }
    }
    ok
}

fn tick(cfg: &Arc<Mutex<Config>>, shared: &SharedState, last_auto: &mut Instant) {
    let (adb_cfg, scrcpy_cfg, preferred) = {
        let c = cfg.lock().unwrap_or_else(|e| e.into_inner());
        (c.adb_path.clone(), c.scrcpy_path.clone(), c.adb_serial.clone())
    };
    let Some(adb) = adb::resolve_adb(&adb_cfg, &scrcpy_cfg) else {
        let mut st = state::lock(shared);
        st.adb_tool = false;
        st.adb_active = None;
        st.adb_devices.clear();
        return;
    };
    state::lock(shared).adb_tool = true;

    // Association par QR code en cours ?
    let pairing = state::lock(shared).adb_pair.clone().filter(|p| !p.done);
    if let Some(p) = pairing {
        if let Ok(services) = adb::mdns_services(&adb) {
            if let Some(s) = services.iter().find(|s| s.pairing && s.name == p.name) {
                set_pair_status(shared, "Association en cours...", false);
                match adb::pair(&adb, &s.addr, &p.password) {
                    Ok(_) => {
                        set_pair_status(shared, "Associé. Connexion...", false);
                        let h = host(&s.addr).to_string();
                        let mut connected = false;
                        for _ in 0..8 {
                            if let Ok(list) = adb::devices(&adb) {
                                if list.iter().any(|d| d.ready() && d.wireless) {
                                    connected = true;
                                    break;
                                }
                            }
                            if let Ok(svcs) = adb::mdns_services(&adb) {
                                if connect_from_mdns(&adb, &svcs, Some(&h)) {
                                    connected = true;
                                    break;
                                }
                            }
                            std::thread::sleep(Duration::from_secs(1));
                        }
                        let msg = if connected { "Connecté sans fil" } else { "Associé : la connexion se fera automatiquement" };
                        set_pair_status(shared, msg, true);
                        state::lock(shared).log(format!("ADB sans fil : {msg}"));
                    }
                    Err(e) => {
                        set_pair_status(shared, format!("Échec de l'association : {e}. Générez un nouveau code."), false);
                    }
                }
            }
        }
    }

    let mut devices = adb::devices(&adb).unwrap_or_default();

    // Reconnexion automatique au telephone deja associe.
    if !devices.iter().any(|d| d.ready()) && last_auto.elapsed() > Duration::from_secs(10) {
        *last_auto = Instant::now();
        if let Ok(services) = adb::mdns_services(&adb) {
            if connect_from_mdns(&adb, &services, None) {
                devices = adb::devices(&adb).unwrap_or_default();
            }
        }
    }

    // Choix du telephone actif : prefere celui choisi, puis celui qui a la meme IP que le telephone KDE Connect.
    let kde_ip: Option<String> = {
        let st = state::lock(shared);
        st.devices
            .values()
            .find(|d| d.connected && d.pair == PairState::Paired)
            .map(|d| d.addr.clone())
    };
    let ready: Vec<&adb::AdbDevice> = devices.iter().filter(|d| d.ready()).collect();
    let active = ready
        .iter()
        .find(|d| !preferred.is_empty() && d.serial == preferred)
        .or_else(|| ready.iter().find(|d| kde_ip.as_ref().map(|ip| d.serial.starts_with(ip.as_str())).unwrap_or(false)))
        .or_else(|| ready.iter().find(|d| !d.wireless))
        .or_else(|| ready.first())
        .map(|d| d.serial.clone());

    let mut st = state::lock(shared);
    let changed = st.adb_active != active || st.adb_devices.len() != devices.len();
    if changed {
        match (&st.adb_active, &active) {
            (None, Some(s)) => {
                let model = devices.iter().find(|d| &d.serial == s).map(|d| d.model.clone()).unwrap_or_default();
                st.log(format!("ADB connecté : {model} [{s}]"));
            }
            (Some(_), None) => st.log("ADB déconnecté"),
            _ => {}
        }
    }
    st.adb_active = active;
    st.adb_devices = devices;
    drop(st);
    if changed {
        state::repaint();
    }
}
