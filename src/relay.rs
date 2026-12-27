//! Verbindung über den Web-App-Dienst statt direkt mit Roon.
//!
//! Der Dienst (`web/`) hält die einzige Verbindung zum Roon Core. Das Windows-Panel kann sich
//! wahlweise mit ihm verbinden, dann braucht es in Roon nur die Freigabe des Dienstes.
//!
//! Schnittstelle (HTTP am Port des Dienstes):
//! - `GET /panel/events`  Server-Sent Events, Ereignis `msg`, Daten = [`Msg`] als JSON (ohne Cover).
//!                        Zuerst ein Schnappschuss (Status, Reset, je Zone ihr letzter Stand).
//! - `POST /panel/req`    [`Req`] als JSON; 204 bei Erfolg, 400 bei unlesbarem Inhalt.
//! - `GET /cover?k=…`     Cover als JPEG.
//!
//! Suche im Netz: Das Panel schickt per UDP-Broadcast an Port [`DISCOVERY_PORT`] den Text
//! [`DISCOVERY_QUERY`]; der Dienst antwortet mit JSON `{service, version, port, proto}`.
//! Die gefundene Adresse wird nirgends gespeichert. Wer die Suche nicht nutzen kann, trägt
//! in der `config.json` des Panels `service_address` ein (z. B. `rechnername:9410`).

use crate::model::{Msg, Req};
use crate::roon::Notify;
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpStream, UdpSocket, lookup_host};
use tokio::sync::mpsc::UnboundedReceiver;

/// UDP-Port der Suche (gleiche Zahl wie der Standard-HTTP-Port des Dienstes)
pub const DISCOVERY_PORT: u16 = 9410;
/// Anfrage der Suche
pub const DISCOVERY_QUERY: &[u8] = b"ROONPANEL-DISCOVER";
/// Version dieser Schnittstelle; ändert sich nur bei inkompatiblen Änderungen
pub const PROTO: u32 = 1;

/// Antwort des Dienstes auf die Suche
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DiscoveryReply {
    pub service: String,
    pub version: String,
    pub port: u16,
    pub proto: u32,
}

/// Nachricht als JSON für `/panel/events`; `None` für Cover (die holt das Panel über `/cover`).
pub fn msg_json(m: &Msg) -> Option<String> {
    if matches!(m, Msg::Cover(..)) {
        return None;
    }
    serde_json::to_string(m).ok()
}

/// Anfrage aus dem Inhalt von `POST /panel/req`
pub fn req_from_json(s: &str) -> Result<Req, String> {
    serde_json::from_str(s).map_err(|e| format!("unlesbare Anfrage: {e}"))
}

/// Für den Dienst: beantwortet die Suche des Panels im lokalen Netz. Läuft endlos.
pub async fn discovery_responder(http_port: u16) {
    let sock = match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT)).await {
        Ok(s) => s,
        Err(e) => {
            crate::log::log(&format!("Suche für das Panel nicht verfügbar (UDP {DISCOVERY_PORT}): {e}"));
            return;
        }
    };
    let reply = serde_json::to_vec(&DiscoveryReply {
        service: "roonpanel-web".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        port: http_port,
        proto: PROTO,
    })
    .unwrap_or_default();
    let mut buf = [0u8; 64];
    loop {
        match sock.recv_from(&mut buf).await {
            Ok((n, from)) if buf[..n].starts_with(DISCOVERY_QUERY) => {
                let _ = sock.send_to(&reply, from).await;
            }
            Ok(_) => {}
            Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
}

/// Sucht den Dienst per UDP-Broadcast. Liefert die HTTP-Adresse des ersten passenden Dienstes.
pub async fn discover(timeout: Duration) -> Option<SocketAddr> {
    let sock = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await.ok()?;
    sock.set_broadcast(true).ok()?;
    let mut buf = [0u8; 512];
    let deadline = tokio::time::Instant::now() + timeout;
    for _ in 0..3 {
        let _ = sock.send_to(DISCOVERY_QUERY, (Ipv4Addr::BROADCAST, DISCOVERY_PORT)).await;
        let round = (tokio::time::Instant::now() + Duration::from_millis(700)).min(deadline);
        while let Ok(Ok((n, from))) = tokio::time::timeout_at(round, sock.recv_from(&mut buf)).await {
            if let Ok(r) = serde_json::from_slice::<DiscoveryReply>(&buf[..n]) {
                if r.service == "roonpanel-web" && r.proto == PROTO {
                    return Some(SocketAddr::new(from.ip(), r.port));
                }
                crate::log::log(&format!("Dienst {} Version {} passt nicht (Schnittstelle {})", from.ip(), r.version, r.proto));
            }
        }
        if tokio::time::Instant::now() >= deadline {
            break;
        }
    }
    None
}

/// Für das Panel: statt `roon::spawn` – alle Anfragen gehen an den Dienst, alle Nachrichten
/// kommen von dort. `manual` = Adresse aus der Einstellung `service_address` (sonst Suche).
pub fn spawn_client(notify: Notify, req_rx: UnboundedReceiver<Req>, manual: Option<String>, cover_px: u32) {
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                notify(Msg::Status(format!("Interner Fehler: {e}")));
                return;
            }
        };
        rt.block_on(client(notify, req_rx, manual, cover_px));
    });
}

async fn resolve(manual: &Option<String>) -> Option<SocketAddr> {
    match manual.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(m) => {
            let with_port = if m.contains(':') { m.to_string() } else { format!("{m}:{DISCOVERY_PORT}") };
            lookup_host(with_port).await.ok()?.next()
        }
        None => discover(Duration::from_secs(3)).await,
    }
}

async fn client(notify: Notify, mut req_rx: UnboundedReceiver<Req>, manual: Option<String>, cover_px: u32) {
    let mut announced_missing = false;
    loop {
        notify(Msg::Status("Suche Web-App-Dienst …".into()));
        let Some(addr) = resolve(&manual).await else {
            if !announced_missing {
                crate::log::log("Web-App-Dienst nicht gefunden – neuer Versuch alle 10 Sekunden");
                announced_missing = true;
            }
            notify(Msg::Status("Web-App-Dienst nicht gefunden".into()));
            idle(&notify, &mut req_rx, Duration::from_secs(10)).await;
            continue;
        };
        announced_missing = false;
        let mut lines = match open_events(addr).await {
            Ok(l) => l,
            Err(e) => {
                crate::log::log(&format!("Web-App-Dienst: Verbindung fehlgeschlagen: {e}"));
                notify(Msg::Status("Web-App-Dienst nicht erreichbar".into()));
                idle(&notify, &mut req_rx, Duration::from_secs(5)).await;
                continue;
            }
        };
        crate::log::log(&format!("Mit dem Web-App-Dienst verbunden (Port {})", addr.port()));
        let mut data = String::new();
        // außerhalb der Schleife: read_line hängt Teildaten an, wenn select! den anderen Zweig wählt
        let mut line = String::new();
        loop {
            tokio::select! {
                r = lines.read_line(&mut line) => {
                    match r {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    if !line.ends_with('\n') {
                        continue;
                    }
                    let l = std::mem::take(&mut line);
                    let l = l.trim_end_matches(['\r', '\n']);
                    if l.is_empty() {
                        if !data.is_empty() {
                            match serde_json::from_str::<Msg>(&data) {
                                Ok(m) => notify(m),
                                Err(e) => crate::log::log(&format!("Web-App-Dienst: unbekannte Nachricht ({e})")),
                            }
                            data.clear();
                        }
                    } else if let Some(d) = l.strip_prefix("data:") {
                        if !data.is_empty() {
                            data.push('\n');
                        }
                        data.push_str(d.strip_prefix(' ').unwrap_or(d));
                    }
                }
                req = req_rx.recv() => {
                    let Some(req) = req else { return };
                    let notify = notify.clone();
                    tokio::spawn(async move { forward(addr, req, &notify, cover_px).await });
                }
            }
        }
        crate::log::log("Verbindung zum Web-App-Dienst getrennt");
        notify(Msg::Reset);
        notify(Msg::Status("Verbindung zum Web-App-Dienst getrennt".into()));
        idle(&notify, &mut req_rx, Duration::from_secs(3)).await;
    }
}

/// Wartet; Anfragen in dieser Zeit werden mit einem Fehler beantwortet, damit nichts hängt.
async fn idle(notify: &Notify, req_rx: &mut UnboundedReceiver<Req>, d: Duration) {
    let until = tokio::time::Instant::now() + d;
    while let Ok(Some(req)) = tokio::time::timeout_at(until, req_rx.recv()).await {
        fail(notify, req, "keine Verbindung zum Web-App-Dienst");
    }
}

fn fail(notify: &Notify, req: Req, e: &str) {
    let e = e.to_string();
    match req {
        Req::Cover(k) => notify(Msg::Cover(k, None)),
        Req::ReadRating { key, .. } | Req::SetRating { key, .. } => notify(Msg::Rating(key, Err(e))),
        Req::History(_) => notify(Msg::History(Err(e))),
        Req::QueuePlayed(zone, ..) => notify(Msg::ZoneQueue(zone, Err(e))),
        Req::JumpQueue { expect, .. } => notify(Msg::JumpQueue(expect, Err(e))),
        Req::SetHistoryRating { library_id, .. } => notify(Msg::HistoryRating(library_id, Err(e))),
        Req::Queue(zone) => notify(Msg::Queue(zone, Err(e))),
        Req::Control(..) | Req::Volume(_) | Req::VolumeStep(..) | Req::Mute(..) | Req::PlayFromHere(..) | Req::SeekTo(..) => {}
    }
}

async fn forward(addr: SocketAddr, req: Req, notify: &Notify, cover_px: u32) {
    if let Req::Cover(key) = req {
        let img = fetch_cover(addr, &key, cover_px).await;
        if img.is_none() {
            crate::log::log(&format!("Cover nicht geladen: {key}"));
        }
        notify(Msg::Cover(key, img));
        return;
    }
    let body = match serde_json::to_string(&req) {
        Ok(b) => b,
        Err(e) => return fail(notify, req, &format!("Anfrage nicht übertragbar: {e}")),
    };
    if let Err(e) = http(addr, "POST", "/panel/req", Some(&body)).await.and_then(|(code, _)| {
        if (200..300).contains(&code) { Ok(()) } else { Err(format!("Dienst antwortet {code}")) }
    }) {
        crate::log::log(&format!("Web-App-Dienst: Anfrage fehlgeschlagen: {e}"));
        fail(notify, req, &e);
    }
}

async fn fetch_cover(addr: SocketAddr, key: &str, px: u32) -> Option<image::RgbaImage> {
    let (code, body) = http(addr, "GET", &format!("/cover?k={}", pct(key)), None).await.ok()?;
    if code != 200 {
        return None;
    }
    let img = image::load_from_memory(&body).ok()?.to_rgba8();
    if px > 0 && (img.width() > px || img.height() > px) {
        let (w, h) = (img.width() as f32, img.height() as f32);
        let f = px as f32 / w.max(h);
        let (nw, nh) = (((w * f).round() as u32).max(1), ((h * f).round() as u32).max(1));
        return Some(image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle));
    }
    Some(img)
}

fn pct(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// Einfache HTTP/1.0-Anfrage (ohne Chunked-Kodierung): (Statuscode, Inhalt)
async fn http(addr: SocketAddr, method: &str, path: &str, body: Option<&str>) -> Result<(u16, Vec<u8>), String> {
    let fut = async {
        let mut s = TcpStream::connect(addr).await.map_err(|e| e.to_string())?;
        let mut req = format!("{method} {path} HTTP/1.0\r\nHost: {addr}\r\nConnection: close\r\n");
        if let Some(b) = body {
            req.push_str(&format!("Content-Type: application/json\r\nContent-Length: {}\r\n", b.len()));
        }
        req.push_str("\r\n");
        if let Some(b) = body {
            req.push_str(b);
        }
        s.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).await.map_err(|e| e.to_string())?;
        let end = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("unvollständige Antwort")?;
        let head = String::from_utf8_lossy(&raw[..end]).to_string();
        let code = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).ok_or("ungültige Antwort")?;
        Ok::<_, String>((code, raw[end + 4..].to_vec()))
    };
    tokio::time::timeout(Duration::from_secs(20), fut).await.map_err(|_| "Zeitüberschreitung".to_string())?
}

/// Öffnet `/panel/events` und liefert den Ereignisstrom nach den Kopfzeilen
async fn open_events(addr: SocketAddr) -> Result<BufReader<TcpStream>, String> {
    let mut s = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(addr))
        .await
        .map_err(|_| "Zeitüberschreitung".to_string())?
        .map_err(|e| e.to_string())?;
    let req = format!("GET /panel/events HTTP/1.0\r\nHost: {addr}\r\nAccept: text/event-stream\r\n\r\n");
    s.write_all(req.as_bytes()).await.map_err(|e| e.to_string())?;
    let mut r = BufReader::new(s);
    let mut status = String::new();
    tokio::time::timeout(Duration::from_secs(5), r.read_line(&mut status))
        .await
        .map_err(|_| "keine Antwort".to_string())?
        .map_err(|e| e.to_string())?;
    let code: u16 = status.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    if code != 200 {
        return Err(format!("Dienst antwortet {code} (zu alte Version?)"));
    }
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).await.map_err(|e| e.to_string())? == 0 {
            return Err("Verbindung beendet".into());
        }
        if h.trim().is_empty() {
            return Ok(r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::internal::{Expect, RatingState};
    use crate::model::{PlayState, ZoneInfo};

    #[test]
    fn roundtrip() {
        let z = ZoneInfo {
            id: "z".into(),
            name: "Zone".into(),
            state: PlayState::Playing,
            track: None,
            seek: Some(1.5),
            outputs: vec![],
            can_prev: true,
            can_next: true,
            can_play: false,
            can_pause: true,
        };
        let j = msg_json(&Msg::Zone(z)).unwrap();
        assert!(matches!(serde_json::from_str::<Msg>(&j).unwrap(), Msg::Zone(z) if z.name == "Zone"));
        let j = msg_json(&Msg::Rating("k".into(), Ok(RatingState::NotInLibrary(Some("TIDAL"))))).unwrap();
        assert!(matches!(serde_json::from_str::<Msg>(&j).unwrap(), Msg::Rating(_, Ok(RatingState::NotInLibrary(Some("TIDAL"))))));
        assert!(msg_json(&Msg::Cover("k".into(), None)).is_none());
        let r = Req::SetRating { zone: "z".into(), key: "k".into(), expect: Expect { title: "T".into(), length: Some(3.0) }, stars: Some(7) };
        let back = req_from_json(&serde_json::to_string(&r).unwrap()).unwrap();
        assert!(matches!(back, Req::SetRating { stars: Some(7), .. }));
        assert_eq!(pct("a b/ä"), "a%20b%2F%C3%A4");
    }
}
