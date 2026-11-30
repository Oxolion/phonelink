//! ADB et scrcpy : appels telephoniques et miroir d'ecran.
//! Necessite le "debogage USB" active sur le telephone (USB ou ADB Wi-Fi).

use crate::config::MirrorOptions;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn exe_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Cherche un outil : chemin configure, puis a cote de l'executable (dossiers scrcpy*, tools), puis PATH.
pub fn find_tool(name: &str, configured: &str) -> Option<PathBuf> {
    let configured = configured.trim().trim_matches('"');
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        if p.is_file() {
            return Some(p);
        }
        if p.join(exe_name(name)).is_file() {
            return Some(p.join(exe_name(name)));
        }
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        dirs.push(d.clone());
        dirs.push(d.join("tools"));
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_lowercase();
                if n.starts_with("scrcpy") && e.path().is_dir() {
                    dirs.push(e.path());
                }
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.into_iter().map(|d| d.join(exe_name(name))).find(|p| p.is_file())
}

/// adb configure, sinon celui livre avec scrcpy, sinon PATH.
pub fn resolve_adb(adb_cfg: &str, scrcpy_cfg: &str) -> Option<PathBuf> {
    find_tool("adb", adb_cfg).or_else(|| {
        find_tool("scrcpy", scrcpy_cfg)
            .and_then(|s| s.parent().map(|d| d.join(exe_name("adb"))))
            .filter(|p| p.is_file())
    })
}

fn command(path: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(path);
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

pub fn run(adb: &Path, serial: &str, args: &[&str]) -> Result<String, String> {
    let mut c = command(adb);
    if !serial.is_empty() {
        c.args(["-s", serial]);
    }
    c.args(args);
    let out = c.output().map_err(|e| format!("lancement d'adb impossible : {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if !out.status.success() {
        return Err(format!("{stdout} {stderr}").trim().to_string());
    }
    // `am start` renvoie 0 meme en cas d'erreur : on detecte le texte.
    if stdout.contains("Error") || stderr.contains("Error") {
        return Err(format!("{stdout} {stderr}").trim().to_string());
    }
    Ok(stdout)
}

#[derive(Clone, Debug)]
pub struct AdbDevice {
    pub serial: String,
    pub model: String,
    /// "device" = pret ; "unauthorized" = empreinte a accepter sur le telephone ; "offline"...
    pub status: String,
    pub wireless: bool,
}

impl AdbDevice {
    pub fn ready(&self) -> bool {
        self.status == "device"
    }
}

/// Appareils connus d'adb.
pub fn devices(adb: &Path) -> Result<Vec<AdbDevice>, String> {
    let out = run(adb, "", &["devices", "-l"])?;
    Ok(out
        .lines()
        .skip_while(|l| !l.starts_with("List of devices"))
        .skip(1)
        .filter_map(|l| {
            let mut parts = l.split_whitespace();
            let serial = parts.next()?.to_string();
            let status = parts.next()?.to_string();
            let model = parts
                .find_map(|p| p.strip_prefix("model:"))
                .map(|m| m.replace('_', " "))
                .unwrap_or_default();
            let wireless = serial.contains(':') || serial.contains("_adb-tls-connect");
            Some(AdbDevice { serial, model, status, wireless })
        })
        .collect())
}

#[derive(Clone, Debug)]
pub struct MdnsService {
    pub name: String,
    pub pairing: bool,
    pub addr: String,
}

/// Services ADB annonces sur le reseau (debogage sans fil d'Android 11+).
pub fn mdns_services(adb: &Path) -> Result<Vec<MdnsService>, String> {
    let out = run(adb, "", &["mdns", "services"])?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let parts: Vec<&str> = l.split_whitespace().collect();
            if parts.len() < 3 {
                return None;
            }
            let pairing = if parts[1].contains("_adb-tls-pairing") {
                true
            } else if parts[1].contains("_adb-tls-connect") {
                false
            } else {
                return None;
            };
            Some(MdnsService { name: parts[0].to_string(), pairing, addr: parts[2].to_string() })
        })
        .collect())
}

/// Associe le PC au telephone (debogage sans fil) avec un code.
pub fn pair(adb: &Path, addr: &str, code: &str) -> Result<String, String> {
    let out = run(adb, "", &["pair", addr.trim(), code.trim()])?;
    if out.contains("Successfully") {
        Ok(out)
    } else {
        Err(out)
    }
}

/// Texte du QR code a scanner dans "Debogage sans fil > Associer avec un code QR".
pub fn qr_payload(name: &str, password: &str) -> String {
    format!("WIFI:T:ADB;S:{name};P:{password};;")
}

fn encode_number(number: &str) -> String {
    number
        .chars()
        .filter_map(|c| match c {
            '0'..='9' | '+' | '*' | ',' | ';' => Some(c.to_string()),
            '#' => Some("%23".to_string()),
            _ => None,
        })
        .collect()
}

pub fn call(adb: &Path, serial: &str, number: &str) -> Result<String, String> {
    let n = encode_number(number);
    if n.is_empty() {
        return Err("numero vide".into());
    }
    run(
        adb,
        serial,
        &["shell", "am", "start", "-a", "android.intent.action.CALL", "-d", &format!("tel:{n}")],
    )
}

pub fn keyevent(adb: &Path, serial: &str, key: &str) -> Result<String, String> {
    run(adb, serial, &["shell", "input", "keyevent", key])
}

pub fn hang_up(adb: &Path, serial: &str) -> Result<String, String> {
    keyevent(adb, serial, "KEYCODE_ENDCALL")
}

pub fn answer(adb: &Path, serial: &str) -> Result<String, String> {
    keyevent(adb, serial, "KEYCODE_CALL")
}

pub fn connect(adb: &Path, addr: &str) -> Result<String, String> {
    let addr = addr.trim();
    let target = if addr.contains(':') { addr.to_string() } else { format!("{addr}:5555") };
    let out = run(adb, "", &["connect", &target])?;
    if out.contains("connected") && !out.contains("cannot") && !out.contains("failed") {
        Ok(out)
    } else {
        Err(out)
    }
}

/// Lance scrcpy (fenetre separee) avec les options choisies.
pub fn launch_scrcpy(
    scrcpy: &Path,
    adb: Option<&Path>,
    serial: &str,
    o: &MirrorOptions,
) -> Result<(), String> {
    let mut c = command(scrcpy);
    c.arg("--window-title=PhoneLink - Ecran du telephone");
    if !serial.is_empty() {
        c.arg(format!("--serial={serial}"));
    }
    if o.max_size > 0 {
        c.arg(format!("--max-size={}", o.max_size));
    }
    c.arg(format!("--video-bit-rate={}M", o.bitrate_mbps.max(1)));
    if o.max_fps > 0 {
        c.arg(format!("--max-fps={}", o.max_fps));
    }
    if o.turn_screen_off {
        c.arg("--turn-screen-off");
    }
    if o.stay_awake {
        c.arg("--stay-awake");
    }
    if !o.audio {
        c.arg("--no-audio");
    }
    if o.always_on_top {
        c.arg("--always-on-top");
    }
    if o.show_touches {
        c.arg("--show-touches");
    }
    if o.fullscreen {
        c.arg("--fullscreen");
    }
    if let Some(adb) = adb {
        c.env("ADB", adb);
    }
    if let Some(dir) = scrcpy.parent() {
        c.current_dir(dir);
    }
    c.spawn().map(|_| ()).map_err(|e| format!("lancement de scrcpy impossible : {e}"))
}
