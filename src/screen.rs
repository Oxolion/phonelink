//! Reception de l'ecran du telephone (application compagnon) : flux H.264 sur TLS, decode avec OpenH264.
//!
//! Trame : [u8 type][u32 taille][u64 pts us][donnees] ; type 0 = SPS/PPS, 1 = image, 2 = taille.

use crate::state::{self, Frame, ScreenState, SharedState};
use openh264::decoder::Decoder;
use openh264::formats::YUVSource;
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::time::timeout;

/// Numero de session : toute session dont le numero n'est plus le courant s'arrete.
pub static GEN: AtomicU64 = AtomicU64::new(0);

pub fn set_state(shared: &SharedState, s: ScreenState) {
    let mut st = state::lock(shared);
    if matches!(s, ScreenState::Idle | ScreenState::Error(_)) {
        st.frame = None;
    }
    st.screen = Some(s);
    drop(st);
    state::repaint();
}

pub async fn receive(
    shared: SharedState,
    listener: TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
    expected_fp: String,
    gen: u64,
) -> Result<(), String> {
    let (tcp, _) = timeout(Duration::from_secs(120), listener.accept())
        .await
        .map_err(|_| "Pas de réponse du téléphone : l'autorisation n'a pas été donnée.".to_string())?
        .map_err(|e| e.to_string())?;
    drop(listener);
    let _ = tcp.set_nodelay(true);
    let tls = timeout(Duration::from_secs(10), acceptor.accept(tcp))
        .await
        .map_err(|_| "TLS : délai dépassé".to_string())?
        .map_err(|e| format!("TLS : {e}"))?;
    let cert = tls
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|c| c.first())
        .map(|c| c.to_vec())
        .ok_or("certificat absent")?;
    let fp: String = Sha256::digest(&cert).iter().map(|b| format!("{b:02x}")).collect();
    if fp != expected_fp {
        return Err("Le flux vidéo ne vient pas du téléphone appairé".into());
    }
    if GEN.load(Ordering::SeqCst) != gen {
        return Ok(());
    }
    set_state(&shared, ScreenState::Streaming);

    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    {
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("decodeur".into())
            .spawn(move || decode_loop(shared, rx, gen))
            .map_err(|e| e.to_string())?;
    }

    // Lecture du son (type 3) : initialisee a la premiere trame audio recue.
    let mut audio: Option<crate::audio::Player> = None;

    let mut rd = BufReader::with_capacity(1 << 16, tls);
    loop {
        if GEN.load(Ordering::SeqCst) != gen {
            return Ok(());
        }
        let kind = rd.read_u8().await.map_err(|_| "Flux terminé".to_string())?;
        let len = rd.read_u32().await.map_err(|e| e.to_string())? as usize;
        let _pts = rd.read_u64().await.map_err(|e| e.to_string())?;
        if len > 32 * 1024 * 1024 {
            return Err("trame invalide".into());
        }
        let mut buf = vec![0u8; len];
        rd.read_exact(&mut buf).await.map_err(|e| e.to_string())?;
        match kind {
            0 | 1 => {
                if tx.send(buf).is_err() {
                    return Err("décodeur arrêté".into());
                }
            }
            3 => {
                if audio.is_none() {
                    audio = crate::audio::Player::start();
                    if audio.is_none() {
                        state::lock(&shared).log("Sortie audio du PC indisponible");
                    }
                }
                if let Some(p) = &audio {
                    p.push(buf);
                }
            }
            _ => {}
        }
    }
}

fn decode_loop(shared: SharedState, rx: std::sync::mpsc::Receiver<Vec<u8>>, gen: u64) {
    let mut dec = match Decoder::new() {
        Ok(d) => d,
        Err(e) => {
            state::lock(&shared).log(format!("Décodeur vidéo indisponible : {e}"));
            return;
        }
    };
    let mut seq = 0u64;
    let mut errors = 0u32;
    while let Ok(mut buf) = rx.recv() {
        // Si le decodage prend du retard, on regroupe les trames en attente.
        while let Ok(more) = rx.try_recv() {
            buf.extend_from_slice(&more);
        }
        if GEN.load(Ordering::SeqCst) != gen {
            return;
        }
        match dec.decode(&buf) {
            Ok(Some(yuv)) => {
                let (w, h) = yuv.dimensions();
                let mut rgba = vec![0u8; w * h * 4];
                yuv.write_rgba8(&mut rgba);
                seq += 1;
                state::lock(&shared).frame = Some(Frame { w, h, rgba: Arc::new(rgba), seq });
                state::repaint();
            }
            Ok(None) => {}
            Err(e) => {
                errors += 1;
                if errors == 1 || errors % 100 == 0 {
                    state::lock(&shared).log(format!("Décodage vidéo : {e}"));
                }
            }
        }
    }
}
