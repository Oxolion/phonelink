# PhoneLink

Your own Android phone <-> Windows PC link. No dependency on Microsoft Phone Link, KDE Connect or any
online service: everything runs directly over your Wi-Fi, encrypted (TLS).

- **PC**: a Rust application (egui, tokio, rustls, OpenH264), in `src/`.
- **Phone**: an Android application written in plain Java, using only the base Android APIs, in `android/`.

**[Download the latest APK](https://github.com/Oxolion/phonelink/releases/latest/download/PhoneLink-compagnon.apk)** (phone companion app) &middot; [all releases](https://github.com/Oxolion/phonelink/releases)

![PhoneLink on the PC](docs/screenshot.png)

## Features

| Feature | On the phone |
|---|---|
| Phone notifications on the PC: reply, run actions, dismiss | notification access |
| SMS: conversations, send, live receive | SMS permission |
| Calls: incoming / missed, dial, answer, hang up, mute | Phone permission |
| Phone screen on the PC (H.264, up to 60 fps) | one-time "Start" per session (required by Android) |
| Control with mouse and keyboard | Accessibility > PhoneLink (once) |
| Battery, ring the phone, PC -> phone clipboard | none |
| Custom notification sound on the PC, with its own volume | none |
| Interface in 6 languages, auto-detected or chosen manually | none |

The companion app replaces KDE Connect while speaking a compatible protocol, so no developer mode is needed.
ADB / scrcpy remain available as a fallback method (Screen page).

**Languages:** English, French, Spanish, German, Italian, Portuguese. The PC app follows the Windows
language by default and can be set manually in Settings. The phone app follows the phone's language.

## Install

1. PC: run `PhoneLink.exe` and allow the private-network access Windows asks for.
2. On the **Devices** page: scan the QR code with the phone camera (same Wi-Fi), then download and
   install the companion app (allow installing from the browser).
3. Uninstall KDE Connect from the phone (it uses the same ports).
4. Open PhoneLink on the phone, grant the listed permissions, then pair with the PC.
   If Android shows "Restricted setting": App info > three-dot menu > "Allow restricted settings".

Call audio stays on the phone (pair the phone over Bluetooth with the PC to talk from the PC);
this is an Android limitation, not a missing feature.

## Build

```powershell
.\build.ps1
```
PC: produces `PhoneLink.exe` (release).

```powershell
.\android\build.ps1
```
Phone: produces `PhoneLink-compagnon.apk` without Gradle (aapt2, javac, d8, apksigner). Requires the JDK and
the Android SDK in `%USERPROFILE%\Android\Sdk` (platform android-36 + build-tools 36.0.0) or `ANDROID_HOME`.
Each build increments the version (`android/version.txt`) and writes `PhoneLink-compagnon.version`:
the PC then automatically pushes the new version to connected phones (local download, SHA-256 check,
install; silent from the second update onwards).

The signing key `android/phonelink.keystore` is **not** included in this repository. The build script
generates a fresh one on first run. Keep your own key safe: without the same key, a new version cannot
install over one signed by a different key.

## Code map

| File | Role |
|---|---|
| `src/net.rs` | UDP discovery, TCP + TLS, pairing, packets |
| `src/screen.rs` | receive and decode the phone screen |
| `src/audio.rs` | phone audio playback, call ringtone, notification sound |
| `src/http.rs` | local server to install the APK via QR code |
| `src/i18n.rs`, `src/i18n_table.rs` | translations (PC) |
| `src/ui.rs`, `src/theme.rs` | interface |
| `src/adb.rs`, `src/adbman.rs` | ADB / scrcpy fallback |
| `android/src/app/phonelink/LinkService.java` | persistent service: connection, pairing, SMS, calls, battery |
| `android/.../NotifListener.java` | notifications |
| `android/.../ScreenService.java` | screen capture and H.264 encoding |
| `android/.../InputService.java` | gestures sent from the PC |
| `android/.../L.java` | translations (phone) |
| `android/.../MainActivity.java` | app screen (PCs, permissions) |

## Protocol & privacy

PhoneLink speaks a KDE Connect-compatible protocol (UDP 1716 discovery, TCP with TLS, trust by certificate
fingerprint) plus a few `phonelink.*` extension packets for screen, calls, contacts and self-update. No data
leaves your local network and nothing is sent to any third-party service.
