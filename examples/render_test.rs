// Rendert Beispielkarten als PNG (nur zum Testen unter Linux).
use roon_nowplaying::{demo, render::*};
use std::path::PathBuf;

fn main() {
    let d = PathBuf::from("/usr/share/fonts/truetype/dejavu");
    let fonts = Fonts::load(
        &[d.join("DejaVuSans.ttf")],
        &[d.join("DejaVuSans-Bold.ttf")],
        vec![PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc")],
    );
    let mut r = Renderer::new(fonts);
    let c1 = demo::cover("demo:3").unwrap();
    let c4 = demo::cover("demo:4").unwrap();
    let cases: Vec<(f32, View)> = vec![
        (1.0, View { title: "Wheelchair", artist: "Justice", album: "Grand Theft Auto VI: Original Score", cover: Some(("demo:3", &c1)), elapsed: Some(44.0), length: Some(451.0), paused: false, show_progress: true, hover: Hit::Star(4), active: Hit::None, controls: Some(Controls { can_prev: true, can_next: true, can_play_pause: true, playing: true, volume: Some(VolView { incremental: false, frac: 0.42, label: "42".into(), muted: false }) }), pinned: false, rating: RatingView::Stars(Some(2)), marquee: None, cols: [0.0, 0.0] }),
        (1.0, View { title: "Checked Out (feat. Boys Noize) – ein wirklich sehr langer Titel zum Durchlaufen", artist: "Justice / Boys Noize", album: "Mezzanine", cover: None, elapsed: Some(100.0), length: Some(330.0), paused: true, show_progress: true, hover: Hit::Line(0), active: Hit::None, controls: Some(Controls { can_prev: false, can_next: true, can_play_pause: true, playing: false, volume: Some(VolView { incremental: true, frac: 0.0, label: String::new(), muted: true }) }), pinned: true, rating: RatingView::NotInLibrary(Some("Qobuz")), marquee: Some((0, 2.2)), cols: [1.0, 0.0] }),
        (1.5, View { title: "Blue in Green", artist: "Miles Davis", album: "Kind of Blue", cover: Some(("demo:4", &c4)), elapsed: Some(100.0), length: Some(330.0), paused: false, show_progress: true, hover: Hit::Next, active: Hit::None, controls: Some(Controls { can_prev: true, can_next: true, can_play_pause: true, playing: true, volume: Some(VolView { incremental: false, frac: 0.7, label: "-18 dB".into(), muted: true }) }), pinned: true, rating: RatingView::Stars(Some(5)), marquee: None, cols: [1.0, 1.0] }),
        (1.0, View { title: "Roygbiv", artist: "Boards of Canada", album: "Music Has the Right to Children", cover: Some(("demo:3", &c1)), elapsed: Some(83.0), length: Some(151.0), paused: false, show_progress: true, hover: Hit::None, active: Hit::None, controls: None, pinned: false, rating: RatingView::Hidden, marquee: None, cols: [0.0, 0.0] }),
        (1.0, View { title: "Weit entfernt von allem, was ich je gekannt habe – ein sehr langer Titel", artist: "Beispielband", album: "Langes Album", cover: None, elapsed: Some(3725.0), length: Some(4810.0), paused: true, show_progress: true, hover: Hit::Queue, active: Hit::None, controls: None, pinned: false, rating: RatingView::Hidden, marquee: None, cols: [0.0, 0.0] }),
        (1.0, View { title: "Radio Paradise", artist: "Live-Stream", album: "", cover: Some(("demo:4", &c4)), elapsed: Some(1312.0), length: None, paused: false, show_progress: true, hover: Hit::Card, active: Hit::None, controls: None, pinned: false, rating: RatingView::Hidden, marquee: None, cols: [0.0, 0.0] }),
        (1.5, View { title: "Sakura", artist: "坂本龍一", album: "Ryuichi Sakamoto: Playing the Piano", cover: Some(("demo:4", &c4)), elapsed: Some(10.0), length: Some(245.0), paused: false, show_progress: false, hover: Hit::Source, active: Hit::Source, controls: None, pinned: false, rating: RatingView::Hidden, marquee: None, cols: [0.0, 0.0] }),
    ];
    // Aufklappliste über einem Panel
    let rows: Vec<ListRow> = [("Wheelchair – Justice", "7:31"), ("Ambulance Ride – Justice", "5:01"), ("Checked In – Justice", "3:57"), ("Checked Out (feat. Boys Noize) – Justice / Boys Noize", "4:38"), ("Getaway Driver – Justice", "3:24"), ("Pineapples – Justice", "5:02"), ("Speedboat Sunset – Justice", "3:50"), ("Eyes Down Hands Up (I) – Justice", "1:49"), ("Eyes Down Hands Up (II) – Justice", "2:02"), ("Eyes Down Hands Up (III) – Justice", "1:49"), ("Eyes Down Hands Up (IV) – Justice", "2:06"), ("Eyes Down Hands Up (V) – Justice", "2:53"), ("Pusher – Justice", "7:04"), ("Pilot Pete – Justice", "3:43")]
        .iter().enumerate().map(|(i, (t, d))| ListRow { text: t.to_string(), detail: d.to_string(), marked: i == 0, enabled: true, rating: None, dim: false }).collect();
    let lv = ListView { header: "WIEDERGABELISTE", header_detail: "14 Titel", rows: &rows, visible: 10, scroll: 0, hover: Some(2), star_hover: None, marquee: None, opens_up: true, mark: Mark::Play, x0: card_bounds([0.0, 1.0]).0, x1: card_bounds([0.0, 1.0]).1 };
    let list = r.render_list(&lv, 1.0);
    let panel = r.render(&View { title: "Wheelchair", artist: "Justice", album: "Grand Theft Auto VI: Original Score", cover: Some(("demo:3", &c1)), elapsed: Some(44.0), length: Some(451.0), paused: false, show_progress: true, hover: Hit::None, active: Hit::Queue, controls: None, pinned: false, rating: RatingView::Hidden, marquee: None, cols: [0.0, 1.0] }, 1.0);
    let zrows = vec![
        ListRow { text: "Automatisch".into(), detail: "spielende Zone".into(), marked: false, enabled: true, rating: None, dim: false },
        ListRow { text: "Wohnzimmer".into(), detail: "▶ Wheelchair".into(), marked: true, enabled: true, rating: None, dim: false },
        ListRow { text: "Büro".into(), detail: "❚❚ Teardrop".into(), marked: false, enabled: true, rating: None, dim: false },
        ListRow { text: "Küche".into(), detail: String::new(), marked: false, enabled: true, rating: None, dim: false },
    ];
    let zv = ListView { header: "WIEDERGABEGERÄT", header_detail: "", rows: &zrows, visible: 4, scroll: 0, hover: Some(2), star_hover: None, marquee: None, opens_up: true, mark: Mark::Check, x0: card_bounds([0.0, 1.0]).0, x1: card_bounds([0.0, 1.0]).1 };
    let zl = r.render_list(&zv, 1.0);
    list.save_png("/tmp/list_q.png").unwrap();
    zl.save_png("/tmp/list_z.png").unwrap();
    panel.save_png("/tmp/list_panel.png").unwrap();

    for (i, (s, v)) in cases.iter().enumerate() {
        let pm = r.render(v, *s);
        pm.save_png(format!("/tmp/card{i}.png")).unwrap();
    }
}
