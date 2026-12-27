//! Demo-Modus ohne Roon: eine Fake-Zone, die alle 20 Sekunden den Titel wechselt.
use crate::model::{Ctl, OutputVol, PlayState, QueueEntry, Track, VolKind, ZoneInfo};

pub const DEMO_ZONE_ID: &str = "demo-zone";
const LEN: f64 = 20.0;

const TRACKS: &[(&str, &str, &str, [u8; 3], [u8; 3])] = &[
    ("Blue in Green", "Miles Davis", "Kind of Blue", [29, 53, 87], [69, 123, 157]),
    ("Teardrop", "Massive Attack", "Mezzanine", [61, 12, 2], [193, 68, 14]),
    (
        "Weit entfernt von allem, was ich je gekannt habe – ein sehr langer Titel",
        "Beispielband",
        "Langes Album",
        [27, 67, 50],
        [82, 183, 136],
    ),
    ("Roygbiv", "Boards of Canada", "Music Has the Right to Children", [60, 9, 108], [199, 125, 255]),
    ("Sakura", "坂本龍一", "Ryuichi Sakamoto: Playing the Piano", [90, 20, 40], [240, 150, 170]),
];

pub struct Demo {
    i: usize,
    seek: f64,
    paused: bool,
    volume: f64,
    muted: bool,
}

impl Default for Demo {
    fn default() -> Self {
        Self { i: 0, seek: 0.0, paused: false, volume: 40.0, muted: false }
    }
}

impl Demo {
    pub fn zone(&self) -> ZoneInfo {
        let (t, a, al, _, _) = TRACKS[self.i % TRACKS.len()];
        ZoneInfo {
            id: DEMO_ZONE_ID.into(),
            name: "Demo-Zone".into(),
            state: if self.paused { PlayState::Paused } else { PlayState::Playing },
            track: Some(Track {
                title: t.into(),
                artist: a.into(),
                album: al.into(),
                image_key: Some(format!("demo:{}", self.i % TRACKS.len())),
                length: Some(LEN),
            }),
            seek: Some(self.seek),
            outputs: vec![OutputVol {
                id: "demo-out".into(),
                kind: VolKind::Number,
                min: 0.0,
                max: 100.0,
                value: self.volume,
                step: 1.0,
                muted: self.muted,
            }],
            can_prev: true,
            can_next: true,
            can_play: true,
            can_pause: true,
        }
    }

    pub fn control(&mut self, c: Ctl) {
        match c {
            Ctl::PlayPause => self.paused = !self.paused,
            Ctl::Next => {
                self.i += 1;
                self.seek = 0.0;
            }
            Ctl::Prev => {
                if self.seek > 3.0 {
                    self.seek = 0.0;
                } else {
                    self.i = (self.i + TRACKS.len() - 1) % TRACKS.len();
                    self.seek = 0.0;
                }
            }
        }
    }

    pub fn set_volume(&mut self, v: f64) {
        self.volume = v.clamp(0.0, 100.0);
    }

    pub fn step_volume(&mut self, n: i32) {
        self.set_volume(self.volume + n as f64);
    }

    pub fn set_muted(&mut self, m: bool) {
        self.muted = m;
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    /// Wiedergabeliste ab dem aktuellen Titel.
    pub fn queue(&self) -> Vec<QueueEntry> {
        (0..TRACKS.len())
            .map(|k| {
                let n = self.i + k;
                let (t, a, ..) = TRACKS[n % TRACKS.len()];
                QueueEntry { id: n as u64, title: t.into(), artist: a.into(), length: Some(LEN) }
            })
            .collect()
    }

    /// Springt an eine Stelle im laufenden Titel (Sekunden).
    pub fn seek_to(&mut self, secs: f64) {
        self.seek = secs.clamp(0.0, LEN - 1.0);
    }

    /// Springt zu einem Eintrag der Wiedergabeliste.
    pub fn jump(&mut self, id: u64) {
        self.i = id as usize;
        self.seek = 0.0;
    }

    /// Eine Sekunde weiter. Liefert `true`, wenn ein neuer Titel beginnt.
    pub fn tick(&mut self) -> bool {
        if self.paused {
            return false;
        }
        self.seek += 1.0;
        if self.seek >= LEN {
            self.seek = 0.0;
            self.i += 1;
            return true;
        }
        false
    }
}

/// Erzeugt ein Farbverlaufs-Cover für den Demo-Modus.
pub fn cover(key: &str) -> Option<image::RgbaImage> {
    let n: usize = key.strip_prefix("demo:")?.parse().ok()?;
    let (_, _, _, c1, c2) = TRACKS[n % TRACKS.len()];
    let size = 240u32;
    Some(image::RgbaImage::from_fn(size, size, |x, y| {
        let t = (x + y) as f32 / (2 * size) as f32;
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t) as u8;
        // dezenter Ring in der Mitte
        let dx = x as f32 - 120.0;
        let dy = y as f32 - 120.0;
        let d = (dx * dx + dy * dy).sqrt();
        let ring = if (d - 60.0).abs() < 3.0 { 60 } else { 0 };
        image::Rgba([
            mix(c1[0], c2[0]).saturating_add(ring),
            mix(c1[1], c2[1]).saturating_add(ring),
            mix(c1[2], c2[2]).saturating_add(ring),
            255,
        ])
    }))
}
