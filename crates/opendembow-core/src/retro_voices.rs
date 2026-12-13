//! Retro 1980s voices: glass digital piano, chorus lead guitar, talkbox and
//! string solo leads, gated pulse basses, Prophet-style pads, synth horn
//! stabs and orchestra hits, singing glass.
//!
//! Inspired by the pop/funk production of the era (glassy FM keys, chorus
//! guitars, Fairlight-style hits and glass choirs, sequencer synth basses,
//! dry drum-machine kits). All synthesized, no samples.
//!
//! Same contract as `extra_voices.rs`: returns `(sample, attack_s, level)`.

use crate::instruments::{Instrument, saw, square};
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

/// `ph`, `lp`, `lp2` are the voice's own oscillator phases and filter memories, `rng` its noise.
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
) -> (f32, f32, f32) {
    let dp = f * dt;
    let a = TAU * f * t;
    match inst {
        // ------------------------------------------------ Keys
        // FM body with a bright, inharmonic glass attack that dies fast.
        Instrument::GlassPiano => {
            let idx = 1.4 * (-5.0 * t).exp() + 0.4;
            let body = (a + idx * a.sin()).sin() * (-1.3 * t).exp();
            let glass = 0.35 * (a * 3.98).sin() * (-7.0 * t).exp()
                + 0.2 * (a * 9.24).sin() * (-16.0 * t).exp();
            let click = 0.12 * noise(rng) * (-110.0 * t).exp();
            *lp += lp_a(6500.0, dt) * ((body + glass + click) * 1.3 - *lp);
            (*lp, 0.002, 0.34)
        }

        // ------------------------------------------------ Plucked
        // Muted funk pluck through an auto-wah that snaps shut as it decays.
        Instrument::WahGuitar => {
            let s = string(f, t, 10, 0.85, 3.0, 1.3) + 0.3 * noise(rng) * (-130.0 * t).exp();
            let fc = 600.0 + 3000.0 * (-8.0 * t).exp();
            let al = lp_a(fc, dt);
            *lp += al * (s - *lp);
            *lp2 += al * (*lp - *lp2);
            (*lp2 * 1.5, 0.002, 0.32)
        }

        // ------------------------------------------------ Leads
        // Clean lead guitar with gentle drive, a slow chorus detune layer and
        // delayed vibrato: the singing ballad guitar.
        Instrument::ChorusGuitar => {
            let vib = 1.0 + 0.005 * (TAU * 5.0 * t).sin() * (1.0 - (-2.0 * t).exp());
            let chorus_det = 1.0 + 0.003 * (TAU * 0.6 * t).sin();
            ph[0] = (ph[0] + dp * vib).fract();
            ph[1] = (ph[1] + dp * vib * chorus_det).fract();
            ph[2] = (ph[2] + dp * 2.0 * vib).fract();
            let raw =
                0.42 * saw(ph[0], dp) + 0.38 * saw(ph[1], dp) + 0.18 * square(ph[2], dp * 2.0);
            *lp += lp_a(3400.0, dt) * ((raw * 1.5).tanh() - *lp);
            (*lp, 0.01, 0.3)
        }
        // Breathy sine lead that glides into the note, vibrato blooming late.
        Instrument::WhistleSynth => {
            let glide = 1.0 - 0.02 * (-8.0 * t).exp();
            let vib_depth = 0.005 * (1.0 - (-1.8 * t).exp());
            let ph_th = a * glide + vib_depth * (TAU * 5.5 * t).sin();
            *lp += lp_a(2000.0, dt) * (noise(rng) - *lp);
            let s = ph_th.sin() + 0.2 * (2.0 * ph_th).sin() + 0.05 * (3.0 * ph_th).sin();
            (s + 0.05 * *lp, 0.04, 0.3)
        }
        // Plucked guitar through a formant filter swept by a slow "mouth" LFO.
        Instrument::TalkboxGuitar => {
            let s = string(f, t, 10, 0.8, 1.2, 0.8);
            ph[0] = (ph[0] + dp).fract();
            let fc = 1000.0 + 1700.0 * (0.5 + 0.5 * (TAU * 0.8 * t).sin());
            let al = lp_a(fc, dt);
            *lp += al * (s + 0.2 * saw(ph[0], dp) - *lp);
            *lp2 += al * (*lp - *lp2);
            (*lp2 * 1.8, 0.005, 0.28)
        }
        // Bowed string solo: slow attack, strong delayed vibrato, bow noise.
        Instrument::SoloViolin => {
            let vib = 1.0 + 0.006 * (TAU * 6.0 * t).sin() * (1.0 - (-1.5 * t).exp());
            ph[0] = (ph[0] + dp * vib).fract();
            ph[1] = (ph[1] + dp * vib * 1.001).fract();
            let raw = (saw(ph[0], dp) + saw(ph[1], dp)) * 0.5;
            *lp += lp_a(2400.0, dt) * (raw - *lp);
            *lp2 += lp_a(3000.0, dt) * (noise(rng) - *lp2);
            (*lp * 1.2 + 0.06 * *lp2, 0.18, 0.26)
        }

        // ------------------------------------------------ Basses
        // Short gated synth bass: square + sub through a pinging envelope filter.
        Instrument::PulseBass => {
            ph[0] = (ph[0] + dp).fract();
            let raw = 0.55 * square(ph[0], dp) + 0.5 * (a).sin();
            let fc = 400.0 + 2200.0 * (-14.0 * t).exp();
            let al = lp_a(fc, dt);
            *lp += al * (raw - *lp);
            *lp2 += al * (*lp - *lp2);
            let gate = 0.3 + 0.7 * (-6.0 * t).exp();
            (*lp2 * 1.4 * gate, 0.003, 0.44)
        }
        // Bright pick click and harmonics over a driving saw + sine sustain.
        Instrument::PickBass => {
            ph[0] = (ph[0] + dp).fract();
            let raw = 0.55 * saw(ph[0], dp) + 0.5 * (a).sin();
            let fc = 500.0 + 2800.0 * (-9.0 * t).exp();
            *lp += lp_a(fc, dt) * (raw - *lp);
            let pick =
                0.4 * noise(rng) * (-100.0 * t).exp() + 0.25 * (2.0 * a).sin() * (-18.0 * t).exp();
            (
                *lp * 1.2 * (0.65 + 0.35 * (-2.0 * t).exp()) + pick,
                0.002,
                0.42,
            )
        }

        // ------------------------------------------------ Pads
        // Two detuned saws + sub square, two-pole filter blooming slowly.
        Instrument::ProphetPad => {
            ph[0] = (ph[0] + dp * 0.996).fract();
            ph[1] = (ph[1] + dp * 1.004).fract();
            ph[2] = (ph[2] + dp * 0.5).fract();
            let raw = 0.4 * saw(ph[0], dp) + 0.4 * saw(ph[1], dp) + 0.3 * square(ph[2], dp * 0.5);
            let fc = 600.0 + 2000.0 * (1.0 - (-0.7 * t).exp());
            let al = lp_a(fc, dt);
            *lp += al * (raw - *lp);
            *lp2 += al * (*lp - *lp2);
            (*lp2 * 1.3, 0.5, 0.24)
        }
        // FM glass voices: soft carrier harmonics shimmering out of phase.
        Instrument::GlassChoir => {
            let idx = 1.1 + 0.5 * (TAU * 0.25 * t).sin();
            let shim1 = 0.75 + 0.25 * (TAU * 0.3 * t).sin();
            let shim2 = 0.75 + 0.25 * (TAU * 0.45 * t + 2.0).sin();
            let s = (a + idx * (a * 0.5).sin()).sin()
                + 0.4 * (2.0 * a).sin() * shim1
                + 0.2 * (3.0 * a).sin() * shim2;
            *lp += lp_a(3200.0, dt) * (s - *lp);
            (*lp * 0.5, 0.35, 0.28)
        }

        // ------------------------------------------------ Brass & winds
        // Short brass accent: bright attack that settles quickly even when held.
        Instrument::HornStabs => {
            ph[0] = (ph[0] + dp * 0.995).fract();
            ph[1] = (ph[1] + dp * 1.005).fract();
            ph[2] = (ph[2] + dp * 0.5).fract();
            let raw = 0.45 * saw(ph[0], dp) + 0.45 * saw(ph[1], dp) + 0.3 * square(ph[2], dp * 0.5);
            let fc = 1400.0 + 3800.0 * (-10.0 * t).exp();
            let al = lp_a(fc, dt);
            *lp += al * (raw - *lp);
            *lp2 += al * (*lp - *lp2);
            let env = 0.35 + 0.65 * (-5.0 * t).exp();
            (*lp2 * 1.5 * env, 0.008, 0.3)
        }
        // Tutti hit: detuned saw stack + harmonic sines + bow noise, fast decay.
        Instrument::OrchestraHit => {
            let det = [0.993, 1.0, 1.007];
            let mut raw = 0.0;
            for i in 0..3 {
                ph[i] = (ph[i] + dp * det[i]).fract();
                raw += saw(ph[i], dp * det[i]) / 3.0;
            }
            raw += 0.3 * a.sin() + 0.18 * (2.0 * a).sin() + 0.1 * (a * 3.0).sin();
            raw += 0.25 * noise(rng) * (-25.0 * t).exp();
            *lp += lp_a(5200.0, dt) * (raw - *lp);
            let env = 0.25 + 0.75 * (-3.0 * t).exp();
            (*lp * 1.3 * env, 0.005, 0.36)
        }

        // ------------------------------------------------ Mallets & bells
        // Singing glass: slow-blooming sine partials with a gentle tremolo.
        Instrument::GlassHarmonica => {
            let trem = 1.0 + 0.08 * (TAU * 5.0 * t).sin();
            let mut s = 0.0;
            for (r, amp, dec) in [(1.0, 1.0, 0.8), (2.76, 0.45, 1.4), (5.4, 0.22, 2.2)] {
                if f * r < 16000.0 {
                    s += amp * (TAU * f * r * t).sin() * (-dec * t).exp();
                }
            }
            (s * trem, 0.2, 0.3)
        }

        _ => (0.0, 0.01, 0.0),
    }
}
