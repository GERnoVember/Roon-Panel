//! Hintergrund-Thread: Verbindung zum Roon Core, Zonen-Abo und Cover-Abruf.
use roon_api::{Core, FileStateStore, ImageOptions, RoonClientBuilder, RoonEvent, ZoneEvent};
use crate::model::{Ctl, Msg, OutputVol, PlayState, QueueEntry, Req, Track, VolKind, ZoneInfo};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc::UnboundedReceiver;

pub type Notify = Arc<dyn Fn(Msg) + Send + Sync>;

/// Wie sich die Erweiterung in Roon (Einstellungen → Erweiterungen) zeigt.
#[derive(Clone, Debug)]
pub struct Extension {
    pub id: String,
    pub name: String,
    /// Kantenlänge der abgerufenen Cover in Pixeln
    pub cover_px: u32,
}

impl Default for Extension {
    fn default() -> Self {
        Self { id: "local.roon.nowplaying.overlay".into(), name: "Now Playing Overlay".into(), cover_px: 240 }
    }
}

pub fn spawn(notify: Notify, req_rx: UnboundedReceiver<Req>, state_path: PathBuf, ext: Extension) {
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                notify(Msg::Status(format!("Interner Fehler: {e}")));
                return;
            }
        };
        rt.block_on(run(notify, req_rx, state_path, ext));
    });
}

fn convert(z: &roon_api::Zone) -> ZoneInfo {
    let state = match z.state {
        roon_api::PlayState::Playing => PlayState::Playing,
        roon_api::PlayState::Paused => PlayState::Paused,
        roon_api::PlayState::Loading => PlayState::Loading,
        roon_api::PlayState::Stopped => PlayState::Stopped,
    };
    let track = z.now_playing.as_ref().map(|np| {
        let (title, artist, album) = match &np.three_line {
            Some(t) => (
                t.line1.clone(),
                t.line2.clone().unwrap_or_default(),
                t.line3.clone().unwrap_or_default(),
            ),
            None => (np.one_line.line1.clone(), String::new(), String::new()),
        };
        Track { title, artist, album, image_key: np.image_key.clone(), length: np.length }
    });
    let seek = z
        .now_playing
        .as_ref()
        .and_then(|np| np.seek_position)
        .or(z.seek_position);
    let outputs = z
        .outputs
        .iter()
        .filter_map(|o| {
            let v = o.volume.as_ref()?;
            let kind = match v.volume_type.as_str() {
                "db" => VolKind::Db,
                "incremental" => VolKind::Incremental,
                _ => VolKind::Number,
            };
            Some(OutputVol {
                id: o.output_id.clone(),
                kind,
                min: v.min,
                max: v.max,
                value: v.value,
                step: v.step,
                muted: v.is_muted.unwrap_or(false),
            })
        })
        .collect();
    ZoneInfo {
        id: z.zone_id.clone(),
        name: z.display_name.clone(),
        state,
        track,
        seek,
        outputs,
        can_prev: z.is_previous_allowed,
        can_next: z.is_next_allowed,
        can_play: z.is_play_allowed,
        can_pause: z.is_pause_allowed,
    }
}

fn convert_queue_item(q: &roon_api::QueueItem) -> QueueEntry {
    let (title, artist) = match &q.three_line {
        Some(t) => (t.line1.clone(), t.line2.clone().unwrap_or_default()),
        None => match &q.two_line {
            Some(t) => (t.line1.clone(), t.line2.clone().unwrap_or_default()),
            None => (q.one_line.line1.clone(), String::new()),
        },
    };
    QueueEntry { id: q.queue_item_id, title, artist, length: q.length }
}

async fn run(notify: Notify, mut req_rx: UnboundedReceiver<Req>, state_path: PathBuf, ext: Extension) {
    crate::log::log(&format!("Roon-Zustand: {}", state_path.display()));
    let cover_px = ext.cover_px;
    let client = match RoonClientBuilder::new(
        &ext.id,
        &ext.name,
        env!("CARGO_PKG_VERSION"),
        "privat",
        "nobody@example.invalid",
    )
    .token_store(FileStateStore::new(state_path))
    .require_transport()
    .build()
    {
        Ok(c) => c,
        Err(e) => {
            notify(Msg::Status(format!("Fehler: {e}")));
            return;
        }
    };
    let mut events = client.events();
    let core: Arc<Mutex<Option<Core>>> = Arc::new(Mutex::new(None));
    let disc_port = Arc::new(AtomicU16::new(0));
    // Adresse und ID des gefundenen Cores (für das interne Protokoll)
    let core_addr: Arc<Mutex<Option<(String, String)>>> = Arc::new(Mutex::new(None));

    // Anfragen der Oberfläche (Cover, Wiedergabeliste, Abspielen)
    {
        let core = core.clone();
        let cover_port = disc_port.clone();
        let notify = notify.clone();
        let core_addr = core_addr.clone();
        tokio::spawn(async move {
            while let Some(req) = req_rx.recv().await {
                if matches!(req, Req::ReadRating { .. } | Req::SetRating { .. } | Req::History(_) | Req::SetHistoryRating { .. } | Req::QueuePlayed(..) | Req::JumpQueue { .. }) {
                    let addr = core_addr.lock().ok().and_then(|g| g.clone());
                    let notify = notify.clone();
                    tokio::task::spawn_blocking(move || {
                        let log = |m: &str| crate::log::log(m);
                        let no_core = || Err::<crate::internal::RatingState, String>("Roon Core noch nicht gefunden".to_string());
                        let msg = match (req, addr) {
                            (Req::History(n), Some((host, id))) => Msg::History(crate::internal::read_history(&host, &id, n, log)),
                            (Req::History(_), None) => Msg::History(Err("Roon Core noch nicht gefunden".to_string())),
                            (Req::QueuePlayed(zone, _, _), None) => Msg::ZoneQueue(zone, Err("Roon Core noch nicht gefunden".to_string())),
                            (Req::QueuePlayed(zone, name, n), Some((host, id))) => {
                                let r = crate::internal::read_queue_played(&host, &id, &zone, &name, n, log);
                                Msg::ZoneQueue(zone, r)
                            }
                            (Req::JumpQueue { zone, pos, expect }, Some((host, id))) => {
                                let r = crate::internal::jump_queue(&host, &id, &zone, pos, &expect, log);
                                Msg::JumpQueue(expect, r)
                            }
                            (Req::JumpQueue { expect, .. }, None) => Msg::JumpQueue(expect, Err("Roon Core noch nicht gefunden".to_string())),
                            (Req::SetHistoryRating { library_id, expect, stars }, Some((host, id))) => Msg::HistoryRating(
                                library_id,
                                crate::internal::set_rating_by_library_id(&host, &id, library_id, &expect, stars, log),
                            ),
                            (Req::SetHistoryRating { library_id, .. }, None) => Msg::HistoryRating(library_id, no_core()),
                            (Req::ReadRating { key, .. } | Req::SetRating { key, .. }, None) => Msg::Rating(key, no_core()),
                            (Req::ReadRating { zone, key, expect }, Some((host, id))) => {
                                Msg::Rating(key, crate::internal::read_rating(&host, &id, &zone, &expect, log))
                            }
                            (Req::SetRating { zone, key, expect, stars }, Some((host, id))) => {
                                Msg::Rating(key, crate::internal::set_rating(&host, &id, &zone, &expect, stars, log))
                            }
                            _ => return,
                        };
                        match &msg {
                            Msg::Rating(_, Err(e)) | Msg::HistoryRating(_, Err(e)) => crate::log::log(&format!("intern: Bewertung: {e}")),
                            Msg::History(Err(e)) => crate::log::log(&format!("intern: Verlauf: {e}")),
                            Msg::JumpQueue(_, Err(e)) => crate::log::log(&format!("EXPERIMENTELL Sprung: {e}")),
                            Msg::ZoneQueue(_, Err(e)) => crate::log::log(&format!("EXPERIMENTELL Wiedergabeliste: {e}")),
                            _ => {}
                        }
                        notify(msg);
                    });
                    continue;
                }
                let c = core.lock().ok().and_then(|g| g.clone());
                // Steuerbefehle der Reihe nach ausführen (Reihenfolge beim Ziehen des Reglers)
                let req = match req {
                    Req::Control(zone, ctl) => {
                        if let Some(c) = &c {
                            let action = match ctl {
                                Ctl::PlayPause => roon_api::ControlAction::PlayPause,
                                Ctl::Prev => roon_api::ControlAction::Previous,
                                Ctl::Next => roon_api::ControlAction::Next,
                            };
                            if let Err(e) = c.transport().control(&zone, action).await {
                                crate::log::log(&format!("Steuerung: {e}"));
                            }
                        }
                        continue;
                    }
                    Req::Volume(list) => {
                        if let Some(c) = &c {
                            for (out, v) in list {
                                if let Err(e) = c.transport().change_volume(&out, roon_api::VolumeMode::Absolute, v).await {
                                    crate::log::log(&format!("Lautstärke: {e}"));
                                }
                            }
                        }
                        continue;
                    }
                    Req::VolumeStep(outs, n) => {
                        if let Some(c) = &c {
                            for out in outs {
                                if let Err(e) = c.transport().change_volume(&out, roon_api::VolumeMode::RelativeStep, n as f64).await {
                                    crate::log::log(&format!("Lautstärke: {e}"));
                                }
                            }
                        }
                        continue;
                    }
                    Req::SeekTo(zone, secs) => {
                        if let Some(c) = &c {
                            let secs = secs.max(0.0).round() as i64;
                            if let Err(e) = c.transport().seek(&zone, roon_api::SeekMode::Absolute, secs).await {
                                crate::log::log(&format!("Springen im Titel: {e}"));
                            }
                        }
                        continue;
                    }
                    Req::Mute(outs, on) => {
                        if let Some(c) = &c {
                            let how = if on { roon_api::MuteAction::Mute } else { roon_api::MuteAction::Unmute };
                            for out in outs {
                                if let Err(e) = c.transport().mute(&out, how).await {
                                    crate::log::log(&format!("Stumm: {e}"));
                                }
                            }
                        }
                        continue;
                    }
                    other => other,
                };
                let notify = notify.clone();
                let fallback = cover_port.load(Ordering::SeqCst);
                tokio::spawn(async move {
                    match req {
                        Req::Cover(key) => {
                            let img = match c {
                                Some(c) => fetch_cover(&c, &key, fallback, cover_px).await,
                                None => None,
                            };
                            if img.is_none() {
                                crate::log::log(&format!("Cover nicht geladen: {key}"));
                            }
                            notify(Msg::Cover(key, img));
                        }
                        Req::Queue(zone) => {
                            let res = match c {
                                Some(c) => c
                                    .transport()
                                    .get_queue(&zone, 50)
                                    .await
                                    .map(|items| {
                                        // Aufbau der Wiedergabeliste ins Log (Fehlersuche: Einträge ganzer Alben)
                                        let head: Vec<String> = items
                                            .iter()
                                            .take(4)
                                            .map(|i| format!("#{} {:?} {:?}s", i.queue_item_id, i.one_line.line1, i.length))
                                            .collect();
                                        crate::log::log(&format!("Wiedergabeliste: {} Einträge, erste: {}", items.len(), head.join(" | ")));
                                        items.iter().map(convert_queue_item).collect()
                                    })
                                    .map_err(|e| e.to_string()),
                                None => Err("nicht mit Roon verbunden".into()),
                            };
                            if let Err(e) = &res {
                                crate::log::log(&format!("Wiedergabeliste: {e}"));
                            }
                            notify(Msg::Queue(zone, res));
                        }
                        Req::PlayFromHere(zone, id) => {
                            if let Some(c) = c {
                                if let Err(e) = c.transport().play_from_here(&zone, id).await {
                                    crate::log::log(&format!("play_from_here: {e}"));
                                }
                            }
                        }
                        Req::Control(..)
                        | Req::Volume(..)
                        | Req::VolumeStep(..)
                        | Req::Mute(..)
                        | Req::SeekTo(..)
                        | Req::ReadRating { .. }
                        | Req::SetRating { .. }
                        | Req::History(_)
                        | Req::SetHistoryRating { .. }
                        | Req::QueuePlayed(..)
                        | Req::JumpQueue { .. } => {}
                    }
                });
            }
        });
    }

    let client = Arc::new(client);
    let paired = Arc::new(AtomicBool::new(false));

    // Suche per SOOD, dann Direktverbindung. Die Bibliothek verbindet danach
    // selbstständig neu (z. B. nach einem Neustart des Cores).
    {
        let client = client.clone();
        let notify = notify.clone();
        let paired = paired.clone();
        let disc_port = disc_port.clone();
        let core_addr = core_addr.clone();
        tokio::spawn(async move {
            loop {
                let (discovery, mut rx) = match roon_sood::SoodDiscovery::start().await {
                    Ok(x) => x,
                    Err(e) => {
                        crate::log::log(&format!("Discovery-Fehler: {e}"));
                        notify(Msg::Status(format!("Netzwerkfehler bei der Suche ({e}) – neuer Versuch …")));
                        tokio::time::sleep(Duration::from_secs(10)).await;
                        continue;
                    }
                };
                notify(Msg::Status("Suche Roon Core …".into()));
                let found = loop {
                    match rx.recv().await {
                        Ok(c) => break Some(c),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break None,
                    }
                };
                discovery.stop().await;
                let Some(found) = found else {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    continue;
                };
                let name = found.name.clone().unwrap_or_else(|| "Roon Core".into());
                let host = found.host.to_string();
                crate::log::log(&format!("Core gefunden: {name} ({host}:{})", found.http_port));
                disc_port.store(found.http_port, Ordering::SeqCst);
                if let Ok(mut g) = core_addr.lock() {
                    *g = Some((host.clone(), found.core_id.clone()));
                }
                notify(Msg::Status(format!("„{name}“ gefunden – warte auf Freigabe in Roon …")));
                let hint = {
                    let p = paired.clone();
                    let n = notify.clone();
                    let nm = name.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_secs(6)).await;
                        if !p.load(Ordering::SeqCst) {
                            n(Msg::NeedsAuth(nm));
                        }
                    })
                };
                let res = client.connect(&host, found.http_port).await;
                hint.abort();
                match res {
                    Ok(_) => break, // CorePaired kommt über die Events
                    Err(e) => {
                        crate::log::log(&format!("Verbindung zu {host} fehlgeschlagen: {e}"));
                        notify(Msg::Status(format!("Verbindung fehlgeschlagen ({e}) – suche erneut …")));
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                }
            }
        });
    }

    let generation = Arc::new(AtomicU64::new(0));
    loop {
        match events.recv().await {
            Ok(RoonEvent::CoreFound { .. }) => {}
            Ok(RoonEvent::CorePaired(c)) => {
                crate::log::log(&format!("Verbunden mit {} ({})", c.display_name(), c.display_version()));
                paired.store(true, Ordering::SeqCst);
                notify(Msg::Status(format!("Verbunden mit {}", c.display_name())));
                if let Ok(mut g) = core.lock() {
                    *g = Some(c.clone());
                }
                let gen_id = generation.fetch_add(1, Ordering::SeqCst) + 1;
                let generation = generation.clone();
                let notify = notify.clone();
                tokio::spawn(async move {
                    let transport = c.transport();
                    let mut rx = match transport.subscribe_zones().await {
                        Ok(rx) => rx,
                        Err(e) => {
                            crate::log::log(&format!("subscribe_zones fehlgeschlagen: {e}"));
                            notify(Msg::Status(format!("Fehler beim Abonnieren der Zonen: {e}")));
                            return;
                        }
                    };
                    while let Some(ev) = rx.recv().await {
                        if generation.load(Ordering::SeqCst) != gen_id {
                            break; // neuere Verbindung aktiv
                        }
                        match ev {
                            ZoneEvent::Initial(zones) => {
                                notify(Msg::Reset);
                                for z in &zones {
                                    notify(Msg::Zone(convert(z)));
                                }
                            }
                            ZoneEvent::Added(zones) | ZoneEvent::Changed(zones) => {
                                for z in &zones {
                                    notify(Msg::Zone(convert(z)));
                                }
                            }
                            ZoneEvent::Seeked(seeks) => {
                                for s in seeks {
                                    notify(Msg::Seek(s.zone_id, s.seek_position));
                                }
                            }
                            ZoneEvent::Removed(ids) => {
                                for id in ids {
                                    notify(Msg::Removed(id));
                                }
                            }
                        }
                    }
                });
            }
            Ok(RoonEvent::CoreLost { core_id }) | Ok(RoonEvent::CoreUnpaired { core_id }) => {
                crate::log::log(&format!("Core getrennt: {core_id}"));
                paired.store(false, Ordering::SeqCst);
                generation.fetch_add(1, Ordering::SeqCst);
                if let Ok(mut g) = core.lock() {
                    *g = None;
                }
                notify(Msg::Reset);
                notify(Msg::Status("Verbindung zum Core verloren – verbinde neu …".into()));
            }
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
        }
    }
}

async fn fetch_cover(core: &Core, key: &str, fallback_port: u16, px: u32) -> Option<image::RgbaImage> {
    let opts = ImageOptions {
        scale: Some("fit".into()),
        width: Some(px),
        height: Some(px),
        format: Some("image/jpeg".into()),
    };
    let decode = |bytes: &[u8]| image::load_from_memory(bytes).ok().map(|i| i.to_rgba8());

    // URL zerlegen; falls der Core keinen HTTP-Port gemeldet hat, die Standard-Ports probieren
    let url = core.image().image_url(key, &opts);
    let rest = url.strip_prefix("http://")?;
    let (hostport, path) = rest.split_once('/')?;
    let (host, port) = hostport.rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    let path = format!("/{path}");
    let mut ports: Vec<u16> = Vec::new();
    for p in [port, fallback_port, 9330, 9100] {
        if p != 0 && !ports.contains(&p) {
            ports.push(p);
        }
    }
    for p in ports {
        if let Some(bytes) = http_get(host, p, &path).await {
            if let Some(img) = decode(&bytes) {
                return Some(img);
            }
        }
    }
    None
}

async fn http_get(host: &str, port: u16, path: &str) -> Option<Vec<u8>> {
    let fut = async {
        let mut s = tokio::net::TcpStream::connect((host, port)).await.ok()?;
        let req = format!("GET {path} HTTP/1.0\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
        s.write_all(req.as_bytes()).await.ok()?;
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.ok()?;
        let pos = buf.windows(4).position(|w| w == b"\r\n\r\n")?;
        let head = String::from_utf8_lossy(&buf[..pos]);
        let status_ok = head.lines().next().map(|l| l.contains(" 200")).unwrap_or(false);
        if !status_ok {
            return None;
        }
        Some(buf[pos + 4..].to_vec())
    };
    tokio::time::timeout(Duration::from_secs(6), fut).await.ok().flatten()
}
