//! Roon Panel Web: Hintergrunddienst, der die Verbindung zum Roon Core hält und
//! die Web-App (iPad, Android, jeder Browser im Heimnetz) ausliefert.
//!
//! Aufruf:
//!   roonpanel-web run [--port N] [--demo]  im Vordergrund starten (--demo: ohne Roon, mit Beispieldaten)
//!   roonpanel-web install [--port N]    als Windows-Dienst einrichten und starten
//!   roonpanel-web uninstall             Windows-Dienst entfernen
//!
//! Ohne Argument läuft das Programm als Windows-Dienst; per Doppelklick gestartet richtet es den Dienst
//! ein bzw. ersetzt eine vorhandene Installation (mit UAC-Rückfrage). Einstellungen und die Kopplung mit
//! Roon bleiben dabei erhalten.
//! Alle Einstellungen werden zur Laufzeit gelesen (config.json im Datenordner) oder automatisch
//! erkannt (der Core über Roons Netzwerksuche); im Programm selbst steht keine Adresse.

mod demo;
mod server;
#[cfg(windows)]
mod service;

use roon_nowplaying::roon::{self, Extension};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub const DEFAULT_PORT: u16 = 9410;

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Config {
    /// TCP-Port der Web-App
    pub port: u16,
    /// Adresse, an die gebunden wird; Standard: alle Netzwerkkarten
    pub bind: IpAddr,
}

impl Default for Config {
    fn default() -> Self {
        Self { port: DEFAULT_PORT, bind: IpAddr::V4(Ipv4Addr::UNSPECIFIED) }
    }
}

impl Config {
    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(dir.join("config.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join("config.json"), serde_json::to_string_pretty(self).unwrap_or_default())
    }
}

/// Datenordner: Kopplung mit Roon, Einstellungen, Log.
/// Windows: %ProgramData%\RoonPanelWeb; sonst $ROONPANEL_WEB_DIR oder ./roonpanel-web-data
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("ROONPANEL_WEB_DIR") {
        return PathBuf::from(d);
    }
    #[cfg(windows)]
    if let Some(pd) = std::env::var_os("ProgramData") {
        return PathBuf::from(pd).join("RoonPanelWeb");
    }
    PathBuf::from("roonpanel-web-data")
}

// ---------------------------------------------------------------------------
// Log

static LOG: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
static ECHO: OnceLock<bool> = OnceLock::new();

pub fn log(msg: &str) {
    let line = format!("{} {msg}", timestamp());
    if *ECHO.get().unwrap_or(&false) {
        eprintln!("{line}");
    }
    let Some(m) = LOG.get() else { return };
    let Ok(g) = m.lock() else { return };
    let Some(path) = g.as_ref() else { return };
    // Einfache Rotation: ab 1 MB wird die alte Datei zu log.old.txt
    if std::fs::metadata(path).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::rename(path, path.with_file_name("log.old.txt"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

fn timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    format!("{h:02}:{m:02}:{s:02} UTC")
}

fn init_log(dir: &Path, echo: bool) {
    let _ = std::fs::create_dir_all(dir);
    let _ = LOG.set(Mutex::new(Some(dir.join("log.txt"))));
    let _ = ECHO.set(echo);
    roon_nowplaying::log::set_sink(log);
}

// ---------------------------------------------------------------------------
// Dienst

/// Startet Roon-Anbindung und Webserver und läuft, bis `stop` fertig ist.
pub async fn serve(cfg: Config, dir: PathBuf, demo: bool, stop: impl std::future::Future<Output = ()> + Send + 'static) -> std::io::Result<()> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let shared = server::Shared::new(tx);
    let sh = shared.clone();
    let notify: roon::Notify = Arc::new(move |m| sh.on_msg(m));
    if demo {
        demo::spawn(notify, rx);
    } else {
        roon::spawn(
            notify,
            rx,
            dir.join("roon-pairing.json"),
            Extension { id: "local.roon.nowplaying.web".into(), name: "Now Playing Web".into(), cover_px: 640 },
        );
    }
    // Das Windows-Panel findet den Dienst per UDP-Suche im lokalen Netz
    tokio::spawn(roon_nowplaying::relay::discovery_responder(cfg.port));
    let addr = SocketAddr::new(cfg.bind, cfg.port);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    log(&format!("Roon Panel Web {} hört auf Port {}", env!("CARGO_PKG_VERSION"), cfg.port));
    // Beim Beenden nicht auf offene Verbindungen warten: die Live-Ereignisse der Seite (z. B. ein
    // offenes iPad) enden nie von selbst. Nach dem Stopp höchstens 2 s Zeit für laufende Anfragen.
    let (tx_stop, rx_stop) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        stop.await;
        let _ = tx_stop.send(true);
    });
    let mut rx1 = rx_stop.clone();
    let server = axum::serve(listener, server::router(shared)).with_graceful_shutdown(async move {
        let _ = rx1.wait_for(|v| *v).await;
    });
    let mut rx2 = rx_stop;
    tokio::select! {
        r = server => r,
        _ = async move {
            let _ = rx2.wait_for(|v| *v).await;
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        } => Ok(()),
    }
}

fn port_arg(args: &[String]) -> Option<u16> {
    let i = args.iter().position(|a| a == "--port")?;
    args.get(i + 1)?.parse().ok()
}

fn run_foreground(args: &[String]) -> i32 {
    let dir = data_dir();
    init_log(&dir, true);
    let mut cfg = Config::load(&dir);
    if let Some(p) = port_arg(args) {
        cfg.port = p;
    }
    eprintln!("Datenordner: {}", dir.display());
    eprintln!("Web-App: http://<Name dieses Rechners>:{}/  (Beenden mit Strg+C)", cfg.port);
    let rt = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("Fehler: {e}");
            return 1;
        }
    };
    let stop = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    let demo = args.iter().any(|a| a == "--demo");
    match rt.block_on(serve(cfg, dir, demo, stop)) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Fehler: {e}");
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("run") => run_foreground(&args),
        #[cfg(windows)]
        Some("install") => {
            let code = service::install(port_arg(&args));
            if args.iter().any(|a| a == "--pause") {
                service::pause();
            }
            code
        }
        #[cfg(windows)]
        Some("uninstall") => service::uninstall(),
        Some("-h" | "--help" | "help") => {
            eprintln!("{}", USAGE);
            0
        }
        #[cfg(windows)]
        None => match service::dispatch() {
            Ok(()) => 0,
            // Nicht vom Dienststeuerungs-Manager gestartet (z. B. Doppelklick): einrichten bzw. aktualisieren
            Err(_) => service::install_interactive(),
        },
        #[cfg(not(windows))]
        None => run_foreground(&args),
        Some(other) => {
            eprintln!("Unbekannter Befehl: {other}\n\n{USAGE}");
            2
        }
    };
    std::process::exit(code);
}

const USAGE: &str = "Roon Panel Web\n\n\
  roonpanel-web run [--port N] [--demo]  im Vordergrund starten (--demo: Beispieldaten ohne Roon)\n\
  roonpanel-web install [--port N]   als Windows-Dienst einrichten oder aktualisieren (als Administrator)\n\
  Doppelklick auf die EXE           dasselbe, mit Rückfrage nach Administratorrechten\n\
  roonpanel-web uninstall            Windows-Dienst entfernen (als Administrator)";
