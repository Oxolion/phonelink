//! Etat partage entre le thread reseau et l'interface.

use chrono::{DateTime, Local};
use eframe::egui;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

static REPAINT: OnceLock<egui::Context> = OnceLock::new();

pub fn set_repaint_ctx(ctx: egui::Context) {
    let _ = REPAINT.set(ctx);
}

/// Demande a l'interface de se redessiner (appelable depuis n'importe quel thread).
pub fn repaint() {
    if let Some(c) = REPAINT.get() {
        c.request_repaint();
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PairState {
    NotPaired,
    RequestedByUs,
    RequestedByPeer,
    Paired,
}

#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub addr: String,
    pub connected: bool,
    pub pair: PairState,
    pub battery: Option<(i64, bool)>,
    pub cert_sha256: String,
    /// Telephone equipe de l'application PhoneLink (ecran et appels sans ADB).
    pub companion: bool,
    /// Version (versionCode) de l'application sur le telephone.
    pub app_version: u64,
    /// Etat de la mise a jour automatique de l'application.
    pub update_status: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScreenState {
    Idle,
    /// En attente de l'accord sur le telephone.
    Waiting,
    Streaming,
    Error(String),
}

/// Derniere image decodee de l'ecran du telephone.
#[derive(Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub rgba: Arc<Vec<u8>>,
    pub seq: u64,
}

#[derive(Clone, Debug)]
pub struct Notif {
    pub device_id: String,
    pub id: String,
    pub app: String,
    pub title: String,
    pub text: String,
    pub time: DateTime<Local>,
    pub reply_id: Option<String>,
    pub actions: Vec<String>,
    pub clearable: bool,
}

#[derive(Clone, Debug)]
pub struct Sms {
    pub id: i64,
    pub thread: i64,
    pub address: String,
    pub body: String,
    pub date: i64,
    pub outgoing: bool,
    pub pending: bool,
}

#[derive(Clone, Debug)]
pub struct Call {
    pub device_id: String,
    pub event: String,
    pub number: String,
    pub contact: String,
    pub time: DateTime<Local>,
}

/// Met un numero au format francais lisible : 06 12 34 56 78, ou +33 renvoye en 0X XX XX XX XX.
/// Les numeros non francais et les numeros courts sont laisses tels quels.
pub fn fmt_number(n: &str) -> String {
    let t = n.trim();
    if t.is_empty() {
        return t.to_string();
    }
    let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    // Format international France : +33 / 0033 suivi de 9 chiffres -> national 0XXXXXXXXX
    let national = if let Some(r) = digits.strip_prefix("0033") {
        if r.len() == 9 { Some(format!("0{r}")) } else { None }
    } else if let Some(r) = digits.strip_prefix("33") {
        if t.starts_with('+') && r.len() == 9 { Some(format!("0{r}")) } else { None }
    } else if digits.len() == 10 && digits.starts_with('0') {
        Some(digits.clone())
    } else {
        None
    };
    match national {
        Some(d) => {
            // groupe par paires : 0X XX XX XX XX
            let mut s = String::with_capacity(14);
            for (i, pair) in d.as_bytes().chunks(2).enumerate() {
                if i > 0 {
                    s.push(' ');
                }
                s.push_str(std::str::from_utf8(pair).unwrap_or(""));
            }
            s
        }
        None => t.to_string(),
    }
}

impl Call {
    pub fn who(&self) -> String {
        let num = fmt_number(&self.number);
        match (self.contact.is_empty(), self.number.is_empty()) {
            (false, false) if self.contact != self.number => format!("{} ({})", self.contact, num),
            (false, _) => self.contact.clone(),
            (true, false) => num,
            _ => "Numero masque".into(),
        }
    }
}

#[derive(Default)]
pub struct Shared {
    pub devices: BTreeMap<String, Device>,
    pub notifications: Vec<Notif>,
    /// appareil -> fil (thread_id) -> messages tries par date
    pub threads: HashMap<String, BTreeMap<i64, Vec<Sms>>>,
    pub active_call: Option<Call>,
    pub call_log: Vec<Call>,
    pub logs: Vec<String>,
    pub adb_devices: Vec<crate::adb::AdbDevice>,
    /// adb.exe trouve ?
    pub adb_tool: bool,
    /// Serie ADB utilisee pour les appels et le miroir.
    pub adb_active: Option<String>,
    /// Association sans fil en cours (QR code affiche).
    pub adb_pair: Option<AdbPair>,
    pub last_clipboard: String,
    pub screen: Option<ScreenState>,
    pub frame: Option<Frame>,
    /// Sonnerie jouee sur le PC (presente = en train de sonner).
    pub ringer: Option<crate::audio::Ringer>,
    /// Adresse de telechargement de l'application Android (serveur local).
    pub apk_url: Option<String>,
    /// appareil -> carnet d'adresses
    pub contacts: HashMap<String, Vec<Contact>>,
}

#[derive(Clone, Debug)]
pub struct Contact {
    pub id: String,
    pub name: String,
    /// (numero, type : Mobile, Domicile...)
    pub numbers: Vec<(String, String)>,
    pub starred: bool,
    /// Photo JPEG (96 px)
    pub photo: Option<Arc<Vec<u8>>>,
}

#[derive(Clone, Debug)]
pub struct AdbPair {
    pub name: String,
    pub password: String,
    pub status: String,
    pub done: bool,
}

impl AdbPair {
    pub fn new() -> Self {
        let r = uuid::Uuid::new_v4().simple().to_string();
        Self {
            name: format!("studio-phonelink-{}", &r[..6]),
            password: r[6..18].to_string(),
            status: "En attente du scan...".into(),
            done: false,
        }
    }
}

impl Shared {
    pub fn log(&mut self, msg: impl Into<String>) {
        let line = format!("[{}] {}", Local::now().format("%H:%M:%S"), msg.into());
        eprintln!("{line}");
        self.logs.push(line);
        if self.logs.len() > 1000 {
            self.logs.drain(..200);
        }
    }
}

pub type SharedState = Arc<Mutex<Shared>>;

pub fn new_shared() -> SharedState {
    Arc::new(Mutex::new(Shared::default()))
}

pub fn lock(s: &SharedState) -> MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// AppUserModelID de PhoneLink. Le nom et l'icone affiches viennent du raccourci
/// "PhoneLink.lnk" associe a cet identifiant (cf. main::ensure_start_menu_shortcut).
/// Un identifiant neuf evite le cache d'icone de Windows lie a l'ancien.
pub const APP_ID: &str = "PhoneLink.App";

/// Notification Windows (toast native), non bloquante.
pub fn toast(title: String, body: String) {
    std::thread::spawn(move || {
        let mut n = notify_rust::Notification::new();
        n.summary(&title).body(&body).appname("PhoneLink");
        #[cfg(windows)]
        n.app_id(APP_ID);
        let _ = n.show();
    });
}