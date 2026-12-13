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
        (1.0, View { title: "Roygbiv", artist: "Boards of Canada", album: "Music Has the Right to Children", cover: Some(("demo:3", &c1)), elapsed: Some(83.0), length: Some(151.0), paused: false, show_progress: true, hover: Hit::None }),
        (1.0, View { title: "Weit entfernt von allem, was ich je gekannt habe – ein sehr langer Titel", artist: "Beispielband", album: "Langes Album", cover: None, elapsed: Some(3725.0), length: Some(4810.0), paused: true, show_progress: true, hover: Hit::Queue }),
        (1.0, View { title: "Radio Paradise", artist: "Live-Stream", album: "", cover: Some(("demo:4", &c4)), elapsed: Some(1312.0), length: None, paused: false, show_progress: true, hover: Hit::Card }),
        (1.5, View { title: "Sakura", artist: "坂本龍一", album: "Ryuichi Sakamoto: Playing the Piano", cover: Some(("demo:4", &c4)), elapsed: Some(10.0), length: Some(245.0), paused: false, show_progress: false, hover: Hit::Source }),
    ];
    for (i, (s, v)) in cases.iter().enumerate() {
        let pm = r.render(v, *s);
        pm.save_png(format!("/tmp/card{i}.png")).unwrap();
    }
}
