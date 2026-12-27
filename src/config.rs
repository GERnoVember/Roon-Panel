use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    /// Nur beim Start eines neuen Titels kurz einblenden
    Toast,
    /// Dauerhaft anzeigen
    Persistent,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
    Center,
}

impl Corner {
    pub const ALL: [(Corner, &'static str); 7] = [
        (Corner::TopLeft, "Oben links"),
        (Corner::TopCenter, "Oben Mitte"),
        (Corner::TopRight, "Oben rechts"),
        (Corner::BottomLeft, "Unten links"),
        (Corner::BottomCenter, "Unten Mitte"),
        (Corner::BottomRight, "Unten rechts"),
        (Corner::Center, "Bildschirmmitte"),
    ];
    /// -1 links, 0 Mitte, 1 rechts
    pub fn h(self) -> i32 {
        match self {
            Corner::TopLeft | Corner::BottomLeft => -1,
            Corner::TopRight | Corner::BottomRight => 1,
            _ => 0,
        }
    }
    /// -1 oben, 0 Mitte, 1 unten
    pub fn v(self) -> i32 {
        match self {
            Corner::TopLeft | Corner::TopCenter | Corner::TopRight => -1,
            Corner::BottomLeft | Corner::BottomCenter | Corner::BottomRight => 1,
            Corner::Center => 0,
        }
    }
}

/// Woher das Panel seine Daten bekommt
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    /// Eigene Verbindung zum Roon Core (eigene Freigabe in Roon)
    #[default]
    Direct,
    /// Über den Web-App-Dienst (nur dessen Freigabe in Roon nötig)
    Service,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    pub corner: Corner,
    /// Abstand der Karte zum Bildschirmrand in (logischen) Pixeln
    pub margin: i32,
    /// Gerätename des Monitors (z. B. "\\.\DISPLAY2"); None = Hauptmonitor
    pub monitor: Option<String>,
    pub toast_seconds: u32,
    /// Name der Zone; None = automatisch (die gerade spielende)
    pub zone: Option<String>,
    pub show_progress: bool,
    pub hide_when_paused: bool,
    /// Größe in Prozent (zusätzlich zur Windows-Skalierung)
    pub size_percent: u32,
    /// Tastenkürzel, z. B. "Ctrl+Alt+N"
    pub hotkey: String,
    /// Direkt mit Roon oder über den Web-App-Dienst
    pub source: Source,
    /// Adresse des Web-App-Dienstes ("rechner" oder "rechner:port"); leer = im Netz suchen
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_address: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Toast,
            corner: Corner::BottomRight,
            margin: 24,
            monitor: None,
            toast_seconds: 7,
            zone: None,
            show_progress: true,
            hide_when_paused: false,
            size_percent: 100,
            hotkey: "Ctrl+Alt+N".into(),
            source: Source::Direct,
            service_address: None,
        }
    }
}

impl Config {
    /// Lädt die Einstellungen. Zweiter Rückgabewert: ob die Datei schon existierte.
    pub fn load(path: &Path) -> (Self, bool) {
        match std::fs::read_to_string(path) {
            Ok(s) => (serde_json::from_str(&s).unwrap_or_default(), true),
            Err(_) => (Self::default(), false),
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self).unwrap_or_default())
    }
}
