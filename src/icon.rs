//! Icone PhoneLink generee par code (telephone blanc a l'ecran bleu sur carre bleu arrondi).
//! Partagee par la fenetre, la barre des taches, la barre systeme, le raccourci et les notifications.

const BLUE: (u8, u8, u8) = (92, 140, 255);
const WHITE: (u8, u8, u8) = (255, 255, 255);

/// Genere l'icone en RGBA (8 bits par canal) a la taille demandee.
pub fn rgba(s: usize) -> (Vec<u8>, u32, u32) {
    let mut px = vec![0u8; s * s * 4];
    let f = s as f32;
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
    let corner = f * 0.20;
    let pw = f * 0.38;
    let ph = f * 0.60;
    let ox = (f - pw) / 2.0;
    let oy = (f - ph) / 2.0;
    let inset = f * 0.055;
    for yy in 0..s {
        for xx in 0..s {
            let (x, y) = (xx as f32 + 0.5, yy as f32 + 0.5);
            if inside(x, y, f, f, corner) {
                put(&mut px, xx, yy, BLUE);
            }
            let (lx, ly) = (x - ox, y - oy);
            if lx >= 0.0 && ly >= 0.0 && lx <= pw && ly <= ph && inside(lx, ly, pw, ph, f * 0.08) {
                put(&mut px, xx, yy, WHITE); // corps du telephone
                // Ecran bleu a l'interieur (laisse des marges blanches haut/bas).
                let (sx, sy) = (lx - inset, ly - inset * 1.8);
                let (sw, sh) = (pw - 2.0 * inset, ph - 3.6 * inset);
                if sx >= 0.0 && sy >= 0.0 && sx <= sw && sy <= sh && inside(sx, sy, sw, sh, f * 0.03) {
                    put(&mut px, xx, yy, BLUE);
                }
            }
        }
    }
    (px, s as u32, s as u32)
}

/// Tailles incluses dans le fichier .ico (barre des taches, notifications, Explorateur).
pub const ICO_SIZES: &[u32] = &[16, 24, 32, 48, 64, 128, 256];

/// Encode l'icone en fichier .ico multi-tailles valide (via le crate `ico`).
/// Sert a l'executable, au raccourci du menu Demarrer et donc aux notifications.
pub fn ico_bytes() -> Vec<u8> {
    let mut dir = ico::IconDir::new(ico::ResourceType::Icon);
    for &s in ICO_SIZES {
        let (px, w, h) = rgba(s as usize);
        let image = ico::IconImage::from_rgba_data(w, h, px);
        if let Ok(entry) = ico::IconDirEntry::encode(&image) {
            dir.add_entry(entry);
        }
    }
    let mut out = Vec::new();
    let _ = dir.write(&mut out);
    out
}

/// Encode l'icone en PNG (pour l'IconUri des notifications Windows).
pub fn png_bytes(s: usize) -> Vec<u8> {
    use image::ImageEncoder;
    let (rgba, w, h) = rgba(s);
    let mut out = std::io::Cursor::new(Vec::new());
    let enc = image::codecs::png::PngEncoder::new(&mut out);
    let _ = enc.write_image(&rgba, w, h, image::ExtendedColorType::Rgba8);
    out.into_inner()
}
