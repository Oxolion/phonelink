//! Couche reseau : decouverte UDP, connexions TCP+TLS, appairage et traitement des paquets.
//!
//! Deroulement KDE Connect :
//! 1. Chaque appareil diffuse son paquet "identity" en UDP sur le port 1716.
//! 2. Celui qui recoit la diffusion ouvre une connexion TCP vers l'emetteur (tcpPort annonce)
//!    et envoie sa propre identite en clair.
//! 3. TLS : l'appareil qui a ouvert le TCP joue le role de *serveur* TLS, l'autre le role de client.
//! 4. Protocole >= 8 : les deux identites sont re-echangees dans le tunnel chiffre.

use crate::config::{Config, Identity, TrustedDevice};
use crate::protocol::{self, b, i, s, Packet};
use crate::state::{self, Call, Device, Notif, PairState, SharedState, Sms};
use chrono::{Local, TimeZone};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::mpsc;
use tokio::time::timeout;

pub enum Command {
    Pair(String),
    AcceptPair(String),
    RejectPair(String),
    Unpair(String),
    Send(String, Packet),
    ConnectIp(String),
    Discover,
    /// Demande l'ecran du telephone (application compagnon).
    ScreenStart(String),
    ScreenStop(String),
    /// Lance le serveur local d'installation de l'application Android.
    ServeApk,
}

struct Core {
    cfg: Arc<Mutex<Config>>,
    state: SharedState,
    links: Mutex<HashMap<String, (u64, mpsc::UnboundedSender<Packet>)>>,
    connecting: Mutex<HashSet<String>>,
    next_link: AtomicU64,
    client_cfg: Arc<rustls::ClientConfig>,
    server_cfg: Arc<rustls::ServerConfig>,
    tcp_port: u16,
    /// appareil -> version de l'application deja proposee en mise a jour
    offered: Mutex<HashMap<String, u64>>,
}

fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn e2s(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

pub async fn run(
    cfg: Arc<Mutex<Config>>,
    identity: Identity,
    shared: SharedState,
    mut rx: mpsc::UnboundedReceiver<Command>,
) {
    let (client_cfg, server_cfg) = match crate::tls::configs(&identity) {
        Ok(v) => v,
        Err(e) => {
            state::lock(&shared).log(format!("Erreur TLS : {e}"));
            return;
        }
    };

    let mut listener = None;
    for p in protocol::TCP_PORT_MIN..=protocol::TCP_PORT_MAX {
        if let Ok(l) = TcpListener::bind((Ipv4Addr::UNSPECIFIED, p)).await {
            listener = Some((l, p));
            break;
        }
    }
    let Some((listener, tcp_port)) = listener else {
        state::lock(&shared).log("Aucun port TCP libre entre 1716 et 1764");
        return;
    };

    let core = Arc::new(Core {
        cfg,
        state: shared.clone(),
        links: Mutex::new(HashMap::new()),
        connecting: Mutex::new(HashSet::new()),
        next_link: AtomicU64::new(1),
        client_cfg,
        server_cfg,
        tcp_port,
        offered: Mutex::new(HashMap::new()),
    });
    core.log(format!("En ecoute sur TCP {tcp_port}"));

    let udp = match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, protocol::UDP_PORT)).await {
        Ok(u) => u,
        Err(e) => {
            core.log(format!(
                "Port UDP {} occupe ({e}) : la detection automatique est limitee (KDE Connect deja lance ?)",
                protocol::UDP_PORT
            ));
            UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.expect("socket UDP")
        }
    };
    let _ = udp.set_broadcast(true);
    let udp = Arc::new(udp);

    tokio::spawn(accept_loop(core.clone(), listener));
    tokio::spawn(udp_loop(core.clone(), udp.clone()));
    tokio::spawn(clipboard_loop(core.clone()));
    tokio::spawn(update_loop(core.clone()));
    {
        let core = core.clone();
        let udp = udp.clone();
        tokio::spawn(async move {
            let mut iv = tokio::time::interval(Duration::from_secs(20));
            loop {
                iv.tick().await;
                core.announce(&udp, false).await;
            }
        });
    }

    while let Some(cmd) = rx.recv().await {
        core.clone().command(cmd, &udp).await;
    }
}

async fn accept_loop(core: Arc<Core>, listener: TcpListener) {
    loop {
        let Ok((tcp, addr)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let core = core.clone();
        tokio::spawn(async move {
            if let Err(e) = core.clone().incoming(tcp, addr).await {
                core.log(format!("Connexion entrante {addr} : {e}"));
            }
        });
    }
}

async fn udp_loop(core: Arc<Core>, udp: Arc<UdpSocket>) {
    let mut buf = vec![0u8; 65536];
    loop {
        let Ok((n, from)) = udp.recv_from(&mut buf).await else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let Ok(p) = serde_json::from_slice::<Packet>(&buf[..n]) else { continue };
        if p.kind != "kdeconnect.identity" {
            continue;
        }
        let id = s(&p.body, "deviceId");
        if id.is_empty() || id == core.my_id() || core.is_linked(&id) {
            continue;
        }
        if !lk(&core.connecting).insert(id.clone()) {
            continue;
        }
        let port = match i(&p.body, "tcpPort") {
            0 => protocol::TCP_PORT_MIN,
            x => x as u16,
        };
        let core = core.clone();
        tokio::spawn(async move {
            let addr = SocketAddr::new(from.ip(), port);
            if let Err(e) = core.clone().outgoing(addr, p).await {
                core.log(format!("Connexion vers {addr} : {e}"));
            }
            lk(&core.connecting).remove(&id);
        });
    }
}

/// Synchronisation PC -> telephone du presse-papiers (si activee).
async fn clipboard_loop(core: Arc<Core>) {
    let mut first = true;
    loop {
        tokio::time::sleep(Duration::from_millis(1000)).await;
        if !lk(&core.cfg).sync_clipboard {
            first = true;
            continue;
        }
        let text = tokio::task::spawn_blocking(|| {
            arboard::Clipboard::new().ok().and_then(|mut c| c.get_text().ok())
        })
        .await
        .ok()
        .flatten();
        let Some(text) = text else { continue };
        let changed = {
            let mut st = state::lock(&core.state);
            if st.last_clipboard != text {
                st.last_clipboard = text.clone();
                true
            } else {
                false
            }
        };
        if changed && !first {
            core.send_all_paired(protocol::clipboard(&text));
        }
        first = false;
    }
}

/// Propose regulierement la derniere version de l'application aux telephones qui ont une version plus ancienne.
async fn update_loop(core: Arc<Core>) {
    loop {
        tokio::time::sleep(Duration::from_secs(10)).await;
        let Some((version, sha, size)) = tokio::task::spawn_blocking(crate::http::apk_info).await.ok().flatten() else { continue };
        let targets: Vec<(String, u64)> = state::lock(&core.state)
            .devices
            .values()
            .filter(|d| d.connected && d.companion && d.pair == PairState::Paired && d.app_version < version)
            .map(|d| (d.id.clone(), d.app_version))
            .collect();
        for (id, old) in targets {
            if lk(&core.offered).get(&id) == Some(&version) {
                continue;
            }
            // Serveur local de telechargement (demarre une seule fois).
            if state::lock(&core.state).apk_url.is_none() {
                tokio::spawn(crate::http::start(core.state.clone()));
                for _ in 0..30 {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    if state::lock(&core.state).apk_url.is_some() {
                        break;
                    }
                }
            }
            let Some(url) = state::lock(&core.state).apk_url.clone() else { continue };
            let url = format!("{url}PhoneLink.apk");
            if core.send(&id, protocol::update_available(version, &url, &sha, size)) {
                lk(&core.offered).insert(id.clone(), version);
                if let Some(d) = state::lock(&core.state).devices.get_mut(&id) {
                    d.update_status = crate::i18n::t("Mise à jour envoyée (version 1.{} vers 1.{})")
                        .replacen("{}", &old.to_string(), 1)
                        .replacen("{}", &version.to_string(), 1);
                }
                core.log(format!("Mise à jour de l'application envoyée à {} (version {old} vers {version})", core.device_name(&id)));
            }
        }
    }
}

async fn read_plain_line(tcp: &mut TcpStream) -> Result<String, String> {
    let mut v = Vec::with_capacity(512);
    loop {
        let byte = tcp.read_u8().await.map_err(e2s)?;
        if byte == b'\n' {
            break;
        }
        v.push(byte);
        if v.len() > 65536 {
            return Err("identite trop longue".into());
        }
    }
    String::from_utf8(v).map_err(e2s)
}

impl Core {
    fn log(&self, msg: impl Into<String>) {
        state::lock(&self.state).log(msg);
        state::repaint();
    }

    fn my_id(&self) -> String {
        lk(&self.cfg).device_id.clone()
    }

    fn identity_packet(&self) -> Packet {
        let c = lk(&self.cfg);
        protocol::identity(&c.device_id, &c.device_name, self.tcp_port)
    }

    fn is_linked(&self, id: &str) -> bool {
        lk(&self.links).contains_key(id)
    }

    fn pair_state(&self, id: &str) -> PairState {
        state::lock(&self.state)
            .devices
            .get(id)
            .map(|d| d.pair.clone())
            .unwrap_or(PairState::NotPaired)
    }

    fn device_name(&self, id: &str) -> String {
        state::lock(&self.state)
            .devices
            .get(id)
            .map(|d| d.name.clone())
            .unwrap_or_else(|| id.to_string())
    }

    fn send(&self, id: &str, p: Packet) -> bool {
        match lk(&self.links).get(id) {
            Some((_, tx)) => tx.send(p).is_ok(),
            None => false,
        }
    }

    fn send_all_paired(&self, p: Packet) {
        let ids: Vec<String> = state::lock(&self.state)
            .devices
            .values()
            .filter(|d| d.connected && d.pair == PairState::Paired)
            .map(|d| d.id.clone())
            .collect();
        for id in ids {
            self.send(&id, p.clone());
        }
    }

    /// Diffuse notre identite (broadcast + IP manuelles).
    async fn announce(&self, udp: &UdpSocket, force: bool) {
        let any_connected = !lk(&self.links).is_empty();
        let line = self.identity_packet().to_line();
        if force || !any_connected {
            let _ = udp
                .send_to(&line, (Ipv4Addr::BROADCAST, protocol::UDP_PORT))
                .await;
        }
        let ips = lk(&self.cfg).manual_ips.clone();
        for ip in ips {
            if let Ok(ip) = ip.trim().parse::<IpAddr>() {
                let _ = udp.send_to(&line, (ip, protocol::UDP_PORT)).await;
            }
        }
    }

    async fn command(self: Arc<Self>, cmd: Command, udp: &UdpSocket) {
        match cmd {
            Command::Pair(id) => {
                self.set_pair_state(&id, PairState::RequestedByUs);
                if !self.send(&id, protocol::pair(true)) {
                    self.log("Appareil non connecte");
                    self.set_pair_state(&id, PairState::NotPaired);
                    return;
                }
                self.log(format!("Demande d'appairage envoyee a {} : acceptez sur le telephone", self.device_name(&id)));
                let core = self.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    if core.pair_state(&id) == PairState::RequestedByUs {
                        core.set_pair_state(&id, PairState::NotPaired);
                        core.log("Delai d'appairage depasse");
                    }
                });
            }
            Command::AcceptPair(id) => {
                self.send(&id, protocol::pair(true));
                self.set_paired(&id);
            }
            Command::RejectPair(id) => {
                self.send(&id, protocol::pair(false));
                self.set_pair_state(&id, PairState::NotPaired);
            }
            Command::Unpair(id) => {
                self.send(&id, protocol::pair(false));
                self.unpair_local(&id);
            }
            Command::Send(id, p) => {
                if self.pair_state(&id) != PairState::Paired {
                    self.log("Appareil non appaire");
                } else if !self.send(&id, p) {
                    self.log("Appareil deconnecte");
                }
            }
            Command::ConnectIp(ip) => match ip.trim().parse::<IpAddr>() {
                Ok(addr) => {
                    let line = self.identity_packet().to_line();
                    match udp.send_to(&line, (addr, protocol::UDP_PORT)).await {
                        Ok(_) => self.log(format!("Identite envoyee a {addr}, en attente de connexion...")),
                        Err(e) => self.log(format!("Envoi vers {addr} impossible : {e}")),
                    }
                }
                Err(_) => self.log(format!("Adresse IP invalide : {ip}")),
            },
            Command::Discover => {
                self.announce(udp, true).await;
                self.log("Recherche des appareils...");
            }
            Command::ScreenStart(id) => self.screen_start(id).await,
            Command::ScreenStop(id) => {
                crate::screen::GEN.fetch_add(1, Ordering::SeqCst);
                self.send(&id, protocol::screen_stop());
                crate::screen::set_state(&self.state, crate::state::ScreenState::Idle);
            }
            Command::ServeApk => {
                tokio::spawn(crate::http::start(self.state.clone()));
            }
        }
        state::repaint();
    }

    async fn screen_start(self: &Arc<Self>, id: String) {
        use crate::state::ScreenState;
        let (fp, companion) = match state::lock(&self.state).devices.get(&id) {
            Some(d) if d.connected && d.pair == PairState::Paired => (d.cert_sha256.clone(), d.companion),
            _ => return,
        };
        if !companion {
            crate::screen::set_state(&self.state, ScreenState::Error(crate::i18n::t("Installez l'application PhoneLink sur le téléphone.")));
            return;
        }
        let gen = crate::screen::GEN.fetch_add(1, Ordering::SeqCst) + 1;
        let listener = match TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await {
            Ok(l) => l,
            Err(e) => {
                crate::screen::set_state(&self.state, ScreenState::Error(e.to_string()));
                return;
            }
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let o = lk(&self.cfg).mirror.clone();
        crate::screen::set_state(&self.state, ScreenState::Waiting);
        self.send(&id, protocol::screen_start(port, o.max_size, o.bitrate_mbps, o.max_fps, o.audio));
        let acceptor = tokio_rustls::TlsAcceptor::from(self.server_cfg.clone());
        let shared = self.state.clone();
        tokio::spawn(async move {
            let res = crate::screen::receive(shared.clone(), listener, acceptor, fp, gen).await;
            if crate::screen::GEN.load(Ordering::SeqCst) == gen {
                match res {
                    Ok(()) => crate::screen::set_state(&shared, ScreenState::Idle),
                    Err(e) => {
                        state::lock(&shared).log(format!("Écran : {e}"));
                        crate::screen::set_state(&shared, ScreenState::Error(e));
                    }
                }
            }
        });
    }

    fn set_pair_state(&self, id: &str, ps: PairState) {
        if let Some(d) = state::lock(&self.state).devices.get_mut(id) {
            d.pair = ps;
        }
        state::repaint();
    }

    fn set_paired(&self, id: &str) {
        let (name, fp) = {
            let mut st = state::lock(&self.state);
            let Some(d) = st.devices.get_mut(id) else { return };
            d.pair = PairState::Paired;
            (d.name.clone(), d.cert_sha256.clone())
        };
        {
            let mut c = lk(&self.cfg);
            c.trusted.insert(id.to_string(), TrustedDevice { name: name.clone(), cert_sha256: fp });
            c.save();
        }
        self.log(format!("Appaire avec {name}"));
        self.on_paired_link(id);
    }

    fn unpair_local(&self, id: &str) {
        {
            let mut c = lk(&self.cfg);
            c.trusted.remove(id);
            c.save();
        }
        {
            let mut st = state::lock(&self.state);
            if let Some(d) = st.devices.get_mut(id) {
                d.pair = PairState::NotPaired;
            }
            st.notifications.retain(|n| n.device_id != id);
            st.threads.remove(id);
        }
        self.log(format!("Appairage supprime : {}", self.device_name(id)));
    }

    /// Requetes initiales une fois appaire et connecte.
    fn on_paired_link(&self, id: &str) {
        self.send(id, protocol::notifications_request_all());
        self.send(id, protocol::sms_request_conversations());
    }

    /// Nous avons ouvert le TCP : nous sommes serveur TLS.
    async fn outgoing(self: Arc<Self>, addr: SocketAddr, peer: Packet) -> Result<(), String> {
        let mut tcp = timeout(Duration::from_secs(5), TcpStream::connect(addr))
            .await
            .map_err(|_| "delai depasse".to_string())?
            .map_err(e2s)?;
        let _ = tcp.set_nodelay(true);
        tcp.write_all(&self.identity_packet().to_line()).await.map_err(e2s)?;
        let acceptor = tokio_rustls::TlsAcceptor::from(self.server_cfg.clone());
        let tls = timeout(Duration::from_secs(10), acceptor.accept(tcp))
            .await
            .map_err(|_| "TLS : delai depasse".to_string())?
            .map_err(|e| format!("TLS : {e}"))?;
        let cert = tls
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|c| c.first())
            .map(|c| c.to_vec())
            .ok_or("le telephone n'a pas presente de certificat")?;
        self.link(tokio_rustls::TlsStream::Server(tls), peer, cert, addr.ip()).await
    }

    /// Le telephone a ouvert le TCP : nous sommes client TLS.
    async fn incoming(self: Arc<Self>, mut tcp: TcpStream, addr: SocketAddr) -> Result<(), String> {
        let _ = tcp.set_nodelay(true);
        let line = timeout(Duration::from_secs(10), read_plain_line(&mut tcp))
            .await
            .map_err(|_| "identite : delai depasse".to_string())??;
        let peer: Packet = serde_json::from_str(&line).map_err(e2s)?;
        if peer.kind != "kdeconnect.identity" {
            return Err("premier paquet inattendu".into());
        }
        if s(&peer.body, "deviceId") == self.my_id() {
            return Ok(());
        }
        let connector = tokio_rustls::TlsConnector::from(self.client_cfg.clone());
        let name = rustls::pki_types::ServerName::try_from("kdeconnect").map_err(e2s)?;
        let tls = timeout(Duration::from_secs(10), connector.connect(name, tcp))
            .await
            .map_err(|_| "TLS : delai depasse".to_string())?
            .map_err(|e| format!("TLS : {e}"))?;
        let cert = tls
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|c| c.first())
            .map(|c| c.to_vec())
            .ok_or("le telephone n'a pas presente de certificat")?;
        self.link(tokio_rustls::TlsStream::Client(tls), peer, cert, addr.ip()).await
    }

    async fn link(
        self: Arc<Self>,
        stream: tokio_rustls::TlsStream<TcpStream>,
        mut peer: Packet,
        cert: Vec<u8>,
        ip: IpAddr,
    ) -> Result<(), String> {
        let (rd, mut wr) = tokio::io::split(stream);
        let mut rd = BufReader::new(rd);

        if i(&peer.body, "protocolVersion") >= 8 {
            wr.write_all(&self.identity_packet().to_line()).await.map_err(e2s)?;
            let mut line = String::new();
            timeout(Duration::from_secs(10), rd.read_line(&mut line))
                .await
                .map_err(|_| "identite chiffree : delai depasse".to_string())?
                .map_err(e2s)?;
            if let Ok(p) = serde_json::from_str::<Packet>(&line) {
                if p.kind == "kdeconnect.identity" {
                    peer = p;
                }
            }
        }

        let id = s(&peer.body, "deviceId");
        if id.is_empty() || id == self.my_id() {
            return Err("identifiant d'appareil invalide".into());
        }
        let name = match s(&peer.body, "deviceName") {
            n if n.is_empty() => id.clone(),
            n => n,
        };
        let fp = sha256_hex(&cert);
        let trusted = lk(&self.cfg).trusted.get(&id).map(|t| t.cert_sha256 == fp);
        if trusted == Some(false) {
            self.log(format!("ATTENTION : le certificat de {name} a change. Appairez-le a nouveau."));
        }
        let paired = trusted == Some(true);

        let (tx, mut rx) = mpsc::unbounded_channel::<Packet>();
        let link_id = self.next_link.fetch_add(1, Ordering::Relaxed);
        lk(&self.links).insert(id.clone(), (link_id, tx));
        {
            let mut st = state::lock(&self.state);
            st.devices.insert(
                id.clone(),
                Device {
                    id: id.clone(),
                    name: name.clone(),
                    addr: ip.to_string(),
                    connected: true,
                    pair: if paired { PairState::Paired } else { PairState::NotPaired },
                    battery: None,
                    cert_sha256: fp,
                    companion: i(&peer.body, "phonelink") >= 1,
                    app_version: i(&peer.body, "appVersion").max(0) as u64,
                    update_status: String::new(),
                },
            );
            st.log(format!(
                "Connecte a {name} ({ip}){}",
                if paired { "" } else { " - non appaire" }
            ));
        }
        state::repaint();
        if paired {
            if let Some(t) = lk(&self.cfg).trusted.get_mut(&id) {
                t.name = name.clone();
            }
            self.on_paired_link(&id);
        }

        let writer = async {
            while let Some(p) = rx.recv().await {
                if wr.write_all(&p.to_line()).await.is_err() {
                    break;
                }
            }
        };
        let reader = async {
            let mut line = String::new();
            loop {
                line.clear();
                match rd.read_line(&mut line).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if line.trim().is_empty() {
                            continue;
                        }
                        match serde_json::from_str::<Packet>(&line) {
                            Ok(p) => self.packet(&id, p),
                            Err(e) => self.log(format!("Paquet illisible : {e}")),
                        }
                    }
                }
            }
        };
        tokio::select! {
            _ = writer => {},
            _ = reader => {},
        }

        let mut links = lk(&self.links);
        if links.get(&id).map(|(l, _)| *l) == Some(link_id) {
            links.remove(&id);
            drop(links);
            let mut st = state::lock(&self.state);
            if let Some(d) = st.devices.get_mut(&id) {
                d.connected = false;
                d.battery = None;
                if d.pair != PairState::Paired {
                    d.pair = PairState::NotPaired;
                }
            }
            if st.active_call.as_ref().map(|c| c.device_id == id).unwrap_or(false) {
                st.active_call = None;
            }
            st.log(format!("Deconnecte de {name}"));
            lk(&self.offered).remove(&id);
            drop(st);
            state::repaint();
        }
        Ok(())
    }

    fn packet(&self, id: &str, p: Packet) {
        match p.kind.as_str() {
            "kdeconnect.identity" => return,
            "kdeconnect.pair" => {
                self.on_pair(id, b(&p.body, "pair").unwrap_or(false));
                return;
            }
            _ => {}
        }
        if self.pair_state(id) != PairState::Paired {
            // Paquet d'un appareil non appaire : on l'ignore (et on le signale).
            if p.kind != "kdeconnect.battery" {
                self.send(id, protocol::pair(false));
            }
            return;
        }
        let body = &p.body;
        match p.kind.as_str() {
            "kdeconnect.notification" => self.on_notification(id, body),
            "kdeconnect.telephony" => self.on_telephony(id, body),
            "kdeconnect.sms.messages" => self.on_sms(id, body),
            "kdeconnect.battery" => {
                let charge = i(body, "currentCharge");
                let charging = b(body, "isCharging").unwrap_or(false);
                if let Some(d) = state::lock(&self.state).devices.get_mut(id) {
                    d.battery = Some((charge, charging));
                }
                if i(body, "thresholdEvent") == 1 && {
                    let c = lk(&self.cfg);
                    c.desktop_notifications && c.notify_calls
                } {
                    state::toast(self.device_name(id), format!("Batterie faible : {charge} %"));
                }
            }
            "kdeconnect.ping" => {
                let name = self.device_name(id);
                self.log(format!("Ping recu de {name}"));
                if lk(&self.cfg).desktop_notifications {
                    let msg = match s(body, "message") {
                        m if m.is_empty() => "Ping !".to_string(),
                        m => m,
                    };
                    state::toast(name, msg);
                }
            }
            "kdeconnect.clipboard" | "kdeconnect.clipboard.connect" => {
                if !lk(&self.cfg).sync_clipboard {
                    return;
                }
                let content = s(body, "content");
                if content.is_empty() {
                    return;
                }
                {
                    let mut st = state::lock(&self.state);
                    if st.last_clipboard == content {
                        return;
                    }
                    st.last_clipboard = content.clone();
                }
                std::thread::spawn(move || {
                    if let Ok(mut c) = arboard::Clipboard::new() {
                        let _ = c.set_text(content);
                    }
                });
            }
            "phonelink.log" => {
                self.log(format!("{} : {}", self.device_name(id), s(body, "message")));
            }
            "phonelink.update.status" => {
                let st = s(body, "state");
                let msg = s(body, "message");
                let text = match st.as_str() {
                    "downloading" => crate::i18n::t("Téléchargement de la mise à jour..."),
                    "installing" => crate::i18n::t("Installation de la mise à jour..."),
                    "need_confirm" => crate::i18n::t("Confirmez la mise à jour sur le téléphone"),
                    "need_permission" => crate::i18n::t("Autorisez les mises à jour dans l'application du téléphone"),
                    "error" => crate::i18n::t1("Échec de la mise à jour : {}", crate::i18n::t(&msg)),
                    _ => msg,
                };
                if let Some(d) = state::lock(&self.state).devices.get_mut(id) {
                    d.update_status = text.clone();
                }
                self.log(format!("{} : {text}", self.device_name(id)));
            }
            "phonelink.contacts" => {
                use base64::Engine;
                let list: Vec<crate::state::Contact> = body["contacts"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|c| crate::state::Contact {
                                id: s(c, "id"),
                                name: s(c, "name"),
                                numbers: c["numbers"]
                                    .as_array()
                                    .map(|n| n.iter().map(|x| (s(x, "number"), s(x, "type"))).collect())
                                    .unwrap_or_default(),
                                starred: b(c, "starred").unwrap_or(false),
                                photo: c["photo"]
                                    .as_str()
                                    .and_then(|p| base64::engine::general_purpose::STANDARD.decode(p).ok())
                                    .map(Arc::new),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                // Envoi par lots : offset 0 = nouvelle liste, la suite est ajoutee.
                let offset = i(body, "offset");
                let total = i(body, "total").max(list.len() as i64);
                let count = {
                    let mut st = state::lock(&self.state);
                    let entry = st.contacts.entry(id.to_string()).or_default();
                    if offset == 0 {
                        entry.clear();
                    }
                    entry.extend(list);
                    entry.len() as i64
                };
                if count >= total {
                    self.log(format!("{count} contacts synchronisés"));
                }
            }
            "phonelink.screen.status" => {
                use crate::state::ScreenState;
                let msg = s(body, "message");
                let st = match s(body, "state").as_str() {
                    "consent" => Some(ScreenState::Waiting),
                    "streaming" => None, // confirme par le flux video lui-meme
                    "denied" => Some(ScreenState::Error(crate::i18n::t("Refusé sur le téléphone."))),
                    "error" => Some(ScreenState::Error(if msg.is_empty() { crate::i18n::t("Erreur sur le téléphone") } else { crate::i18n::t(&msg) })),
                    "stopped" => Some(ScreenState::Idle),
                    _ => None,
                };
                if let Some(st) = st {
                    if !matches!(st, ScreenState::Waiting) {
                        crate::screen::GEN.fetch_add(1, Ordering::SeqCst);
                    }
                    crate::screen::set_state(&self.state, st);
                }
            }
            other => self.log(format!("Paquet non gere : {other}")),
        }
        state::repaint();
    }

    fn on_pair(&self, id: &str, pair: bool) {
        let name = self.device_name(id);
        if pair {
            match self.pair_state(id) {
                PairState::RequestedByUs => self.set_paired(id),
                PairState::Paired => {
                    self.send(id, protocol::pair(true));
                }
                _ => {
                    self.set_pair_state(id, PairState::RequestedByPeer);
                    self.log(format!("{name} demande a s'appairer"));
                    state::toast("PhoneLink".into(), format!("{name} demande a s'appairer avec ce PC"));
                }
            }
        } else {
            match self.pair_state(id) {
                PairState::Paired => self.unpair_local(id),
                PairState::RequestedByUs => {
                    self.set_pair_state(id, PairState::NotPaired);
                    self.log(format!("{name} a refuse l'appairage"));
                }
                _ => self.set_pair_state(id, PairState::NotPaired),
            }
        }
    }

    fn on_notification(&self, id: &str, body: &serde_json::Value) {
        let nid = s(body, "id");
        if b(body, "isCancel") == Some(true) {
            state::lock(&self.state)
                .notifications
                .retain(|n| !(n.device_id == id && n.id == nid));
            return;
        }
        let time = match i(body, "time") {
            0 => Local::now(),
            ms => Local.timestamp_millis_opt(ms).single().unwrap_or_else(Local::now),
        };
        let mut text = s(body, "text");
        if text.is_empty() {
            text = s(body, "ticker");
        }
        let n = Notif {
            device_id: id.to_string(),
            id: nid.clone(),
            app: s(body, "appName"),
            title: s(body, "title"),
            text,
            time,
            reply_id: Some(s(body, "requestReplyId")).filter(|r| !r.is_empty()),
            actions: body["actions"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default(),
            clearable: b(body, "isClearable").unwrap_or(true),
        };
        let silent = b(body, "silent").unwrap_or(false);
        let (desktop, play_sound, volume, sound_path) = {
            let c = lk(&self.cfg);
            (
                c.desktop_notifications,
                c.notify_sound,
                c.notify_volume,
                if c.notify_sound_path.is_empty() { None } else { Some(std::path::PathBuf::from(&c.notify_sound_path)) },
            )
        };
        let toast = (!silent && desktop).then(|| (format!("{} - {}", n.app, n.title), n.text.clone()));
        {
            let mut st = state::lock(&self.state);
            st.notifications.retain(|x| !(x.device_id == id && x.id == nid));
            st.notifications.insert(0, n);
            st.notifications.truncate(300);
        }
        if let Some((t, m)) = toast {
            state::toast(t, m);
        }
        if !silent && play_sound {
            crate::audio::play_notification(volume, sound_path);
        }
    }

    fn on_telephony(&self, id: &str, body: &serde_json::Value) {
        let event = s(body, "event");
        let call = Call {
            device_id: id.to_string(),
            event: event.clone(),
            number: s(body, "phoneNumber"),
            contact: s(body, "contactName"),
            time: Local::now(),
        };
        let (notify, auto_mute, pc_ring) = {
            let c = lk(&self.cfg);
            (c.desktop_notifications && c.notify_calls, c.auto_mute_ringer, c.pc_ring)
        };
        let mut st = state::lock(&self.state);
        if b(body, "isCancel") == Some(true) {
            st.active_call = None;
            st.ringer = None;
            return;
        }
        match event.as_str() {
            "ringing" => {
                if notify {
                    state::toast("Appel entrant".into(), call.who());
                }
                if pc_ring && st.ringer.is_none() {
                    st.ringer = crate::audio::Ringer::start();
                }
                st.active_call = Some(call.clone());
                st.call_log.insert(0, call);
            }
            "talking" => {
                st.ringer = None;
                st.active_call = Some(call);
            }
            "missedCall" => {
                st.ringer = None;
                if notify {
                    state::toast("Appel manque".into(), call.who());
                }
                st.active_call = None;
                st.call_log.insert(0, call);
            }
            _ => {}
        }
        st.call_log.truncate(200);
        drop(st);
        if event == "ringing" && auto_mute {
            self.send(id, protocol::mute_ringer());
        }
    }

    fn on_sms(&self, id: &str, body: &serde_json::Value) {
        let Some(arr) = body["messages"].as_array() else { return };
        let mut st = state::lock(&self.state);
        let threads = st.threads.entry(id.to_string()).or_default();
        for m in arr {
            let mut address = m["addresses"][0]["address"].as_str().unwrap_or("").to_string();
            if address.is_empty() {
                address = s(m, "address");
            }
            let kind = i(m, "type");
            let sms = Sms {
                id: i(m, "_id"),
                thread: i(m, "thread_id"),
                address,
                body: s(m, "body"),
                date: i(m, "date"),
                outgoing: matches!(kind, 2 | 4 | 5 | 6),
                pending: false,
            };
            let list = threads.entry(sms.thread).or_default();
            if sms.outgoing {
                list.retain(|x| !(x.pending && x.body == sms.body));
            }
            if let Some(existing) = list.iter_mut().find(|x| x.id == sms.id && !x.pending) {
                *existing = sms;
            } else {
                list.push(sms);
            }
            list.sort_by_key(|x| x.date);
        }
    }
}
