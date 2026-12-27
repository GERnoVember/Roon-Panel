//! HTTP-Teil: liefert die Seite aus, schickt Ereignisse per Server-Sent Events
//! und nimmt Befehle als JSON entgegen.
//!
//! - `GET /`            Seite (index.html, app.js, style.css, Manifest, Icons)
//! - `GET /events`      Live-Ereignisse (zuerst ein Schnappschuss `hello`)
//! - `GET /cover?k=…`   Cover als JPEG
//! - `POST /api`        Befehl, z. B. `{"cmd":"control","zone":"…","action":"next"}`
//!
//! Für das Windows-Panel (Modus „über Roon Panel Web“, Format aus `roon_nowplaying::relay`):
//! - `GET /panel/events` Nachrichten des Kerns als JSON (Ereignis `msg`), zuerst ein Schnappschuss
//! - `POST /panel/req`   Anfrage an den Kern als JSON

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use futures_util::stream::{self, Stream, StreamExt};
use roon_nowplaying::internal::{Expect, HistoryItem, RatingState, ZoneQueue};
use roon_nowplaying::model::{Ctl, Msg, PlayState, QueueEntry, Req, VolKind, ZoneInfo};
use roon_nowplaying::relay;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, mpsc::UnboundedSender, oneshot};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;

/// So viele Cover bleiben im Speicher
const COVER_CACHE: usize = 64;
/// Eine gelesene Bewertung gilt so lange, bevor sie neu gelesen wird
const RATING_FRESH: Duration = Duration::from_secs(20);

#[derive(Clone, Debug)]
pub struct Ev {
    pub name: &'static str,
    pub data: String,
}

#[derive(Default)]
struct Snapshot {
    status: String,
    needs_auth: Option<String>,
    zones: BTreeMap<String, Value>,
    /// Bewertung je Titelschlüssel: (Wert, Streaminganbieter, Zeitpunkt)
    ratings: HashMap<String, (i32, Option<String>, Instant)>,
}

type CoverWaiter = oneshot::Sender<Option<Arc<Vec<u8>>>>;

#[derive(Default)]
struct Covers {
    map: HashMap<String, Arc<Vec<u8>>>,
    order: VecDeque<String>,
    waiting: HashMap<String, Vec<CoverWaiter>>,
}

/// Letzter Stand für ein neu verbundenes Panel (JSON im Format von `relay::msg_json`)
#[derive(Default)]
struct PanelSnap {
    status: Option<String>,
    needs_auth: Option<String>,
    zones: BTreeMap<String, String>,
}

pub struct Shared {
    req: UnboundedSender<Req>,
    events: broadcast::Sender<Ev>,
    /// Nachrichten für das Windows-Panel (getrennt von denen der Seite)
    panel: broadcast::Sender<String>,
    panel_snap: Mutex<PanelSnap>,
    snap: Mutex<Snapshot>,
    covers: Mutex<Covers>,
}

impl Shared {
    pub fn new(req: UnboundedSender<Req>) -> Arc<Self> {
        let (events, _) = broadcast::channel(256);
        let (panel, _) = broadcast::channel(256);
        Arc::new(Self {
            req,
            events,
            panel,
            panel_snap: Mutex::new(PanelSnap::default()),
            snap: Mutex::new(Snapshot::default()),
            covers: Mutex::new(Covers::default()),
        })
    }

    fn emit(&self, name: &'static str, data: Value) {
        let _ = self.events.send(Ev { name, data: data.to_string() });
    }

    fn send(&self, r: Req) {
        let _ = self.req.send(r);
    }

    /// Nachricht aus der Roon-Anbindung verarbeiten (läuft auf deren Threads)
    pub fn on_msg(&self, m: Msg) {
        if let Some(j) = relay::msg_json(&m) {
            if let Ok(mut g) = self.panel_snap.lock() {
                match &m {
                    Msg::Status(_) => {
                        g.status = Some(j.clone());
                        g.needs_auth = None;
                    }
                    Msg::NeedsAuth(_) => g.needs_auth = Some(j.clone()),
                    Msg::Reset => g.zones.clear(),
                    Msg::Zone(z) => {
                        g.needs_auth = None;
                        g.zones.insert(z.id.clone(), j.clone());
                    }
                    Msg::Removed(id) => {
                        g.zones.remove(id);
                    }
                    _ => {}
                }
            }
            let _ = self.panel.send(j);
        }
        match m {
            Msg::Status(s) => {
                if let Ok(mut g) = self.snap.lock() {
                    g.status = s.clone();
                    if s.starts_with("Verbunden") {
                        g.needs_auth = None;
                    }
                }
                self.emit("status", json!({ "text": s }));
            }
            Msg::NeedsAuth(name) => {
                if let Ok(mut g) = self.snap.lock() {
                    g.needs_auth = Some(name.clone());
                }
                self.emit("needs_auth", json!({ "core": name }));
            }
            Msg::Reset => {
                if let Ok(mut g) = self.snap.lock() {
                    g.zones.clear();
                }
                self.emit("reset", json!({}));
            }
            Msg::Zone(z) => {
                let v = zone_json(&z);
                if let Ok(mut g) = self.snap.lock() {
                    g.needs_auth = None;
                    g.zones.insert(z.id.clone(), v.clone());
                }
                self.emit("zone", v);
            }
            Msg::Removed(id) => {
                if let Ok(mut g) = self.snap.lock() {
                    g.zones.remove(&id);
                }
                self.emit("removed", json!({ "id": id }));
            }
            Msg::Seek(zone, seek) => {
                if let Ok(mut g) = self.snap.lock() {
                    if let Some(z) = g.zones.get_mut(&zone) {
                        z["seek"] = json!(seek);
                    }
                }
                self.emit("seek", json!({ "zone": zone, "seek": seek }));
            }
            Msg::Cover(key, img) => {
                let jpeg = img.and_then(|i| encode_jpeg(i)).map(Arc::new);
                let waiters = match self.covers.lock() {
                    Ok(mut c) => {
                        if let Some(j) = &jpeg {
                            if !c.map.contains_key(&key) {
                                c.order.push_back(key.clone());
                                while c.order.len() > COVER_CACHE {
                                    if let Some(old) = c.order.pop_front() {
                                        c.map.remove(&old);
                                    }
                                }
                            }
                            c.map.insert(key.clone(), j.clone());
                        }
                        c.waiting.remove(&key).unwrap_or_default()
                    }
                    Err(_) => Vec::new(),
                };
                for w in waiters {
                    let _ = w.send(jpeg.clone());
                }
            }
            Msg::Queue(zone, res) => {
                let v = match res {
                    Ok(q) => json!({ "zone": zone, "items": queue_json(&q) }),
                    Err(e) => json!({ "zone": zone, "error": e }),
                };
                self.emit("queue", v);
            }
            Msg::Rating(key, res) => {
                let (stars, err) = match &res {
                    Ok(r) => (rating_int(&Some(*r)), None),
                    Err(e) => (-2, Some(e.clone())),
                };
                let source = match &res {
                    Ok(RatingState::NotInLibrary(src)) => src.map(str::to_string),
                    _ => None,
                };
                if let Ok(mut g) = self.snap.lock() {
                    if err.is_none() {
                        g.ratings.insert(key.clone(), (stars, source.clone(), Instant::now()));
                    } else {
                        g.ratings.remove(&key);
                    }
                    // nicht endlos wachsen lassen
                    if g.ratings.len() > 200 {
                        let cutoff = Instant::now() - Duration::from_secs(3600);
                        g.ratings.retain(|_, v| v.2 > cutoff);
                    }
                }
                self.emit("rating", json!({ "key": key, "stars": stars, "source": source, "error": err }));
            }
            Msg::History(res) => {
                let v = match res {
                    Ok(items) => json!({ "items": history_json(&items) }),
                    Err(e) => json!({ "error": e }),
                };
                self.emit("history", v);
            }
            Msg::ZoneQueue(zone, res) => {
                let v = match res {
                    Ok(zq) => json!({ "zone": zone, "queue": zone_queue_json(&zq) }),
                    Err(e) => json!({ "zone": zone, "error": e }),
                };
                self.emit("zone_queue", v);
            }
            Msg::JumpQueue(expect, res) => {
                let v = match res {
                    Ok(ok) => json!({ "title": expect.title, "ok": ok }),
                    Err(e) => json!({ "title": expect.title, "ok": false, "error": e }),
                };
                self.emit("jump", v);
            }
            Msg::HistoryRating(lib_id, res) => {
                let v = match &res {
                    Ok(r) => json!({ "library_id": lib_id, "stars": rating_int(&Some(*r)) }),
                    Err(e) => json!({ "library_id": lib_id, "stars": -2, "error": e }),
                };
                self.emit("history_rating", v);
            }
        }
    }

    fn hello(&self) -> Value {
        let g = match self.snap.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let ratings: serde_json::Map<String, Value> =
            g.ratings.iter().map(|(k, v)| (k.clone(), json!({ "stars": v.0, "source": v.1 }))).collect();
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "status": g.status,
            "needs_auth": g.needs_auth,
            "zones": g.zones.values().cloned().collect::<Vec<_>>(),
            "ratings": ratings,
        })
    }
}

fn encode_jpeg(img: image::RgbaImage) -> Option<Vec<u8>> {
    let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&rgb).ok()?;
    Some(out)
}

pub fn zone_json(z: &ZoneInfo) -> Value {
    let state = match z.state {
        PlayState::Playing => "playing",
        PlayState::Paused => "paused",
        PlayState::Loading => "loading",
        PlayState::Stopped => "stopped",
    };
    let outputs: Vec<_> = z
        .outputs
        .iter()
        .map(|o| {
            json!({
                "id": o.id,
                "kind": match o.kind { VolKind::Number => "number", VolKind::Db => "db", VolKind::Incremental => "incremental" },
                "min": o.min, "max": o.max, "value": o.value, "step": o.step, "muted": o.muted,
            })
        })
        .collect();
    json!({
        "id": z.id,
        "name": z.name,
        "state": state,
        "seek": z.seek,
        "key": z.track_key(),
        "track": z.track.as_ref().map(|t| json!({
            "title": t.title, "artist": t.artist, "album": t.album,
            "image_key": t.image_key, "length": t.length,
        })),
        "outputs": outputs,
        "can_prev": z.can_prev, "can_next": z.can_next, "can_play": z.can_play, "can_pause": z.can_pause,
    })
}

fn queue_json(q: &[QueueEntry]) -> Value {
    Value::Array(q.iter().map(|e| json!({ "id": e.id, "title": e.title, "artist": e.artist, "length": e.length })).collect())
}

/// -2 = unbekannt, -1 = nicht in der Bibliothek, 0 = keine Bewertung, 1..10 = halbe Sterne
fn rating_int(r: &Option<RatingState>) -> i32 {
    match r {
        Some(RatingState::NotInLibrary(_)) => -1,
        Some(RatingState::Rated(s)) => s.map(|v| v as i32).unwrap_or(0),
        None => -2,
    }
}

fn item_json(h: &HistoryItem) -> Value {
    let source = match h.rating {
        Some(RatingState::NotInLibrary(src)) => src.or(h.source),
        _ => None,
    };
    json!({
        "id": h.id, "played_at": h.played_at, "title": h.title, "artist": h.artist,
        "album": h.album, "length": h.length, "library_id": h.library_id,
        "rating": rating_int(&h.rating), "source": source,
        "queue_pos": h.queue_pos.map(|(a, b)| [a, b]),
    })
}

fn history_json(items: &[HistoryItem]) -> Value {
    Value::Array(items.iter().map(item_json).collect())
}

/// Titel aus der Wiedergabeliste der Zone: gespielt (neueste zuerst), laufend, kommend und die
/// Titel weiterer (aufgeklappter) Einträge
fn zone_queue_json(zq: &ZoneQueue) -> Value {
    json!({
        "played": history_json(&zq.played),
        "current": zq.current.as_ref().map(item_json),
        "upcoming": history_json(&zq.upcoming),
        "items": zq.items.iter().map(|(id, ts)| json!({ "id": id, "tracks": history_json(ts) })).collect::<Vec<_>>(),
    })
}

// ---------------------------------------------------------------------------
// Befehle von der Seite

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Cmd {
    Control { zone: String, action: String },
    /// Absolute Werte je Ausgang
    Volume { outputs: Vec<String>, values: Vec<f64> },
    VolumeStep { outputs: Vec<String>, steps: i32 },
    Mute { outputs: Vec<String>, on: bool },
    ReadRating { zone: String, key: String, title: String, length: Option<f64> },
    /// stars: 0 = entfernen, 1..10 = halbe Sterne
    SetRating { zone: String, key: String, title: String, length: Option<f64>, stars: u8 },
    History { limit: Option<usize> },
    SetHistoryRating { library_id: i64, title: String, length: Option<f64>, stars: u8 },
    Queue { zone: String },
    /// Titel der Wiedergabeliste der Zone mit Bewertungen (internes Protokoll, nur lesend)
    QueuePlayed { zone: String, name: Option<String>, limit: Option<usize> },
    /// Direkt zu einem Titel der Wiedergabeliste springen (prüft vorher Titel und Länge)
    JumpQueue { zone: String, pos: (usize, usize), title: String, length: Option<f64> },
    PlayFromHere { zone: String, id: u64 },
    /// An eine Stelle im laufenden Titel springen (Sekunden ab Anfang)
    Seek { zone: String, seconds: f64 },
}

fn stars(s: u8) -> Option<u8> {
    (1..=10).contains(&s).then_some(s)
}

fn length(l: Option<f64>) -> Option<f64> {
    l.filter(|v| v.is_finite() && *v > 0.0)
}

async fn api(State(sh): State<Arc<Shared>>, axum::Json(cmd): axum::Json<Cmd>) -> StatusCode {
    match cmd {
        Cmd::Control { zone, action } => {
            let ctl = match action.as_str() {
                "prev" => Ctl::Prev,
                "next" => Ctl::Next,
                "playpause" => Ctl::PlayPause,
                _ => return StatusCode::BAD_REQUEST,
            };
            sh.send(Req::Control(zone, ctl));
        }
        Cmd::Volume { outputs, values } => {
            if outputs.len() != values.len() || values.iter().any(|v| !v.is_finite()) {
                return StatusCode::BAD_REQUEST;
            }
            sh.send(Req::Volume(outputs.into_iter().zip(values).collect()));
        }
        Cmd::VolumeStep { outputs, steps } => sh.send(Req::VolumeStep(outputs, steps.clamp(-10, 10))),
        Cmd::Mute { outputs, on } => sh.send(Req::Mute(outputs, on)),
        Cmd::ReadRating { zone, key, title, length: l } => {
            // Frisch gelesene Bewertung direkt wiederholen, statt den Core erneut zu fragen
            let cached = sh
                .snap
                .lock()
                .ok()
                .and_then(|g| g.ratings.get(&key).filter(|v| v.2.elapsed() < RATING_FRESH).map(|v| (v.0, v.1.clone())));
            match cached {
                Some((s, src)) => sh.emit("rating", json!({ "key": key, "stars": s, "source": src, "error": null })),
                None => sh.send(Req::ReadRating { zone, key, expect: Expect { title, length: length(l) } }),
            }
        }
        Cmd::SetRating { zone, key, title, length: l, stars: s } => {
            sh.send(Req::SetRating { zone, key, expect: Expect { title, length: length(l) }, stars: stars(s) })
        }
        Cmd::History { limit } => sh.send(Req::History(limit.unwrap_or(20).clamp(1, 100))),
        Cmd::SetHistoryRating { library_id, title, length: l, stars: s } => {
            sh.send(Req::SetHistoryRating { library_id, expect: Expect { title, length: length(l) }, stars: stars(s) })
        }
        Cmd::Queue { zone } => sh.send(Req::Queue(zone)),
        Cmd::QueuePlayed { zone, name, limit } => {
            sh.send(Req::QueuePlayed(zone, name.unwrap_or_default(), limit.unwrap_or(20).clamp(1, 100)))
        }
        Cmd::JumpQueue { zone, pos, title, length: l } => {
            sh.send(Req::JumpQueue { zone, pos, expect: Expect { title, length: length(l) } })
        }
        Cmd::PlayFromHere { zone, id } => sh.send(Req::PlayFromHere(zone, id)),
        Cmd::Seek { zone, seconds } => {
            if !seconds.is_finite() || seconds < 0.0 {
                return StatusCode::BAD_REQUEST;
            }
            sh.send(Req::SeekTo(zone, seconds))
        }
    }
    StatusCode::NO_CONTENT
}

// ---------------------------------------------------------------------------
// Ereignisse

async fn events(State(sh): State<Arc<Shared>>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    // Erst abonnieren, dann den Schnappschuss bilden: so geht nichts dazwischen verloren
    let rx = sh.events.subscribe();
    let hello = Event::default().event("hello").data(sh.hello().to_string());
    let sh2 = sh.clone();
    let live = BroadcastStream::new(rx).map(move |r| {
        Ok(match r {
            Ok(ev) => Event::default().event(ev.name).data(ev.data),
            // Zu langsam gelesen: alles neu schicken
            Err(BroadcastStreamRecvError::Lagged(_)) => Event::default().event("hello").data(sh2.hello().to_string()),
        })
    });
    Sse::new(stream::once(async move { Ok(hello) }).chain(live)).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

// ---------------------------------------------------------------------------
// Windows-Panel

impl Shared {
    /// Schnappschuss als Nachrichtenfolge: Status, Freigabe-Hinweis, Reset, alle Zonen
    fn panel_hello(&self) -> Vec<String> {
        let g = match self.panel_snap.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        let mut out: Vec<String> = g.status.iter().chain(g.needs_auth.iter()).cloned().collect();
        out.extend(relay::msg_json(&Msg::Reset));
        out.extend(g.zones.values().cloned());
        out
    }
}

async fn panel_events(State(sh): State<Arc<Shared>>) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = sh.panel.subscribe();
    let hello: Vec<Result<Event, Infallible>> = sh.panel_hello().into_iter().map(|j| Ok(Event::default().event("msg").data(j))).collect();
    let sh2 = sh.clone();
    let live = BroadcastStream::new(rx).flat_map(move |r| {
        let evs: Vec<Result<Event, Infallible>> = match r {
            Ok(j) => vec![Ok(Event::default().event("msg").data(j))],
            // Zu langsam gelesen: Stand neu schicken
            Err(BroadcastStreamRecvError::Lagged(_)) => {
                sh2.panel_hello().into_iter().map(|j| Ok(Event::default().event("msg").data(j))).collect()
            }
        };
        stream::iter(evs)
    });
    Sse::new(stream::iter(hello).chain(live)).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

async fn panel_req(State(sh): State<Arc<Shared>>, headers: axum::http::HeaderMap, body: String) -> Response {
    // Das Panel schickt keinen Origin-Kopf. Browser tun es bei fremden Seiten immer: so kann keine
    // andere Webseite über den Browser Befehle unterschieben.
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
        let o = origin.split("://").nth(1).unwrap_or("");
        if host.is_empty() || o != host {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    match relay::req_from_json(&body) {
        Ok(r) => {
            sh.send(r);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    }
}

// ---------------------------------------------------------------------------
// Cover

#[derive(Deserialize)]
struct CoverQ {
    k: String,
}

async fn cover(State(sh): State<Arc<Shared>>, Query(q): Query<CoverQ>) -> Response {
    if q.k.is_empty() || q.k.len() > 200 {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let rx = {
        let Ok(mut c) = sh.covers.lock() else { return StatusCode::INTERNAL_SERVER_ERROR.into_response() };
        if let Some(j) = c.map.get(&q.k) {
            return jpeg_response(j.clone());
        }
        let (tx, rx) = oneshot::channel();
        let first = !c.waiting.contains_key(&q.k);
        c.waiting.entry(q.k.clone()).or_default().push(tx);
        if first {
            sh.send(Req::Cover(q.k.clone()));
        }
        rx
    };
    match tokio::time::timeout(Duration::from_secs(15), rx).await {
        Ok(Ok(Some(j))) => jpeg_response(j),
        _ => {
            // Abgelaufene Warteplätze aufräumen, damit ein späterer Abruf neu anfragt
            if let Ok(mut c) = sh.covers.lock() {
                if let Some(v) = c.waiting.get_mut(&q.k) {
                    v.retain(|w| !w.is_closed());
                    if v.is_empty() {
                        c.waiting.remove(&q.k);
                    }
                }
            }
            StatusCode::NOT_FOUND.into_response()
        }
    }
}

fn jpeg_response(j: Arc<Vec<u8>>) -> Response {
    let mut r = (StatusCode::OK, (*j).clone()).into_response();
    let h = r.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    // Bildschlüssel ändern sich nie: dauerhaft zwischenspeichern
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    r
}

// ---------------------------------------------------------------------------
// Statische Dateien (in die EXE eingebettet)

macro_rules! asset {
    ($name:literal, $ty:literal) => {
        get(|| async {
            ([(header::CONTENT_TYPE, $ty), (header::CACHE_CONTROL, "no-cache")], &include_bytes!(concat!("../static/", $name))[..])
        })
    };
}

pub fn router(sh: Arc<Shared>) -> Router {
    Router::new()
        .route("/", asset!("index.html", "text/html; charset=utf-8"))
        .route("/app.js", asset!("app.js", "text/javascript; charset=utf-8"))
        .route("/style.css", asset!("style.css", "text/css; charset=utf-8"))
        .route("/manifest.webmanifest", asset!("manifest.webmanifest", "application/manifest+json"))
        .route("/icon.svg", asset!("icon.svg", "image/svg+xml"))
        .route("/icon-180.png", asset!("icon-180.png", "image/png"))
        .route("/icon-192.png", asset!("icon-192.png", "image/png"))
        .route("/icon-512.png", asset!("icon-512.png", "image/png"))
        .route("/events", get(events))
        .route("/cover", get(cover))
        .route("/api", post(api))
        .route("/panel/events", get(panel_events))
        .route("/panel/req", post(panel_req))
        .with_state(sh)
}
