//! Psychedelic & Minneapolis voices: phaser/filtered keys, Juno- and tape-style pads,
//! fuzz and phaser guitars, analog leads, funk basses and synth brass.
//!
//! Inspired by the sounds of 1970s psychedelic rock (phased Rhodes, Mellotron,
//! Juno chorus pads, fuzz octave guitar) and 1980s Minneapolis funk (Oberheim
//! brass, chorus bass, wah clavinet, resonant synth sequencer plucks).
//! All synthesized, no samples.
//!
//! Same contract as `extra_voices.rs` / `more_voices.rs`: returns
//! `(sample, attack_s, level)`; the caller applies velocity, attack and the
//! release envelope. `st` holds the phaser all-pass memories (`st[0]/st[1]`
//! first stage, `st[2]/st[3]` second stage); melodic voices leave it unused.

use crate::instruments::{saw, square, Instrument};
use std::f32::consts::TAU;

fn lp_a(fc: f32, dt: f32) -> f32 {
    1.0 - (-TAU * fc.min(0.45 / dt) * dt).exp()
}

/// White noise in -1..1 (xorshift).
fn noise(rng: &mut u32) -> f32 {
    *rng ^= *rng << 13;
    *rng ^= *rng >> 17;
    *rng ^= *rng << 5;
    (*rng as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// A string-like note: `n` partials, 1/k^`roll` amplitude, decay `d0 + d1*k`.
fn string(f: f32, t: f32, n: u32, roll: f32, d0: f32, d1: f32) -> f32 {
    let mut s = 0.0;
    for k in 1..=n {
        let kf = k as f32;
        let fk = f * kf;
        if fk > 16000.0 {
            break;
        }
        s += (TAU * fk * t).sin() / kf.powf(roll) * (-(d0 + d1 * kf) * t).exp();
    }
    s
}

/// First-order all-pass (`y = a*(x - y_prev) + x_prev`): unity magnitude, the
/// phase rotates as `a` sweeps, which is exactly what a phaser does. Cascading
/// two stages and mixing with the dry signal sweeps deep notches through it.
fn allpass(x: f32, a: f32, st: &mut [f32; 4], i: usize, j: usize) -> f32 {
    let y = a * (x - st[j]) + st[i];
    st[i] = x;
    st[j] = y;
    y
}

/// Two all-pass stages swept by an LFO at `rate` Hz, mixed 50/50 with the dry signal.
fn phaser(x: f32, t: f32, rate: f32, st: &mut [f32; 4]) -> f32 {
    let a = 0.8 * (TAU * rate * t).sin();
    let w1 = allpass(x, a, st, 0, 1);
    let a2 = 0.8 * (TAU * rate * t + 1.3).sin();
    let w2 = allpass(w1, a2, st, 2, 3);
    0.5 * x + 0.5 * w2
}

/// `ph`, `lp`, `lp2` are the voice's own oscillator phases and filter memories,
/// `rng` its noise, `st` the phaser memories.
#[allow(clippy::too_many_arguments)]
pub fn voice(
    inst: Instrument,
    f: f32,
    t: f32,
    dt: f32,
    ph: &mut [f32; 5],
    lp: &mut f32,
    lp2: &mut f32,
    rng: &mut u32,
    st: &mut [f32; 4],
) -> (f32, f32, f32) {
    let dp = f * dt;
    let a = TAU * f * t;
    match inst {
        // ------------------------------------------------ Keys
        // FM Rhodes through a slow two-stage phaser: the psychedelic staple.
        Instrument::PhaserRhodes => {
            let idx = 2.0 * (-4.0 * t).exp() + 0.3;
            let body = (a + idx * a.sin()).sin() * (-1.1 * t).exp();
            let tine = 0.16 * (a * 8.0).sin() * (-12.0 * t).exp();
            let dry = body + tine;
            (phaser(dry * 1.3, t, 0.45, st).tanh() * 0.9, 0.003, 0.36)
        }
        // Clavinet pluck through an auto-wah low-pass that snaps shut as it decays.
        Instrument::WahClav => {
            let s = string(f, t, 9, 0.7, 2.2, 2.0) + 0.35 * noise(rng) * (-90.0 * t).exp();
            let fc = 500.0 + 2600.0 * (-6.0 * t).exp();
            let al = lp_a(fc, dt);
            *lp += al * (s - *lp);
            *lp2 += al * (*lp - *lp2);
            (*lp2 * 1.6, 0.002, 0.32)
        }

        // ------------------------------------------------ Organs
        // Drawbars through a fast rotary speaker: doppler pitch + tremolo at ~7 Hz.
        Instrument::LeslieOrgan => {
            let bars = [
                (1.0, 1.0),
                (2.0, 0.9),
                (3.0, 0.6),
                (4.0, 0.45),
                (6.0, 0.3),
                (8.0, 0.2),
            ];
            let rot = TAU * 6.8 * t;
            let vib = 1.0 + 0.009 * (rot + std::f32::consts::FRAC_PI_2).sin();
            let trem = 0.78 + 0.22 * rot.sin();
            let s: f32 = bars
                .iter()
                .map(|(h, amp)| amp * (TAU * f * vib * h * t).sin())
                .sum();
            (s / 3.4 * trem, 0.008, 0.28)
        }

        // ------------------------------------------------ Pads & strings
        // Two detuned saws + sub square + a modulated third saw for the ensemble
        // chorus, filter opening slowly: the classic poly-synth chorus pad.
        Instrument::JunoPad => {
            ph[0] = (ph[0] + dp * 0.996).fract();
            ph[1] = (ph[1] + dp * 1.004).fract();
            let chorus_det = 1.0 + 0.003 * (TAU * 0.35 * t).sin();
            ph[2] = (ph[2] + dp * chorus_det).fract();
            ph[3] = (ph[3] + dp * 0.5).fract();
            let raw = 0.35 * saw(ph[0], dp)
                + 0.35 * saw(ph[1], dp)
                + 0.3 * saw(ph[2], dp * chorus_det)
                + 0.3 * square(ph[3], dp * 0.5);
            let fc = 700.0 + 2200.0 * (1.0 - (-0.9 * t).exp());
            *lp += lp_a(fc, dt) * (raw - *lp);
            (*lp * 1.2, 0.4, 0.26)
        }
        // Bright, divided string-machine ensemble: faster attack, a slight shimmer.
        Instrument::StringMachine => {
            let det = [0.994, 1.0, 1.006];
            let mut raw = 0.0;
            for i in 0..3 {
                ph[i] = (ph[i] + dp * det[i]).fract();
                raw += saw(ph[i], dp * det[i]) / 3.0;
            }
            ph[3] = (ph[3] + dp * 2.0).fract();
            raw += 0.12 * square(ph[3], dp * 2.0);
            let fc = 2200.0 + 1500.0 * (1.0 - (-3.0 * t).exp());
            *lp += lp_a(fc, dt) * (raw - *lp);
            let shim = 1.0 + 0.05 * (TAU * 4.0 * t).sin();
            (*lp * shim, 0.18, 0.24)
        }
        // Tape strings: wide detune, wow & flutter pitch wobble, dull and slow.
        Instrument::MellotronStrings => {
            let wow = 1.0 + 0.004 * (TAU * 0.6 * t).sin() + 0.0015 * (TAU * 5.0 * t).sin();
            let det = [0.992, 1.0, 1.008];
            let mut raw = 0.0;
            for i in 0..3 {
                ph[i] = (ph[i] + dp * det[i] * wow).fract();
                raw += saw(ph[i], dp) / 3.0;
            }
            *lp += lp_a(1700.0, dt) * (raw - *lp);
            (*lp * 1.1 + 0.25 * a.sin() * wow, 0.3, 0.24)
        }
        // A swell that opens like a tape played backwards, then sustains.
        Instrument::ReversePad => {
            let swell = (1.0 - (-3.5 * t).exp()).powi(2);
            let det = [0.997, 1.0, 1.003];
            let mut raw = 0.0;
            for i in 0..3 {
                ph[i] = (ph[i] + dp * det[i]).fract();
                raw += saw(ph[i], dp * det[i]) / 3.0;
            }
            let fc = 350.0 + 2400.0 * (1.0 - (-1.8 * t).exp());
            *lp += lp_a(fc, dt) * (raw - *lp);
            (*lp * swell + 0.3 * a.sin() * swell, 0.02, 0.28)
        }

        // ------------------------------------------------ Brass & winds
        // Tape flute: breathy sine harmonics with wow/flutter and a string halo.
        Instrument::MellotronFlute => {
            let wow = 1.0 + 0.003 * (TAU * 0.7 * t).sin() + 0.001 * (TAU * 4.5 * t).sin();
            let ph_flute = a * wow;
            let tone =
                ph_flute.sin() + 0.18 * (2.0 * ph_flute).sin() + 0.05 * (3.0 * ph_flute).sin();
            ph[0] = (ph[0] + dp * wow).fract();
            *lp += lp_a(2400.0, dt) * (0.25 * saw(ph[0], dp) + 0.08 * noise(rng) - *lp);
            (*lp * 0.6 + tone * 0.55, 0.12, 0.3)
        }
        // Fat detuned saws + sub, bright filter that blooms on the attack:
        // the Minneapolis synth-brass stack.
        Instrument::ObBrass => {
            ph[0] = (ph[0] + dp * 0.994).fract();
            ph[1] = (ph[1] + dp * 1.006).fract();
            ph[2] = (ph[2] + dp * 0.5).fract();
            let raw = 0.45 * saw(ph[0], dp) + 0.45 * saw(ph[1], dp) + 0.3 * square(ph[2], dp * 0.5);
            let fc = 900.0 + 3400.0 * (1.0 - (-9.0 * t).exp()) + 500.0 * (-2.0 * t).exp();
            let al = lp_a(fc, dt);
            *lp += al * (raw - *lp);
            *lp2 += al * (*lp - *lp2);
            (*lp2 * 1.4, 0.035, 0.28)
        }

        // ------------------------------------------------ Plucked (guitars)
        // Plucked harmonics driven into heavy fuzz, with an octave-up square
        // poking through: the riff guitar.
        Instrument::FuzzGuitar => {
            let s = string(f, t, 12, 0.8, 1.0, 0.7);
            ph[0] = (ph[0] + dp * 2.0).fract();
            let oct = 0.35 * square(ph[0], dp * 2.0) * (-2.5 * t).exp();
            let click = 0.2 * noise(rng) * (-120.0 * t).exp();
            *lp += lp_a(4200.0, dt) * (((s + oct + click) * 3.0).tanh() - *lp);
            (*lp * 0.85, 0.003, 0.34)
        }
        // Short muted funk pluck through a faster phaser: chicken-scratch rhythm.
        Instrument::PhaserGuitar => {
            let s = string(f, t, 10, 0.8, 2.5, 1.1) + 0.25 * noise(rng) * (-140.0 * t).exp();
            *lp += lp_a(3800.0, dt) * (s - *lp);
            (phaser(*lp * 1.2, t, 0.8, st), 0.002, 0.3)
        }

        // ------------------------------------------------ Leads
        // Sustained, saturated lead guitar: detuned saws, fast vibrato, aliasing grit.
        Instrument::ShredGuitar => {
            let vib = 1.0 + 0.006 * (TAU * 6.0 * t).sin() * (1.0 - (-3.0 * t).exp());
            ph[0] = (ph[0] + dp * vib).fract();
            ph[1] = (ph[1] + dp * vib * 1.003).fract();
            ph[2] = (ph[2] + dp * 2.0 * vib).fract();
            let raw =
                0.45 * saw(ph[0], dp) + 0.45 * saw(ph[1], dp) + 0.25 * square(ph[2], dp * 2.0);
            *lp += lp_a(3600.0, dt) * ((raw * 2.4).tanh() - *lp);
            (*lp, 0.008, 0.3)
        }
        // Warm resonant ladder lead: two saws, a sub square, delayed vibrato.
        Instrument::MoogLead => {
            let vib = 1.0 + 0.004 * (TAU * 5.0 * t).sin() * (1.0 - (-2.0 * t).exp());
            ph[0] = (ph[0] + dp * vib).fract();
            ph[1] = (ph[1] + dp * vib * 1.002).fract();
            ph[2] = (ph[2] + dp * 0.5 * vib).fract();
            let raw = 0.45 * saw(ph[0], dp) + 0.45 * saw(ph[1], dp) + 0.3 * square(ph[2], dp * 0.5);
            let fc = 1100.0 + 1600.0 * (-2.5 * t).exp();
            let al = lp_a(fc, dt);
            *lp += al * (raw - *lp);
            *lp2 += al * (*lp - *lp2);
            (*lp2 * 1.5, 0.01, 0.28)
        }
        // Saw carrier through vocal formants: the talking-synth lead.
        Instrument::VocoderLead => {
            ph[0] = (ph[0] + dp).fract();
            let mut s = 0.0;
            for k in 1..=24u32 {
                let kf = k as f32;
                let fk = f * kf;
                if fk > 6000.0 {
                    break;
                }
                let w = (-((fk - 730.0) / 320.0).powi(2)).exp()
                    + 0.8 * (-((fk - 1090.0) / 280.0).powi(2)).exp()
                    + 0.3 * (-((fk - 2440.0) / 450.0).powi(2)).exp();
                s += w / kf.powf(0.8) * (a * kf).sin();
            }
            let carrier = 0.35 * saw(ph[0], dp);
            let norm = (220.0 / f.max(220.0)).sqrt();
            ((s * 0.4 + carrier) * norm, 0.02, 0.28)
        }
        // Pure sine that glides up into the note, vibrato blooming late.
        Instrument::Theremin => {
            let glide = 1.0 - 0.07 * (-2.5 * t).exp();
            let vib_depth = 0.004 * (1.0 - (-1.5 * t).exp());
            let ph_th = a * glide + vib_depth * (TAU * 5.5 * t).sin();
            let s = ph_th.sin() + 0.12 * (2.0 * ph_th).sin() + 0.04 * (3.0 * ph_th).sin();
            (s, 0.06, 0.34)
        }
        // Resonant filter ping on a square+saw: the sequencer-loop pluck.
        Instrument::AnalogArp => {
            ph[0] = (ph[0] + dp).fract();
            ph[1] = (ph[1] + dp * 1.001).fract();
            let raw = 0.55 * square(ph[0], dp) + 0.45 * saw(ph[1], dp);
            let fc = 700.0 + 4200.0 * (-9.0 * t).exp();
            let al = lp_a(fc, dt);
            *lp += al * (raw - *lp);
            *lp2 += al * (*lp - *lp2);
            (*lp2 * 1.7 * (0.35 + 0.65 * (-3.5 * t).exp()), 0.002, 0.28)
        }

        // ------------------------------------------------ Basses
        // Saw + octave-up square driven hard: the fuzzy psychedelic riff bass.
        Instrument::OctaveFuzzBass => {
            ph[0] = (ph[0] + dp).fract();
            ph[1] = (ph[1] + dp * 2.0).fract();
            let raw = 0.65 * saw(ph[0], dp) + 0.45 * square(ph[1], dp * 2.0) + 0.4 * (a).sin();
            let fc = 500.0 + 1800.0 * (-7.0 * t).exp();
            *lp += lp_a(fc, dt) * ((raw * 2.2).tanh() - *lp);
            (*lp * 1.1, 0.003, 0.42)
        }
        // Pop attack (noise click + bright partials) over a round thump.
        Instrument::SlapBass => {
            ph[0] = (ph[0] + dp).fract();
            let raw = 0.5 * saw(ph[0], dp) + 0.5 * (a).sin();
            let fc = 320.0 + 2400.0 * (-11.0 * t).exp();
            *lp += lp_a(fc, dt) * (raw - *lp);
            let pop =
                0.5 * noise(rng) * (-75.0 * t).exp() + 0.3 * (2.0 * a).sin() * (-25.0 * t).exp();
            (*lp * 1.2 + pop, 0.002, 0.44)
        }
        // Fretless-style sine+saw with a slow chorus detune wobble on top.
        Instrument::ChorusBass => {
            let glide = 1.0 - 0.015 * (-18.0 * t).exp();
            ph[0] = (ph[0] + dp * glide).fract();
            let lfo = 1.0 + 0.004 * (TAU * 0.8 * t).sin();
            ph[1] = (ph[1] + dp * lfo).fract();
            let raw =
                0.55 * (TAU * ph[0]).sin() + 0.35 * saw(ph[0], dp) + 0.3 * saw(ph[1], dp * lfo);
            *lp += lp_a(1300.0, dt) * (raw - *lp);
            (*lp * 1.2, 0.008, 0.42)
        }

        _ => (0.0, 0.01, 0.0),
    }
}
