// Erzeugt die Bilder für die README (docs/*.png) mit demselben Renderer wie die App.
// Aufruf: cargo run --release --example screenshots -- docs
// Titel und Cover sind ausgedacht (Cover = Farbverläufe aus dem Demo-Modus).
use roon_nowplaying::{demo, render::*};
use std::path::PathBuf;
use tiny_skia::{Color, GradientStop, LinearGradient, Paint, Pixmap, PixmapPaint, Point, Rect, SpreadMode, Transform};

const S: f32 = 1.5;

fn background(w: u32, h: u32) -> Pixmap {
    let mut pm = Pixmap::new(w, h).unwrap();
    let mut p = Paint::default();
    p.shader = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(w as f32, h as f32),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(28, 44, 70, 255)),
            GradientStop::new(1.0, Color::from_rgba8(70, 46, 82, 255)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    pm.fill_rect(Rect::from_xywh(0.0, 0.0, w as f32, h as f32).unwrap(), &p, Transform::identity(), None);
    pm
}

fn put(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32) {
    dst.draw_pixmap(x, y, src.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or("docs".into()));
    std::fs::create_dir_all(&out).unwrap();
    let inter = PathBuf::from("/usr/share/fonts/opentype/inter");
    let fonts = Fonts::load(&[inter.join("Inter-Regular.otf")], &[inter.join("Inter-SemiBold.otf")], vec![]);
    let mut r = Renderer::new(fonts);
    let blue = demo::cover("demo:0").unwrap();
    let vol = |frac: f32, label: &str| Some(VolView { incremental: false, frac, label: label.into(), muted: false });

    // 1) Ruhezustand: schmale Karte mit Bewertung
    let card = r.render(
        &View {
            title: "Northern Lights",
            artist: "Aurora Ensemble",
            album: "Night Drive",
            cover: Some(("demo:0", &blue)),
            elapsed: Some(83.0),
            length: Some(254.0),
            paused: false,
            show_progress: true,
            hover: Hit::None,
            active: Hit::None,
            controls: Some(Controls { can_prev: true, can_next: true, can_play_pause: true, playing: true, volume: vol(0.42, "42") }),
            pinned: false,
            rating: RatingView::Stars(Some(7)),
            marquee: None,
            cols: [0.0, 0.0],
        },
        S,
    );
    let (bw, bh) = (card.width() + 80, card.height() + 60);
    let mut bg = background(bw, bh);
    put(&mut bg, &card, 40, 30);
    bg.save_png(out.join("panel.png")).unwrap();

    // 2) Ausgeklappt: beide Randspalten offen, Wiedergabeliste klappt nach oben auf
    let cols = [1.0, 1.0];
    // Gespielte Titel (mit Sternen) über dem laufenden Titel
    let played = |t: &str, r: RowRating| ListRow { text: t.into(), detail: String::new(), marked: false, enabled: true, rating: Some(r), dim: true };
    let mut rows: Vec<ListRow> = vec![
        played("Harbour Bells – Aurora Ensemble", RowRating::Stars(Some(8), false)),
        played("Paper Moons – Mira Holt", RowRating::NotInLibrary(Some("TIDAL"))),
        played("Glass Harbour – Aurora Ensemble", RowRating::Stars(Some(7), false)),
    ];
    rows.extend(
        [
            ("Northern Lights – Aurora Ensemble", "4:14"),
            ("Midnight Ferry – Aurora Ensemble", "5:07"),
            ("Low Tide – Aurora Ensemble", "4:31"),
            ("Signal Fires – Aurora Ensemble feat. Mira Holt", "6:02"),
        ]
        .iter()
        .enumerate()
        .map(|(i, (t, d))| ListRow { text: t.to_string(), detail: d.to_string(), marked: i == 0, enabled: true, rating: None, dim: false }),
    );
    let (x0, x1) = card_bounds(cols);
    let lv = ListView {
        header: "WIEDERGABELISTE",
        header_detail: "4 Titel",
        rows: &rows,
        visible: rows.len(),
        scroll: 0,
        hover: Some(2),
        star_hover: Some((2, 9)),
        marquee: None,
        opens_up: true,
        mark: Mark::Play,
        x0,
        x1,
    };
    let list = r.render_list(&lv, S);
    let panel = r.render(
        &View {
            title: "Northern Lights",
            artist: "Aurora Ensemble",
            album: "Night Drive",
            cover: Some(("demo:0", &blue)),
            elapsed: Some(83.0),
            length: Some(254.0),
            paused: false,
            show_progress: true,
            hover: Hit::None,
            active: Hit::Queue,
            controls: Some(Controls { can_prev: true, can_next: true, can_play_pause: true, playing: true, volume: vol(0.42, "42") }),
            pinned: true,
            rating: RatingView::Stars(Some(7)),
            marquee: None,
            cols,
        },
        S,
    );
    // Lage wie in der App: Liste liegt hinter dem Panel, um LIST_OVERLAP überlappend
    let list_dy = ((LIST_OVERLAP - list_card_h(lv.visible)) * S).round() as i32;
    let top = -list_dy;
    let (bw, bh) = (panel.width() + 80, (top + panel.height() as i32) as u32 + 50);
    let mut bg = background(bw, bh);
    put(&mut bg, &list, 40, 25 + top + list_dy);
    put(&mut bg, &panel, 40, 25 + top);
    bg.save_png(out.join("panel-expanded.png")).unwrap();
    println!("geschrieben: {}", out.display());
}
