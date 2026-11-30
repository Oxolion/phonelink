// PhoneLink : couplage telephone Android <-> PC Windows.
// - Reseau : protocole de type KDE Connect (TLS sur le LAN) avec l'application Android PhoneLink (dossier android/) :
//   notifications, SMS, appels, batterie, presse-papiers, ecran du telephone (H.264) et controle a la souris.
// - ADB + scrcpy : methode alternative pour les telephones sans l'application.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod adb;
mod adbman;
mod audio;
mod config;
mod http;
mod i18n;
mod icon;
mod net;
mod protocol;
mod screen;
mod state;
mod theme;
mod tls;
mod ui;

use eframe::egui;
use std::sync::{Arc, Mutex};

/// Associe le processus a l'AppUserModelID "PhoneLink" : Windows affiche alors les
/// notifications au nom de "PhoneLink" (et non PowerShell) et regroupe la fenetre sous ce nom.
#[cfg(windows)]
fn register_app_id() {
    use std::os::windows::process::CommandExt;
    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
    }
    let id: Vec<u16> = state::APP_ID.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
    // Enregistre le nom et l'icone affiches par les notifications pour cet AppUserModelID.
    let png = config::data_dir().join("PhoneLink.png");
    let _ = std::fs::write(&png, icon::png_bytes(64));
    let key = format!(r"HKCU\Software\Classes\AppUserModelId\{}", state::APP_ID);
    let reg = |args: &[&str]| {
        let _ = std::process::Command::new("reg")
            .args(args)
            .creation_flags(0x0800_0000)
            .output();
    };
    reg(&["add", &key, "/v", "DisplayName", "/t", "REG_SZ", "/d", "PhoneLink", "/f"]);
    reg(&["add", &key, "/v", "IconUri", "/t", "REG_SZ", "/d", &png.to_string_lossy(), "/f"]);
    reg(&["add", &key, "/v", "IconBackgroundColor", "/t", "REG_SZ", "/d", "FF5C8CFF", "/f"]);
}

/// Windows n'affiche les notifications d'une application de bureau que si elle possede un
/// raccourci dans le menu Demarrer portant son AppUserModelID. On le cree au premier lancement.
#[cfg(windows)]
fn ensure_start_menu_shortcut() {
    use std::os::windows::process::CommandExt;
    let Some(appdata) = std::env::var_os("APPDATA") else { return };
    let lnk = std::path::Path::new(&appdata)
        .join(r"Microsoft\Windows\Start Menu\Programs")
        .join("PhoneLink.lnk");
    // Ecrit l'icone PhoneLink utilisee par le raccourci (et donc par les notifications).
    let ico = config::data_dir().join("PhoneLink.ico");
    let _ = std::fs::write(&ico, icon::ico_bytes());
    // Recree le raccourci s'il manque, ou une fois pour lui ajouter l'icone (marqueur de version).
    let marker = config::data_dir().join("shortcut_v4");
    if lnk.exists() && marker.exists() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let ps = config::data_dir().join("make_shortcut.ps1");
    if std::fs::write(&ps, MAKE_SHORTCUT_PS1).is_err() {
        return;
    }
    let status = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &ps.to_string_lossy(),
            "-Lnk",
            &lnk.to_string_lossy(),
            "-Exe",
            &exe.to_string_lossy(),
            "-AppId",
            state::APP_ID,
            "-Icon",
            &ico.to_string_lossy(),
        ])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output();
    let _ = std::fs::remove_file(&ps);
    if status.map(|o| o.status.success()).unwrap_or(false) {
        let _ = std::fs::write(&marker, "");
    }
}

/// Script PowerShell : cree un raccourci et y inscrit l'AppUserModelID (methode eprouvee, type BurntToast).
#[cfg(windows)]
const MAKE_SHORTCUT_PS1: &str = r#"param([string]$Lnk,[string]$Exe,[string]$AppId,[string]$Icon)
$ErrorActionPreference='Stop'
$def = @'
using System;
using System.Runtime.InteropServices;
using System.Text;
namespace PL {
  [ComImport, Guid("00021401-0000-0000-C000-000000000046")] public class CShellLink {}
  [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("000214F9-0000-0000-C000-000000000046")]
  public interface IShellLinkW {
    void GetPath([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder f, int c, IntPtr fd, uint fl);
    void GetIDList(out IntPtr ppidl); void SetIDList(IntPtr pidl);
    void GetDescription([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder n, int c);
    void SetDescription([MarshalAs(UnmanagedType.LPWStr)] string n);
    void GetWorkingDirectory([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder d, int c);
    void SetWorkingDirectory([MarshalAs(UnmanagedType.LPWStr)] string d);
    void GetArguments([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder a, int c);
    void SetArguments([MarshalAs(UnmanagedType.LPWStr)] string a);
    void GetHotkey(out short h); void SetHotkey(short h);
    void GetShowCmd(out int c); void SetShowCmd(int c);
    void GetIconLocation([Out, MarshalAs(UnmanagedType.LPWStr)] StringBuilder i, int c, out int idx);
    void SetIconLocation([MarshalAs(UnmanagedType.LPWStr)] string i, int idx);
    void SetRelativePath([MarshalAs(UnmanagedType.LPWStr)] string r, uint res);
    void Resolve(IntPtr hwnd, uint fl);
    void SetPath([MarshalAs(UnmanagedType.LPWStr)] string f);
  }
  [StructLayout(LayoutKind.Sequential, Pack=4)] public struct PropertyKey { public Guid fmtid; public int pid; }
  [StructLayout(LayoutKind.Sequential)] public class PropVariant {
    ushort vt; ushort r1; ushort r2; ushort r3; IntPtr p; IntPtr p2;
    public PropVariant(string v) { vt = 31; p = Marshal.StringToCoTaskMemUni(v); }
  }
  [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99")]
  public interface IPropertyStore {
    void GetCount(out uint c); void GetAt(uint i, out PropertyKey k);
    void GetValue(ref PropertyKey k, [Out] PropVariant pv);
    void SetValue(ref PropertyKey k, [In] PropVariant pv);
    void Commit();
  }
  [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("0000010b-0000-0000-C000-000000000046")]
  public interface IPersistFile {
    void GetClassID(out Guid c); [PreserveSig] int IsDirty();
    void Load([MarshalAs(UnmanagedType.LPWStr)] string f, int m);
    void Save([MarshalAs(UnmanagedType.LPWStr)] string f, [MarshalAs(UnmanagedType.Bool)] bool remember);
    void SaveCompleted([MarshalAs(UnmanagedType.LPWStr)] string f);
    void GetCurFile([MarshalAs(UnmanagedType.LPWStr)] out string f);
  }
  public static class M {
    public static void Make(string lnk, string exe, string appId, string icon) {
      IShellLinkW link = (IShellLinkW)(new CShellLink());
      link.SetPath(exe);
      if (!string.IsNullOrEmpty(icon)) link.SetIconLocation(icon, 0);
      IPropertyStore store = (IPropertyStore)link;
      var key = new PropertyKey { fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 };
      store.SetValue(ref key, new PropVariant(appId));
      store.Commit();
      ((IPersistFile)link).Save(lnk, true);
    }
  }
}
'@
Add-Type -TypeDefinition $def -Language CSharp
[PL.M]::Make($Lnk, $Exe, $AppId, $Icon)
"#;

fn main() -> eframe::Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    #[cfg(windows)]
    {
        register_app_id();
        ensure_start_menu_shortcut();
    }

    let mut cfg = config::Config::load();
    // Langue : choix manuel, sinon langue de Windows.
    let lang = i18n::Lang::from_code(&cfg.language).unwrap_or_else(i18n::system_lang);
    i18n::set(lang);
    // Aligne la case "demarrer avec Windows" sur l'etat reel du registre.
    cfg.start_with_windows = config::startup::is_enabled();
    // Verifie des le lancement que la configuration peut etre ecrite (antivirus...).
    cfg.save();
    let identity = match config::Identity::load_or_create(&cfg.device_id) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("Impossible de creer le certificat : {e}");
            std::process::exit(1);
        }
    };
    let cfg = Arc::new(Mutex::new(cfg));
    let shared = state::new_shared();
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
    adbman::spawn(cfg.clone(), shared.clone());

    {
        let cfg = cfg.clone();
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("reseau".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .expect("runtime tokio");
                rt.block_on(net::run(cfg, identity, shared, cmd_rx));
            })
            .expect("thread reseau");
    }

    let start_hidden = lk(&cfg).start_hidden;
    let (ico_rgba, ico_w, ico_h) = icon::rgba(64);
    let app_icon = egui::IconData { rgba: ico_rgba, width: ico_w, height: ico_h };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PhoneLink")
            .with_app_id(state::APP_ID)
            .with_icon(app_icon)
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([820.0, 520.0])
            .with_visible(!start_hidden),
        ..Default::default()
    };

    eframe::run_native(
        "PhoneLink",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            state::set_repaint_ctx(cc.egui_ctx.clone());
            // Demarrage silencieux : la fenetre reste masquee, il faut relancer les passes de logique
            // pour que l'icone de la barre systeme reagisse aux clics.
            if start_hidden {
                cc.egui_ctx.request_repaint();
            }
            Ok(Box::new(ui::PhoneApp::new(cfg, shared, cmd_tx, start_hidden)))
        }),
    )
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
