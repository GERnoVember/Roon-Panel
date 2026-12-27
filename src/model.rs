use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum PlayState {
    Playing,
    Paused,
    Loading,
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub image_key: Option<String>,
    /// Länge in Sekunden (None bei Radio/Streams)
    pub length: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VolKind {
    Number,
    Db,
    /// nur lauter/leiser, kein Wert
    Incremental,
}

/// Lautstärke eines Ausgangs
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutputVol {
    pub id: String,
    pub kind: VolKind,
    pub min: f64,
    pub max: f64,
    pub value: f64,
    pub step: f64,
    pub muted: bool,
}

impl OutputVol {
    pub fn frac(&self) -> f32 {
        if self.max > self.min {
            ((self.value - self.min) / (self.max - self.min)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    /// Wert für einen Anteil 0..1, auf die Schrittweite gerundet
    pub fn value_for(&self, frac: f32) -> f64 {
        let v = self.min + (self.max - self.min) * frac.clamp(0.0, 1.0) as f64;
        let step = if self.step > 0.0 { self.step } else { 1.0 };
        (self.min + ((v - self.min) / step).round() * step).clamp(self.min, self.max)
    }

    pub fn label_for(&self, value: f64) -> String {
        match self.kind {
            VolKind::Number => format!("{value:.0}"),
            VolKind::Db if self.step > 0.0 && self.step < 1.0 => format!("{value:.1} dB"),
            VolKind::Db => format!("{value:.0} dB"),
            VolKind::Incremental => String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ZoneInfo {
    pub id: String,
    pub name: String,
    pub state: PlayState,
    pub track: Option<Track>,
    pub seek: Option<f64>,
    /// Ausgänge mit regelbarer Lautstärke
    pub outputs: Vec<OutputVol>,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_play: bool,
    pub can_pause: bool,
}

impl ZoneInfo {
    /// Kennung des aktuellen Titels; ändert sich genau dann, wenn ein anderer Titel läuft.
    pub fn track_key(&self) -> Option<String> {
        self.track.as_ref().map(|t| {
            format!(
                "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
                self.id,
                t.title,
                t.artist,
                t.album,
                t.image_key.as_deref().unwrap_or("")
            )
        })
    }
}

/// Eintrag der Wiedergabeliste.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QueueEntry {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub length: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ctl {
    PlayPause,
    Prev,
    Next,
}

/// Anfragen von der Oberfläche an den Hintergrund-Thread.
/// Über den Web-App-Dienst werden sie als JSON übertragen (siehe `relay`).
#[derive(Debug, Serialize, Deserialize)]
pub enum Req {
    Cover(String),
    /// Zone, Aktion
    Control(String, Ctl),
    /// (Ausgang, absoluter Wert)
    Volume(Vec<(String, f64)>),
    /// Ausgänge, Schritte (+/-)
    VolumeStep(Vec<String>, i32),
    /// Ausgänge, stumm
    Mute(Vec<String>, bool),
    /// Bewertung des laufenden Titels lesen (internes Protokoll)
    ReadRating { zone: String, key: String, expect: crate::internal::Expect },
    /// Bewertung setzen (Some, halbe Sterne 1..=10) oder entfernen (None)
    SetRating { zone: String, key: String, expect: crate::internal::Expect, stars: Option<u8> },
    /// Die letzten gespielten Titel aus Roons Verlauf lesen (mit Bewertung)
    History(usize),
    /// EXPERIMENTELL: gespielte Titel aus der Wiedergabeliste der Zone (statt Verlauf)
    QueuePlayed(String, String, usize),
    /// EXPERIMENTELL: direkt zu einem Titel der Wiedergabeliste springen
    JumpQueue { zone: String, pos: (usize, usize), expect: crate::internal::Expect },
    /// Bewertung eines Titels aus dem Verlauf setzen (halbe Sterne 1..=10, None = entfernen)
    SetHistoryRating { library_id: i64, expect: crate::internal::Expect, stars: Option<u8> },
    /// Wiedergabeliste einer Zone abrufen
    Queue(String),
    /// Zone, Queue-Eintrag
    PlayFromHere(String, u64),
    /// Zone, Position im laufenden Titel (Sekunden, absolut)
    SeekTo(String, f64),
}

/// Formatiert Sekunden als m:ss bzw. h:mm:ss.
pub fn fmt_time(secs: f64) -> String {
    let t = secs.max(0.0) as u64;
    let (h, m, s) = (t / 3600, (t / 60) % 60, t % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Nachrichten vom Hintergrund-Thread (Roon) an die Oberfläche.
/// Über den Web-App-Dienst werden sie als JSON übertragen (siehe `relay`), außer `Cover`.
#[derive(Serialize, Deserialize)]
pub enum Msg {
    Status(String),
    /// Core gefunden, aber die Erweiterung ist in Roon noch nicht freigegeben
    NeedsAuth(String),
    Reset,
    Zone(ZoneInfo),
    Removed(String),
    Seek(String, Option<f64>),
    #[serde(skip)]
    Cover(String, Option<image::RgbaImage>),
    /// Zone, Ergebnis (Einträge oder Fehlertext)
    Queue(String, Result<Vec<QueueEntry>, String>),
    /// Bewertung für den Titel mit diesem Schlüssel
    Rating(String, Result<crate::internal::RatingState, String>),
    /// Gespielte Titel (neueste zuerst)
    History(Result<Vec<crate::internal::HistoryItem>, String>),
    /// Bewertung eines Verlaufs-Titels (Bibliotheks-ID)
    HistoryRating(i64, Result<crate::internal::RatingState, String>),
    /// EXPERIMENTELL: gespielte und kommende Titel des laufenden Eintrags der Wiedergabeliste
    ZoneQueue(String, Result<crate::internal::ZoneQueue, String>),
    /// EXPERIMENTELL: Ergebnis eines direkten Sprungs (true = Titel läuft)
    JumpQueue(crate::internal::Expect, Result<bool, String>),
}
