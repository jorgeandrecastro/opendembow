//! The reusable song model: tracks, clips, and notes.

use crate::effects::FxSettings;
use crate::instruments::Instrument;
use std::sync::Arc;

#[derive(Clone)]
pub struct Note {
    /// Start in beats, relative to the clip.
    pub start: f64,
    pub len: f64,
    pub key: u8,
    pub vel: f32,
}

#[derive(Clone)]
pub enum ClipKind {
    Midi(Vec<Note>),
    Audio(Arc<Vec<f32>>),
}

#[derive(Clone)]
pub struct Clip {
    pub name: String,
    /// Start in beats on the timeline.
    pub start: f64,
    /// Length in beats (MIDI clips only; audio length is derived from the data).
    pub len: f64,
    pub kind: ClipKind,
}

/// Un point individuel d'une courbe d'automatisation
#[derive(Clone, Copy, Debug)]
pub struct AutomationPoint {
    /// Position temporelle en battements (beats) sur la timeline
    pub beat: f64,
    /// Valeur du paramètre (généralement normalisée entre 0.0 et 1.0, ou selon la plage du paramètre)
    pub value: f32,
}

/// Une ligne d'automatisation complète pour un paramètre donné sur une piste
#[derive(Clone, Debug)]
pub struct AutomationLane {
    /// Identifiant du paramètre ciblé (ex: "volume", "pan", "fx_reverb_mix", "cutoff")
    pub parameter_id: String,
    /// Liste des points clés de la courbe, triés par ordre de temps
    pub points: Vec<AutomationPoint>,
}

/// Plage de boucle, en beats, telle qu'elle est enregistrée dans le projet.
/// L'état « vivant » de la boucle reste dans `loops.rs` ; cette copie sert à la
/// sauvegarde / au chargement (voir `App::loop_region` et `App::set_loop_region`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LoopRegion {
    pub start: f64,
    pub end: f64,
    pub on: bool,
}

impl Clip {
    pub fn len_beats(&self, bpm: f64, sr: f32) -> f64 {
        match &self.kind {
            ClipKind::Midi(_) => self.len,
            ClipKind::Audio(d) => d.len() as f64 / sr as f64 * bpm / 60.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum TrackKind {
    Instrument(Instrument),
    Audio,
}

#[derive(Clone)]
pub struct Track {
    pub name: String,
    pub kind: TrackKind,
    pub color: usize,
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
    pub clips: Vec<Clip>,
    /// EQ, compressor, reverb, delay.
    pub fx: FxSettings,
    /// Lignes d'automatisation de la piste
    pub automations: Vec<AutomationLane>,
}

impl Track {
    pub fn new(name: &str, kind: TrackKind, color: usize) -> Self {
        Self {
            name: name.into(),
            kind,
            color,
            volume: 0.8,
            pan: 0.0,
            mute: false,
            solo: false,
            clips: Vec::new(),
            fx: FxSettings::default(),
            automations: Vec::new(),
        }
    }

    /// Récupère la valeur interpolée d'un paramètre automatisé à un battement (beat) précis
    pub fn get_automation_value(
        &self,
        parameter_id: &str,
        current_beat: f64,
        default_value: f32,
    ) -> f32 {
        let Some(lane) = self
            .automations
            .iter()
            .find(|l| l.parameter_id == parameter_id)
        else {
            return default_value;
        };
        if lane.points.is_empty() {
            return default_value;
        }

        if current_beat <= lane.points[0].beat {
            return lane.points[0].value;
        }
        if current_beat >= lane.points.last().unwrap().beat {
            return lane.points.last().unwrap().value;
        }

        for window in lane.points.windows(2) {
            let p1 = window[0];
            let p2 = window[1];
            if current_beat >= p1.beat && current_beat <= p2.beat {
                let t = (current_beat - p1.beat) / (p2.beat - p1.beat);
                return p1.value + (p2.value - p1.value) * t as f32;
            }
        }

        default_value
    }
}

#[derive(Clone)]
pub struct Project {
    pub sr: f32,
    pub bpm: f64,
    pub tracks: Vec<Track>,
    /// Plage de boucle sauvegardée avec le projet (`None` : aucune loop définie).
    pub loop_region: Option<LoopRegion>,
}

impl Project {
    pub fn end_beats(&self) -> f64 {
        self.tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(|c| c.start + c.len_beats(self.bpm, self.sr))
            .fold(0.0, f64::max)
    }

    /// The "Purple Rain" intro loop and guitar solo as a starter song so that pressing
    /// play makes sound immediately: Prince's actual progression — Bbadd9 - Gm7add11 -
    /// F - Ebadd9, one chord per bar, twice — with the piano's broken-chord intro figure
    /// (first track), a rhythm-guitar figure, chorus bass and a dry drum-machine beat,
    /// and the opening phrases of the guitar solo (bends written as their target
    /// pitches) on a saturated lead guitar.
    pub fn demo(sr: f32) -> Self {
        // The intro/verse loop voicings: Bbadd9 - Gm7add11 - F - Ebadd9.
        let prog: [[u8; 4]; 4] = [
            [46, 53, 58, 60], // Bbadd9:    Bb2 F3 Bb3 C4 (add9 = C)
            [43, 53, 55, 60], // Gm7add11:  G2 F3 G3 C4 (11th = C)
            [41, 48, 55, 57], // Fadd9:     F2 C3 G3 A3
            [39, 46, 53, 55], // Ebadd9:    Eb2 Bb2 F3 G3
        ];
        let roots = [34u8, 31, 29, 39]; // bass roots per bar: Bb1 G1 F1 Eb2

        // First track: the piano — broken-chord intro figure for the first loop,
        // sustained chord tones under the solo for the second.
        let mut keys = Vec::new();
        for bar in 0..8usize {
            let chord = prog[bar % 4];
            let s = bar as f64 * 4.0;
            if bar < 4 {
                for (i, &idx) in [0usize, 1, 2, 3, 2, 1, 2, 3].iter().enumerate() {
                    keys.push(Note {
                        start: s + i as f64 * 0.5,
                        len: 0.4,
                        key: chord[idx],
                        vel: if i % 2 == 0 { 0.75 } else { 0.55 },
                    });
                }
            } else {
                for &k in &chord {
                    keys.push(Note {
                        start: s,
                        len: 3.8,
                        key: k,
                        vel: 0.6,
                    });
                }
            }
        }
        let mut piano = Track::new("Grand Piano", TrackKind::Instrument(Instrument::Piano), 0);
        piano.fx.reverb.on = true;
        piano.fx.reverb.mix = 0.18;
        piano.clips.push(Clip {
            name: "Purple Rain Piano".into(),
            start: 0.0,
            len: 32.0,
            kind: ClipKind::Midi(keys),
        });

        // Second track: the lead guitar solo — the opening phrases of Prince's solo
        // over the two loops (string/fret positions from a solo transcription,
        // bends written as the pitch they bend to). (start, len, key) in beats.
        let guitar_line: [(f64, f64, u8); 39] = [
            // loop 1, Bb bar: long Bb, then the short answers
            (0.0, 1.8, 70),
            (2.0, 0.9, 70),
            // Gm bar: repeated answers, ending on the high bend
            (4.0, 0.45, 70),
            (4.5, 0.45, 65),
            (5.0, 0.45, 70),
            (5.5, 0.45, 65),
            (6.0, 0.45, 70),
            (6.5, 0.45, 65),
            (7.0, 0.45, 70),
            (7.5, 0.45, 87),
            // F bar: the big bent F held, then hammered repeats
            (8.0, 1.8, 89),
            (10.0, 0.45, 89),
            (10.5, 0.45, 89),
            (11.0, 0.45, 89),
            (11.5, 0.45, 86),
            // Eb bar: bend-release figure over the top
            (12.0, 0.9, 72),
            (13.0, 0.45, 70),
            (13.5, 0.45, 72),
            (14.0, 0.45, 70),
            (14.5, 0.45, 65),
            (15.0, 0.45, 65),
            (15.5, 0.45, 72),
            // loop 2, Bb bar: the bent F released and restruck
            (16.0, 1.8, 89),
            (18.0, 0.9, 89),
            // Gm bar
            (20.0, 0.9, 89),
            (22.0, 0.9, 89),
            (23.0, 0.45, 72),
            // F bar
            (24.0, 0.45, 89),
            (24.5, 0.45, 89),
            (25.0, 0.45, 70),
            (26.0, 0.45, 89),
            (27.0, 0.45, 86),
            // Eb bar: repeated bent Fs ringing out
            (28.0, 0.45, 89),
            (28.5, 0.45, 89),
            (29.0, 0.45, 89),
            (29.5, 0.45, 89),
            (30.0, 0.45, 89),
            (30.5, 0.45, 89),
            (31.0, 0.9, 89),
        ];
        let guitar_notes: Vec<Note> = guitar_line
            .iter()
            .map(|&(start, len, key)| Note {
                start,
                len,
                key,
                vel: 0.85,
            })
            .collect();
        let mut guitar = Track::new(
            "Guitar Solo",
            TrackKind::Instrument(Instrument::ShredGuitar),
            1,
        );
        guitar.fx.reverb.on = true;
        guitar.fx.reverb.mix = 0.3;
        guitar.fx.reverb.size = 0.6;
        guitar.fx.delay.on = true;
        guitar.fx.delay.time = 388.0; // dotted 16th at 58 bpm
        guitar.fx.delay.feedback = 0.35;
        guitar.fx.delay.mix = 0.22;
        guitar.clips.push(Clip {
            name: "Purple Rain Guitar Solo".into(),
            start: 0.0,
            len: 32.0,
            kind: ClipKind::Midi(guitar_notes),
        });

        // Third track: the rhythm guitar figure — clean chord hits on the beat and
        // the off-beat eighths of the second half of each bar.
        let mut rhythm_notes = Vec::new();
        for bar in 0..8usize {
            let chord = prog[bar % 4];
            let s = bar as f64 * 4.0;
            for (i, &off) in [0.0f64, 2.0, 2.5, 3.0, 3.5].iter().enumerate() {
                rhythm_notes.push(Note {
                    start: s + off,
                    len: 0.35,
                    key: chord[[0usize, 1, 2, 3, 2][i]] + 12,
                    vel: 0.5,
                });
            }
        }
        let mut rhythm = Track::new(
            "Rhythm Guitar",
            TrackKind::Instrument(Instrument::ElectricGuitar),
            2,
        );
        rhythm.fx.reverb.on = true;
        rhythm.fx.reverb.mix = 0.15;
        rhythm.clips.push(Clip {
            name: "Rhythm Figure".into(),
            start: 0.0,
            len: 32.0,
            kind: ClipKind::Midi(rhythm_notes),
        });

        // Chorus bass on the bar roots, and a dry 80s ballad beat
        // (kick on 1 and 3, snare on 2 and 4, hats on the eighths) throughout.
        let mut bass_notes = Vec::new();
        for bar in 0..8usize {
            let root = roots[bar % 4];
            let s = bar as f64 * 4.0;
            for off in [0.0, 2.0] {
                bass_notes.push(Note {
                    start: s + off,
                    len: 1.8,
                    key: root,
                    vel: if off == 0.0 { 0.85 } else { 0.75 },
                });
            }
        }
        let mut beat = Vec::new();
        for bar in 0..8usize {
            let b0 = bar as f64 * 4.0;
            for off in [0.0, 2.0] {
                beat.push(Note {
                    start: b0 + off,
                    len: 0.2,
                    key: 36,
                    vel: 0.95,
                });
            }
            for off in [1.0, 3.0] {
                beat.push(Note {
                    start: b0 + off,
                    len: 0.2,
                    key: 38,
                    vel: 0.85,
                });
            }
            for i in 0..8 {
                beat.push(Note {
                    start: b0 + i as f64 * 0.5,
                    len: 0.1,
                    key: 42,
                    vel: if i % 2 == 0 { 0.55 } else { 0.35 },
                });
            }
        }
        beat.push(Note {
            start: 0.0,
            len: 0.4,
            key: 49,
            vel: 0.7,
        }); // crash on the downbeat
        beat.push(Note {
            start: 16.0,
            len: 0.4,
            key: 49,
            vel: 0.6,
        }); // and again as the second solo loop starts
        let mut b = Track::new(
            "Chorus Bass",
            TrackKind::Instrument(Instrument::ChorusBass),
            3,
        );
        b.clips.push(Clip {
            name: "Bass".into(),
            start: 0.0,
            len: 32.0,
            kind: ClipKind::Midi(bass_notes),
        });
        let mut drums = Track::new("LM-1 Kit", TrackKind::Instrument(Instrument::Lm1Kit), 4);
        drums.clips.push(Clip {
            name: "Beat".into(),
            start: 0.0,
            len: 32.0,
            kind: ClipKind::Midi(beat),
        });

        Project {
            sr,
            bpm: 58.0,
            tracks: vec![piano, guitar, rhythm, b, drums],
            loop_region: None,
        }
    }
}
