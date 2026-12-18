//! Demo-Modus ohne Roon (`roonpanel-web run --demo`): eine Fake-Zone aus dem
//! gemeinsamen Kern, Bewertungen und Verlauf nur im Speicher.

use roon_nowplaying::demo::{self, DEMO_ZONE_ID, Demo};
use roon_nowplaying::internal::{HistoryItem, RatingState};
use roon_nowplaying::model::{Msg, Req};
use roon_nowplaying::roon::Notify;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

struct St {
    d: Demo,
    /// Titel → halbe Sterne
    ratings: HashMap<String, Option<u8>>,
    /// gespielte Titel, neueste zuerst
    played: Vec<(String, String, String)>,
}

fn title(st: &St) -> Option<(String, String, String)> {
    st.d.zone().track.map(|t| (t.title, t.artist, t.album))
}

fn note_change(st: &mut St, before: Option<(String, String, String)>) {
    let after = title(st);
    if before != after {
        if let Some(b) = before {
            st.played.insert(0, b);
            st.played.truncate(30);
        }
    }
}

pub fn spawn(notify: Notify, mut rx: UnboundedReceiver<Req>) {
    let st = Arc::new(Mutex::new(St { d: Demo::default(), ratings: HashMap::new(), played: Vec::new() }));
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
                    note_change(&mut g, before);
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
            match req {
                Req::Cover(key) => notify(Msg::Cover(key.clone(), demo::cover(&key))),
                Req::Control(_, c) => g.d.control(c),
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
                        RatingState::NotInLibrary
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
                    let mut items: Vec<HistoryItem> = Vec::new();
                    if let Some(cur) = title(&g) {
                        items.push(item(&g, &cur, 0));
                    }
                    for (i, p) in g.played.iter().take(n.saturating_sub(1)).enumerate() {
                        items.push(item(&g, p, i as i64 + 1));
                    }
                    notify(Msg::History(Ok(items)));
                }
                Req::SetHistoryRating { library_id, expect, stars } => {
                    g.ratings.insert(expect.title.clone(), stars);
                    notify(Msg::HistoryRating(library_id, Ok(RatingState::Rated(stars))));
                }
                Req::Queue(zone) => notify(Msg::Queue(zone, Ok(g.d.queue()))),
                Req::PlayFromHere(_, id) => g.d.jump(id),
            }
            note_change(&mut g, before);
            notify(Msg::Zone(g.d.zone()));
        }
    });
}

fn item(g: &St, (t, a, al): &(String, String, String), n: i64) -> HistoryItem {
    let in_lib = !t.starts_with("Weit entfernt");
    HistoryItem {
        id: format!("demo-{n}"),
        played_at: 0,
        title: t.clone(),
        artist: a.clone(),
        album: al.clone(),
        length: Some(20.0),
        library_id: in_lib.then(|| t.len() as i64),
        rating: Some(if in_lib { RatingState::Rated(g.ratings.get(t).copied().flatten()) } else { RatingState::NotInLibrary }),
    }
}
