//! Interface graphique (egui / eframe).

use crate::adb;
use crate::config::Config;
use crate::i18n::{self, t};
use crate::net::Command;
use crate::protocol::{self, Packet};
use crate::state::{self, AdbPair, Call, Contact, Device, Notif, PairState, SharedState, Sms};
use crate::theme::{self, ic, Kind, ACCENT, BORDER, CARD, CARD_HI, GREEN, GREEN_SOFT, MUTED, ORANGE, ORANGE_SOFT, RED, RED_SOFT};
use chrono::{Local, TimeZone, Timelike};
use eframe::egui::{self, Align, Color32, Frame, Label, Layout, Margin, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Home,
    Notifications,
    Messages,
    Calls,
    Contacts,
    Screen,
    Devices,
    Settings,
    Logs,
}

#[derive(PartialEq, Clone, Copy)]
enum AdbMode {
    Qr,
    Code,
    Usb,
}

pub struct PhoneApp {
    cfg: Arc<Mutex<Config>>,
    state: SharedState,
    tx: UnboundedSender<Command>,
    tab: Tab,
    selected: Option<String>,
    // notifications
    reply_open: Option<String>,
    reply_drafts: HashMap<String, String>,
    // messages
    thread: Option<i64>,
    new_conv: bool,
    new_number: String,
    draft: String,
    // appels
    dial: String,
    // ecran / adb
    adb_status: Arc<Mutex<String>>,
    adb_mode: AdbMode,
    pair_addr: String,
    pair_code: String,
    // parametres
    ip_input: String,
    name_input: String,
    // ecran (application compagnon)
    screen_tex: Option<egui::TextureHandle>,
    tex_seq: u64,
    drag_start: Option<(egui::Pos2, std::time::Instant)>,
    show_adb: bool,
    // contacts
    contact_search: String,
    msg_search: String,
    contact_sel: Option<String>,
    photos: HashMap<String, Option<egui::TextureHandle>>,
    // vrai quand l'utilisateur demande explicitement a quitter (bouton Quitter)
    quitting: bool,
    // barre systeme : icone presente uniquement quand la fenetre est masquee
    #[cfg(windows)]
    tray: Option<tray_icon::TrayIcon>,
    hidden: bool,
}

fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn fmt_ms(ms: i64) -> String {
    match Local.timestamp_millis_opt(ms).single() {
        Some(t) if t.date_naive() == Local::now().date_naive() => t.format("%H:%M").to_string(),
        Some(t) => t.format("%d/%m").to_string(),
        None => String::new(),
    }
}

fn fmt_time(t: &chrono::DateTime<Local>) -> String {
    if t.date_naive() == Local::now().date_naive() {
        t.format("%H:%M").to_string()
    } else {
        t.format("%d/%m %H:%M").to_string()
    }
}

/// Numero normalise pour comparer (8 derniers chiffres).
fn num_key(n: &str) -> String {
    let d: String = n.chars().filter(|c| c.is_ascii_digit()).collect();
    d[d.len().saturating_sub(8)..].to_string()
}

/// Icone 32x32 (RGBA) pour la barre systeme : telephone blanc sur carre bleu arrondi.
#[cfg(windows)]
fn tray_rgba() -> (Vec<u8>, u32, u32) {
    let s = 32usize;
    let mut px = vec![0u8; s * s * 4];
    // Point dans un rectangle arrondi [0,w]x[0,h] de rayon r.
    let inside = |x: f32, y: f32, w: f32, h: f32, r: f32| -> bool {
        let cx = x.clamp(r, w - r);
        let cy = y.clamp(r, h - r);
        ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() <= r + 0.5
    };
    let put = |px: &mut [u8], xx: usize, yy: usize, c: (u8, u8, u8)| {
        let i = (yy * s + xx) * 4;
        px[i] = c.0;
        px[i + 1] = c.1;
        px[i + 2] = c.2;
        px[i + 3] = 255;
    };
    let (pw, ph) = (12.0f32, 20.0f32);
    let (ox, oy) = ((s as f32 - pw) / 2.0, (s as f32 - ph) / 2.0);
    for yy in 0..s {
        for xx in 0..s {
            let (x, y) = (xx as f32 + 0.5, yy as f32 + 0.5);
            if inside(x, y, s as f32, s as f32, 6.0) {
                put(&mut px, xx, yy, (92, 140, 255)); // bleu accent
            }
            let (lx, ly) = (x - ox, y - oy);
            if lx >= 0.0 && ly >= 0.0 && lx <= pw && ly <= ph && inside(lx, ly, pw, ph, 2.5) {
                put(&mut px, xx, yy, (255, 255, 255)); // corps du telephone
            }
        }
    }
    (px, s as u32, s as u32)
}

/// Cree l'icone de la barre systeme avec un menu (Afficher / Quitter).
#[cfg(windows)]
fn build_tray() -> Option<tray_icon::TrayIcon> {
    use tray_icon::menu::{Menu, MenuItem};
    let (rgba, w, h) = tray_rgba();
    let icon = tray_icon::Icon::from_rgba(rgba, w, h).ok()?;
    let menu = Menu::new();
    let show = MenuItem::with_id("show", i18n::t("Afficher PhoneLink"), true, None);
    let quit = MenuItem::with_id("quit", i18n::t("Quitter PhoneLink"), true, None);
    menu.append(&show).ok()?;
    menu.append(&quit).ok()?;
    tray_icon::TrayIconBuilder::new()
        .with_tooltip("PhoneLink")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()
        .ok()
}

impl PhoneApp {
    pub fn new(cfg: Arc<Mutex<Config>>, state: SharedState, tx: UnboundedSender<Command>) -> Self {
        let name_input = lk(&cfg).device_name.clone();
        let _ = tx.send(Command::Discover);
        Self {
            cfg,
            state,
            tx,
            tab: Tab::Home,
            selected: None,
            reply_open: None,
            reply_drafts: HashMap::new(),
            thread: None,
            new_conv: false,
            new_number: String::new(),
            draft: String::new(),
            dial: String::new(),
            adb_status: Arc::new(Mutex::new(String::new())),
            adb_mode: AdbMode::Qr,
            pair_addr: String::new(),
            pair_code: String::new(),
            ip_input: String::new(),
            name_input,
            screen_tex: None,
            tex_seq: 0,
            drag_start: None,
            show_adb: false,
            contact_search: String::new(),
            msg_search: String::new(),
            contact_sel: None,
            photos: HashMap::new(),
            quitting: false,
            #[cfg(windows)]
            tray: None,
            hidden: false,
        }
    }

    /// Masque la fenetre dans la barre systeme (icone cliquable), au lieu de quitter.
    #[cfg(windows)]
    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        if self.tray.is_none() {
            self.tray = build_tray();
        }
        if self.tray.is_some() {
            self.hidden = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.request_repaint_after(Duration::from_millis(200));
        } else {
            // Si la barre systeme echoue, on se rabat sur une simple reduction.
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    /// Restaure la fenetre et retire l'icone de la barre systeme.
    #[cfg(windows)]
    fn show_window(&mut self, ctx: &egui::Context) {
        self.hidden = false;
        self.tray = None; // le drop retire l'icone
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Le telephone actif a-t-il l'application PhoneLink ?
    fn companion(&self) -> bool {
        let st = state::lock(&self.state);
        self.selected.as_ref().and_then(|id| st.devices.get(id)).map(|d| d.companion).unwrap_or(false)
    }

    /// Decrocher / raccrocher : via l'application si possible, sinon via ADB.
    fn call_action(&self, action: &'static str) {
        state::lock(&self.state).ringer = None; // coupe la sonnerie du PC
        if self.companion() {
            self.send(protocol::call(action, ""));
        } else if action == "answer" {
            self.adb_job("Décrocher", |a, s| adb::answer(a, s));
        } else {
            self.adb_job("Raccrocher", |a, s| adb::hang_up(a, s));
        }
    }

    /// Rejette l'appel en cours (raccroche) et envoie un SMS au correspondant.
    fn reject_with_sms(&self, number: &str, text: &str) {
        self.call_action("hangup");
        if !number.trim().is_empty() {
            self.send(protocol::sms_send(number.trim(), text));
            state::lock(&self.state).log(format!("Appel rejeté, SMS envoyé à {}", number.trim()));
        }
    }

    fn cmd(&self, c: Command) {
        let _ = self.tx.send(c);
    }

    fn send(&self, p: Packet) {
        match &self.selected {
            Some(id) => self.cmd(Command::Send(id.clone(), p)),
            None => state::lock(&self.state).log("Aucun téléphone appairé et connecté"),
        }
    }

    fn adb_ready(&self) -> bool {
        state::lock(&self.state).adb_active.is_some()
    }

    /// Operation ADB dans un thread pour ne pas figer l'interface.
    fn adb_job<F>(&self, label: &str, f: F)
    where
        F: FnOnce(&Path, &str) -> Result<String, String> + Send + 'static,
    {
        let adb_path = {
            let c = lk(&self.cfg);
            adb::resolve_adb(&c.adb_path, &c.scrcpy_path)
        };
        let serial = state::lock(&self.state).adb_active.clone().unwrap_or_default();
        let status = self.adb_status.clone();
        let shared = self.state.clone();
        let label = label.to_string();
        *lk(&status) = format!("{label}...");
        std::thread::spawn(move || {
            let msg = match adb_path {
                None => "adb introuvable : placez le dossier scrcpy à côté de PhoneLink.exe".to_string(),
                Some(p) => match f(&p, &serial) {
                    Ok(o) if o.is_empty() => format!("{label} : OK"),
                    Ok(o) => format!("{label} : {o}"),
                    Err(e) => format!("{label} : échec ({e})"),
                },
            };
            *lk(&status) = msg.clone();
            state::lock(&shared).log(msg);
            state::repaint();
        });
    }

    fn place_call(&self, number: String) {
        if self.companion() {
            self.send(protocol::call("dial", &number));
            *lk(&self.adb_status) = format!("Appel de {number} depuis le téléphone...");
            return;
        }
        if !self.adb_ready() {
            state::lock(&self.state).log("Appel impossible : ADB non connecté (page Écran)");
            *lk(&self.adb_status) = "Connectez d'abord ADB (page Écran) pour appeler depuis le PC.".into();
            return;
        }
        self.adb_job("Appel", move |adb, serial| adb::call(adb, serial, &number));
    }

    fn launch_mirror(&self) {
        let (scrcpy, adb_path, opts) = {
            let c = lk(&self.cfg);
            (adb::find_tool("scrcpy", &c.scrcpy_path), adb::resolve_adb(&c.adb_path, &c.scrcpy_path), c.mirror.clone())
        };
        let serial = state::lock(&self.state).adb_active.clone().unwrap_or_default();
        let msg = match scrcpy {
            None => "scrcpy introuvable".to_string(),
            Some(s) => match adb::launch_scrcpy(&s, adb_path.as_deref(), &serial, &opts) {
                Ok(()) => "Écran du téléphone ouvert dans une nouvelle fenêtre".to_string(),
                Err(e) => e,
            },
        };
        *lk(&self.adb_status) = msg.clone();
        state::lock(&self.state).log(msg);
    }

    /// Nom connu pour un numero : carnet d'adresses du telephone, sinon historique d'appels.
    fn contacts(&self) -> HashMap<String, String> {
        let st = state::lock(&self.state);
        let mut m: HashMap<String, String> = st
            .call_log
            .iter()
            .filter(|c| !c.contact.is_empty() && !c.number.is_empty())
            .map(|c| (num_key(&c.number), c.contact.clone()))
            .collect();
        if let Some(list) = self.selected.as_ref().and_then(|id| st.contacts.get(id)) {
            for c in list {
                for (n, _) in &c.numbers {
                    m.insert(num_key(n), c.name.clone());
                }
            }
        }
        m
    }

    fn contact_list(&self) -> Vec<Contact> {
        let st = state::lock(&self.state);
        self.selected.as_ref().and_then(|id| st.contacts.get(id)).cloned().unwrap_or_default()
    }

    /// numero normalise -> contact
    fn contact_index(&self) -> HashMap<String, Contact> {
        let mut m = HashMap::new();
        for c in self.contact_list() {
            for (n, _) in &c.numbers {
                m.insert(num_key(n), c.clone());
            }
        }
        m
    }

    fn photo(&mut self, ctx: &egui::Context, c: &Contact) -> Option<egui::TextureHandle> {
        let bytes = c.photo.as_ref()?;
        let key = format!("{}-{}", c.id, bytes.len());
        if let Some(t) = self.photos.get(&key) {
            return t.clone();
        }
        let tex = image::load_from_memory(bytes).ok().map(|img| {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            ctx.load_texture(
                format!("photo-{key}"),
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw()),
                egui::TextureOptions::LINEAR,
            )
        });
        self.photos.insert(key, tex.clone());
        tex
    }

    /// Photo du contact si elle existe, sinon pastille avec l'initiale.
    fn person_avatar(&mut self, ui: &mut Ui, contact: Option<&Contact>, seed: &str, name: &str, size: f32) {
        if let Some(c) = contact {
            if let Some(tex) = self.photo(ui.ctx(), c) {
                ui.add(
                    egui::Image::new(egui::load::SizedTexture::new(tex.id(), Vec2::splat(size)))
                        .fit_to_exact_size(Vec2::splat(size))
                        .corner_radius(size / 2.0),
                );
                return;
            }
            theme::avatar(ui, &c.name, &c.name, size);
            return;
        }
        theme::avatar(ui, seed, name, size);
    }

    /// Ouvre la conversation SMS avec ce numero (ou un nouveau message).
    fn open_sms(&mut self, number: &str) {
        let key = num_key(number);
        let found = self
            .sorted_threads()
            .into_iter()
            .find(|(_, m)| m.iter().any(|x| num_key(&x.address) == key))
            .map(|(t, _)| t);
        match found {
            Some(t) => {
                self.thread = Some(t);
                self.new_conv = false;
                self.send(protocol::sms_request_conversation(t));
            }
            None => {
                self.thread = None;
                self.new_conv = true;
                self.new_number = number.to_string();
            }
        }
        self.tab = Tab::Messages;
    }
}

/// Contacts correspondant a une saisie (nom ou chiffres) : (contact, numero, type).
fn suggest(list: &[Contact], query: &str, max: usize) -> Vec<(Contact, String, String)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let digits: String = q.chars().filter(|c| c.is_ascii_digit()).collect();
    let has_letters = q.chars().any(|c| c.is_alphabetic());
    let mut out = Vec::new();
    for c in list {
        let name_ok = has_letters && c.name.to_lowercase().contains(&q);
        for (n, t) in &c.numbers {
            let nd: String = n.chars().filter(|c| c.is_ascii_digit()).collect();
            let num_ok = !has_letters && digits.len() >= 2 && (nd.contains(&digits) || nd.contains(digits.trim_start_matches('0')));
            if name_ok || num_ok {
                out.push((c.clone(), n.clone(), t.clone()));
                break;
            }
        }
        if out.len() >= max {
            break;
        }
    }
    out
}

/// Ouvre un dossier dans l'explorateur Windows.
fn open_folder(path: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer")
            .arg(path)
            .creation_flags(0x0800_0000)
            .spawn();
    }
    #[cfg(not(windows))]
    let _ = path;
}

/// Numero a appeler : la saisie si c'est un numero, sinon le premier contact trouve.
fn dial_target(input: &str, sugg: &[(Contact, String, String)]) -> Option<String> {
    let t = input.trim();
    if t.is_empty() {
        return None;
    }
    if t.chars().all(|c| c.is_ascii_digit() || "+*#,; ().-".contains(c)) {
        return Some(t.to_string());
    }
    sugg.first().map(|(_, n, _)| n.clone())
}

const EMOJIS: &[&str] = &[
    "😀", "😂", "🤣", "😊", "😍", "🥰", "😘", "😉", "😎", "🤔", "😅", "🙂", "😇", "🥳", "😴", "🙄", "😬", "😢", "😭", "😡",
    "😱", "🤗", "🤩", "😋", "🤪", "😏", "😮", "🥺", "🤯", "🤝", "🙏", "👍", "👎", "👏", "🙌", "💪", "👌", "✌️", "🤞", "👋",
    "❤️", "🧡", "💛", "💚", "💙", "💜", "💔", "😻", "🔥", "✨", "🎉", "🎂", "🎁", "⭐", "✅", "❌", "⚠️", "💯", "💤", "👀",
    "☀️", "🌙", "🌧️", "❄️", "☕", "🍕", "🍔", "🍟", "🍺", "🍷", "⚽", "🚗", "✈️", "🏠", "💼", "📞", "📱", "💬", "📷", "🎵",
];

/// Bouton qui ouvre une grille d'emojis et les ajoute au texte.
fn emoji_picker(ui: &mut Ui, target: &mut String) {
    ui.menu_button(RichText::new(t("😀")).size(20.0), |ui| {
        ui.set_max_width(330.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(2.0);
            for e in EMOJIS {
                if ui.add(egui::Button::new(RichText::new(*e).size(22.0)).frame(false).min_size(Vec2::splat(32.0))).clicked() {
                    target.push_str(e);
                }
            }
        });
    })
    .response
    .on_hover_text(t("Emojis (ou Windows + point)"));
}

impl eframe::App for PhoneApp {
    // Appele a chaque image, meme quand la fenetre est masquee dans la barre systeme :
    // c'est ici qu'on surveille l'icone pour rouvrir ou quitter.
    #[cfg(windows)]
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.tray.is_some() {
            while let Ok(ev) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                if ev.id == "quit" {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else if ev.id == "show" {
                    self.show_window(ctx);
                }
            }
            while let Ok(ev) = tray_icon::TrayIconEvent::receiver().try_recv() {
                if let tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } = ev
                {
                    self.show_window(ctx);
                }
            }
            if self.hidden {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        ui.ctx().request_repaint_after(Duration::from_secs(1));

        // Bouton X : selon le reglage, placer PhoneLink dans la barre systeme au lieu de quitter.
        if ui.ctx().input(|i| i.viewport().close_requested()) && !self.quitting {
            if lk(&self.cfg).minimize_on_close {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
                #[cfg(windows)]
                {
                    let ctx = ui.ctx().clone();
                    self.hide_to_tray(&ctx);
                }
            }
        }

        let (devices, active_call, notif_count) = {
            let st = state::lock(&self.state);
            let n = st.notifications.iter().filter(|n| Some(&n.device_id) == self.selected.as_ref()).count();
            (st.devices.clone(), st.active_call.clone(), n)
        };
        let valid = |id: &String| devices.get(id).map(|d| d.connected && d.pair == PairState::Paired).unwrap_or(false);
        if !self.selected.as_ref().map(valid).unwrap_or(false) {
            self.selected = devices.values().find(|d| d.connected && d.pair == PairState::Paired).map(|d| d.id.clone());
        }

        // Raccourcis clavier pendant un appel : F9 décrocher, F10 raccrocher/rejeter.
        if active_call.is_some() {
            let (answer, hang) = ui.input(|i| (i.key_pressed(egui::Key::F9), i.key_pressed(egui::Key::F10)));
            if answer && active_call.as_ref().map(|c| c.event == "ringing").unwrap_or(false) {
                self.call_action("answer");
            } else if hang {
                self.call_action("hangup");
            }
        }

        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(250.0)
            .frame(Frame::new().fill(theme::SIDEBAR).inner_margin(Margin::symmetric(14, 18)))
            .show(ui, |ui| self.sidebar(ui, &devices, notif_count));

        let save_err = crate::config::SAVE_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(err) = save_err {
            egui::Panel::top("erreur")
                .frame(Frame::new().fill(theme::BG).inner_margin(Margin { left: 28, right: 28, top: 16, bottom: 0 }))
                .show(ui, |ui| {
                    Frame::new()
                        .fill(RED_SOFT)
                        .stroke(Stroke::new(1.0, RED.gamma_multiply(0.5)))
                        .corner_radius(14.0)
                        .inner_margin(Margin::symmetric(16, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(theme::with_icon(ic::INFO, "Réglages non enregistrés : l'appairage sera perdu au prochain lancement. Autorisez PhoneLink.exe dans votre antivirus.")).color(RED));
                            ui.label(theme::muted(err).size(12.0));
                        });
                });
        }

        if let Some(call) = &active_call {
            egui::Panel::top("appel")
                .frame(Frame::new().fill(theme::BG).inner_margin(Margin { left: 28, right: 28, top: 16, bottom: 0 }))
                .show(ui, |ui| self.call_banner(ui, call));
        }

        egui::CentralPanel::default()
            .frame(Frame::new().fill(theme::BG).inner_margin(Margin { left: 28, right: 28, top: 24, bottom: 16 }))
            .show(ui, |ui| match self.tab {
                Tab::Home => self.page_home(ui, &devices),
                Tab::Notifications => self.page_notifications(ui),
                Tab::Messages => self.page_messages(ui),
                Tab::Calls => self.page_calls(ui),
                Tab::Contacts => self.page_contacts(ui),
                Tab::Screen => self.page_screen(ui),
                Tab::Devices => self.page_devices(ui, &devices),
                Tab::Settings => self.page_settings(ui),
                Tab::Logs => self.page_logs(ui),
            });
    }
}

// ================================================================ cadre general
impl PhoneApp {
    fn sidebar(&mut self, ui: &mut Ui, devices: &BTreeMap<String, Device>, notif_count: usize) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), Sense::hover());
            ui.painter().rect_filled(rect, 11.0, ACCENT);
            let glyph = match theme::icon(ic::DEVICE) {
                "" => "P",
                g => g,
            };
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, glyph, egui::FontId::new(19.0, theme::bold_family()), Color32::WHITE);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(theme::bold("PhoneLink", 20.0));
                ui.label(theme::muted("Votre téléphone sur le PC").size(12.0));
            });
        });
        ui.add_space(24.0);

        let items: [(Tab, &'static str, &str, usize); 9] = [
            (Tab::Home, ic::HOME, "Accueil", 0),
            (Tab::Notifications, ic::BELL, "Notifications", notif_count),
            (Tab::Messages, ic::CHAT, "Messages", 0),
            (Tab::Calls, ic::PHONE, "Appels", 0),
            (Tab::Contacts, ic::PEOPLE, "Contacts", 0),
            (Tab::Screen, ic::SCREEN, "Écran", 0),
            (Tab::Devices, ic::DEVICE, "Appareils", 0),
            (Tab::Settings, ic::SETTINGS, "Réglages", 0),
            (Tab::Logs, ic::LIST, "Journal", 0),
        ];
        for (i, (tab, icon, label, badge)) in items.into_iter().enumerate() {
            if i == 6 {
                ui.add_space(10.0);
                ui.label(theme::muted("SYSTÈME").size(11.0));
            }
            if theme::nav_item(ui, icon, label, self.tab == tab, badge).clicked() {
                self.tab = tab;
            }
        }

        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            let me = lk(&self.cfg).device_name.clone();
            ui.label(theme::muted(i18n::t1("Ce PC : {}", me)).size(11.5));
            ui.add_space(6.0);
            let phone = self.selected.as_ref().and_then(|id| devices.get(id)).cloned();
            let resp = Frame::new()
                .fill(CARD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(14.0)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    // Layout bas -> haut : la batterie est ajoutee avant l'en-tete.
                    ui.set_width(ui.available_width());
                    if let Some((pct, charging)) = phone.as_ref().and_then(|d| d.battery) {
                        ui.horizontal(|ui| {
                            theme::battery_bar(ui, pct, charging, ui.available_width() - 70.0);
                            ui.label(RichText::new(format!("{pct} %{}", if charging { " +" } else { "" })).size(12.5).color(MUTED));
                        });
                    }
                    {
                        ui.horizontal(|ui| {
                            let col = if phone.is_some() { GREEN } else { MUTED };
                            theme::icon_avatar(ui, ic::DEVICE, col, 36.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                match &phone {
                                    Some(d) => {
                                        ui.add(Label::new(theme::bold(&d.name, 14.5)).truncate());
                                        ui.label(RichText::new(t("Connecté")).color(GREEN).size(12.5));
                                    }
                                    None => {
                                        ui.label(theme::bold("Aucun téléphone", 14.5));
                                        ui.label(theme::muted("Cliquez pour connecter").size(12.5));
                                    }
                                }
                            });
                        });
                    }
                })
                .response;
            let resp = ui.interact(resp.rect, ui.scope_id().with("phonecard"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                self.tab = if self.selected.is_some() { Tab::Home } else { Tab::Devices };
            }
        });
    }

    fn call_banner(&mut self, ui: &mut Ui, c: &Call) {
        let ringing = c.event == "ringing";
        let (col, soft) = if ringing { (ORANGE, ORANGE_SOFT) } else { (GREEN, GREEN_SOFT) };
        Frame::new()
            .fill(soft)
            .stroke(Stroke::new(1.0, col.gamma_multiply(0.5)))
            .corner_radius(16.0)
            .inner_margin(Margin::symmetric(18, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    theme::icon_avatar(ui, ic::PHONE, col, 44.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(if ringing { "Appel entrant" } else { "Appel en cours" }).color(col).size(13.0));
                        ui.label(theme::bold(c.who(), 18.0));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::button(ui, ic::HANGUP, "Raccrocher", Kind::Danger).clicked() {
                            self.call_action("hangup");
                        }
                        if ringing {
                            if theme::button(ui, ic::PHONE, "Décrocher", Kind::Success).clicked() {
                                self.call_action("answer");
                            }
                            if self.companion() {
                                self.reject_menu(ui, &c.number);
                            }
                            if theme::button(ui, ic::MUTE, "Silence", Kind::Secondary).clicked() {
                                self.send(protocol::mute_ringer());
                            }
                        }
                    });
                });
            });
    }

    /// Menu "Rejeter par SMS" avec les messages types.
    fn reject_menu(&mut self, ui: &mut Ui, number: &str) {
        let templates = lk(&self.cfg).reject_messages.clone();
        let number = number.to_string();
        ui.menu_button(RichText::new(theme::with_icon(ic::CHAT, "Rejeter par SMS")).color(Color32::WHITE), |ui| {
            if number.trim().is_empty() {
                ui.label(theme::muted("Numéro masqué : SMS impossible."));
                return;
            }
            for t in &templates {
                if ui.add(egui::Button::new(t).frame(false)).clicked() {
                    self.reject_with_sms(&number, t);
                    ui.close();
                }
            }
        });
    }
}

// ================================================================ accueil
impl PhoneApp {
    fn page_home(&mut self, ui: &mut Ui, devices: &BTreeMap<String, Device>) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let Some(phone) = self.selected.as_ref().and_then(|id| devices.get(id)).cloned() else {
                self.onboarding(ui, devices);
                return;
            };
            let hello = if Local::now().hour() >= 18 { "Bonsoir" } else { "Bonjour" };
            theme::page_header(ui, hello, i18n::t1("Votre {} est connecté à ce PC.", &phone.name));

            let (adb_active, adb_model) = {
                let st = state::lock(&self.state);
                let model = st
                    .adb_active
                    .as_ref()
                    .and_then(|s| st.adb_devices.iter().find(|d| &d.serial == s))
                    .map(|d| d.model.clone())
                    .unwrap_or_default();
                (st.adb_active.is_some() || st.devices.get(&phone.id).map(|d| d.companion).unwrap_or(false), model)
            };

            // Carte principale
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::icon_avatar(ui, ic::DEVICE, ACCENT, 72.0);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(theme::bold(&phone.name, 24.0));
                        ui.horizontal_wrapped(|ui| {
                            theme::chip(ui, &format!("Wi-Fi  {}", phone.addr), ACCENT, theme::ACCENT_SOFT);
                            if let Some((pct, charging)) = phone.battery {
                                let (c, s) = if pct <= 20 && !charging { (RED, RED_SOFT) } else { (GREEN, GREEN_SOFT) };
                                theme::chip(ui, format!("{}{}", i18n::t1("Batterie {} %", pct), if charging { format!(" ({})", i18n::t("en charge")) } else { String::new() }), c, s);
                            }
                            if phone.companion {
                                theme::chip(ui, "Application PhoneLink", GREEN, GREEN_SOFT);
                            } else if adb_active {
                                theme::chip(ui, format!("{}{}", i18n::t("Appels et écran prêts"), if adb_model.is_empty() { String::new() } else { format!(" ({adb_model})") }), GREEN, GREEN_SOFT);
                            } else {
                                theme::chip(ui, "Appels et écran à configurer", ORANGE, ORANGE_SOFT);
                            }
                        });
                    });
                });
                if !phone.update_status.is_empty() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(theme::with_icon(ic::REFRESH, &phone.update_status)).color(ACCENT).size(13.0));
                }
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    if adb_active {
                        if theme::button(ui, ic::SCREEN, "Afficher l'écran", Kind::Primary).clicked() {
                            if phone.companion {
                                self.cmd(Command::ScreenStart(phone.id.clone()));
                                self.tab = Tab::Screen;
                            } else {
                                self.launch_mirror();
                            }
                        }
                    } else if theme::button(ui, ic::LINK, "Activer appels et écran", Kind::Primary).clicked() {
                        self.tab = Tab::Screen;
                    }
                    if theme::button(ui, ic::PHONE, "Composer", Kind::Secondary).clicked() {
                        self.tab = Tab::Calls;
                    }
                    if theme::button(ui, ic::CHAT, "Nouveau SMS", Kind::Secondary).clicked() {
                        self.new_conv = true;
                        self.thread = None;
                        self.tab = Tab::Messages;
                    }
                    if theme::button(ui, ic::RING, "Faire sonner", Kind::Secondary).on_hover_text(t("Fait sonner le téléphone pour le retrouver")).clicked() {
                        self.send(protocol::find_phone());
                    }
                    if theme::button(ui, ic::PING, "Ping", Kind::Ghost).clicked() {
                        self.send(protocol::ping());
                    }
                });
            });
            ui.add_space(14.0);

            let notifs: Vec<Notif> = {
                let st = state::lock(&self.state);
                st.notifications.iter().filter(|n| n.device_id == phone.id).take(5).cloned().collect()
            };
            let threads = self.sorted_threads();
            let contacts = self.contacts();
        let people = self.contact_index();

            ui.columns(2, |cols| {
                theme::card(&mut cols[0], |ui| {
                    ui.horizontal(|ui| {
                        theme::section(ui, "Notifications récentes");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::button(ui, "", "Tout voir", Kind::Ghost).clicked() {
                                self.tab = Tab::Notifications;
                            }
                        });
                    });
                    if notifs.is_empty() {
                        ui.label(theme::muted("Rien de nouveau."));
                    }
                    for n in &notifs {
                        ui.horizontal(|ui| {
                            theme::avatar(ui, &n.app, &n.app, 34.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let title = if n.title.is_empty() { n.app.clone() } else { format!("{} · {}", n.app, n.title) };
                                ui.add(Label::new(theme::bold(title, 13.5)).truncate());
                                ui.add(Label::new(theme::muted(n.text.replace('\n', " ")).size(13.0)).truncate());
                            });
                        });
                    }
                });
                theme::card(&mut cols[1], |ui| {
                    ui.horizontal(|ui| {
                        theme::section(ui, "Conversations");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::button(ui, "", "Tout voir", Kind::Ghost).clicked() {
                                self.tab = Tab::Messages;
                            }
                        });
                    });
                    if threads.is_empty() {
                        ui.label(theme::muted("Aucune conversation chargée."));
                    }
                    for (tid, msgs) in threads.iter().take(5) {
                        let Some(last) = msgs.last() else { continue };
                        let name = contacts.get(&num_key(&last.address)).cloned().unwrap_or_else(|| state::fmt_number(&last.address));
                        let r = ui
                            .horizontal(|ui| {
                                self.person_avatar(ui, people.get(&num_key(&last.address)), &last.address, &name, 34.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.0;
                                    ui.add(Label::new(theme::bold(&name, 13.5)).truncate());
                                    ui.add(Label::new(theme::muted(last.body.replace('\n', " ")).size(13.0)).truncate());
                                });
                            })
                            .response;
                        if ui.interact(r.rect, ui.scope_id().with(("homethread", *tid)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.thread = Some(*tid);
                            self.new_conv = false;
                            self.send(protocol::sms_request_conversation(*tid));
                            self.tab = Tab::Messages;
                        }
                    }
                });
            });
        });
    }

    fn onboarding(&mut self, ui: &mut Ui, devices: &BTreeMap<String, Device>) {
        theme::page_header(ui, "Bienvenue", "Reliez votre téléphone Android à ce PC en quelques secondes.");
        self.install_card(ui);
        ui.add_space(14.0);
        self.device_cards(ui, devices);
    }

    /// Carte "Installer l'application sur le telephone" avec QR code de telechargement.
    fn install_card(&mut self, ui: &mut Ui) {
        let url = state::lock(&self.state).apk_url.clone();
        if url.is_none() {
            self.cmd(Command::ServeApk);
        }
        let apk_ok = crate::http::apk_path().is_some();
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                match (&url, apk_ok) {
                    (Some(u), true) => theme::qr(ui, u, 200.0),
                    _ => {
                        ui.allocate_exact_size(Vec2::splat(200.0), Sense::hover());
                    }
                }
                ui.add_space(14.0);
                ui.vertical(|ui| {
                    theme::section(ui, "Installer PhoneLink sur le téléphone");
                    ui.add_space(4.0);
                    theme::step(ui, 1, "Scannez ce code avec l'appareil photo", "Le téléphone doit être sur le même Wi-Fi que ce PC.");
                    theme::step(ui, 2, "Téléchargez et installez", "Autorisez l'installation depuis le navigateur si Android le demande.");
                    theme::step(ui, 3, "Ouvrez PhoneLink", "Accordez les autorisations, puis acceptez l'appairage avec ce PC.");
                    ui.add_space(4.0);
                    match (&url, apk_ok) {
                        (_, false) => {
                            ui.label(RichText::new(t("Fichier PhoneLink-compagnon.apk introuvable à côté de PhoneLink.exe.")).color(RED).size(12.5));
                        }
                        (Some(u), true) => {
                            ui.label(theme::muted(format!("Ou ouvrez {u} dans le navigateur du téléphone.")).size(12.5));
                        }
                        (None, true) => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(theme::muted("Préparation..."));
                            });
                        }
                    }
                });
            });
        });
    }

    fn sorted_threads(&self) -> Vec<(i64, Vec<Sms>)> {
        let st = state::lock(&self.state);
        let mut v: Vec<(i64, Vec<Sms>)> = self
            .selected
            .as_ref()
            .and_then(|id| st.threads.get(id))
            .map(|t| t.iter().filter(|(_, m)| !m.is_empty()).map(|(k, m)| (*k, m.clone())).collect())
            .unwrap_or_default();
        v.sort_by_key(|(_, m)| std::cmp::Reverse(m.last().map(|x| x.date).unwrap_or(0)));
        v
    }
}

// ================================================================ notifications
impl PhoneApp {
    fn page_notifications(&mut self, ui: &mut Ui) {
        let notifs: Vec<Notif> = {
            let st = state::lock(&self.state);
            st.notifications.iter().filter(|n| Some(&n.device_id) == self.selected.as_ref()).cloned().collect()
        };
        theme::page_header(ui, "Notifications", i18n::t1("{} notification(s) sur le téléphone", notifs.len()));
        ui.horizontal(|ui| {
            if theme::button(ui, ic::REFRESH, "Actualiser", Kind::Secondary).clicked() {
                self.send(protocol::notifications_request_all());
            }
            if theme::button(ui, ic::DELETE, "Tout effacer", Kind::Secondary).on_hover_text(t("Ferme les notifications effaçables du téléphone")).clicked() {
                for n in notifs.iter().filter(|n| n.clearable) {
                    self.send(protocol::notification_dismiss(&n.id));
                }
            }
        });
        ui.add_space(8.0);
        if notifs.is_empty() {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::icon_avatar(ui, ic::BELL, MUTED, 48.0);
                    ui.vertical(|ui| {
                        ui.label(theme::bold("Tout est calme", 16.0));
                        ui.label(theme::muted("Si rien n'arrive, vérifiez que l'accès aux notifications est accordé dans l'application PhoneLink du téléphone."));
                    });
                });
            });
            return;
        }

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for n in &notifs {
                let key = format!("{}|{}", n.device_id, n.id);
                theme::card_frame().inner_margin(Margin::same(14)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        theme::avatar(ui, &n.app, &n.app, 42.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&n.app).color(theme::color_for(&n.app)).size(13.0));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(theme::muted(fmt_time(&n.time)).size(12.0));
                                });
                            });
                            if !n.title.is_empty() {
                                ui.label(theme::bold(&n.title, 15.0));
                            }
                            if !n.text.is_empty() {
                                ui.label(&n.text);
                            }
                            ui.horizontal_wrapped(|ui| {
                                if n.reply_id.is_some() && theme::button(ui, ic::REPLY, "Répondre", Kind::Secondary).clicked() {
                                    self.reply_open = if self.reply_open.as_ref() == Some(&key) { None } else { Some(key.clone()) };
                                }
                                for a in &n.actions {
                                    if theme::button(ui, "", a, Kind::Secondary).clicked() {
                                        self.send(protocol::notification_action(&n.id, a));
                                    }
                                }
                                if n.clearable && theme::button(ui, ic::CLOSE, "Ignorer", Kind::Ghost).clicked() {
                                    self.send(protocol::notification_dismiss(&n.id));
                                }
                            });
                            if self.reply_open.as_ref() == Some(&key) {
                                if let Some(rid) = &n.reply_id {
                                    let mut sent = false;
                                    ui.horizontal(|ui| {
                                        let draft = self.reply_drafts.entry(key.clone()).or_default();
                                        let r = ui.add(theme::field(draft, "Votre réponse...").desired_width(ui.available_width() - 170.0));
                                        emoji_picker(ui, draft);
                                        r.request_focus();
                                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                        if (theme::button(ui, ic::SEND, "Envoyer", Kind::Primary).clicked() || enter) && !draft.trim().is_empty() {
                                            let msg = draft.trim().to_string();
                                            draft.clear();
                                            sent = true;
                                            let _ = self.tx.send(Command::Send(n.device_id.clone(), protocol::notification_reply(rid, &msg)));
                                        }
                                    });
                                    if sent {
                                        self.reply_open = None;
                                        state::lock(&self.state).log(format!("Réponse envoyée ({})", n.app));
                                    }
                                }
                            }
                        });
                    });
                });
                ui.add_space(8.0);
            }
        });
    }
}

// ================================================================ messages
impl PhoneApp {
    fn page_messages(&mut self, ui: &mut Ui) {
        let threads = self.sorted_threads();
        let contacts = self.contacts();
        let people = self.contact_index();
        let name_of = |addr: &str| contacts.get(&num_key(addr)).cloned().unwrap_or_else(|| state::fmt_number(addr));

        egui::Panel::left("fils")
            .resizable(false)
            .exact_size(320.0)
            .frame(Frame::new().fill(CARD).stroke(Stroke::new(1.0, BORDER)).corner_radius(16.0).inner_margin(Margin::same(12)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(theme::bold("Messages", 20.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::button(ui, ic::ADD, "", Kind::Primary).on_hover_text(t("Nouveau message")).clicked() {
                            self.new_conv = true;
                            self.thread = None;
                        }
                        if theme::button(ui, ic::REFRESH, "", Kind::Secondary).on_hover_text(t("Actualiser")).clicked() {
                            self.send(protocol::sms_request_conversations());
                        }
                    });
                });
                ui.add(theme::field(&mut self.msg_search, "Rechercher un nom, un numéro, un mot").desired_width(ui.available_width()));
                ui.add_space(4.0);
                if threads.is_empty() {
                    ui.label(theme::muted("Aucune conversation reçue. Autorisez les SMS dans l'application PhoneLink du téléphone, puis actualisez."));
                }
                let q = self.msg_search.trim().to_lowercase();
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    for (tid, msgs) in &threads {
                        let Some(last) = msgs.last() else { continue };
                        if !q.is_empty() {
                            let hay = format!("{} {} {}", name_of(&last.address).to_lowercase(), last.address, msgs.iter().map(|m| m.body.as_str()).collect::<Vec<_>>().join(" ").to_lowercase());
                            if !hay.contains(&q) { continue; }
                        }
                        let selected = self.thread == Some(*tid) && !self.new_conv;
                        let name = name_of(&last.address);
                        let resp = Frame::new()
                            .fill(if selected { theme::ACCENT_SOFT } else { Color32::TRANSPARENT })
                            .corner_radius(12.0)
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    self.person_avatar(ui, people.get(&num_key(&last.address)), &last.address, &name, 42.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        ui.horizontal(|ui| {
                                            ui.add(Label::new(theme::bold(&name, 14.5)).truncate());
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(theme::muted(fmt_ms(last.date)).size(12.0));
                                            });
                                        });
                                        let prefix = if last.outgoing { "Vous : " } else { "" };
                                        ui.add(Label::new(theme::muted(format!("{prefix}{}", last.body.replace('\n', " "))).size(13.0)).truncate());
                                    });
                                });
                            })
                            .response;
                        let r = ui.interact(resp.rect, ui.scope_id().with(("thread", *tid)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if r.hovered() && !selected {
                            ui.painter().rect_stroke(resp.rect, 12.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                        }
                        if r.clicked() {
                            self.thread = Some(*tid);
                            self.new_conv = false;
                            self.send(protocol::sms_request_conversation(*tid));
                        }
                    }
                });
            });

        let current: Option<Vec<Sms>> = self.thread.and_then(|t| threads.iter().find(|(k, _)| *k == t).map(|(_, v)| v.clone()));
        let address = if self.new_conv {
            self.new_number.clone()
        } else {
            current.as_ref().and_then(|v| v.iter().find(|m| !m.address.is_empty()).map(|m| m.address.clone())).unwrap_or_default()
        };

        let has_conv = self.new_conv || current.is_some();
        if has_conv {
            egui::Panel::bottom("saisie")
                .frame(Frame::new().inner_margin(Margin { left: 18, right: 0, top: 10, bottom: 0 }))
                .show(ui, |ui| {
                    let can_send = address.chars().any(|c| c.is_ascii_digit());
                    ui.horizontal(|ui| {
                        let r = Frame::new()
                            .fill(theme::FIELD)
                            .stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(22.0)
                            .inner_margin(Margin::symmetric(14, 8))
                            .show(ui, |ui| {
                                ui.add_enabled(
                                    can_send,
                                    egui::TextEdit::multiline(&mut self.draft)
                                        .hint_text("Écrire un SMS...  (Entrée pour envoyer, Maj+Entrée pour aller à la ligne)")
                                        .frame(egui::Frame::NONE)
                                        .desired_rows(1)
                                        .desired_width(ui.available_width() - 110.0),
                                )
                            })
                            .inner;
                        let enter = r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
                        if enter {
                            while self.draft.ends_with('\n') {
                                self.draft.pop();
                            }
                        }
                        emoji_picker(ui, &mut self.draft);
                        let send_glyph = match theme::icon(ic::SEND) {
                            "" => ">",
                            g => g,
                        };
                        let clicked = theme::round_button(ui, send_glyph, "", if can_send { ACCENT } else { CARD_HI }, Color32::WHITE, 44.0).clicked();
                        if (clicked || enter) && can_send && !self.draft.trim().is_empty() {
                            let text = self.draft.trim().to_string();
                            self.draft.clear();
                            self.send(protocol::sms_send(address.trim(), &text));
                            if let (Some(dev), Some(tid), false) = (self.selected.clone(), self.thread, self.new_conv) {
                                let mut st = state::lock(&self.state);
                                st.threads.entry(dev).or_default().entry(tid).or_default().push(Sms {
                                    id: -1,
                                    thread: tid,
                                    address: address.clone(),
                                    body: text,
                                    date: protocol::now_ms(),
                                    outgoing: true,
                                    pending: true,
                                });
                            } else {
                                state::lock(&self.state).log(format!("SMS envoyé à {}", address.trim()));
                                self.new_conv = false;
                                let tx = self.tx.clone();
                                if let Some(dev) = self.selected.clone() {
                                    std::thread::spawn(move || {
                                        std::thread::sleep(Duration::from_secs(3));
                                        let _ = tx.send(Command::Send(dev, protocol::sms_request_conversations()));
                                    });
                                }
                            }
                        }
                    });
                });
        }

        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin { left: 18, right: 0, top: 0, bottom: 0 }))
            .show(ui, |ui| {
                if self.new_conv {
                    ui.label(theme::bold("Nouveau message", 22.0));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(theme::muted("À :"));
                        ui.add(theme::field(&mut self.new_number, "Nom ou numéro").desired_width(260.0));
                    });
                    let all = self.contact_list();
                    let sugg = suggest(&all, &self.new_number, 6);
                    let exact = sugg.len() == 1 && sugg[0].1 == self.new_number;
                    if !exact {
                        for (c, num, typ) in &sugg {
                            let resp = ui
                                .horizontal(|ui| {
                                    self.person_avatar(ui, Some(c), num, &c.name, 32.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        ui.label(theme::bold(&c.name, 14.0));
                                        ui.label(theme::muted(format!("{}  {typ}", state::fmt_number(num))).size(12.0));
                                    });
                                })
                                .response;
                            if ui.interact(resp.rect, ui.scope_id().with(("dest", num.as_str())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                self.new_number = num.clone();
                            }
                        }
                    }
                    return;
                }
                let Some(msgs) = current else {
                    ui.centered_and_justified(|ui| {
                        ui.label(theme::muted("Sélectionnez une conversation ou créez un nouveau message.").size(15.0));
                    });
                    return;
                };
                let name = name_of(&address);
                ui.horizontal(|ui| {
                    self.person_avatar(ui, people.get(&num_key(&address)), &address, &name, 44.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(theme::bold(&name, 18.0));
                        if name != address {
                            ui.label(theme::muted(state::fmt_number(&address)).size(12.5));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !address.is_empty() && theme::button(ui, ic::PHONE, "Appeler", Kind::Secondary).clicked() {
                            self.place_call(address.clone());
                        }
                    });
                });
                ui.add_space(4.0);
                ui.separator();
                egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                    let max_w = (ui.available_width() * 0.68).max(220.0);
                    for m in &msgs {
                        let layout = if m.outgoing { Layout::right_to_left(Align::TOP) } else { Layout::left_to_right(Align::TOP) };
                        ui.with_layout(layout, |ui| {
                            let (fill, fg) = if m.outgoing { (ACCENT, Color32::WHITE) } else { (CARD_HI, theme::TEXT) };
                            Frame::new()
                                .fill(fill)
                                .corner_radius(egui::CornerRadius {
                                    nw: 16,
                                    ne: 16,
                                    sw: if m.outgoing { 16 } else { 4 },
                                    se: if m.outgoing { 4 } else { 16 },
                                })
                                .inner_margin(Margin::symmetric(14, 9))
                                .show(ui, |ui| {
                                    ui.set_max_width(max_w);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 3.0;
                                        ui.label(RichText::new(&m.body).color(fg).size(14.5));
                                        let when = if m.pending { "envoi...".to_string() } else { fmt_ms(m.date) };
                                        ui.label(RichText::new(when).size(11.0).color(fg.gamma_multiply(0.65)));
                                    });
                                });
                        });
                        ui.add_space(2.0);
                    }
                });
            });
    }
}

// ================================================================ appels
impl PhoneApp {
    fn page_calls(&mut self, ui: &mut Ui) {
        theme::page_header(ui, "Appels", "Composez un numéro : l'appel part de votre téléphone.");
        if !self.adb_ready() && !self.companion() {
            Frame::new()
                .fill(ORANGE_SOFT)
                .stroke(Stroke::new(1.0, ORANGE.gamma_multiply(0.4)))
                .corner_radius(14.0)
                .inner_margin(Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(theme::with_icon(ic::INFO, "Pour appeler depuis le PC, activez la liaison ADB (une seule fois, sans câble).")).color(ORANGE));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if theme::button(ui, ic::LINK, "Configurer", Kind::Primary).clicked() {
                                self.tab = Tab::Screen;
                            }
                        });
                    });
                });
            ui.add_space(12.0);
        }

        let log: Vec<Call> = {
            let st = state::lock(&self.state);
            st.call_log.iter().filter(|c| Some(&c.device_id) == self.selected.as_ref()).cloned().collect()
        };

        let people = self.contact_index();
        let all_contacts = self.contact_list();
        ui.columns(2, |cols| {
            theme::card(&mut cols[0], |ui| {
                ui.vertical_centered(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.dial)
                            .id_salt("composeur")
                            .font(egui::FontId::new(30.0, theme::bold_family()))
                            .hint_text("Numéro ou nom")
                            .frame(egui::Frame::NONE)
                            .align(egui::Align2::CENTER_CENTER)
                            .desired_width(ui.available_width()),
                    );
                    // Le clavier (et le pave numerique) ecrit directement dans le composeur.
                    if ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.dial.clear();
                    }
                    let sugg = suggest(&all_contacts, &self.dial, 4);
                    if enter {
                        if let Some(num) = dial_target(&self.dial, &sugg) {
                            self.place_call(num);
                        }
                    }
                    for (c, num, typ) in &sugg {
                        let resp = ui
                            .horizontal(|ui| {
                                self.person_avatar(ui, Some(c), num, &c.name, 30.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    ui.label(theme::bold(&c.name, 13.5));
                                    ui.label(theme::muted(format!("{}  {typ}", state::fmt_number(num))).size(12.0));
                                });
                            })
                            .response;
                        if ui.interact(resp.rect, ui.scope_id().with(("sugg", num.as_str())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            self.dial = num.clone();
                        }
                    }
                    ui.add_space(10.0);
                    let size = 66.0;
                    let gap = 18.0;
                    let rows = [
                        [("1", ""), ("2", "ABC"), ("3", "DEF")],
                        [("4", "GHI"), ("5", "JKL"), ("6", "MNO")],
                        [("7", "PQRS"), ("8", "TUV"), ("9", "WXYZ")],
                        [("*", ""), ("0", "+"), ("#", "")],
                    ];
                    let pad = ((ui.available_width() - (3.0 * size + 2.0 * gap)) / 2.0).max(0.0);
                    for row in rows {
                        ui.horizontal(|ui| {
                            ui.add_space(pad);
                            ui.spacing_mut().item_spacing.x = gap;
                            for (k, sub) in row {
                                if theme::round_button(ui, k, sub, CARD_HI, theme::TEXT, size).clicked() {
                                    self.dial.push_str(k);
                                }
                            }
                        });
                        ui.add_space(gap - 10.0);
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(pad);
                        ui.spacing_mut().item_spacing.x = gap;
                        let back = match theme::icon(ic::BACK) {
                            "" => "<",
                            g => g,
                        };
                        if theme::round_button(ui, back, "", Color32::TRANSPARENT, MUTED, size).on_hover_text(t("Effacer")).clicked() {
                            self.dial.pop();
                        }
                        let ph = match theme::icon(ic::PHONE) {
                            "" => "OK",
                            g => g,
                        };
                        if theme::round_button(ui, ph, "", GREEN, Color32::WHITE, size).on_hover_text(t("Appeler")).clicked() {
                            if let Some(num) = dial_target(&self.dial, &suggest(&all_contacts, &self.dial, 1)) {
                                self.place_call(num);
                            }
                        }
                        let hg = match theme::icon(ic::HANGUP) {
                            "" => "X",
                            g => g,
                        };
                        if theme::round_button(ui, hg, "", RED, Color32::WHITE, size).on_hover_text(t("Raccrocher")).clicked() {
                            self.call_action("hangup");
                        }
                    });
                    let status = lk(&self.adb_status).clone();
                    if !status.is_empty() {
                        ui.add_space(6.0);
                        ui.label(theme::muted(status).size(12.5));
                    }
                });
                ui.add_space(8.0);
                ui.label(theme::muted("Le son de l'appel reste sur le téléphone. Pour parler depuis le PC, associez le téléphone en Bluetooth (kit mains libres).").size(12.0));
            });

            theme::card(&mut cols[1], |ui| {
                theme::section(ui, "Historique");
                if log.is_empty() {
                    ui.label(theme::muted("Les appels reçus depuis le lancement apparaîtront ici."));
                }
                egui::ScrollArea::vertical().id_salt("histo").auto_shrink([false, true]).show(ui, |ui| {
                    for c in &log {
                        ui.horizontal(|ui| {
                            self.person_avatar(ui, people.get(&num_key(&c.number)), &c.number, &c.who(), 38.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.add(Label::new(theme::bold(c.who(), 14.0)).truncate());
                                let (txt, col) = if c.event == "missedCall" { ("Manqué", RED) } else { ("Reçu", GREEN) };
                                ui.label(RichText::new(format!("{txt} · {}", fmt_time(&c.time))).color(col).size(12.5));
                            });
                            if !c.number.is_empty() {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if theme::button(ui, ic::CHAT, "", Kind::Secondary).on_hover_text(t("Envoyer un SMS")).clicked() {
                                        self.new_conv = true;
                                        self.new_number = c.number.clone();
                                        self.tab = Tab::Messages;
                                    }
                                    if theme::button(ui, ic::PHONE, "", Kind::Secondary).on_hover_text(t("Rappeler")).clicked() {
                                        self.place_call(c.number.clone());
                                    }
                                });
                            }
                        });
                        ui.add_space(4.0);
                    }
                });
            });
        });
    }
}

// ================================================================ ecran / ADB
impl PhoneApp {
    fn page_screen(&mut self, ui: &mut Ui) {
        let phone = {
            let st = state::lock(&self.state);
            self.selected.as_ref().and_then(|id| st.devices.get(id)).cloned()
        };
        match phone {
            Some(p) if p.companion => {
                if self.show_adb {
                    if theme::button(ui, ic::BACK, "Revenir à l'écran via l'application", Kind::Ghost).clicked() {
                        self.show_adb = false;
                    }
                    self.page_screen_adb(ui);
                } else {
                    self.screen_viewer(ui, &p);
                }
            }
            _ => self.page_screen_adb(ui),
        }
    }

    /// Ecran du telephone recu de l'application compagnon, pilotable a la souris et au clavier.
    fn screen_viewer(&mut self, ui: &mut Ui, phone: &Device) {
        use crate::state::ScreenState;
        let (sstate, frame) = {
            let st = state::lock(&self.state);
            (st.screen.clone().unwrap_or(ScreenState::Idle), st.frame.clone())
        };
        let live = matches!(sstate, ScreenState::Waiting | ScreenState::Streaming);

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(theme::bold("Écran du téléphone", 28.0));
                match &sstate {
                    ScreenState::Idle => {
                        ui.label(theme::muted(format!("Affichez et pilotez votre {} depuis ce PC.", phone.name)));
                    }
                    ScreenState::Waiting => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(t("Touchez « Commencer » sur le téléphone (choisissez « Écran entier »).")).color(ORANGE));
                        });
                    }
                    ScreenState::Streaming => {
                        ui.label(RichText::new(t("En direct. Cliquez pour toucher, glissez pour faire défiler, tapez au clavier pour écrire.")).color(GREEN));
                    }
                    ScreenState::Error(e) => {
                        ui.label(RichText::new(e).color(RED));
                    }
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if live {
                    if theme::button(ui, ic::CLOSE, "Arrêter", Kind::Danger).clicked() {
                        self.cmd(Command::ScreenStop(phone.id.clone()));
                    }
                } else if theme::big_button(ui, ic::PLAY, "Afficher l'écran", Kind::Primary, 200.0).clicked() {
                    self.cmd(Command::ScreenStart(phone.id.clone()));
                }
            });
        });
        ui.add_space(12.0);

        if let Some(f) = &frame {
            if f.seq != self.tex_seq {
                let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
                match &mut self.screen_tex {
                    Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                    None => self.screen_tex = Some(ui.ctx().load_texture("ecran", img, egui::TextureOptions::LINEAR)),
                }
                self.tex_seq = f.seq;
            }
        }

        ui.horizontal_top(|ui| {
            let side = 260.0;
            let avail_w = (ui.available_width() - side - 24.0).max(160.0);
            let avail_h = (ui.available_height() - 8.0).max(200.0);
            let aspect = frame.as_ref().map(|f| f.w as f32 / f.h.max(1) as f32).unwrap_or(0.46);
            let mut h = avail_h;
            let mut w = h * aspect;
            if w > avail_w {
                w = avail_w;
                h = w / aspect;
            }
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click_and_drag());
            let p = ui.painter();
            p.rect_filled(rect.expand(8.0), 28.0, Color32::from_rgb(4, 5, 8));
            p.rect_stroke(rect.expand(8.0), 28.0, Stroke::new(1.0, BORDER), StrokeKind::Outside);
            match (&frame, &self.screen_tex) {
                (Some(_), Some(t)) => {
                    p.image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
                _ => {
                    let msg = if live { "Connexion..." } else { "Cliquez sur « Afficher l'écran »" };
                    p.text(rect.center(), egui::Align2::CENTER_CENTER, msg, egui::FontId::proportional(14.0), MUTED);
                }
            }
            if frame.is_some() && matches!(sstate, ScreenState::Streaming) {
                self.viewer_input(ui, rect, &resp);
            }

            ui.add_space(20.0);
            ui.vertical(|ui| {
                ui.set_width(side);
                theme::card(ui, |ui| {
                    theme::section(ui, "Navigation");
                    for (icon, label, key) in [
                        (ic::BACK, "Retour", "back"),
                        (ic::HOME, "Accueil", "home"),
                        (ic::LIST, "Applications récentes", "recents"),
                        (ic::BELL, "Notifications", "notifications"),
                    ] {
                        let r = ui.add_sized(
                            [ui.available_width(), 36.0],
                            egui::Button::new(theme::with_icon(icon, label)).fill(CARD_HI).corner_radius(10.0),
                        );
                        if r.clicked() {
                            self.send(protocol::input_key(key));
                        }
                    }
                });
                ui.add_space(10.0);
                theme::card(ui, |ui| {
                    theme::section(ui, "Qualité");
                    let mut c = lk(&self.cfg);
                    let mut changed = false;
                    ui.label(theme::muted("Résolution max").size(12.5));
                    changed |= ui.add(egui::Slider::new(&mut c.mirror.max_size, 480..=2400).step_by(80.0).suffix(" px")).changed();
                    ui.label(theme::muted("Débit").size(12.5));
                    changed |= ui.add(egui::Slider::new(&mut c.mirror.bitrate_mbps, 1..=24).suffix(" Mbit/s")).changed();
                    ui.label(theme::muted("Images par seconde").size(12.5));
                    changed |= ui.add(egui::Slider::new(&mut c.mirror.max_fps, 15..=60)).changed();
                    ui.add_space(4.0);
                    changed |= ui.checkbox(&mut c.mirror.audio, t("Son du téléphone sur le PC")).changed();
                    ui.label(theme::muted("Musique, vidéos et sons du téléphone (pas le son des appels).").size(11.0));
                    if changed {
                        c.save();
                    }
                    ui.label(theme::muted("Appliqué au prochain affichage.").size(11.5));
                });
                ui.add_space(10.0);
                ui.label(theme::muted("Clic droit = retour. Molette = défiler. Pour piloter, activez « Contrôle depuis le PC » dans l'application du téléphone.").size(12.0));
                if theme::button(ui, "", "Utiliser ADB / scrcpy à la place", Kind::Ghost).clicked() {
                    self.show_adb = true;
                }
            });
        });
    }

    fn viewer_input(&mut self, ui: &mut Ui, rect: egui::Rect, resp: &egui::Response) {
        let norm = |p: egui::Pos2| {
            let q = rect.clamp(p);
            (((q.x - rect.min.x) / rect.width()), ((q.y - rect.min.y) / rect.height()))
        };
        let (pressed, released, pos, secondary, scroll) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.latest_pos(),
                i.pointer.secondary_clicked(),
                i.smooth_scroll_delta().y,
            )
        });
        if pressed {
            if let Some(p) = pos.filter(|p| rect.contains(*p)) {
                self.drag_start = Some((p, std::time::Instant::now()));
                resp.request_focus();
            }
        }
        if released {
            if let (Some((p0, t0)), Some(p1)) = (self.drag_start.take(), pos) {
                let (x0, y0) = norm(p0);
                let (x1, y1) = norm(p1);
                let ms = t0.elapsed().as_millis() as u64;
                if p0.distance(p1) < 8.0 {
                    self.send(protocol::input_tap(x0, y0, if ms > 450 { 700 } else { 40 }));
                } else {
                    self.send(protocol::input_swipe(x0, y0, x1, y1, ms.clamp(80, 1500)));
                }
            }
        }
        if secondary && pos.map(|p| rect.contains(p)).unwrap_or(false) {
            self.send(protocol::input_key("back"));
        }
        if resp.hovered() && scroll.abs() > 0.5 {
            let dy = (scroll / rect.height()).clamp(-0.35, 0.35);
            self.send(protocol::input_swipe(0.5, 0.5, 0.5, 0.5 + dy, 150));
        }
        if resp.has_focus() {
            let events = ui.input(|i| i.events.clone());
            for ev in events {
                match ev {
                    egui::Event::Text(t) => self.send(protocol::input_text(&t)),
                    egui::Event::Key { key: egui::Key::Backspace, pressed: true, .. } => self.send(protocol::input_key("backspace")),
                    egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } => self.send(protocol::input_key("enter")),
                    _ => {}
                }
            }
        }
    }

    fn page_screen_adb(&mut self, ui: &mut Ui) {
        let (adb_tool, active, devices, pair) = {
            let st = state::lock(&self.state);
            (st.adb_tool, st.adb_active.clone(), st.adb_devices.clone(), st.adb_pair.clone())
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            theme::page_header(ui, "Écran et appels", "Affichez et pilotez votre téléphone, passez des appels depuis le PC.");

            if !adb_tool {
                theme::card(ui, |ui| {
                    ui.label(theme::bold("Outils manquants", 16.0));
                    ui.label(theme::muted("Placez le dossier scrcpy (qui contient adb) à côté de PhoneLink.exe, ou indiquez son chemin dans Réglages."));
                });
                return;
            }

            match active {
                Some(serial) => {
                    let dev = devices.iter().find(|d| d.serial == serial).cloned();
                    theme::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            theme::icon_avatar(ui, ic::SCREEN, GREEN, 64.0);
                            ui.vertical(|ui| {
                                ui.label(theme::bold("Tout est prêt", 22.0));
                                ui.horizontal_wrapped(|ui| {
                                    let model = dev.as_ref().map(|d| d.model.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| serial.clone());
                                    theme::chip(ui, &model, GREEN, GREEN_SOFT);
                                    let wireless = dev.as_ref().map(|d| d.wireless).unwrap_or(false);
                                    theme::chip(ui, if wireless { "Sans fil" } else { "Câble USB" }, ACCENT, theme::ACCENT_SOFT);
                                });
                            });
                        });
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if theme::big_button(ui, ic::PLAY, "Afficher l'écran du téléphone", Kind::Primary, 320.0).clicked() {
                                self.launch_mirror();
                            }
                        });
                        let status = lk(&self.adb_status).clone();
                        if !status.is_empty() {
                            ui.label(theme::muted(status).size(12.5));
                        }
                        ui.label(theme::muted("Dans la fenêtre : clic droit = retour, clic molette = accueil, la souris et le clavier pilotent le téléphone.").size(12.5));

                        let ready: Vec<_> = devices.iter().filter(|d| d.ready()).collect();
                        if ready.len() > 1 {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(theme::muted("Téléphone utilisé :"));
                                let mut pref = lk(&self.cfg).adb_serial.clone();
                                egui::ComboBox::from_id_salt("serial")
                                    .selected_text(if pref.is_empty() { "Automatique".to_string() } else { pref.clone() })
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(&mut pref, String::new(), "Automatique");
                                        for d in &ready {
                                            ui.selectable_value(&mut pref, d.serial.clone(), format!("{} [{}]", d.model, d.serial));
                                        }
                                    });
                                if pref != lk(&self.cfg).adb_serial {
                                    let mut c = lk(&self.cfg);
                                    c.adb_serial = pref;
                                    c.save();
                                }
                            });
                        }
                    });
                    ui.add_space(14.0);
                    self.mirror_options(ui);
                }
                None => self.adb_wizard(ui, &devices, pair),
            }
        });
    }

    fn adb_wizard(&mut self, ui: &mut Ui, devices: &[adb::AdbDevice], pair: Option<AdbPair>) {
        if devices.iter().any(|d| d.status == "unauthorized") {
            Frame::new()
                .fill(ORANGE_SOFT)
                .corner_radius(14.0)
                .inner_margin(Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(t("Téléphone détecté : acceptez « Autoriser le débogage » sur son écran.")).color(ORANGE));
                });
            ui.add_space(12.0);
        }

        theme::card(ui, |ui| {
            ui.label(theme::bold("Activer les appels et l'écran", 20.0));
            ui.label(theme::muted("Une seule fois. Ensuite PhoneLink se reconnecte tout seul."));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                for (mode, icon, label) in [
                    (AdbMode::Qr, ic::QR, "QR code (recommandé)"),
                    (AdbMode::Code, ic::KEY, "Code d'association"),
                    (AdbMode::Usb, ic::USB, "Câble USB"),
                ] {
                    let sel = self.adb_mode == mode;
                    let txt = RichText::new(theme::with_icon(icon, label)).color(if sel { Color32::WHITE } else { MUTED });
                    if ui
                        .add(egui::Button::new(txt).fill(if sel { ACCENT } else { CARD_HI }).corner_radius(20.0).min_size(Vec2::new(0.0, 34.0)))
                        .clicked()
                    {
                        self.adb_mode = mode;
                    }
                }
            });
            ui.add_space(14.0);

            let dev_opts = "Paramètres > À propos du téléphone > Informations sur le logiciel, touchez 7 fois « Numéro de version ».";
            match self.adb_mode {
                AdbMode::Qr => {
                    // Session d'association : creee a l'ouverture de la page.
                    let pair = match pair {
                        Some(p) if !p.done || !p.status.starts_with("Connecté") => p,
                        _ => {
                            let p = AdbPair::new();
                            state::lock(&self.state).adb_pair = Some(p.clone());
                            p
                        }
                    };
                    ui.horizontal(|ui| {
                        theme::qr(ui, &adb::qr_payload(&pair.name, &pair.password), 230.0);
                        ui.add_space(14.0);
                        ui.vertical(|ui| {
                            theme::step(ui, 1, "Activez les options de développement", dev_opts);
                            theme::step(ui, 2, "Activez le débogage sans fil", "Paramètres > Options de développement > Débogage sans fil.");
                            theme::step(ui, 3, "Scannez depuis le débogage sans fil", "Dans l'écran Débogage sans fil, touchez « Associer l'appareil avec un code QR » : le scanner s'ouvre, visez ce code.");
                            ui.label(RichText::new(theme::with_icon(ic::INFO, "Pas avec l'appareil photo : il croirait à un réseau Wi-Fi.")).color(ORANGE).size(13.0));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if !pair.done {
                                    ui.spinner();
                                }
                                let col = if pair.status.starts_with("Échec") { RED } else if pair.done { GREEN } else { theme::TEXT };
                                ui.label(RichText::new(&pair.status).color(col));
                            });
                            if theme::button(ui, ic::REFRESH, "Nouveau code", Kind::Ghost).clicked() {
                                state::lock(&self.state).adb_pair = Some(AdbPair::new());
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.label(theme::muted("Le PC et le téléphone doivent être sur le même Wi-Fi.").size(12.5));
                }
                AdbMode::Code => {
                    theme::step(ui, 1, "Activez les options de développement", dev_opts);
                    theme::step(ui, 2, "Ouvrez le débogage sans fil", "Options de développement > Débogage sans fil > « Associer l'appareil avec un code d'association ».");
                    theme::step(ui, 3, "Recopiez l'adresse et le code affichés", "");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add(theme::field(&mut self.pair_addr, "192.168.1.59:41234").desired_width(200.0));
                        ui.add(theme::field(&mut self.pair_code, "Code à 6 chiffres").desired_width(150.0));
                        if theme::button(ui, ic::LINK, "Associer", Kind::Primary).clicked() && !self.pair_addr.trim().is_empty() && !self.pair_code.trim().is_empty() {
                            let (addr, code) = (self.pair_addr.trim().to_string(), self.pair_code.trim().to_string());
                            self.adb_job("Association", move |a, _| adb::pair(a, &addr, &code));
                        }
                    });
                    let status = lk(&self.adb_status).clone();
                    if !status.is_empty() {
                        ui.label(theme::muted(status).size(12.5));
                    }
                }
                AdbMode::Usb => {
                    theme::step(ui, 1, "Activez les options de développement", dev_opts);
                    theme::step(ui, 2, "Activez le débogage USB", "Paramètres > Options de développement > Débogage USB.");
                    theme::step(ui, 3, "Branchez le câble", "Acceptez « Autoriser le débogage USB » sur le téléphone. La détection est automatique.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(theme::muted("En attente du téléphone..."));
                    });
                }
            }
        });
    }

    fn mirror_options(&mut self, ui: &mut Ui) {
        theme::card(ui, |ui| {
            theme::section(ui, "Options d'affichage");
            let mut c = lk(&self.cfg);
            let mut changed = false;
            let o = &mut c.mirror;
            egui::Grid::new("opts").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                ui.label(theme::muted("Résolution max (px)"));
                changed |= ui.add(egui::Slider::new(&mut o.max_size, 0..=2560).step_by(80.0)).changed();
                ui.end_row();
                ui.label(theme::muted("Débit vidéo (Mbit/s)"));
                changed |= ui.add(egui::Slider::new(&mut o.bitrate_mbps, 1..=32)).changed();
                ui.end_row();
                ui.label(theme::muted("Images par seconde"));
                changed |= ui.add(egui::Slider::new(&mut o.max_fps, 0..=120)).changed();
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                changed |= ui.checkbox(&mut o.audio, t("Son du téléphone sur le PC")).changed();
                changed |= ui.checkbox(&mut o.turn_screen_off, t("Éteindre l'écran du téléphone")).changed();
                changed |= ui.checkbox(&mut o.stay_awake, t("Garder éveillé")).changed();
                changed |= ui.checkbox(&mut o.show_touches, t("Afficher les touches")).changed();
                changed |= ui.checkbox(&mut o.always_on_top, t("Toujours au premier plan")).changed();
                changed |= ui.checkbox(&mut o.fullscreen, t("Plein écran")).changed();
            });
            if changed {
                c.save();
            }
        });
    }
}

// ================================================================ appareils
impl PhoneApp {
    fn page_devices(&mut self, ui: &mut Ui, devices: &BTreeMap<String, Device>) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            theme::page_header(ui, "Appareils", "Téléphones détectés sur le réseau Wi-Fi.");
            self.device_cards(ui, devices);
            ui.add_space(14.0);
            self.install_card(ui);
            ui.add_space(8.0);
            ui.label(theme::muted("Si le téléphone n'apparaît pas : même Wi-Fi, et PhoneLink autorisé dans le pare-feu Windows sur les réseaux privés.").size(12.5));
        });
    }

    fn device_cards(&mut self, ui: &mut Ui, devices: &BTreeMap<String, Device>) {
        ui.horizontal(|ui| {
            theme::section(ui, "Téléphones à proximité");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::button(ui, ic::REFRESH, "Rechercher", Kind::Secondary).clicked() {
                    self.cmd(Command::Discover);
                }
            });
        });
        let trusted = lk(&self.cfg).trusted.clone();
        if devices.is_empty() {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::muted("Recherche en cours... Ouvrez l'application PhoneLink sur le téléphone."));
                });
            });
        }
        for d in devices.values() {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::icon_avatar(ui, ic::DEVICE, if d.connected { ACCENT } else { MUTED }, 48.0);
                    ui.vertical(|ui| {
                        ui.label(theme::bold(&d.name, 17.0));
                        ui.horizontal(|ui| {
                            if d.connected {
                                theme::chip(ui, "Connecté", GREEN, GREEN_SOFT);
                            } else {
                                theme::chip(ui, "Hors ligne", MUTED, CARD_HI);
                            }
                            match d.pair {
                                PairState::Paired => {
                                    theme::chip(ui, "Appairé", ACCENT, theme::ACCENT_SOFT);
                                }
                                PairState::RequestedByPeer => {
                                    theme::chip(ui, "Demande d'appairage", ORANGE, ORANGE_SOFT);
                                }
                                _ => {}
                            }
                            ui.label(theme::muted(&d.addr).size(12.5));
                            if d.companion && d.app_version > 0 {
                                ui.label(theme::muted(format!("app 1.{}", d.app_version)).size(12.5));
                            }
                        });
                        if !d.update_status.is_empty() {
                            ui.label(RichText::new(theme::with_icon(ic::REFRESH, &d.update_status)).color(ACCENT).size(12.5));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| match d.pair {
                        PairState::NotPaired => {
                            if d.connected && theme::button(ui, ic::LINK, "Appairer", Kind::Primary).clicked() {
                                self.cmd(Command::Pair(d.id.clone()));
                            }
                        }
                        PairState::RequestedByUs => {
                            ui.label(theme::muted("Acceptez sur le téléphone..."));
                            ui.spinner();
                        }
                        PairState::RequestedByPeer => {
                            if theme::button(ui, ic::CLOSE, "Refuser", Kind::Secondary).clicked() {
                                self.cmd(Command::RejectPair(d.id.clone()));
                            }
                            if theme::button(ui, ic::CHECK, "Accepter", Kind::Success).clicked() {
                                self.cmd(Command::AcceptPair(d.id.clone()));
                            }
                        }
                        PairState::Paired => {
                            if theme::button(ui, "", "Désappairer", Kind::Ghost).clicked() {
                                self.cmd(Command::Unpair(d.id.clone()));
                            }
                            if d.connected && Some(&d.id) != self.selected.as_ref() && theme::button(ui, ic::CHECK, "Utiliser", Kind::Secondary).clicked() {
                                self.selected = Some(d.id.clone());
                            }
                        }
                    });
                });
            });
            ui.add_space(8.0);
        }

        let offline: Vec<_> = trusted.iter().filter(|(id, _)| !devices.contains_key(*id)).collect();
        if !offline.is_empty() {
            ui.add_space(4.0);
            ui.label(theme::muted("Appairés mais hors ligne"));
            for (id, t) in offline {
                ui.horizontal(|ui| {
                    ui.label(&t.name);
                    if theme::button(ui, "", "Oublier", Kind::Ghost).clicked() {
                        let mut c = lk(&self.cfg);
                        c.trusted.remove(id);
                        c.save();
                    }
                });
            }
        }

        ui.add_space(8.0);
        theme::card(ui, |ui| {
            theme::section(ui, "Connexion manuelle");
            ui.label(theme::muted("Si le téléphone n'apparaît pas, saisissez son adresse IP (visible dans l'application PhoneLink ou les paramètres Wi-Fi du téléphone)."));
            ui.horizontal(|ui| {
                ui.add(theme::field(&mut self.ip_input, "192.168.1.42").desired_width(200.0));
                if theme::button(ui, ic::LINK, "Connecter", Kind::Primary).clicked() && !self.ip_input.trim().is_empty() {
                    let ip = self.ip_input.trim().to_string();
                    {
                        let mut c = lk(&self.cfg);
                        if !c.manual_ips.contains(&ip) {
                            c.manual_ips.push(ip.clone());
                            c.save();
                        }
                    }
                    self.cmd(Command::ConnectIp(ip));
                }
            });
        });
    }
}

// ================================================================ reglages et journal
impl PhoneApp {
    fn page_settings(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            theme::page_header(ui, "Réglages", "Personnalisez PhoneLink et gérez la connexion au téléphone.");
            let mut changed = false;
            let mut c = lk(&self.cfg);

            // ---- Langue
            theme::card(ui, |ui| {
                theme::section(ui, "Langue");
                ui.label(theme::muted("Langue de l'application. 'Automatique' suit la langue de Windows.").size(12.5));
                ui.add_space(4.0);
                let current = c.language.clone();
                let label = if current.is_empty() {
                    t("Automatique (langue de Windows)")
                } else {
                    i18n::Lang::from_code(&current).map(|l| l.name().to_string()).unwrap_or(current.clone())
                };
                egui::ComboBox::from_id_salt("langue").selected_text(label).width(280.0).show_ui(ui, |ui| {
                    let mut sel = current.clone();
                    ui.selectable_value(&mut sel, String::new(), t("Automatique (langue de Windows)"));
                    for l in i18n::Lang::ALL {
                        ui.selectable_value(&mut sel, l.code().to_string(), l.name());
                    }
                    if sel != current {
                        c.language = sel.clone();
                        let lang = i18n::Lang::from_code(&sel).unwrap_or_else(i18n::system_lang);
                        i18n::set(lang);
                        changed = true;
                    }
                });
            });
            ui.add_space(12.0);

            // ---- Ce PC
            theme::card(ui, |ui| {
                theme::section(ui, "Ce PC");
                ui.label(theme::muted("Nom affiché dans l'application PhoneLink du téléphone.").size(12.5));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add(theme::field(&mut self.name_input, "Nom du PC").desired_width(260.0));
                    if theme::button(ui, ic::CHECK, "Renommer", Kind::Secondary).clicked() && !self.name_input.trim().is_empty() {
                        c.device_name = self.name_input.trim().to_string();
                        changed = true;
                    }
                });
            });
            ui.add_space(12.0);

            // ---- Démarrage
            theme::card(ui, |ui| {
                theme::section(ui, "Démarrage");
                let mut start = c.start_with_windows;
                if ui.checkbox(&mut start, t("Lancer PhoneLink au démarrage de Windows")).changed() {
                    if crate::config::startup::set(start) {
                        c.start_with_windows = start;
                        changed = true;
                    } else {
                        state::lock(&self.state).log("Impossible de modifier le démarrage automatique");
                    }
                }
                ui.label(theme::muted("PhoneLink se lance avec Windows et reste prêt à se connecter au téléphone.").size(12.5));
                ui.add_space(8.0);
                changed |= ui.checkbox(&mut c.minimize_on_close, t("Réduire dans la barre système au lieu de quitter (bouton X)")).changed();
                if c.minimize_on_close {
                    ui.label(theme::muted("Le bouton X place PhoneLink dans la barre système (près de l'horloge) ; cliquez l'icône pour rouvrir.").size(12.5));
                    ui.add_space(4.0);
                    if theme::button(ui, ic::CLOSE, "Quitter PhoneLink", Kind::Secondary).clicked() {
                        self.quitting = true;
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            });
            ui.add_space(12.0);

            // ---- Notifications et presse-papiers
            theme::card(ui, |ui| {
                theme::section(ui, "Notifications et presse-papiers");
                changed |= ui.checkbox(&mut c.desktop_notifications, t("Afficher les notifications du téléphone dans Windows")).changed();
                ui.add_enabled_ui(c.desktop_notifications, |ui| {
                    changed |= ui.checkbox(&mut c.notify_calls, t("Y compris les appels et la batterie faible")).changed();
                });
                changed |= ui.checkbox(&mut c.sync_clipboard, t("Partager le presse-papiers entre le PC et le téléphone")).changed();
            });
            ui.add_space(12.0);

            // ---- Son des notifications
            theme::card(ui, |ui| {
                theme::section(ui, "Son des notifications");
                changed |= ui.checkbox(&mut c.notify_sound, t("Jouer un son à l'arrivée d'une notification")).changed();
                ui.add_enabled_ui(c.notify_sound, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(theme::muted("Volume"));
                        let mut pct = (c.notify_volume.clamp(0.0, 1.0) * 100.0).round() as i32;
                        if ui.add(egui::Slider::new(&mut pct, 0..=100).suffix(" %")).changed() {
                            c.notify_volume = pct as f32 / 100.0;
                            changed = true;
                        }
                    });
                    ui.add_space(6.0);
                    let label = if c.notify_sound_path.is_empty() {
                        t("Son par défaut")
                    } else {
                        std::path::Path::new(&c.notify_sound_path)
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| c.notify_sound_path.clone())
                    };
                    ui.horizontal(|ui| {
                        ui.label(theme::muted("Son"));
                        ui.label(theme::bold(label, 13.5));
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if theme::button(ui, "", "Choisir un fichier...", Kind::Secondary).clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter(&t("Son (WAV, MP3)"), crate::audio::SOUND_EXTENSIONS)
                                .pick_file()
                            {
                                c.notify_sound_path = path.to_string_lossy().into_owned();
                                changed = true;
                            }
                        }
                        if !c.notify_sound_path.is_empty()
                            && theme::button(ui, ic::CLOSE, "Son par défaut", Kind::Ghost).clicked()
                        {
                            c.notify_sound_path.clear();
                            changed = true;
                        }
                        if theme::button(ui, ic::PLAY, "Tester", Kind::Ghost).clicked() {
                            let path = if c.notify_sound_path.is_empty() {
                                None
                            } else {
                                Some(std::path::PathBuf::from(&c.notify_sound_path))
                            };
                            crate::audio::play_notification(c.notify_volume, path);
                        }
                    });
                    ui.label(theme::muted("Fichiers WAV ou MP3. Ce volume est propre à PhoneLink.").size(11.5));
                });
            });
            ui.add_space(12.0);

            // ---- Écran et appels (valeurs par défaut du miroir)
            theme::card(ui, |ui| {
                theme::section(ui, "Écran du téléphone");
                ui.label(theme::muted("Qualité par défaut de l'affichage sur le PC.").size(12.5));
                ui.add_space(4.0);
                egui::Grid::new("video").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                    ui.label(theme::muted("Résolution max"));
                    changed |= ui.add(egui::Slider::new(&mut c.mirror.max_size, 480..=2560).step_by(80.0).suffix(" px")).changed();
                    ui.end_row();
                    ui.label(theme::muted("Débit vidéo"));
                    changed |= ui.add(egui::Slider::new(&mut c.mirror.bitrate_mbps, 1..=32).suffix(" Mbit/s")).changed();
                    ui.end_row();
                    ui.label(theme::muted("Images par seconde"));
                    changed |= ui.add(egui::Slider::new(&mut c.mirror.max_fps, 15..=120)).changed();
                    ui.end_row();
                });
            });
            ui.add_space(12.0);

            // ---- Appels
            theme::card(ui, |ui| {
                theme::section(ui, "Appels");
                changed |= ui.checkbox(&mut c.auto_mute_ringer, t("Couper la sonnerie du téléphone à l'arrivée d'un appel")).changed();
                changed |= ui.checkbox(&mut c.pc_ring, t("Faire sonner le PC à l'arrivée d'un appel")).changed();
                ui.add_space(6.0);
                ui.label(theme::muted("Messages pour rejeter un appel par SMS").size(13.0));
                let mut remove = None;
                for (idx, msg) in c.reject_messages.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        changed |= ui.add(theme::field(msg, "Message").desired_width(ui.available_width() - 90.0)).changed();
                        if theme::button(ui, ic::DELETE, "", Kind::Ghost).on_hover_text(t("Retirer")).clicked() {
                            remove = Some(idx);
                        }
                    });
                }
                if let Some(idx) = remove {
                    c.reject_messages.remove(idx);
                    changed = true;
                }
                if c.reject_messages.len() < 8 && theme::button(ui, ic::ADD, "Ajouter un message", Kind::Secondary).clicked() {
                    c.reject_messages.push(String::new());
                    changed = true;
                }
                ui.label(theme::muted("Le son d'appel ne peut pas passer par le PC (limite d'Android).").size(11.5));
            });
            ui.add_space(12.0);

            // ---- Avancé
            theme::card(ui, |ui| {
                ui.collapsing(theme::bold("Avancé (ADB / scrcpy, IP)", 15.0), |ui| {
                    ui.label(theme::muted("Uniquement pour la méthode alternative sans l'application PhoneLink.").size(12.5));
                    ui.add_space(4.0);
                    egui::Grid::new("outils").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label(theme::muted("adb.exe"));
                        changed |= ui.add(theme::field(&mut c.adb_path, "automatique").desired_width(420.0)).changed();
                        ui.end_row();
                        ui.label(theme::muted("scrcpy.exe"));
                        changed |= ui.add(theme::field(&mut c.scrcpy_path, "automatique").desired_width(420.0)).changed();
                        ui.end_row();
                    });
                    for (n, p) in [
                        ("adb", adb::resolve_adb(&c.adb_path, &c.scrcpy_path)),
                        ("scrcpy", adb::find_tool("scrcpy", &c.scrcpy_path)),
                    ] {
                        match p {
                            Some(p) => ui.label(RichText::new(format!("{n} : {}", p.display())).color(GREEN).size(12.0)),
                            None => ui.label(RichText::new(format!("{n} : introuvable")).color(MUTED).size(12.0)),
                        };
                    }
                    ui.add_space(8.0);
                    ui.label(theme::muted("Adresses IP mémorisées").size(13.0));
                    let mut remove = None;
                    for (idx, ip) in c.manual_ips.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(ip);
                            if theme::button(ui, "", "Retirer", Kind::Ghost).clicked() {
                                remove = Some(idx);
                            }
                        });
                    }
                    if let Some(idx) = remove {
                        c.manual_ips.remove(idx);
                        changed = true;
                    }
                    if c.manual_ips.is_empty() {
                        ui.label(theme::muted("Aucune").size(12.5));
                    }
                });
            });
            ui.add_space(12.0);

            // ---- À propos
            theme::card(ui, |ui| {
                theme::section(ui, "À propos");
                ui.label(theme::bold(format!("PhoneLink {}", env!("CARGO_PKG_VERSION")), 15.0));
                ui.label(theme::muted(i18n::t1("Identifiant de ce PC : {}", &c.device_id)).size(12.5));
                ui.horizontal(|ui| {
                    ui.label(theme::muted(i18n::t1("Données : {}", crate::config::data_dir().display())).size(12.5));
                    if theme::button(ui, "", "Ouvrir le dossier", Kind::Ghost).clicked() {
                        open_folder(&crate::config::data_dir());
                    }
                });
            });

            drop(c);
            if changed {
                lk(&self.cfg).save();
            }
        });
    }

    fn page_logs(&mut self, ui: &mut Ui) {
        theme::page_header(ui, "Journal", "Événements de connexion, utile en cas de problème.");
        if theme::button(ui, ic::DELETE, "Vider", Kind::Secondary).clicked() {
            state::lock(&self.state).logs.clear();
        }
        ui.add_space(6.0);
        let logs = state::lock(&self.state).logs.clone();
        theme::card(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                for l in &logs {
                    ui.label(RichText::new(l).monospace().color(MUTED));
                }
            });
        });
    }
}

// ================================================================ contacts
impl PhoneApp {
    fn page_contacts(&mut self, ui: &mut Ui) {
        let mut list = self.contact_list();
        list.sort_by(|a, b| b.starred.cmp(&a.starred).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        let q = self.contact_search.trim().to_lowercase();
        let qd: String = q.chars().filter(|c| c.is_ascii_digit()).collect();
        let shown: Vec<Contact> = list
            .iter()
            .filter(|c| {
                q.is_empty()
                    || c.name.to_lowercase().contains(&q)
                    || (qd.len() >= 2 && c.numbers.iter().any(|(n, _)| n.chars().filter(|x| x.is_ascii_digit()).collect::<String>().contains(&qd)))
            })
            .cloned()
            .collect();

        egui::Panel::left("liste_contacts")
            .resizable(false)
            .exact_size(330.0)
            .frame(Frame::new().fill(CARD).stroke(Stroke::new(1.0, BORDER)).corner_radius(16.0).inner_margin(Margin::same(12)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(theme::bold("Contacts", 20.0));
                    ui.label(theme::muted(list.len().to_string()).size(13.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::button(ui, ic::REFRESH, "", Kind::Secondary).on_hover_text(t("Resynchroniser")).clicked() {
                            self.send(protocol::contacts_request());
                        }
                    });
                });
                ui.add(theme::field(&mut self.contact_search, "Rechercher un nom ou un numéro").desired_width(ui.available_width()));
                ui.add_space(4.0);
                if list.is_empty() {
                    ui.label(theme::muted("Aucun contact reçu. Autorisez « Contacts » dans l'application PhoneLink du téléphone."));
                }
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let mut last_star = None;
                    for c in &shown {
                        if q.is_empty() && last_star != Some(c.starred) {
                            ui.add_space(4.0);
                            ui.label(theme::muted(if c.starred { "FAVORIS" } else { "TOUS LES CONTACTS" }).size(11.0));
                            last_star = Some(c.starred);
                        }
                        let selected = self.contact_sel.as_deref() == Some(c.id.as_str());
                        let resp = Frame::new()
                            .fill(if selected { theme::ACCENT_SOFT } else { Color32::TRANSPARENT })
                            .corner_radius(12.0)
                            .inner_margin(Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    self.person_avatar(ui, Some(c), &c.name, &c.name, 38.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.add(Label::new(theme::bold(&c.name, 14.5)).truncate());
                                        if let Some((n, _)) = c.numbers.first() {
                                            ui.label(theme::muted(state::fmt_number(n)).size(12.5));
                                        }
                                    });
                                });
                            })
                            .response;
                        let r = ui.interact(resp.rect, ui.scope_id().with(("contact", c.id.as_str())), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if r.hovered() && !selected {
                            ui.painter().rect_stroke(resp.rect, 12.0, Stroke::new(1.0, BORDER), StrokeKind::Inside);
                        }
                        if r.clicked() {
                            self.contact_sel = Some(c.id.clone());
                        }
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin { left: 18, right: 0, top: 0, bottom: 0 }))
            .show(ui, |ui| {
                let Some(c) = self.contact_sel.as_ref().and_then(|id| list.iter().find(|c| &c.id == id)).cloned() else {
                    ui.centered_and_justified(|ui| {
                        ui.label(theme::muted("Sélectionnez un contact.").size(15.0));
                    });
                    return;
                };
                ui.add_space(10.0);
                ui.vertical_centered(|ui| {
                    self.person_avatar(ui, Some(&c), &c.name, &c.name, 110.0);
                    ui.add_space(6.0);
                    ui.label(theme::bold(&c.name, 26.0));
                    if c.starred {
                        ui.label(RichText::new(theme::with_icon(ic::STAR, "Favori")).color(ORANGE).size(13.0));
                    }
                });
                ui.add_space(18.0);
                for (n, t) in &c.numbers {
                    theme::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(theme::muted(if t.is_empty() { "Téléphone" } else { t.as_str() }).size(12.5));
                                ui.label(theme::bold(state::fmt_number(n), 18.0));
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::button(ui, ic::CHAT, "SMS", Kind::Secondary).clicked() {
                                    self.open_sms(n);
                                }
                                if theme::button(ui, ic::PHONE, "Appeler", Kind::Success).clicked() {
                                    self.place_call(n.clone());
                                }
                            });
                        });
                    });
                    ui.add_space(8.0);
                }
                let status = lk(&self.adb_status).clone();
                if !status.is_empty() {
                    ui.label(theme::muted(status).size(12.5));
                }
            });
    }
}