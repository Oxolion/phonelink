//! Theme visuel : couleurs, polices Windows (Segoe UI + icones Segoe Fluent), composants reutilisables.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Response,
    RichText, Sense, Stroke, TextStyle, Theme, Ui, Vec2,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// ---------------------------------------------------------------- couleurs
pub const BG: Color32 = Color32::from_rgb(14, 16, 21);
pub const SIDEBAR: Color32 = Color32::from_rgb(10, 12, 16);
pub const CARD: Color32 = Color32::from_rgb(22, 25, 32);
pub const CARD_HI: Color32 = Color32::from_rgb(30, 34, 43);
pub const FIELD: Color32 = Color32::from_rgb(17, 20, 26);
pub const BORDER: Color32 = Color32::from_rgb(38, 43, 54);
pub const TEXT: Color32 = Color32::from_rgb(232, 235, 242);
pub const MUTED: Color32 = Color32::from_rgb(138, 147, 166);
pub const ACCENT: Color32 = Color32::from_rgb(92, 140, 255);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(33, 46, 82);
pub const GREEN: Color32 = Color32::from_rgb(52, 199, 123);
pub const GREEN_SOFT: Color32 = Color32::from_rgb(22, 56, 41);
pub const ORANGE: Color32 = Color32::from_rgb(245, 166, 35);
pub const ORANGE_SOFT: Color32 = Color32::from_rgb(62, 45, 18);
pub const RED: Color32 = Color32::from_rgb(244, 84, 84);
pub const RED_SOFT: Color32 = Color32::from_rgb(64, 26, 30);

const PALETTE: [Color32; 8] = [
    Color32::from_rgb(92, 140, 255),
    Color32::from_rgb(139, 92, 246),
    Color32::from_rgb(236, 72, 153),
    Color32::from_rgb(245, 158, 11),
    Color32::from_rgb(16, 185, 129),
    Color32::from_rgb(6, 182, 212),
    Color32::from_rgb(239, 68, 68),
    Color32::from_rgb(132, 204, 22),
];

/// Couleur stable derivee d'un texte (avatars).
pub fn color_for(s: &str) -> Color32 {
    let h = s.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    PALETTE[(h as usize) % PALETTE.len()]
}

// ---------------------------------------------------------------- icones (Segoe Fluent Icons / MDL2)
static ICONS: AtomicBool = AtomicBool::new(false);

pub mod ic {
    pub const HOME: &str = "\u{E80F}";
    pub const BELL: &str = "\u{EA8F}";
    pub const CHAT: &str = "\u{E8BD}";
    pub const PHONE: &str = "\u{E717}";
    pub const PEOPLE: &str = "\u{E716}";
    pub const STAR: &str = "\u{E735}";
    pub const SCREEN: &str = "\u{E7F4}";
    pub const DEVICE: &str = "\u{E8EA}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const LIST: &str = "\u{E8FD}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const ADD: &str = "\u{E710}";
    pub const CLOSE: &str = "\u{E711}";
    pub const CHECK: &str = "\u{E73E}";
    pub const HANGUP: &str = "\u{E778}";
    pub const SEND: &str = "\u{E724}";
    pub const QR: &str = "\u{ED14}";
    pub const RING: &str = "\u{E767}";
    pub const MUTE: &str = "\u{E74F}";
    pub const INFO: &str = "\u{E946}";
    pub const LINK: &str = "\u{E71B}";
    pub const PLAY: &str = "\u{E768}";
    pub const REPLY: &str = "\u{E97A}";
    pub const USB: &str = "\u{E88E}";
    pub const KEY: &str = "\u{E8D7}";
    pub const BACK: &str = "\u{E72B}";
    pub const DELETE: &str = "\u{E74D}";
    pub const PING: &str = "\u{E7F5}";
}

/// Renvoie l'icone si la police d'icones est disponible, sinon une chaine vide.
pub fn icon(c: &'static str) -> &'static str {
    if ICONS.load(Ordering::Relaxed) {
        c
    } else {
        ""
    }
}

pub fn with_icon(c: &'static str, label: impl AsRef<str>) -> String {
    let label = crate::i18n::t(label.as_ref());
    let label = label.as_str();
    match icon(c) {
        "" => label.to_string(),
        i if label.is_empty() => i.to_string(),
        i => format!("{i}   {label}"),
    }
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(crate::i18n::t(&text.into())).family(bold_family()).size(size).color(TEXT)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(crate::i18n::t(&text.into())).color(MUTED)
}

// ---------------------------------------------------------------- installation
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let read = |names: &[&str]| -> Option<Vec<u8>> {
        names.iter().find_map(|n| std::fs::read(format!("C:\\Windows\\Fonts\\{n}")).ok())
    };
    let defaults = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut prop = defaults.clone();
    let mut bold_list = defaults.clone();

    if let Some(b) = read(&["segoeui.ttf"]) {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(b)));
        prop.insert(0, "segoe".into());
        bold_list.insert(0, "segoe".into());
    }
    // Emojis en couleur (police COLR, prise en charge par egui).
    if let Some(b) = read(&["seguiemj.ttf"]) {
        fonts.font_data.insert("emoji".into(), Arc::new(FontData::from_owned(b)));
        let pos = prop.iter().position(|n| n == "segoe").map(|i| i + 1).unwrap_or(0);
        prop.insert(pos, "emoji".into());
        let pos = bold_list.iter().position(|n| n == "segoe").map(|i| i + 1).unwrap_or(0);
        bold_list.insert(pos, "emoji".into());
    }
    if let Some(b) = read(&["seguisb.ttf", "segoeuib.ttf"]) {
        fonts.font_data.insert("segoe-sb".into(), Arc::new(FontData::from_owned(b)));
        bold_list.insert(0, "segoe-sb".into());
    }
    if let Some(b) = read(&["SegoeIcons.ttf", "segmdl2.ttf"]) {
        fonts.font_data.insert("icons".into(), Arc::new(FontData::from_owned(b)));
        prop.push("icons".into());
        bold_list.push("icons".into());
        ICONS.store(true, Ordering::Relaxed);
    }
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(bold_family(), bold_list);
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = CARD_HI;
    v.code_bg_color = FIELD;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.widgets.noninteractive.bg_fill = CARD;
    v.widgets.noninteractive.weak_bg_fill = CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(10);
    for (w, fill) in [
        (&mut v.widgets.inactive, CARD_HI),
        (&mut v.widgets.hovered, Color32::from_rgb(40, 45, 57)),
        (&mut v.widgets.active, Color32::from_rgb(48, 54, 68)),
        (&mut v.widgets.open, CARD_HI),
    ] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.corner_radius = CornerRadius::same(10);
        w.bg_stroke = Stroke::NONE;
        w.fg_stroke = Stroke::new(1.5, TEXT);
        w.expansion = 0.0;
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER);
    ctx.set_visuals_of(Theme::Dark, v);
    ctx.style_mut_of(Theme::Dark, |s| {
        s.spacing.item_spacing = Vec2::new(10.0, 10.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.interact_size.y = 32.0;
        s.spacing.window_margin = Margin::same(16);
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Heading, FontId::new(24.0, bold_family()));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(13.0));
    });
    ctx.set_theme(Theme::Dark);
}

// ---------------------------------------------------------------- composants
pub fn card_frame() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(16.0)
        .inner_margin(Margin::same(18))
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    card_frame()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// En-tete de page.
pub fn page_header(ui: &mut Ui, title: impl AsRef<str>, subtitle: impl AsRef<str>) {
    let subtitle = subtitle.as_ref();
    ui.label(bold(title.as_ref(), 28.0));
    if !subtitle.is_empty() {
        ui.label(muted(subtitle).size(14.5));
    }
    ui.add_space(14.0);
}

pub fn section(ui: &mut Ui, title: impl AsRef<str>) {
    ui.label(bold(title.as_ref(), 16.5));
    ui.add_space(2.0);
}

/// Pastille d'etat (point de couleur + texte).
pub fn chip(ui: &mut Ui, text: impl AsRef<str>, color: Color32, soft: Color32) -> Response {
    let text = crate::i18n::t(text.as_ref());
    let text = text.as_str();
    Frame::new()
        .fill(soft)
        .corner_radius(20.0)
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, color);
                ui.label(RichText::new(text).color(color).size(13.0));
            });
        })
        .response
}

/// Avatar rond avec initiale (ou icone).
pub fn avatar(ui: &mut Ui, seed: &str, label: &str, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let col = color_for(seed);
    ui.painter().circle_filled(rect.center(), size / 2.0, col.gamma_multiply(0.22));
    ui.painter().circle_stroke(rect.center(), size / 2.0 - 0.5, Stroke::new(1.0, col.gamma_multiply(0.5)));
    let initial: String = label.chars().filter(|c| !c.is_whitespace()).take(1).collect::<String>().to_uppercase();
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        if initial.is_empty() { "?".into() } else { initial },
        FontId::new(size * 0.42, bold_family()),
        col,
    );
    resp
}

/// Avatar rond affichant une icone.
pub fn icon_avatar(ui: &mut Ui, ic: &'static str, color: Color32, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().circle_filled(rect.center(), size / 2.0, color.gamma_multiply(0.2));
    let glyph = match icon(ic) {
        "" => "o",
        g => g,
    };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(size * 0.42), color);
    resp
}

pub enum Kind {
    Primary,
    Secondary,
    Success,
    Danger,
    Ghost,
}

/// Bouton stylise avec icone optionnelle.
pub fn button(ui: &mut Ui, ic: &'static str, label: impl AsRef<str>, kind: Kind) -> Response {
    let label = label.as_ref();
    let (fill, fg) = match kind {
        Kind::Primary => (ACCENT, Color32::WHITE),
        Kind::Secondary => (CARD_HI, TEXT),
        Kind::Success => (GREEN, Color32::from_rgb(8, 30, 18)),
        Kind::Danger => (RED, Color32::WHITE),
        Kind::Ghost => (Color32::TRANSPARENT, MUTED),
    };
    let text = RichText::new(with_icon(ic, label)).color(fg).size(14.5);
    ui.add(egui::Button::new(text).fill(fill).corner_radius(10.0).min_size(Vec2::new(0.0, 34.0)))
}

pub fn big_button(ui: &mut Ui, ic: &'static str, label: impl AsRef<str>, kind: Kind, width: f32) -> Response {
    let label = label.as_ref();
    let (fill, fg) = match kind {
        Kind::Primary => (ACCENT, Color32::WHITE),
        Kind::Secondary => (CARD_HI, TEXT),
        Kind::Success => (GREEN, Color32::from_rgb(8, 30, 18)),
        Kind::Danger => (RED, Color32::WHITE),
        Kind::Ghost => (Color32::TRANSPARENT, MUTED),
    };
    let text = RichText::new(with_icon(ic, label)).family(bold_family()).color(fg).size(16.0);
    ui.add(egui::Button::new(text).fill(fill).corner_radius(12.0).min_size(Vec2::new(width, 46.0)))
}

/// Bouton rond (clavier, raccrocher...).
pub fn round_button(ui: &mut Ui, text: &str, sub: &str, fill: Color32, fg: Color32, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let f = if resp.is_pointer_button_down_on() {
        fill.gamma_multiply(0.7)
    } else if resp.hovered() {
        fill.gamma_multiply(1.25)
    } else {
        fill
    };
    ui.painter().circle_filled(rect.center(), size / 2.0, f);
    if sub.is_empty() {
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::new(size * 0.36, bold_family()), fg);
    } else {
        ui.painter().text(rect.center() - Vec2::new(0.0, 6.0), Align2::CENTER_CENTER, text, FontId::new(size * 0.34, bold_family()), fg);
        ui.painter().text(rect.center() + Vec2::new(0.0, 13.0), Align2::CENTER_CENTER, sub, FontId::proportional(9.5), MUTED);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Element de navigation du menu lateral.
pub fn nav_item(ui: &mut Ui, ic: &'static str, label: impl AsRef<str>, selected: bool, badge: usize) -> Response {
    let label = crate::i18n::t(label.as_ref());
    let label = label.as_str();
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 42.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 10.0, ACCENT_SOFT);
        let bar = egui::Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 10.0), Vec2::new(3.0, 22.0));
        p.rect_filled(bar, 2.0, ACCENT);
    } else if resp.hovered() {
        p.rect_filled(rect, 10.0, CARD);
    }
    let fg = if selected { TEXT } else if resp.hovered() { TEXT } else { MUTED };
    let mut x = rect.left() + 16.0;
    if !icon(ic).is_empty() {
        p.text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, ic, FontId::proportional(17.0), if selected { ACCENT } else { fg });
        x += 32.0;
    }
    let family = if selected { bold_family() } else { FontFamily::Proportional };
    p.text(egui::pos2(x, rect.center().y), Align2::LEFT_CENTER, label, FontId::new(15.0, family), fg);
    if badge > 0 {
        let txt = if badge > 99 { "99+".to_string() } else { badge.to_string() };
        let c = egui::pos2(rect.right() - 22.0, rect.center().y);
        let bw = 10.0 + 7.0 * txt.len() as f32;
        p.rect_filled(egui::Rect::from_center_size(c, Vec2::new(bw.max(22.0), 20.0)), 10.0, ACCENT);
        p.text(c, Align2::CENTER_CENTER, txt, FontId::new(11.5, bold_family()), Color32::WHITE);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Barre de batterie fine.
pub fn battery_bar(ui: &mut Ui, pct: i64, charging: bool, width: f32) {
    let col = if charging {
        GREEN
    } else if pct <= 15 {
        RED
    } else if pct <= 30 {
        ORANGE
    } else {
        GREEN
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, CARD_HI);
    let mut fill = rect;
    fill.set_width(rect.width() * (pct.clamp(0, 100) as f32 / 100.0));
    ui.painter().rect_filled(fill, 3.0, col);
}

/// QR code peint en modules carres sur fond blanc.
pub fn qr(ui: &mut Ui, data: &str, size: f32) {
    let Ok(code) = qrcode::QrCode::new(data.as_bytes()) else {
        ui.label("QR code impossible");
        return;
    };
    let colors = code.to_colors();
    let n = (colors.len() as f32).sqrt() as usize;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().rect_filled(rect, 14.0, Color32::WHITE);
    let quiet = 3.0;
    let cell = size / (n as f32 + 2.0 * quiet);
    for y in 0..n {
        for x in 0..n {
            if colors[y * n + x] == qrcode::Color::Dark {
                let min = rect.min + Vec2::new((x as f32 + quiet) * cell, (y as f32 + quiet) * cell);
                ui.painter().rect_filled(egui::Rect::from_min_size(min, Vec2::splat(cell + 0.3)), 0.0, Color32::from_rgb(12, 14, 20));
            }
        }
    }
}

/// Champ de saisie stylise.
pub fn field<'a>(text: &'a mut String, hint: impl AsRef<str>) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(text)
        .hint_text(crate::i18n::t(hint.as_ref()))
        .margin(Margin::symmetric(10, 8))
        .background_color(FIELD)
}

/// Etape numerotee (assistant).
pub fn step(ui: &mut Ui, n: usize, title: impl AsRef<str>, detail: impl AsRef<str>) {
    let (title, detail) = (title.as_ref(), detail.as_ref());
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 13.0, ACCENT_SOFT);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, n.to_string(), FontId::new(13.0, bold_family()), ACCENT);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(bold(title, 14.5));
            if !detail.is_empty() {
                ui.label(muted(detail).size(13.0));
            }
        });
    });
}
