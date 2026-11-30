use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Dossier de donnees : %APPDATA%\PhoneLink
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("PhoneLink");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TrustedDevice {
    pub name: String,
    /// SHA-256 (hex) du certificat du telephone, verifie a chaque connexion.
    pub cert_sha256: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct MirrorOptions {
    pub max_size: u32,
    pub bitrate_mbps: u32,
    pub max_fps: u32,
    pub turn_screen_off: bool,
    pub stay_awake: bool,
    pub audio: bool,
    pub always_on_top: bool,
    pub show_touches: bool,
    pub fullscreen: bool,
}

impl Default for MirrorOptions {
    fn default() -> Self {
        Self {
            max_size: 1280,
            bitrate_mbps: 8,
            max_fps: 60,
            turn_screen_off: false,
            stay_awake: true,
            audio: true,
            always_on_top: false,
            show_touches: false,
            fullscreen: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub device_id: String,
    pub device_name: String,
    pub trusted: BTreeMap<String, TrustedDevice>,
    pub desktop_notifications: bool,
    pub sync_clipboard: bool,
    pub adb_path: String,
    pub scrcpy_path: String,
    pub adb_serial: String,
    pub manual_ips: Vec<String>,
    pub mirror: MirrorOptions,
    /// Lancer PhoneLink au demarrage de Windows.
    pub start_with_windows: bool,
    /// Notifier aussi l'etat des appels et la batterie faible dans Windows.
    pub notify_calls: bool,
    /// Couper automatiquement la sonnerie du telephone a l'arrivee d'un appel.
    pub auto_mute_ringer: bool,
    /// Faire sonner le PC a l'arrivee d'un appel.
    pub pc_ring: bool,
    /// Jouer un son sur le PC a l'arrivee d'une notification.
    pub notify_sound: bool,
    /// Volume du son de notification (0.0 a 1.0).
    pub notify_volume: f32,
    /// Fichier audio personnalise pour les notifications (vide = son par defaut).
    pub notify_sound_path: String,
    /// Messages proposes pour rejeter un appel par SMS.
    pub reject_messages: Vec<String>,
    /// Code langue ("fr", "en"...) ou vide = langue de Windows.
    pub language: String,
    /// Le bouton X reduit la fenetre au lieu de quitter l'application.
    pub minimize_on_close: bool,
    /// Demarrer directement reduit dans la barre systeme (sans ouvrir la fenetre).
    pub start_hidden: bool,
}

fn default_reject_messages() -> Vec<String> {
    vec![
        "Je vous rappelle.".into(),
        "Je ne peux pas répondre pour le moment.".into(),
        "En réunion, je reviens vers vous.".into(),
    ]
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device_id: String::new(),
            device_name: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into()),
            trusted: BTreeMap::new(),
            desktop_notifications: true,
            sync_clipboard: false,
            adb_path: String::new(),
            scrcpy_path: String::new(),
            adb_serial: String::new(),
            manual_ips: Vec::new(),
            mirror: MirrorOptions::default(),
            start_with_windows: false,
            notify_calls: true,
            auto_mute_ringer: false,
            pc_ring: false,
            notify_sound: true,
            notify_volume: 0.6,
            notify_sound_path: String::new(),
            reject_messages: default_reject_messages(),
            language: String::new(),
            minimize_on_close: false,
            start_hidden: false,
        }
    }
}

/// Demarrage automatique avec Windows (cle de registre HKCU\...\Run).
pub mod startup {
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "PhoneLink";

    fn reg(args: &[&str]) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            std::process::Command::new("reg")
                .args(args)
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        }
        #[cfg(not(windows))]
        {
            let _ = args;
            false
        }
    }

    pub fn is_enabled() -> bool {
        reg(&["query", KEY, "/v", NAME])
    }

    pub fn set(enabled: bool) -> bool {
        if enabled {
            match std::env::current_exe() {
                Ok(exe) => reg(&["add", KEY, "/v", NAME, "/t", "REG_SZ", "/d", &format!("\"{}\"", exe.display()), "/f"]),
                Err(_) => false,
            }
        } else {
            reg(&["delete", KEY, "/v", NAME, "/f"])
        }
    }
}

fn valid_device_id(id: &str) -> bool {
    (32..=38).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

impl Config {
    fn path() -> PathBuf {
        data_dir().join("config.json")
    }

    pub fn load() -> Self {
        let mut cfg: Config = std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if !valid_device_id(&cfg.device_id) {
            cfg.device_id = uuid::Uuid::new_v4().simple().to_string();
            // Nouvel identifiant : l'ancien certificat ne correspond plus.
            let _ = std::fs::remove_file(data_dir().join("cert.der"));
            let _ = std::fs::remove_file(data_dir().join("key.der"));
            cfg.save();
        }
        cfg
    }

    pub fn save(&self) {
        let res = serde_json::to_string_pretty(self)
            .map_err(|e| e.to_string())
            .and_then(|s| std::fs::write(Self::path(), s).map_err(|e| e.to_string()));
        let mut err = SAVE_ERROR.lock().unwrap_or_else(|e| e.into_inner());
        match res {
            Ok(()) => *err = None,
            Err(e) => {
                eprintln!("Enregistrement de la configuration impossible : {e}");
                *err = Some(format!("{} : {e}", Self::path().display()));
            }
        }
    }
}

/// Derniere erreur d'enregistrement (ex. bloque par un antivirus), affichee par l'interface.
pub static SAVE_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

impl Config {
}

/// Certificat auto-signe de ce PC (CN = device_id, exige par KDE Connect).
pub struct Identity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
}

impl Identity {
    pub fn load_or_create(device_id: &str) -> Result<Self, String> {
        let dir = data_dir();
        let cert_p = dir.join("cert.der");
        let key_p = dir.join("key.der");
        if let (Ok(cert_der), Ok(key_der)) = (std::fs::read(&cert_p), std::fs::read(&key_p)) {
            return Ok(Self { cert_der, key_der });
        }

        let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
        let mut params =
            rcgen::CertificateParams::new(Vec::<String>::new()).map_err(|e| e.to_string())?;
        let mut dn = rcgen::DistinguishedName::new();
        dn.push(rcgen::DnType::CommonName, device_id.to_string());
        dn.push(rcgen::DnType::OrganizationName, "KDE".to_string());
        dn.push(rcgen::DnType::OrganizationalUnitName, "KDE Connect".to_string());
        params.distinguished_name = dn;
        params.not_before = rcgen::date_time_ymd(2020, 1, 1);
        params.not_after = rcgen::date_time_ymd(2050, 1, 1);
        let cert = params.self_signed(&key).map_err(|e| e.to_string())?;

        let id = Self {
            cert_der: cert.der().to_vec(),
            key_der: key.serialize_der(),
        };
        std::fs::write(&cert_p, &id.cert_der).map_err(|e| e.to_string())?;
        std::fs::write(&key_p, &id.key_der).map_err(|e| e.to_string())?;
        Ok(id)
    }
}
