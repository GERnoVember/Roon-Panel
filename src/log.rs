//! Einfacher Log-Hook: die jeweilige Oberfläche (Windows, Android) setzt das Ziel.
use std::sync::OnceLock;

type Sink = Box<dyn Fn(&str) + Send + Sync>;
static SINK: OnceLock<Sink> = OnceLock::new();

/// Ziel für Log-Zeilen setzen (nur der erste Aufruf zählt).
pub fn set_sink(f: impl Fn(&str) + Send + Sync + 'static) {
    let _ = SINK.set(Box::new(f));
}

pub fn log(msg: &str) {
    if let Some(f) = SINK.get() {
        f(msg);
    }
}
