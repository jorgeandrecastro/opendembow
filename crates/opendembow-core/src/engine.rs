//! Real-time mixer, audio output and offline bounce.

use crate::meter_bus::publish_gr;
use crate::tap::Tap;
use crate::effects::FxProcessor;
use crate::instruments::{Instrument, Voice};
use crate::project::*;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn soft(x: f32) -> f32 {
    let a = x.abs();
    if a < 0.8 {
        x
    } else {
        x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh())
    }
}

pub struct Mixer {
    pub voices: Vec<Voice>,
    pub meters: Vec<f32>,
    pub master: f32,
    l: Vec<f32>,
    r: Vec<f32>,
    peaks: Vec<f32>,
    // Per-track stereo buffers (before volume/pan) and one effect chain per track.
    tl: Vec<Vec<f32>>,
    tr: Vec<Vec<f32>>,
    fx: Vec<FxProcessor>,
    fx_sr: f32,
}

impl Mixer {
    pub fn new() -> Self {
        Mixer {
            voices: Vec::new(),
            meters: Vec::new(),
            master: 0.0,
            l: Vec::new(),
            r: Vec::new(),
            peaks: Vec::new(),
            tl: Vec::new(),
            tr: Vec::new(),
            fx: Vec::new(),
            fx_sr: 0.0,
        }
    }

    /// Renders `n` frames starting at sample `pos` into the internal L/R buffers.
    pub fn render(&mut self, p: &Project, pos: usize, playing: bool, n: usize) {
        let Mixer {
            voices,
            meters,
            master,
            l,
            r,
            peaks,
            tl,
            tr,
            fx,
            fx_sr,
        } = self;
        l.clear();
        l.resize(n, 0.0);
        r.clear();
        r.resize(n, 0.0);
        let count = p.tracks.len();
        peaks.clear();
        peaks.resize(count, 0.0);
        if meters.len() != count {
            *meters = vec![0.0; count];
        }

        // One FxProcessor per track (all recreated only when the sample rate changes).
        if *fx_sr != p.sr {
            fx.clear();
            *fx_sr = p.sr;
        }
        while fx.len() < count {
            fx.push(FxProcessor::new(p.sr));
        }
        fx.truncate(count);

        // Per-track buffers, zeroed.
        tl.resize_with(count, Vec::new);
        tr.resize_with(count, Vec::new);
        tl.truncate(count);
        tr.truncate(count);
        for b in tl.iter_mut().chain(tr.iter_mut()) {
            b.clear();
            b.resize(n, 0.0);
        }

        let any_solo = p.tracks.iter().any(|t| t.solo);
        let spb = 60.0 / p.bpm * p.sr as f64;
        let dt = 1.0 / p.sr;

        if playing {
            for (ti, t) in p.tracks.iter().enumerate() {
                if t.mute || (any_solo && !t.solo) {
                    continue;
                }
                for c in &t.clips {
                    match &c.kind {
                        ClipKind::Midi(notes) => {
                            if let TrackKind::Instrument(inst) = t.kind {
                                for nn in notes {
                                    if nn.start >= c.len {
                                        continue;
                                    }
                                    let s = ((c.start + nn.start) * spb) as usize;
                                    if s >= pos && s < pos + n {
                                        let hold = ((nn.len * spb) as usize).max(1);
                                        voices.push(Voice::new(
                                            ti,
                                            inst,
                                            nn.key,
                                            nn.vel,
                                            s - pos,
                                            hold,
                                        ));
                                    }
                                }
                            }
                        }
                        ClipKind::Audio(data) => {
                            let start = (c.start * spb) as usize;
                            if pos + n > start && pos < start + data.len() {
                                for i in 0..n {
                                    let a = pos + i;
                                    if a >= start && a - start < data.len() {
                                        let s = data[a - start];
                                        // Dry signal, no gain: effects come first.
                                        tl[ti][i] += s;
                                        tr[ti][i] += s;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        voices.retain_mut(|v| {
            if p.tracks.get(v.track).is_none() {
                return false;
            }
            for i in 0..n {
                if v.delay > 0 {
                    v.delay -= 1;
                    continue;
                }
                if v.hold != usize::MAX {
                    if v.hold == 0 {
                        v.release();
                    } else {
                        v.hold -= 1;
                    }
                }
                match v.next(dt) {
                    Some(x) => {
                        tl[v.track][i] += x;
                        tr[v.track][i] += x;
                    }
                    None => return false,
                }
            }
            true
        });

        // Track effects first, THEN automated volume/pan/mute/solo, THEN sum into the master bus.
        for ti in 0..count {
            let t = &p.tracks[ti];
            fx[ti].process_block(&t.fx, &mut tl[ti], &mut tr[ti]);
            // 0.11: exact gain reduction for the compressor meter (atomic store, no lock)
            publish_gr(ti, fx[ti].gain_reduction_db());

            if t.mute || (any_solo && !t.solo) {
                peaks[ti] = 0.0;
                continue;
            }

            let mut pk = 0.0f32;
            // Fast path (the common case): no volume/pan automation on this track, so
            // the gains are constant for the whole block. Computing them — automation
            // lookup plus sin/cos of the pan law — for every sample of every track
            // needlessly starved the real-time callback (buffer under/overruns).
            let has_auto = t.automations.iter().any(|lane| {
                !lane.points.is_empty()
                    && (lane.parameter_id == "volume" || lane.parameter_id == "pan")
            });
            if has_auto {
                for i in 0..n {
                    // Position in beats for this exact sample
                    let current_beat = (pos + i) as f64 / spb;

                    // Automated values (or the slider values when there is no automation)
                    let vol = t.get_automation_value("volume", current_beat, t.volume);
                    let pan = t.get_automation_value("pan", current_beat, t.pan);

                    let ang = (pan.clamp(-1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
                    let gl = vol * ang.cos() * std::f32::consts::SQRT_2;
                    let gr = vol * ang.sin() * std::f32::consts::SQRT_2;

                    let a = tl[ti][i] * gl;
                    let b = tr[ti][i] * gr;
                    l[i] += a;
                    r[i] += b;
                    pk = pk.max(a.abs()).max(b.abs());
                }
            } else {
                let ang = (t.pan.clamp(-1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
                let gl = t.volume * ang.cos() * std::f32::consts::SQRT_2;
                let gr = t.volume * ang.sin() * std::f32::consts::SQRT_2;
                for i in 0..n {
                    let a = tl[ti][i] * gl;
                    let b = tr[ti][i] * gr;
                    l[i] += a;
                    r[i] += b;
                    pk = pk.max(a.abs()).max(b.abs());
                }
            }
            peaks[ti] = pk;
        }

        for (m, pk) in meters.iter_mut().zip(peaks.iter()) {
            *m = (*m * 0.88).max(*pk);
        }
        let mut mp = 0.0f32;
        for i in 0..n {
            mp = mp.max(l[i].abs()).max(r[i].abs());
        }
        *master = (*master * 0.88).max(mp);
    }
}

/// Bounces the whole project to interleaved stereo.
pub fn render_offline(p: &Project) -> Vec<f32> {
    let mut m = Mixer::new();
    let end = (p.end_beats() * 60.0 / p.bpm * p.sr as f64) as usize + (p.sr * 3.0) as usize;
    let mut out = Vec::with_capacity(end * 2);
    let mut pos = 0;
    while pos < end {
        let n = 512.min(end - pos);
        m.render(p, pos, true, n);
        for i in 0..n {
            out.push(soft(m.l[i]));
            out.push(soft(m.r[i]));
        }
        pos += n;
    }
    out
}

pub struct Shared {
    pub project: Arc<Project>,
    pub pos: usize,
    pub playing: bool,
    pub mixer: Mixer,
    /// Loop region in samples (start, end). `None` = no loop. Wrapping is done
    /// inside the audio callback, so it is sample-accurate and never misses a pass.
    pub loop_range: Option<(usize, usize)>,
    /// Output accumulation buffers of the callback (L / R), reused between calls.
    ol: Vec<f32>,
    orr: Vec<f32>,
}

/// The real-time output callback. Never blocks on the UI lock: if the UI thread is
/// mid-edit (e.g. cloning the project in `set_project`), emit one silent buffer
/// instead of missing the device deadline, which ALSA reports to us as repeated
/// "buffer underrun or overrun" errors.
fn output_callback(
    shared: Arc<Mutex<Shared>>,
    tap: Arc<Tap>,
    channels: usize,
) -> impl FnMut(&mut [f32], &cpal::OutputCallbackInfo) {
    move |data: &mut [f32], _| {
        let Ok(mut g) = shared.try_lock() else {
            data.fill(0.0);
            return;
        };
        let s = &mut *g;
        let n = data.len() / channels;
        let proj = s.project.clone();

        // Render in chunks: when the playhead reaches the loop end inside this
        // buffer, render up to the end, jump to the loop start, and keep going.
        s.ol.clear();
        s.ol.resize(n, 0.0);
        s.orr.clear();
        s.orr.resize(n, 0.0);
        let mut done = 0;
        while done < n {
            let mut chunk = n - done;
            let mut wrap_to = None;
            if s.playing {
                if let Some((a, b)) = s.loop_range {
                    // A playhead already past the end just plays on normally.
                    if b > a && s.pos < b && s.pos + chunk >= b {
                        chunk = b - s.pos;
                        wrap_to = Some(a);
                    }
                }
            }
            s.mixer.render(&proj, s.pos, s.playing, chunk);
            s.ol[done..done + chunk].copy_from_slice(&s.mixer.l[..chunk]);
            s.orr[done..done + chunk].copy_from_slice(&s.mixer.r[..chunk]);
            if s.playing {
                s.pos += chunk;
            }
            done += chunk;
            if let Some(a) = wrap_to {
                s.pos = a;
                // cut the tails of the notes still ringing from the last pass
                for v in s.mixer.voices.iter_mut().filter(|v| !v.live) {
                    v.release();
                }
            }
        }

        let mut w = tap.begin();
        let (mut pl, mut pr) = (0.0f32, 0.0f32);
        for (i, frame) in data.chunks_mut(channels).enumerate() {
            let (xl, xr) = (s.ol[i], s.orr[i]);
            // peaks BEFORE the soft limiter, so an over (> 0 dBFS) is visible
            pl = pl.max(xl.abs());
            pr = pr.max(xr.abs());
            let (l, r) = (soft(xl), soft(xr));
            tap.put(&mut w, (l + r) * 0.5);
            if channels == 1 {
                frame[0] = (l + r) * 0.5;
            } else {
                frame[0] = l;
                frame[1] = r;
                for x in frame.iter_mut().skip(2) {
                    *x = 0.0;
                }
            }
        }
        tap.end(w, pl, pr);
    }
}

/// Stream error callback that does not spam the console: ALSA can report an
/// underrun on every single buffer, so print the first one and then only a
/// summary every 500 occurrences.
fn error_callback() -> impl FnMut(cpal::Error) {
    let count = Arc::new(AtomicU64::new(0));
    move |e: cpal::Error| {
        let n = count.fetch_add(1, Ordering::Relaxed) + 1;
        if n == 1 || n % 500 == 0 {
            let msg = format!("audio error (#{n}): {e}");
            crate::log_bus::publish(&msg);
            eprintln!("{msg}");
        }
    }
}

pub struct Engine {
    shared: Arc<Mutex<Shared>>,
    pub error: Option<String>,
    /// Lock-free tap of the master output (spectrum + peaks), read by the UI.
    pub tap: Arc<Tap>,
    _stream: Option<cpal::Stream>,
}

pub fn device_sr() -> f32 {
    cpal::default_host()
        .default_output_device()
        .and_then(|d| d.default_output_config().ok())
        .map(|c| c.sample_rate() as f32)
        .unwrap_or(44100.0)
}

impl Engine {
    pub fn new(project: Project) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            project: Arc::new(project),
            pos: 0,
            playing: false,
            mixer: Mixer::new(),
            loop_range: None,
            ol: Vec::new(),
            orr: Vec::new(),
        }));
        let tap = Tap::new();
        match Self::open(shared.clone(), tap.clone()) {
            Ok(s) => Engine {
                shared,
                error: None,
                tap,
                _stream: Some(s),
            },
            Err(e) => {
                crate::log_bus::publish(&format!("audio: {e}"));
                Engine {
                    shared,
                    error: Some(e),
                    tap,
                    _stream: None,
                }
            }
        }
    }

    fn open(shared: Arc<Mutex<Shared>>, tap: Arc<Tap>) -> Result<cpal::Stream, String> {
        let dev = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| "No audio output device found".to_string())?;
        let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
        if cfg.sample_format() != cpal::SampleFormat::F32 {
            return Err("Unsupported audio format (f32 required)".into());
        }
        tap.set_sr(cfg.sample_rate() as f32);
        let channels = cfg.channels() as usize;
        let base: cpal::StreamConfig = cfg.config();
        // Pre-warm the mixer before the device starts: the first real render allocates
        // every per-track buffer and effect chain, which is exactly the kind of spike
        // that trips a single underrun right at startup.
        {
            let mut g = shared.lock().unwrap();
            let proj = g.project.clone();
            g.mixer.render(&proj, 0, false, 2048);
            g.mixer.voices.clear();
        }
        // Ask for a generous fixed buffer first: the device default on ALSA/PipeWire
        // can be as small as a few dozen frames (~1 ms), a deadline the mixer cannot
        // reliably meet, which shows up as a stream of under/overrun errors. Fall
        // back through other sizes, then the device default, if a size is rejected.
        let mut last_err = "could not build output stream".to_string();
        for size in [2048u32, 1024, 4096, 512, 0] {
            let mut sc = base.clone();
            sc.buffer_size = if size == 0 {
                cpal::BufferSize::Default
            } else {
                cpal::BufferSize::Fixed(size)
            };
            let stream = dev.build_output_stream(
                sc,
                output_callback(shared.clone(), tap.clone(), channels),
                error_callback(),
                None,
            );
            match stream {
                Ok(stream) => match stream.play() {
                    Ok(()) => {
                        let label = if size == 0 {
                            "default".to_string()
                        } else {
                            size.to_string()
                        };
                        let msg = format!(
                            "audio output: {label} frames @ {} Hz, {channels} ch",
                            base.sample_rate
                        );
                        crate::log_bus::publish(&msg);
                        eprintln!("{msg}");
                        return Ok(stream);
                    }
                    Err(e) => last_err = e.to_string(),
                },
                Err(e) => last_err = e.to_string(),
            }
        }
        Err(last_err)
    }

    pub fn set_project(&self, p: &Project) {
        self.shared.lock().unwrap().project = Arc::new(p.clone());
    }

    /// Sets (or clears) the loop region, given in beats. Called every frame by the UI.
    pub fn set_loop(&self, r: Option<(f64, f64)>, bpm: f64, sr: f32) {
        let k = 60.0 / bpm * sr as f64;
        self.shared.lock().unwrap().loop_range =
            r.map(|(a, b)| ((a.max(0.0) * k) as usize, (b.max(0.0) * k) as usize));
    }

    pub fn toggle_play(&self) {
        let mut g = self.shared.lock().unwrap();
        g.playing = !g.playing;
        if !g.playing {
            for v in g.mixer.voices.iter_mut().filter(|v| !v.live) {
                v.release();
            }
        }
    }

    pub fn set_pos(&self, beats: f64, bpm: f64, sr: f32) {
        let mut g = self.shared.lock().unwrap();
        g.pos = (beats.max(0.0) * 60.0 / bpm * sr as f64) as usize;
        for v in g.mixer.voices.iter_mut().filter(|v| !v.live) {
            v.release();
        }
    }

    pub fn note_on(&self, track: usize, inst: Instrument, key: u8) {
        self.shared
            .lock()
            .unwrap()
            .mixer
            .voices
            .push(Voice::live(track, inst, key, 0.85));
    }

    pub fn note_off(&self, key: u8) {
        for v in self.shared.lock().unwrap().mixer.voices.iter_mut() {
            if v.live && v.key == key && !v.released() {
                v.release();
            }
        }
    }

    /// Short preview of a note (used when editing in the piano roll).
    pub fn audition(&self, track: usize, inst: Instrument, key: u8, sr: f32) {
        let hold = (0.25 * sr) as usize;
        self.shared
            .lock()
            .unwrap()
            .mixer
            .voices
            .push(Voice::new(track, inst, key, 0.8, 0, hold));
    }

    /// (position in samples, playing, per-track meters, master meter)
    pub fn status(&self) -> (usize, bool, Vec<f32>, f32) {
        let g = self.shared.lock().unwrap();
        (g.pos, g.playing, g.mixer.meters.clone(), g.mixer.master)
    }
}
