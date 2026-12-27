//! Demo-Modus ohne Roon (`roonpanel-web run --demo`): eine Fake-Zone aus dem
//! gemeinsamen Kern, Bewertungen und Verlauf nur im Speicher.

use roon_nowplaying::demo::{self, DEMO_ZONE_ID, Demo};
use roon_nowplaying::internal::{HistoryItem, RatingState, ZoneQueue};
use roon_nowplaying::model::{Msg, Req};
use roon_nowplaying::roon::Notify;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

struct St {
    d: Demo,
    /// laufender Titel (absolute Nummer in der Demo-Wiedergabeliste)
    i: usize,
    /// Titel → halbe Sterne
    ratings: HashMap<String, Option<u8>>,
    /// gespielte Titel (absolute Nummern), neueste zuerst
    played: Vec<usize>,
}

/// Titel zur absoluten Nummer
fn track_at(n: usize) -> (String, String, String) {
    let mut t = Demo::default();
    t.jump(n as u64);
    let tr = t.zone().track.expect("Demo hat immer einen Titel");
    (tr.title, tr.artist, tr.album)
}

fn title(st: &St) -> Option<(String, String, String)> {
    st.d.zone().track.map(|t| (t.title, t.artist, t.album))
}

/// Nach einem Titelwechsel: alten Titel als gespielt merken, neue Nummer bestimmen
fn note_change(st: &mut St, before: Option<(String, String, String)>, new_i: Option<usize>) {
    if before != title(st) {
        st.played.retain(|&n| n != st.i);
        st.played.insert(0, st.i);
        st.played.truncate(30);
        st.i = new_i.unwrap_or(st.i + 1);
        st.played.retain(|&n| n < st.i);
    }
}

pub fn spawn(notify: Notify, mut rx: UnboundedReceiver<Req>) {
    let st = Arc::new(Mutex::new(St { d: Demo::default(), i: 0, ratings: HashMap::new(), played: Vec::new() }));
    notify(Msg::Status("Verbunden mit Demo".into()));
    notify(Msg::Reset);
    notify(Msg::Zone(st.lock().unwrap().d.zone()));
    {
        let st = st.clone();
        let notify = notify.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let mut g = st.lock().unwrap();
                let before = title(&g);
                if g.d.tick() {
                    note_change(&mut g, before, None);
                    notify(Msg::Zone(g.d.zone()));
                } else {
                    notify(Msg::Seek(DEMO_ZONE_ID.into(), g.d.zone().seek));
                }
            }
        });
    }
    tokio::spawn(async move {
        while let Some(req) = rx.recv().await {
            let mut g = st.lock().unwrap();
            let before = title(&g);
            let mut new_i = None;
            match req {
                Req::Cover(key) => notify(Msg::Cover(key.clone(), demo::cover(&key))),
                Req::Control(_, c) => {
                    g.d.control(c);
                    if title(&g) != before {
                        new_i = Some(match c {
                            roon_nowplaying::model::Ctl::Prev => g.i.saturating_sub(1),
                            _ => g.i + 1,
                        });
                    }
                }
                Req::Volume(list) => {
                    if let Some((_, v)) = list.first() {
                        g.d.set_volume(*v)
                    }
                }
                Req::VolumeStep(_, n) => g.d.step_volume(n),
                Req::Mute(_, on) => g.d.set_muted(on),
                Req::ReadRating { key, expect, .. } => {
                    // Der dritte Demo-Titel tut so, als läge er nicht in der Bibliothek
                    let r = if expect.title.starts_with("Weit entfernt") {
                        RatingState::NotInLibrary(Some("TIDAL"))
                    } else {
                        RatingState::Rated(g.ratings.get(&expect.title).copied().flatten())
                    };
                    notify(Msg::Rating(key, Ok(r)));
                }
                Req::SetRating { key, expect, stars, .. } => {
                    g.ratings.insert(expect.title.clone(), stars);
                    notify(Msg::Rating(key, Ok(RatingState::Rated(stars))));
                }
                Req::History(n) => {
                    let items: Vec<HistoryItem> = std::iter::once(g.i).chain(g.played.iter().copied()).take(n).map(|k| item(&g, k)).collect();
                    notify(Msg::History(Ok(items)));
                }
                Req::QueuePlayed(zone, _, n) => {
                    let zq = ZoneQueue {
                        played: g.played.iter().take(n).map(|&k| item(&g, k)).collect(),
                        current: Some(item(&g, g.i)),
                        upcoming: Vec::new(),
                        items: Vec::new(),
                    };
                    notify(Msg::ZoneQueue(zone, Ok(zq)));
                }
                Req::JumpQueue { pos, expect, .. } => {
                    let ok = track_at(pos.1).0 == expect.title;
                    if ok {
                        g.d.jump(pos.1 as u64);
                        new_i = Some(pos.1);
                    }
                    notify(Msg::JumpQueue(expect, Ok(ok)));
                }
                Req::SetHistoryRating { library_id, expect, stars } => {
                    g.ratings.insert(expect.title.clone(), stars);
                    notify(Msg::HistoryRating(library_id, Ok(RatingState::Rated(stars))));
                }
                Req::Queue(zone) => notify(Msg::Queue(zone, Ok(g.d.queue()))),
                Req::PlayFromHere(_, id) => {
                    g.d.jump(id);
                    new_i = Some(id as usize);
                }
                Req::SeekTo(_, secs) => g.d.seek_to(secs),
            }
            note_change(&mut g, before, new_i);
            notify(Msg::Zone(g.d.zone()));
        }
    });
}

fn item(g: &St, n: usize) -> HistoryItem {
    let (t, a, al) = track_at(n);
    let in_lib = !t.starts_with("Weit entfernt");
    HistoryItem {
        id: format!("demo-{n}"),
        played_at: 0,
        library_id: in_lib.then(|| t.len() as i64),
        source: (!in_lib).then_some("TIDAL"),
        queue_pos: Some((0, n)),
        rating: Some(if in_lib { RatingState::Rated(g.ratings.get(&t).copied().flatten()) } else { RatingState::NotInLibrary(Some("TIDAL")) }),
        title: t,
        artist: a,
        album: al,
        length: Some(20.0),
    }
}
