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

    /// Original dark dembow demo as the starter song (F minor, 94 bpm, 8 bars,
    /// loops cleanly): Fm - Db - Ab - Eb, dry and tight, with a syncopated hook —
    /// dembow drums first, sub bass locked to the kick, a pulsing night arpeggio
    /// and a syncopated lead hook riding the dembow accents.
    pub fn demo(sr: f32) -> Self {
        let chords: [[u8; 4]; 4] = [
            [53, 56, 60, 65], // Fm: F3 Ab3 C4 F4
            [49, 53, 56, 61], // Db: Db3 F3 Ab3 Db4
            [56, 60, 63, 68], // Ab: Ab3 C4 Eb4 Ab4
            [51, 55, 58, 63], // Eb: Eb3 G3 Bb3 Eb4
        ];
        let roots: [u8; 4] = [29, 37, 32, 39]; // F1 Db2 Ab1 Eb2

        // Dembow: kick on every beat, snare on the 3-3-2 syncopation, hats on eighths.
        let mut beat = Vec::new();
        for bar in 0..8usize {
            let b0 = bar as f64 * 4.0;
            for i in 0..4 {
                beat.push(Note {
                    start: b0 + i as f64,
                    len: 0.2,
                    key: 36,
                    vel: if i % 2 == 0 { 0.95 } else { 0.8 },
                });
            }
            for off in [0.75, 1.5, 2.75, 3.5] {
                beat.push(Note {
                    start: b0 + off,
                    len: 0.15,
                    key: 38,
                    vel: 0.8,
                });
            }
            for i in 0..8 {
                beat.push(Note {
                    start: b0 + i as f64 * 0.5,
                    len: 0.1,
                    key: 42,
                    vel: if i % 2 == 0 { 0.5 } else { 0.3 },
                });
            }
            // 16th hat fill leading into the next bar on odd bars
            if bar % 2 == 1 {
                for off in [3.25, 3.75] {
                    beat.push(Note {
                        start: b0 + off,
                        len: 0.08,
                        key: 42,
                        vel: 0.35,
                    });
                }
            }
        }
        beat.push(Note {
            start: 0.0,
            len: 0.4,
            key: 49,
            vel: 0.6,
        });
        beat.push(Note {
            start: 16.0,
            len: 0.4,
            key: 49,
            vel: 0.55,
        });
        let mut drums = Track::new("Dembow Kit", TrackKind::Instrument(Instrument::Lm1Kit), 0);
        drums.volume = 0.75;
        drums.clips.push(Clip {
            name: "Dembow".into(),
            start: 0.0,
            len: 32.0,
            kind: ClipKind::Midi(beat),
        });

        // Bass: root locked on the kick, then pushing off the beat.
        let mut bass_notes = Vec::new();
        for bar in 0..8usize {
            let root = roots[bar % 4];
            let s = bar as f64 * 4.0;
            let hits: [(f64, f64, f32); 4] = [(0.0, 1.0, 0.9), (1.5, 0.6, 0.7), (2.0, 0.7, 0.8), (3.5, 0.4, 0.65)];
            for &(off, len, vel) in &hits {
                bass_notes.push(Note {
                    start: s + off,
                    len,
                    key: root,
                    vel,
                });
            }
        }
        let mut bass = Track::new("Sub Bass", TrackKind::Instrument(Instrument::ChorusBass), 1);
        bass.volume = 0.7;
        bass.clips.push(Clip {
            name: "Bass".into(),
            start: 0.0,
            len: 32.0,
            kind: ClipKind::Midi(bass_notes),
        });

        // Synth-like arpeggio: constant eighths, short and pulsing (80s feel).
        let pattern = [0usize, 1, 2, 3, 2, 1, 2, 3];
        let mut arp = Vec::new();
        for bar in 0..8usize {
            let chord = chords[bar % 4];
            let s = bar as f64 * 4.0;
            for (i, &idx) in pattern.iter().enumerate() {
                arp.push(Note {
                    start: s + i as f64 * 0.5,
                    len: 0.4,
                    key: chord[idx],
                    vel: if i % 2 == 0 { 0.5 } else { 0.35 },
                });
            }
        }
        let mut arpeggio = Track::new(
            "Night Arp",
            TrackKind::Instrument(Instrument::ElectricGuitar),
            2,
        );
        arpeggio.volume = 0.45;
        arpeggio.fx.reverb.on = true;
        arpeggio.fx.reverb.mix = 0.08; // dry: no church
        arpeggio.fx.reverb.size = 0.3;
        arpeggio.fx.delay.on = true;
        arpeggio.fx.delay.time = 479.0; // dotted eighth at 94 bpm
        arpeggio.fx.delay.feedback = 0.3;
        arpeggio.fx.delay.mix = 0.2;
        arpeggio.clips.push(Clip {
            name: "Arp".into(),
            start: 0.0,
            len: 32.0,
            kind: ClipKind::Midi(arp),
        });

        // Lead hook: syncopated, riding the dembow accents. (start, len, key)
        let line: &[(f64, f64, u8)] = &[
            // Fm
            (0.0, 0.5, 72),
            (0.75, 0.5, 75),
            (1.5, 1.0, 77),
            (3.0, 0.5, 75),
            // Db
            (4.0, 0.5, 73),
            (4.75, 0.5, 72),
            (5.5, 1.0, 68),
            (7.0, 0.5, 70),
            // Ab
            (8.0, 0.5, 72),
            (8.75, 0.5, 75),
            (9.5, 1.5, 80),
            (11.5, 0.5, 77),
            // Eb
            (12.0, 0.5, 75),
            (12.75, 0.5, 74),
            (13.5, 1.0, 70),
            (15.0, 0.5, 67),
            // Fm, higher
            (16.0, 0.5, 72),
            (16.75, 0.5, 75),
            (17.5, 1.0, 77),
            (18.75, 0.5, 80),
            (19.5, 0.5, 77),
            // Db
            (20.0, 0.5, 73),
            (20.75, 0.5, 72),
            (21.5, 1.0, 68),
            (23.0, 0.5, 73),
            // Ab
            (24.0, 0.5, 72),
            (24.75, 0.5, 75),
            (25.5, 1.0, 80),
            (27.0, 0.5, 77),
            (27.5, 0.5, 75),
            // Eb: falls and rests on the loop
            (28.0, 1.0, 75),
            (29.5, 0.5, 74),
            (30.0, 2.0, 70),
        ];
        let lead_notes: Vec<Note> = line
            .iter()
            .map(|&(start, len, key)| Note {
                start,
                len,
                key,
                vel: 0.75,
            })
            .collect();
        let mut lead = Track::new(
            "Dark Lead",
            TrackKind::Instrument(Instrument::ShredGuitar),
            3,
        );
        lead.volume = 0.55;
        lead.fx.reverb.on = true;
        lead.fx.reverb.mix = 0.1;
        lead.fx.reverb.size = 0.35;
        lead.fx.delay.on = true;
        lead.fx.delay.time = 479.0;
        lead.fx.delay.feedback = 0.35;
        lead.fx.delay.mix = 0.25;
        lead.clips.push(Clip {
            name: "Hook".into(),
            start: 0.0,
            len: 32.0,
            kind: ClipKind::Midi(lead_notes),
        });

        Project {
            sr,
            bpm: 94.0,
            tracks: vec![drums, bass, arpeggio, lead],
            loop_region: None,
        }
    }

    /// Alias kept under the name of the original snippet this demo came from.
    pub fn demo_dembow(sr: f32) -> Self {
        Self::demo(sr)
    }
}
