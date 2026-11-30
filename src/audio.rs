//! Lecture du son du telephone sur le PC (cpal).
//! Le telephone envoie du PCM 16 bits signe, 48 kHz, stereo. On le reechantillonne vers le peripherique
//! de sortie puis on le joue. Le flux cpal vit sur un thread dedie (il n'est pas Send sur Windows).

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

const SRC_RATE: f64 = 48_000.0;

/// Formats de fichiers audio acceptes pour le son de notification personnalise.
pub const SOUND_EXTENSIONS: &[&str] = &["wav", "mp3"];

/// Joue une fois le son de notification : le fichier choisi (WAV/MP3) ou, a defaut, un son genere.
/// Tout se passe sur un thread dedie pour ne pas bloquer le reseau ni l'interface.
pub fn play_notification(volume: f32, path: Option<PathBuf>) {
    let vol = volume.clamp(0.0, 1.0);
    let _ = std::thread::Builder::new().name("notif-son".into()).spawn(move || {
        let (samples, rate, ch) = match path.as_deref().and_then(decode_file) {
            Some(x) => x,
            None => default_ding(),
        };
        play_once(samples, rate, ch, vol);
    });
}

/// Son de notification genere par defaut : deux notes courtes et douces (~0,45 s), mono 48 kHz.
fn default_ding() -> (Vec<f32>, u32, usize) {
    let rate = 48_000u32;
    let total = (rate as f32 * 0.45) as usize;
    let mut out = Vec::with_capacity(total);
    for n in 0..total {
        let t = n as f32 / rate as f32;
        // Premiere note (880 Hz) puis seconde (1175 Hz), chacune avec une enveloppe qui decroit.
        let (freq, start) = if t < 0.22 { (880.0, 0.0) } else { (1174.7, 0.22) };
        let env = (-(t - start) * 9.0).exp();
        out.push((t * freq * std::f32::consts::TAU).sin() * env * 0.5);
    }
    (out, rate, 1)
}

/// Decode un fichier WAV ou MP3 en echantillons f32 entrelaces. Renvoie (samples, frequence, canaux).
fn decode_file(path: &Path) -> Option<(Vec<f32>, u32, usize)> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = std::fs::File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let mut format = probed.format;
    let track = format.default_track()?.clone();
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .ok()?;
    let track_id = track.id;

    let mut samples: Vec<f32> = Vec::new();
    let mut rate = track.codec_params.sample_rate.unwrap_or(44_100);
    let mut channels = track.codec_params.channels.map(|c| c.count()).unwrap_or(2).max(1);
    let mut sbuf: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break, // fin du flux ou erreur : on s'arrete avec ce qu'on a
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(audio) => {
                if sbuf.is_none() {
                    let spec = *audio.spec();
                    rate = spec.rate;
                    channels = spec.channels.count().max(1);
                    sbuf = Some(SampleBuffer::<f32>::new(audio.capacity() as u64, spec));
                }
                if let Some(b) = sbuf.as_mut() {
                    b.copy_interleaved_ref(audio);
                    samples.extend_from_slice(b.samples());
                }
                if samples.len() > rate as usize * channels * 15 {
                    break; // securite : 15 s maximum
                }
            }
            Err(symphonia::core::errors::Error::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    if samples.is_empty() {
        None
    } else {
        Some((samples, rate, channels))
    }
}

/// Reechantillonne `src` (entrelace, `src_ch` canaux) vers le peripherique, applique `vol`, joue puis s'arrete.
fn play_once(src: Vec<f32>, src_rate: u32, src_ch: usize, vol: f32) {
    if src.is_empty() || src_ch == 0 {
        return;
    }
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else { return };
    let Ok(default) = device.default_output_config() else { return };
    let out_rate = default.sample_rate() as f64;
    let out_ch = default.channels().max(1) as usize;
    let fmt = default.sample_format();
    let config: cpal::StreamConfig = default.into();

    // Trames stereo (L, R) depuis la source.
    let frames: Vec<(f32, f32)> = src
        .chunks(src_ch)
        .map(|c| {
            if src_ch == 1 {
                (c[0], c[0])
            } else {
                (c[0], *c.get(1).unwrap_or(&c[0]))
            }
        })
        .collect();

    // Reechantillonnage lineaire vers la frequence du peripherique, volume applique.
    let ratio = src_rate as f64 / out_rate;
    let mut pos = 0.0f64;
    let mut data: VecDeque<f32> = VecDeque::new();
    while pos < frames.len() as f64 {
        let i = pos.floor() as usize;
        let frac = (pos - i as f64) as f32;
        let a = if i == 0 { frames[0] } else { frames[i - 1] };
        let b = frames[i];
        let l = (a.0 + (b.0 - a.0) * frac) * vol;
        let r = (a.1 + (b.1 - a.1) * frac) * vol;
        match out_ch {
            1 => data.push_back((l + r) * 0.5),
            _ => {
                data.push_back(l);
                data.push_back(r);
                for _ in 2..out_ch {
                    data.push_back(0.0);
                }
            }
        }
        pos += ratio;
    }
    let out_frames = data.len() / out_ch;

    let buf = Arc::new(Mutex::new(data));
    let cb = buf.clone();
    let fill = move |out: &mut [f32]| {
        let mut b = cb.lock().unwrap_or_else(|e| e.into_inner());
        for s in out.iter_mut() {
            *s = b.pop_front().unwrap_or(0.0);
        }
    };
    let err = |e| eprintln!("notif-son: {e}");
    let stream = match fmt {
        cpal::SampleFormat::F32 => {
            let f = fill;
            device.build_output_stream(config, move |d: &mut [f32], _: &_| f(d), err, None)
        }
        cpal::SampleFormat::I16 => {
            let f = fill;
            device.build_output_stream(
                config,
                move |d: &mut [i16], _: &_| {
                    let mut tmp = vec![0f32; d.len()];
                    f(&mut tmp);
                    for (o, s) in d.iter_mut().zip(tmp) {
                        *o = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                    }
                },
                err,
                None,
            )
        }
        cpal::SampleFormat::U16 => {
            let f = fill;
            device.build_output_stream(
                config,
                move |d: &mut [u16], _: &_| {
                    let mut tmp = vec![0f32; d.len()];
                    f(&mut tmp);
                    for (o, s) in d.iter_mut().zip(tmp) {
                        *o = (((s.clamp(-1.0, 1.0) * 0.5) + 0.5) * 65535.0) as u16;
                    }
                },
                err,
                None,
            )
        }
        _ => return,
    };
    let Ok(stream) = stream else { return };
    if stream.play().is_err() {
        return;
    }
    // Laisse le temps a tout l'echantillon de sortir, plus une courte marge.
    let ms = (out_frames as f64 / out_rate * 1000.0) as u64 + 200;
    std::thread::sleep(std::time::Duration::from_millis(ms));
    drop(stream);
}

/// Poignee d'envoi : tant qu'elle vit, le thread audio tourne.
pub struct Player {
    tx: Sender<Vec<u8>>,
}

impl Player {
    /// Demarre la lecture. Renvoie None si aucun peripherique de sortie n'est disponible.
    pub fn start() -> Option<Player> {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<bool>();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || run(rx, ready_tx))
            .ok()?;
        // Attend que le peripherique soit pret (ou echoue).
        match ready_rx.recv_timeout(std::time::Duration::from_secs(3)) {
            Ok(true) => Some(Player { tx }),
            _ => None,
        }
    }

    pub fn push(&self, pcm: Vec<u8>) {
        let _ = self.tx.send(pcm);
    }
}

/// Sonnerie jouee sur le PC a l'arrivee d'un appel. S'arrete quand la poignee est relachee.
pub struct Ringer {
    stop: Arc<AtomicBool>,
}

impl Ringer {
    pub fn start() -> Option<Ringer> {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        std::thread::Builder::new()
            .name("sonnerie".into())
            .spawn(move || ring(s))
            .ok()?;
        Some(Ringer { stop })
    }
}

impl Drop for Ringer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn ring(stop: Arc<AtomicBool>) {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else { return };
    let Ok(default) = device.default_output_config() else { return };
    let rate = default.sample_rate() as f32;
    let ch = default.channels().max(1) as usize;
    let fmt = default.sample_format();
    let config: cpal::StreamConfig = default.into();

    let mut n = 0u64;
    // Cadence FR : ~1,5 s de sonnerie, 3,5 s de silence ; tonalite 440 + 480 Hz.
    let mut gen = move || -> f32 {
        let t = n as f32 / rate;
        n += 1;
        let phase = t % 5.0;
        if phase < 1.5 {
            let a = (t * 440.0 * std::f32::consts::TAU).sin();
            let b = (t * 480.0 * std::f32::consts::TAU).sin();
            (a + b) * 0.12
        } else {
            0.0
        }
    };
    let fill = move |out: &mut [f32]| {
        for frame in out.chunks_mut(ch) {
            let v = gen();
            for s in frame.iter_mut() {
                *s = v;
            }
        }
    };
    let err = |e| eprintln!("sonnerie: {e}");
    let stream = match fmt {
        cpal::SampleFormat::F32 => {
            let mut f = fill;
            device.build_output_stream(config, move |d: &mut [f32], _: &_| f(d), err, None)
        }
        cpal::SampleFormat::I16 => {
            let mut f = fill;
            device.build_output_stream(
                config,
                move |d: &mut [i16], _: &_| {
                    let mut tmp = vec![0f32; d.len()];
                    f(&mut tmp);
                    for (o, s) in d.iter_mut().zip(tmp) {
                        *o = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                    }
                },
                err,
                None,
            )
        }
        _ => return,
    };
    let Ok(stream) = stream else { return };
    if stream.play().is_err() {
        return;
    }
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    drop(stream);
}

fn run(rx: Receiver<Vec<u8>>, ready: Sender<bool>) {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        let _ = ready.send(false);
        return;
    };
    let Ok(default) = device.default_output_config() else {
        let _ = ready.send(false);
        return;
    };
    let out_rate = default.sample_rate() as f64;
    let out_ch = default.channels().max(1) as usize;
    let fmt = default.sample_format();
    let config: cpal::StreamConfig = default.into();

    // File de samples f32 entrelaces, deja au format du peripherique.
    let buf: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
    let max_len = (out_rate as usize) * out_ch / 3; // ~330 ms de latence max

    let cb_buf = buf.clone();
    let fill = move |out: &mut [f32]| {
        let mut b = cb_buf.lock().unwrap_or_else(|e| e.into_inner());
        for s in out.iter_mut() {
            *s = b.pop_front().unwrap_or(0.0);
        }
    };
    let err = |e| eprintln!("audio: {e}");

    // cpal fournit des samples au format natif : on convertit depuis f32.
    let stream = match fmt {
        cpal::SampleFormat::F32 => {
            let f = fill;
            device.build_output_stream(config.clone(), move |d: &mut [f32], _: &_| f(d), err, None)
        }
        cpal::SampleFormat::I16 => {
            let f = fill;
            device.build_output_stream(
                config.clone(),
                move |d: &mut [i16], _: &_| {
                    let mut tmp = vec![0f32; d.len()];
                    f(&mut tmp);
                    for (o, s) in d.iter_mut().zip(tmp) {
                        *o = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                    }
                },
                err,
                None,
            )
        }
        cpal::SampleFormat::U16 => {
            let f = fill;
            device.build_output_stream(
                config.clone(),
                move |d: &mut [u16], _: &_| {
                    let mut tmp = vec![0f32; d.len()];
                    f(&mut tmp);
                    for (o, s) in d.iter_mut().zip(tmp) {
                        *o = (((s.clamp(-1.0, 1.0) * 0.5) + 0.5) * 65535.0) as u16;
                    }
                },
                err,
                None,
            )
        }
        _ => {
            let _ = ready.send(false);
            return;
        }
    };
    let Ok(stream) = stream else {
        let _ = ready.send(false);
        return;
    };
    if stream.play().is_err() {
        let _ = ready.send(false);
        return;
    }
    let _ = ready.send(true);

    // Reechantillonnage lineaire 48 kHz stereo -> format du peripherique.
    let ratio = SRC_RATE / out_rate;
    let mut pos = 0.0f64;
    let mut prev = (0.0f32, 0.0f32);
    while let Ok(pcm) = rx.recv() {
        if pcm.len() < 4 {
            continue;
        }
        // octets -> trames stereo f32
        let frames: Vec<(f32, f32)> = pcm
            .chunks_exact(4)
            .map(|c| {
                let l = i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0;
                let r = i16::from_le_bytes([c[2], c[3]]) as f32 / 32768.0;
                (l, r)
            })
            .collect();

        let mut out: Vec<f32> = Vec::with_capacity(((frames.len() as f64 / ratio) as usize + 2) * out_ch);
        // pos avance de `ratio` echantillons source par echantillon de sortie.
        while pos < frames.len() as f64 {
            let i = pos.floor() as usize;
            let frac = (pos - i as f64) as f32;
            let a = if i == 0 { prev } else { frames[i - 1] };
            let b = frames[i];
            let l = a.0 + (b.0 - a.0) * frac;
            let r = a.1 + (b.1 - a.1) * frac;
            match out_ch {
                1 => out.push((l + r) * 0.5),
                _ => {
                    out.push(l);
                    out.push(r);
                    for _ in 2..out_ch {
                        out.push(0.0);
                    }
                }
            }
            pos += ratio;
        }
        pos -= frames.len() as f64;
        prev = *frames.last().unwrap_or(&prev);

        let mut b = buf.lock().unwrap_or_else(|e| e.into_inner());
        if b.len() + out.len() > max_len {
            // Retard trop grand : on vide pour rester synchrone.
            let overflow = b.len() + out.len() - max_len;
            for _ in 0..overflow.min(b.len()) {
                b.pop_front();
            }
        }
        b.extend(out);
    }
    // rx ferme : fin de la lecture.
    drop(stream);
}
