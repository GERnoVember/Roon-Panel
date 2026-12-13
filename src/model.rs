#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlayState {
    Playing,
    Paused,
    Loading,
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub image_key: Option<String>,
    /// Länge in Sekunden (None bei Radio/Streams)
    pub length: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct ZoneInfo {
    pub id: String,
    pub name: String,
    pub state: PlayState,
    pub track: Option<Track>,
    pub seek: Option<f64>,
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

/// Nachrichten vom Hintergrund-Thread (Roon) an die Oberfläche.
pub enum Msg {
    Status(String),
    /// Core gefunden, aber die Erweiterung ist in Roon noch nicht freigegeben
    NeedsAuth(String),
    Reset,
    Zone(ZoneInfo),
    Removed(String),
    Seek(String, Option<f64>),
    Cover(String, Option<image::RgbaImage>),
}
