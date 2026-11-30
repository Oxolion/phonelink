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

/// Encode l'icone en fichier .ico (bitmap 32 bits BGRA, sans dependance externe).
/// Sert au raccourci du menu Demarrer et donc a l'icone des notifications.
pub fn ico_bytes(s: usize) -> Vec<u8> {
    let (px, w, h) = rgba(s);
    let (w, h) = (w as usize, h as usize);
    let xor_len = w * h * 4;
    let and_row = w.div_ceil(32) * 4; // octets par ligne du masque AND (aligne sur 32 bits)
    let and_len = and_row * h;
    let img_len = 40 + xor_len + and_len;
    let mut out: Vec<u8> = Vec::with_capacity(22 + img_len);
    // ICONDIR
    out.extend_from_slice(&[0, 0, 1, 0, 1, 0]);
    // ICONDIRENTRY
    out.push(if w >= 256 { 0 } else { w as u8 });
    out.push(if h >= 256 { 0 } else { h as u8 });
    out.extend_from_slice(&[0, 0]); // colorCount, reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bitCount
    out.extend_from_slice(&(img_len as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes()); // offset
    // BITMAPINFOHEADER
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&((2 * h) as i32).to_le_bytes()); // hauteur = XOR + AND
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // compression BI_RGB
    out.extend_from_slice(&0u32.to_le_bytes()); // sizeImage
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    // Pixels XOR : BGRA, lignes de bas en haut.
    for row in (0..h).rev() {
        for col in 0..w {
            let i = (row * w + col) * 4;
            out.push(px[i + 2]); // B
            out.push(px[i + 1]); // G
            out.push(px[i]); // R
            out.push(px[i + 3]); // A
        }
    }
    // Masque AND : tout a zero (transparence geree par l'alpha).
    out.extend(std::iter::repeat(0u8).take(and_len));
    out
}
