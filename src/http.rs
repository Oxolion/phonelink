//! Mini serveur HTTP local : permet d'installer l'application Android en scannant un QR code.

use crate::state::{self, SharedState};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const APK_NAME: &str = "PhoneLink-compagnon.apk";

/// Chemin de l'APK : a cote de PhoneLink.exe, sinon dans le dossier courant.
pub fn apk_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        candidates.push(d.join(APK_NAME));
        if let Some(up) = d.parent().and_then(|p| p.parent()) {
            candidates.push(up.join(APK_NAME));
        }
    }
    candidates.push(PathBuf::from(APK_NAME));
    candidates.into_iter().find(|p| p.is_file())
}

/// Version (versionCode), empreinte SHA-256 et taille de l'APK disponible sur le PC.
/// La version est lue dans PhoneLink-compagnon.version, ecrit par android/build.ps1.
pub fn apk_info() -> Option<(u64, String, u64)> {
    use sha2::{Digest, Sha256};
    let apk = apk_path()?;
    let version: u64 = std::fs::read_to_string(apk.with_extension("version")).ok()?.trim().parse().ok()?;
    let data = std::fs::read(&apk).ok()?;
    let sha: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
    Some((version, sha, data.len() as u64))
}

/// Adresse IP du PC sur le reseau local (aucun paquet n'est envoye : connect() sur UDP ne fait que choisir la route).
pub fn local_ip() -> Option<IpAddr> {
    let s = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

pub async fn start(shared: SharedState) {
    if state::lock(&shared).apk_url.is_some() {
        return;
    }
    let Some(ip) = local_ip() else {
        state::lock(&shared).log("Adresse IP locale introuvable");
        return;
    };
    let mut bound = None;
    for port in 8765..8785u16 {
        if let Ok(l) = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            bound = Some((l, port));
            break;
        }
    }
    let Some((listener, port)) = bound else { return };
    let url = format!("http://{ip}:{port}/");
    {
        let mut st = state::lock(&shared);
        st.log(format!("Installation de l'application disponible sur {url}"));
        st.apk_url = Some(url);
    }
    state::repaint();
    loop {
        let Ok((sock, _)) = listener.accept().await else { continue };
        let shared = shared.clone();
        tokio::spawn(async move {
            let _ = serve(sock, shared).await;
        });
    }
}

async fn serve(mut sock: TcpStream, shared: SharedState) -> std::io::Result<()> {
    let mut buf = vec![0u8; 8192];
    let mut n = 0;
    while n < buf.len() {
        let r = sock.read(&mut buf[n..]).await?;
        if r == 0 {
            break;
        }
        n += r;
        if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let req = String::from_utf8_lossy(&buf[..n]);
    let path = req.split_whitespace().nth(1).unwrap_or("/");
    if path.starts_with("/PhoneLink.apk") {
        match apk_path() {
            Some(p) => {
                let data = tokio::fs::read(&p).await?;
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.android.package-archive\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"PhoneLink.apk\"\r\nConnection: close\r\n\r\n",
                    data.len()
                );
                sock.write_all(head.as_bytes()).await?;
                sock.write_all(&data).await?;
                state::lock(&shared).log("Application Android téléchargée par un téléphone");
            }
            None => {
                let body = "APK introuvable sur le PC";
                let head = format!("HTTP/1.1 404 Not Found\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                sock.write_all(head.as_bytes()).await?;
                sock.write_all(body.as_bytes()).await?;
            }
        }
    } else {
        let body = PAGE;
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        sock.write_all(head.as_bytes()).await?;
        sock.write_all(body.as_bytes()).await?;
    }
    sock.shutdown().await
}

const PAGE: &str = r#"<!doctype html><html lang="fr"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>PhoneLink</title><style>
body{margin:0;font-family:system-ui,sans-serif;background:#0e1015;color:#e8ebf2;display:flex;min-height:100vh;align-items:center;justify-content:center}
.c{max-width:420px;padding:28px;text-align:center}.logo{width:72px;height:72px;border-radius:20px;background:#5c8cff;margin:0 auto 18px}
h1{margin:0 0 8px}p{color:#8a93a6;line-height:1.5}a.b{display:block;margin:24px 0 16px;padding:16px;border-radius:14px;background:#5c8cff;color:#fff;text-decoration:none;font-weight:600;font-size:18px}
ol{text-align:left;color:#8a93a6;line-height:1.7;padding-left:20px}</style></head><body><div class="c"><div class="logo"></div>
<h1>PhoneLink</h1><p>Reliez ce téléphone à votre PC.</p><a class="b" href="/PhoneLink.apk">Télécharger l'application</a>
<ol><li>Ouvrez le fichier téléchargé.</li><li>Si Android le demande, autorisez l'installation depuis ce navigateur.</li><li>Ouvrez PhoneLink et suivez les étapes.</li></ol></div></body></html>"#;
