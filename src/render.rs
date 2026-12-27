//! Zeichnet die Now-Playing-Karte in eine RGBA-Pixmap (vormultipliertes Alpha).
use ab_glyph::{Font, FontVec, GlyphId, PxScale, point};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, Path as SkPath, PathBuilder, Pattern, Pixmap,
    PremultipliedColorU8, SpreadMode, Stroke, Transform,
};

/// Fenstergröße in logischen Pixeln (die Karte plus Platz für den Schatten).
pub const WIN_W: f32 = 520.0;
pub const WIN_H: f32 = 190.0;
pub const CARD_X: f32 = 20.0;
pub const CARD_Y: f32 = 20.0;
pub const CARD_W: f32 = 480.0;
pub const CARD_H: f32 = 150.0;
/// Wie weit die Karte beim Ein-/Ausblenden gleitet (logische Pixel).
pub const SLIDE: f32 = 12.0;

const COVER: f32 = 108.0;
const PAD: f32 = 10.0;
const GAP: f32 = 14.0;
const BTN: f32 = 28.0;
// Raster: links Anpinnen/Monitor, rechts Wiedergabeliste/Ausgabegerät –
// jeweils oben bündig mit dem Cover und unten bündig mit dem Cover
const COL_L_X: f32 = CARD_X + PAD;
const COVER_X: f32 = COL_L_X + BTN + PAD;
const COVER_Y: f32 = CARD_Y + PAD;
const BTN_X: f32 = CARD_X + CARD_W - PAD - BTN;
const BTN_TOP_Y: f32 = COVER_Y;
// unten: auf Höhe der Sternezeile (= Bedienzeile)
const BTN_BOTTOM_Y: f32 = CARD_Y + 130.0 - BTN / 2.0;
const TEXT_X: f32 = COVER_X + COVER + GAP;
const TEXT_R: f32 = BTN_X - 12.0;
/// Karte im Ruhezustand (Button-Spalten eingeklappt): knapp um Cover und Text
pub const CARD_X0_MIN: f32 = COVER_X - 14.0;
pub const CARD_X1_MIN: f32 = TEXT_R + 14.0;

/// Linke/rechte Kartenkante (logisch) je nach Ausklappzustand der Spalten 0..1
pub fn card_bounds(cols: [f32; 2]) -> (f32, f32) {
    let x0 = CARD_X0_MIN + (CARD_X - CARD_X0_MIN) * cols[0].clamp(0.0, 1.0);
    let x1 = CARD_X1_MIN + (CARD_X + CARD_W - CARD_X1_MIN) * cols[1].clamp(0.0, 1.0);
    (x0, x1)
}

// Textzeilen (Grundlinien) und Zeitzeile
const TITLE_B: f32 = CARD_Y + 30.0;
const ARTIST_B: f32 = CARD_Y + 49.0;
const ALBUM_B: f32 = CARD_Y + 66.0;
const TIME_B: f32 = CARD_Y + 92.0;
// Sterne mittig unter dem Cover, auf Höhe der Bedienzeile
const STAR_DX: f32 = 19.0;
const STAR_R: f32 = 7.5;
const STAR_X0: f32 = COVER_X + COVER / 2.0 - 2.0 * STAR_DX;
// Bedienzeile
const CTL_Y: f32 = CARD_Y + 130.0; // Mitte der Zeile
const STAR_Y: f32 = CTL_Y;
const CTL_PREV_X: f32 = TEXT_X + 12.0;
const CTL_PLAY_X: f32 = TEXT_X + 46.0;
const CTL_NEXT_X: f32 = TEXT_X + 80.0;
const CTL_MUTE_X: f32 = TEXT_X + 124.0;
const VOL_X0: f32 = TEXT_X + 142.0;
const VOL_X1: f32 = TEXT_R - 42.0;
const VOL_DOWN_X: f32 = TEXT_X + 156.0;
const VOL_UP_X: f32 = TEXT_X + 188.0;

// ---------------------------------------------------------------- Schriften

pub struct Fonts {
    /// 0 = normal, 1 = halbfett, danach Ersatzschriften (z. B. für Japanisch)
    fonts: RefCell<Vec<FontVec>>,
    pending_fallbacks: RefCell<Vec<PathBuf>>,
}

fn load_font(path: &Path) -> Option<FontVec> {
    let data = std::fs::read(path).ok()?;
    let is_collection = path
        .extension()
        .map(|e| e.eq_ignore_ascii_case("ttc"))
        .unwrap_or(false);
    if is_collection {
        FontVec::try_from_vec_and_index(data, 0).ok()
    } else {
        FontVec::try_from_vec(data).ok()
    }
}

fn first_font(paths: &[PathBuf]) -> Option<FontVec> {
    paths.iter().find_map(|p| load_font(p))
}

fn px_scale(font: &FontVec, px: f32) -> PxScale {
    // px entspricht der CSS-Schriftgröße (em), ab_glyph erwartet die Zeilenhöhe.
    let upem = font.units_per_em().unwrap_or(1000.0);
    PxScale::from(px * font.height_unscaled() / upem)
}

impl Fonts {
    pub fn load(regular: &[PathBuf], semibold: &[PathBuf], fallbacks: Vec<PathBuf>) -> Option<Fonts> {
        let reg = first_font(regular)?;
        let semi = first_font(semibold).or_else(|| first_font(regular))?;
        Some(Fonts {
            fonts: RefCell::new(vec![reg, semi]),
            pending_fallbacks: RefCell::new(fallbacks),
        })
    }

    /// Lädt die nächste noch nicht geladene Ersatzschrift (einzeln, um Speicher zu sparen).
    fn load_next_fallback(&self) -> bool {
        loop {
            let next = {
                let mut pending = self.pending_fallbacks.borrow_mut();
                if pending.is_empty() {
                    return false;
                }
                pending.remove(0)
            };
            if let Some(f) = load_font(&next) {
                self.fonts.borrow_mut().push(f);
                return true;
            }
        }
    }

    /// Sucht eine Schrift, die das Zeichen enthält.
    fn find(&self, c: char, primary: usize) -> (usize, GlyphId) {
        loop {
            {
                let fonts = self.fonts.borrow();
                let id = fonts[primary].glyph_id(c);
                if id.0 != 0 || c.is_whitespace() || c.is_control() {
                    return (primary, id);
                }
                for (i, f) in fonts.iter().enumerate().skip(2) {
                    let id = f.glyph_id(c);
                    if id.0 != 0 {
                        return (i, id);
                    }
                }
            }
            if !self.load_next_fallback() {
                return (primary, self.fonts.borrow()[primary].glyph_id(c));
            }
        }
    }
}

struct Laid {
    font: usize,
    id: GlyphId,
    x: f32,
}

impl Fonts {
    fn shape(&self, text: &str, primary: usize, px: f32) -> Vec<(usize, GlyphId, f32)> {
        let found: Vec<(usize, GlyphId)> = text
            .chars()
            .filter(|c| !c.is_control())
            .map(|c| self.find(c, primary))
            .collect();
        let fonts = self.fonts.borrow();
        let mut out = Vec::with_capacity(found.len());
        for (i, &(fi, id)) in found.iter().enumerate() {
            let f = &fonts[fi];
            let s = px_scale(f, px);
            let k = s.x / f.height_unscaled();
            let mut adv = f.h_advance_unscaled(id) * k;
            if let Some(&(nfi, nid)) = found.get(i + 1) {
                if nfi == fi {
                    adv += f.kern_unscaled(id, nid) * k;
                }
            }
            out.push((fi, id, adv));
        }
        out
    }

    /// Setzt Text einzeilig; kürzt mit „…“, wenn er breiter als `maxw` ist.
    fn layout(&self, text: &str, primary: usize, px: f32, maxw: f32) -> (Vec<Laid>, f32) {
        let mut shaped = self.shape(text, primary, px);
        let total: f32 = shaped.iter().map(|g| g.2).sum();
        if total > maxw {
            let ell = self.shape("…", primary, px);
            let ell_w: f32 = ell.iter().map(|g| g.2).sum();
            let mut w = total;
            while let Some(g) = shaped.pop() {
                w -= g.2;
                if w + ell_w <= maxw {
                    break;
                }
            }
            // Leerzeichen vor dem „…“ entfernen
            {
                let fonts = self.fonts.borrow();
                while let Some(&(fi, id, adv)) = shaped.last() {
                    let space = fonts[fi].glyph_id(' ');
                    if id == space {
                        shaped.pop();
                        w -= adv;
                    } else {
                        break;
                    }
                }
            }
            let _ = w;
            shaped.extend(ell);
        }
        let mut x = 0.0;
        let mut out = Vec::with_capacity(shaped.len());
        for (font, id, adv) in shaped {
            out.push(Laid { font, id, x });
            x += adv;
        }
        (out, x)
    }

    pub fn measure(&self, text: &str, primary: usize, px: f32) -> f32 {
        self.layout(text, primary, px, f32::MAX).1
    }

    /// Zeichnet Text; gibt die tatsächliche Breite zurück.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        pm: &mut Pixmap,
        text: &str,
        primary: usize,
        px: f32,
        x: f32,
        baseline: f32,
        maxw: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) -> f32 {
        let (glyphs, width) = self.layout(text, primary, px, maxw);
        self.draw_glyphs(pm, glyphs, px, x, baseline, rgb, alpha, None);
        width
    }

    /// Lauftext: ganze Zeile, um `offset` nach links verschoben, auf [x, x+maxw]
    /// beschnitten, mit weichen Rändern.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_scrolled(
        &self,
        pm: &mut Pixmap,
        text: &str,
        primary: usize,
        px: f32,
        x: f32,
        baseline: f32,
        maxw: f32,
        offset: f32,
        rgb: [u8; 3],
        alpha: f32,
    ) {
        let (glyphs, width) = self.layout(text, primary, px, f32::MAX);
        let fade = px * 0.9;
        let fl = if offset > 0.5 { fade } else { 0.0 };
        let fr = if offset + maxw < width - 0.5 { fade } else { 0.0 };
        self.draw_glyphs(pm, glyphs, px, x - offset, baseline, rgb, alpha, Some((x, x + maxw, fl, fr)));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_glyphs(
        &self,
        pm: &mut Pixmap,
        glyphs: Vec<Laid>,
        px: f32,
        x: f32,
        baseline: f32,
        rgb: [u8; 3],
        alpha: f32,
        clip: Option<(f32, f32, f32, f32)>,
    ) {
        let fonts = self.fonts.borrow();
        let (pw, ph) = (pm.width() as i32, pm.height() as i32);
        let data = pm.data_mut();
        for g in glyphs {
            let f = &fonts[g.font];
            let glyph = g
                .id
                .with_scale_and_position(px_scale(f, px), point(x + g.x, baseline));
            if let Some(outline) = f.outline_glyph(glyph) {
                let b = outline.px_bounds();
                outline.draw(|gx, gy, cov| {
                    let px_x = b.min.x as i32 + gx as i32;
                    let px_y = b.min.y as i32 + gy as i32;
                    if px_x < 0 || px_y < 0 || px_x >= pw || px_y >= ph {
                        return;
                    }
                    let mut edge = 1.0;
                    if let Some((x0, x1, fl, fr)) = clip {
                        let fx = px_x as f32 + 0.5;
                        if fx < x0 || fx > x1 {
                            return;
                        }
                        if fl > 0.0 {
                            edge *= ((fx - x0) / fl).clamp(0.0, 1.0);
                        }
                        if fr > 0.0 {
                            edge *= ((x1 - fx) / fr).clamp(0.0, 1.0);
                        }
                    }
                    // leichte Gamma-Anpassung: helle Schrift auf dunklem Grund wirkt sonst zu dünn
                    let a = (cov.clamp(0.0, 1.0).powf(0.8) * alpha * edge).clamp(0.0, 1.0);
                    if a <= 0.0 {
                        return;
                    }
                    let i = ((px_y * pw + px_x) * 4) as usize;
                    let inv = 1.0 - a;
                    for (c, &src) in rgb.iter().enumerate() {
                        let v = src as f32 * a + data[i + c] as f32 * inv;
                        data[i + c] = v.round().min(255.0) as u8;
                    }
                    let v = 255.0 * a + data[i + 3] as f32 * inv;
                    data[i + 3] = v.round().min(255.0) as u8;
                });
            }
        }
    }
}

// ---------------------------------------------------------------- Formen

fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> SkPath {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish().expect("gültiger Pfad")
}

fn paint(r: u8, g: u8, b: u8, a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, a);
    p.anti_alias = true;
    p
}

fn box_blur(a: &mut [u8], w: usize, h: usize, r: usize) {
    let mut tmp = vec![0u8; a.len()];
    let div = (2 * r + 1) as u32;
    // horizontal
    for y in 0..h {
        let row = &a[y * w..(y + 1) * w];
        let mut sum: u32 = 0;
        for i in 0..=2 * r {
            let x = i as isize - r as isize;
            sum += row[x.clamp(0, w as isize - 1) as usize] as u32;
        }
        for x in 0..w {
            tmp[y * w + x] = (sum / div) as u8;
            let out = (x as isize - r as isize).clamp(0, w as isize - 1) as usize;
            let inn = (x as isize + r as isize + 1).clamp(0, w as isize - 1) as usize;
            sum = sum + row[inn] as u32 - row[out] as u32;
        }
    }
    // vertikal
    for x in 0..w {
        let mut sum: u32 = 0;
        for i in 0..=2 * r {
            let y = (i as isize - r as isize).clamp(0, h as isize - 1) as usize;
            sum += tmp[y * w + x] as u32;
        }
        for y in 0..h {
            a[y * w + x] = (sum / div) as u8;
            let out = (y as isize - r as isize).clamp(0, h as isize - 1) as usize;
            let inn = (y as isize + r as isize + 1).clamp(0, h as isize - 1) as usize;
            sum = sum + tmp[inn * w + x] as u32 - tmp[out * w + x] as u32;
        }
    }
}

// ---------------------------------------------------------------- Karte

/// Bereich unter dem Mauszeiger
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Hit {
    #[default]
    None,
    Card,
    Queue,
    Source,
    Prev,
    PlayPause,
    Next,
    Mute,
    Volume,
    VolDown,
    VolUp,
    /// automatisch ausblenden an/aus
    Pin,
    Monitor,
    /// Textzeile 0 = Titel, 1 = Interpret, 2 = Album (für den Lauftext)
    Line(u8),
    /// Zeitzeile mit Fortschrittsbalken (Klick springt im Titel)
    Progress,
    /// Stern 1–5
    Star(u8),
    /// Rand-Spalte links/rechts (ohne Button) – blendet die Buttons ein
    EdgeL,
    EdgeR,
}

/// Lauftext-Versatz (logische Pixel) nach `t` Sekunden Hover bei `overflow` Pixeln Überlänge:
/// kurz stehen, durchlaufen, am Ende stehen, von vorn.
pub fn marquee_offset(t: f32, overflow: f32) -> f32 {
    if overflow <= 0.0 {
        return 0.0;
    }
    const SPEED: f32 = 35.0;
    const WAIT_START: f32 = 0.9;
    const WAIT_END: f32 = 1.3;
    let travel = overflow / SPEED;
    let tt = t % (WAIT_START + travel + WAIT_END);
    if tt < WAIT_START {
        0.0
    } else if tt < WAIT_START + travel {
        (tt - WAIT_START) * SPEED
    } else {
        overflow
    }
}

/// Zusätzlicher Versatz der Textzeilen, wenn keine Zeitzeile angezeigt wird
pub fn text_offset(has_time_row: bool) -> f32 {
    if has_time_row { 0.0 } else { 8.0 }
}

/// Anteil 0..1 auf dem Lautstärkeregler für eine x-Position (logisch).
pub fn volume_frac(x: f32) -> f32 {
    ((x - VOL_X0) / (VOL_X1 - VOL_X0)).clamp(0.0, 1.0)
}

/// Trefferprüfung in logischen Koordinaten (relativ zur Fensterecke).
pub fn hit_test(x: f32, y: f32, text_off: f32, cols: [f32; 2]) -> Hit {
    let inside = |rx: f32, ry: f32, w: f32, h: f32| x >= rx && x < rx + w && y >= ry && y < ry + h;
    let (x0, x1) = card_bounds(cols);
    if !inside(x0, CARD_Y, x1 - x0, CARD_H) {
        return Hit::None;
    }
    for h in [Hit::Pin, Hit::Monitor, Hit::Queue, Hit::Source] {
        let col = if matches!(h, Hit::Pin | Hit::Monitor) { cols[0] } else { cols[1] };
        let (bx, by, bw, bh) = button_rect(h).unwrap();
        if col > 0.5 && inside(bx - 3.0, by - 3.0, bw + 6.0, bh + 6.0) {
            return h;
        }
    }
    if x < COVER_X - 4.0 {
        return Hit::EdgeL;
    }
    if x > TEXT_R + 4.0 {
        return Hit::EdgeR;
    }
    for k in 0..5u8 {
        let cx = STAR_X0 + k as f32 * STAR_DX;
        if inside(cx - STAR_DX / 2.0, STAR_Y - 11.0, STAR_DX, 22.0) {
            // linke Hälfte = halber Stern; Wert in halben Sternen (1..=10)
            return Hit::Star(2 * k + if x < cx { 1 } else { 2 });
        }
    }
    let row = |cx: f32, r: f32| inside(cx - r, CTL_Y - 14.0, 2.0 * r, 28.0);
    if row(CTL_PREV_X, 15.0) {
        return Hit::Prev;
    }
    if row(CTL_PLAY_X, 17.0) {
        return Hit::PlayPause;
    }
    if row(CTL_NEXT_X, 15.0) {
        return Hit::Next;
    }
    if row(CTL_MUTE_X, 12.0) {
        return Hit::Mute;
    }
    if inside(VOL_X0 - 6.0, CTL_Y - 12.0, VOL_X1 - VOL_X0 + 12.0, 24.0) {
        return Hit::Volume; // bzw. −/+ bei Geräten ohne festen Wert, siehe vol_button_hit
    }
    // Zeitzeile (gibt es nur, wenn die Textzeilen nicht verschoben sind)
    if text_off == 0.0 && inside(TEXT_X, TIME_B - 12.0, TEXT_R - TEXT_X, 18.0) {
        return Hit::Progress;
    }
    for (i, b) in [TITLE_B, ARTIST_B, ALBUM_B].into_iter().enumerate() {
        if inside(TEXT_X, b + text_off - 15.0, TEXT_R - TEXT_X, 20.0) {
            return Hit::Line(i as u8);
        }
    }
    Hit::Card
}

/// Bei Geräten mit schrittweiser Lautstärke liegen dort −/+.
pub fn vol_button_hit(x: f32) -> Hit {
    if (x - VOL_DOWN_X).abs() <= 14.0 {
        Hit::VolDown
    } else if (x - VOL_UP_X).abs() <= 14.0 {
        Hit::VolUp
    } else {
        Hit::Card
    }
}

/// Bildschirmrechteck eines Buttons in logischen Koordinaten (x, y, w, h).
pub fn button_rect(h: Hit) -> Option<(f32, f32, f32, f32)> {
    match h {
        Hit::Pin => Some((COL_L_X, BTN_TOP_Y, BTN, BTN)),
        Hit::Monitor => Some((COL_L_X, BTN_BOTTOM_Y, BTN, BTN)),
        Hit::Queue => Some((BTN_X, BTN_TOP_Y, BTN, BTN)),
        Hit::Source => Some((BTN_X, BTN_BOTTOM_Y, BTN, BTN)),
        _ => None,
    }
}

/// Bewertungsanzeige unter dem Cover
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RatingView {
    Hidden,
    Loading,
    /// Nicht in der Bibliothek: Streaminganbieter (falls bekannt) statt Sternen
    NotInLibrary(Option<&'static str>),
    Stars(Option<u8>),
}

pub struct View<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    /// (Bildschlüssel, Bild)
    pub cover: Option<(&'a str, &'a image::RgbaImage)>,
    /// Position im Titel in Sekunden
    pub elapsed: Option<f64>,
    /// Titellänge in Sekunden (None bei Radio)
    pub length: Option<f64>,
    pub paused: bool,
    pub show_progress: bool,
    pub hover: Hit,
    /// Button, dessen Liste gerade aufgeklappt ist
    pub active: Hit,
    pub controls: Option<Controls>,
    /// dauerhaft angezeigt (nicht automatisch ausblenden)
    pub pinned: bool,
    pub rating: RatingView,
    /// Lauftext: (Zeile, Sekunden seit Hover-Beginn)
    pub marquee: Option<(u8, f32)>,
    /// Sichtbarkeit der Button-Spalten links/rechts (0 = nur Griff, 1 = Buttons)
    pub cols: [f32; 2],
}

#[derive(Clone, Debug)]
pub struct Controls {
    pub can_prev: bool,
    pub can_next: bool,
    pub can_play_pause: bool,
    pub playing: bool,
    pub volume: Option<VolView>,
}

#[derive(Clone, Debug)]
pub struct VolView {
    /// nur −/+ (kein fester Wert)
    pub incremental: bool,
    pub frac: f32,
    pub label: String,
    pub muted: bool,
}

pub struct Renderer {
    pub fonts: Option<Fonts>,
    base: Option<((u32, u32, u32), Pixmap)>,
    cover: Option<(String, u32, Pixmap)>,
    list_base: Option<((u32, u32), Pixmap)>,
    /// Lage des Fortschrittsbalkens beim letzten Zeichnen (logische x-Werte), None = kein Balken
    progress_x: Option<(f32, f32)>,
}

pub fn size_for(scale: f32) -> (u32, u32) {
    ((WIN_W * scale).round() as u32, (WIN_H * scale).round() as u32)
}

fn fill(pm: &mut Pixmap, path: &SkPath, p: &Paint) {
    pm.fill_path(path, p, FillRule::Winding, Transform::identity(), None);
}

/// Wiedergabeliste: drei Linien und ein kleines Play-Dreieck
fn icon_queue(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, a: u8) {
    let p = paint(242, 242, 244, a);
    let lw = 1.8 * s;
    for (i, w) in [(0, 13.0), (1, 13.0), (2, 8.0)] {
        let y = cy + (i as f32 - 1.0) * 5.0 * s - lw / 2.0;
        fill(pm, &rrect(cx - 8.0 * s, y, w * s, lw, lw / 2.0), &p);
    }
    let mut pb = PathBuilder::new();
    pb.move_to(cx + 2.5 * s, cy + 2.5 * s);
    pb.line_to(cx + 8.5 * s, cy + 5.5 * s);
    pb.line_to(cx + 2.5 * s, cy + 8.5 * s);
    pb.close();
    if let Some(t) = pb.finish() {
        fill(pm, &t, &p);
    }
}

fn tri(pm: &mut Pixmap, pts: [(f32, f32); 3], p: &Paint) {
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    pb.line_to(pts[1].0, pts[1].1);
    pb.line_to(pts[2].0, pts[2].1);
    pb.close();
    if let Some(t) = pb.finish() {
        fill(pm, &t, p);
    }
}

fn bar(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, p: &Paint) {
    fill(pm, &rrect(x, y, w, h, (w.min(h) / 2.0).min(1.2 * h)), p);
}

/// Zurück (dir = -1) bzw. Vor (dir = 1)
fn icon_skip(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, dir: f32, a: u8) {
    let p = paint(242, 242, 244, a);
    let h = 5.5 * s;
    tri(pm, [(cx - dir * 5.0 * s, cy - h), (cx + dir * 4.0 * s, cy), (cx - dir * 5.0 * s, cy + h)], &p);
    let bx = cx + dir * 4.5 * s - 1.0 * s;
    bar(pm, bx, cy - h, 2.2 * s, 2.0 * h, &p);
}

/// Lautsprecher mit Wellen bzw. Kreuz (stumm)
fn icon_speaker(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, muted: bool, a: u8) {
    let p = paint(242, 242, 244, a);
    let x = cx - 7.0 * s;
    let mut pb = PathBuilder::new();
    pb.move_to(x, cy - 2.5 * s);
    pb.line_to(x + 3.0 * s, cy - 2.5 * s);
    pb.line_to(x + 7.0 * s, cy - 6.0 * s);
    pb.line_to(x + 7.0 * s, cy + 6.0 * s);
    pb.line_to(x + 3.0 * s, cy + 2.5 * s);
    pb.line_to(x, cy + 2.5 * s);
    pb.close();
    if let Some(t) = pb.finish() {
        fill(pm, &t, &p);
    }
    let st = Stroke { width: 1.5 * s, line_cap: tiny_skia::LineCap::Round, ..Stroke::default() };
    let mut pb = PathBuilder::new();
    if muted {
        pb.move_to(x + 10.0 * s, cy - 3.0 * s);
        pb.line_to(x + 16.0 * s, cy + 3.0 * s);
        pb.move_to(x + 16.0 * s, cy - 3.0 * s);
        pb.line_to(x + 10.0 * s, cy + 3.0 * s);
    } else {
        pb.move_to(x + 9.5 * s, cy - 3.0 * s);
        pb.quad_to(x + 12.0 * s, cy, x + 9.5 * s, cy + 3.0 * s);
        pb.move_to(x + 12.0 * s, cy - 6.0 * s);
        pb.quad_to(x + 16.5 * s, cy, x + 12.0 * s, cy + 6.0 * s);
    }
    if let Some(t) = pb.finish() {
        pm.stroke_path(&t, &p, &st, Transform::identity(), None);
    }
}

fn hover_bg(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, s: f32) {
    fill(pm, &rrect((cx - r) * s, (cy - 13.0) * s, 2.0 * r * s, 26.0 * s, 7.0 * s), &paint(255, 255, 255, 32));
}

/// Pinnnadel: senkrecht = angepinnt (dauerhaft), schräg = automatisch ausblenden
fn icon_pin(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, pinned: bool, a: u8) {
    let p = paint(242, 242, 244, a);
    let t = if pinned { Transform::identity() } else { Transform::from_rotate_at(45.0, cx, cy) };
    let mut pb = PathBuilder::new();
    // Kopf
    pb.move_to(cx - 3.5 * s, cy - 7.0 * s);
    pb.line_to(cx + 3.5 * s, cy - 7.0 * s);
    pb.line_to(cx + 3.0 * s, cy - 1.5 * s);
    pb.line_to(cx + 6.0 * s, cy + 1.0 * s);
    pb.line_to(cx - 6.0 * s, cy + 1.0 * s);
    pb.line_to(cx - 3.0 * s, cy - 1.5 * s);
    pb.close();
    if let Some(head) = pb.finish() {
        if pinned {
            pm.fill_path(&head, &p, FillRule::Winding, t, None);
        } else {
            let st = Stroke { width: 1.4 * s, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
            pm.stroke_path(&head, &p, &st, t, None);
        }
    }
    // Nadel
    if let Some(r) = tiny_skia::Rect::from_xywh(cx - 0.75 * s, cy + 1.0 * s, 1.5 * s, 6.5 * s) {
        let mut pb = PathBuilder::new();
        pb.push_rect(r);
        if let Some(n) = pb.finish() {
            pm.fill_path(&n, &p, FillRule::Winding, t, None);
        }
    }
}

/// Fünfzackiger Stern
fn star_path(cx: f32, cy: f32, r: f32) -> Option<SkPath> {
    let mut pb = PathBuilder::new();
    for i in 0..10 {
        let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let rr = if i % 2 == 0 { r } else { r * 0.45 };
        let (x, y) = (cx + rr * ang.cos(), cy + rr * ang.sin());
        if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
    }
    pb.close();
    pb.finish()
}

/// Linke Hälfte eines Sterns
fn half_star_path(cx: f32, cy: f32, r: f32) -> Option<SkPath> {
    let pts: Vec<(f32, f32)> = (0..10)
        .map(|i| {
            let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            (cx + rr * ang.cos(), cy + rr * ang.sin())
        })
        .collect();
    // Sutherland–Hodgman gegen die Halbebene x <= cx
    let mut out: Vec<(f32, f32)> = Vec::new();
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        let (ain, bin) = (a.0 <= cx, b.0 <= cx);
        if ain {
            out.push(a);
        }
        if ain != bin {
            let t = (cx - a.0) / (b.0 - a.0);
            out.push((cx, a.1 + t * (b.1 - a.1)));
        }
    }
    let mut pb = PathBuilder::new();
    for (i, (x, y)) in out.iter().enumerate() {
        if i == 0 { pb.move_to(*x, *y) } else { pb.line_to(*x, *y) }
    }
    pb.close();
    pb.finish()
}

/// Fünf Sterne mit halben Stufen zeichnen (value/preview in halben Sternen)
#[allow(clippy::too_many_arguments)]
fn draw_stars(pm: &mut Pixmap, x0: f32, dx: f32, cy: f32, r: f32, s: f32, value: u8, preview: Option<u8>, dim: bool) {
    let shown = preview.unwrap_or(value);
    for k in 1..=5u8 {
        let cx = (x0 + (k - 1) as f32 * dx) * s;
        let Some(path) = star_path(cx, cy, r * s) else { continue };
        let full = shown >= 2 * k;
        let half = !full && shown == 2 * k - 1;
        let (fa, oa) = match (dim, preview.is_some()) {
            (true, _) => (110, 45),
            (false, true) => (255, 140),
            (false, false) => (235, 95),
        };
        if full {
            fill(pm, &path, &paint(242, 242, 244, fa));
            continue;
        }
        let st = Stroke { width: 1.2 * s, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
        pm.stroke_path(&path, &paint(242, 242, 244, oa), &st, Transform::identity(), None);
        if half {
            if let Some(h) = half_star_path(cx, cy, r * s) {
                fill(pm, &h, &paint(242, 242, 244, fa));
            }
        }
    }
}

/// Monitor
fn icon_monitor(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, a: u8) {
    let p = paint(242, 242, 244, a);
    let st = Stroke { width: 1.5 * s, ..Stroke::default() };
    pm.stroke_path(&rrect(cx - 7.5 * s, cy - 6.5 * s, 15.0 * s, 10.5 * s, 1.5 * s), &p, &st, Transform::identity(), None);
    bar(pm, cx - 0.75 * s, cy + 4.0 * s, 1.5 * s, 3.0 * s, &p);
    bar(pm, cx - 4.0 * s, cy + 6.5 * s, 8.0 * s, 1.5 * s, &p);
}

/// Wiedergabegerät: Lautsprecher
fn icon_source(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, a: u8) {
    let p = paint(242, 242, 244, a);
    let stroke = Stroke { width: 1.6 * s, ..Stroke::default() };
    let body = rrect(cx - 5.5 * s, cy - 8.0 * s, 11.0 * s, 16.0 * s, 2.0 * s);
    pm.stroke_path(&body, &p, &stroke, Transform::identity(), None);
    let mut pb = PathBuilder::new();
    pb.push_circle(cx, cy - 4.0 * s, 1.3 * s);
    if let Some(c) = pb.finish() {
        fill(pm, &c, &p);
    }
    let mut pb = PathBuilder::new();
    pb.push_circle(cx, cy + 2.5 * s, 2.8 * s);
    if let Some(c) = pb.finish() {
        pm.stroke_path(&c, &p, &Stroke { width: 1.4 * s, ..Stroke::default() }, Transform::identity(), None);
    }
}

/// Karte (abgerundet, halbtransparent) mit weichem Schatten.
fn card_with_shadow(w: u32, h: u32, x0: f32, cw: f32, card_h: f32, s: f32) -> Pixmap {
    let mut pm = Pixmap::new(w, h).expect("Pixmap");
    let mut mask = Pixmap::new(w, h).expect("Pixmap");
    fill(
        &mut mask,
        &rrect(x0 * s, (CARD_Y + 5.0) * s, cw * s, card_h * s, 14.0 * s),
        &paint(0, 0, 0, 255),
    );
    let mut alpha: Vec<u8> = mask.pixels().iter().map(|p| p.alpha()).collect();
    let r = (5.0 * s).round().max(1.0) as usize;
    for _ in 0..3 {
        box_blur(&mut alpha, w as usize, h as usize, r);
    }
    for (px, a) in pm.pixels_mut().iter_mut().zip(alpha) {
        let a = (a as f32 * 0.55) as u8;
        *px = PremultipliedColorU8::from_rgba(0, 0, 0, a).expect("gültig");
    }
    let card = rrect(x0 * s, CARD_Y * s, cw * s, card_h * s, 14.0 * s);
    fill(&mut pm, &card, &paint(22, 22, 26, 240));
    pm
}

impl Renderer {
    pub fn new(fonts: Option<Fonts>) -> Self {
        Self { fonts, base: None, cover: None, list_base: None, progress_x: None }
    }

    fn base(&mut self, s: f32, x0: f32, x1: f32) -> Pixmap {
        let key = ((s * 1000.0) as u32, (x0 * 10.0) as u32, (x1 * 10.0) as u32);
        if let Some((k, pm)) = &self.base {
            if *k == key {
                return pm.clone();
            }
        }
        let (w, h) = size_for(s);
        let pm = card_with_shadow(w, h, x0, x1 - x0, CARD_H, s);
        self.base = Some((key, pm.clone()));
        pm
    }

    fn cover_pixmap(&mut self, key: &str, img: &image::RgbaImage, size: u32) -> Pixmap {
        if let Some((k, sz, pm)) = &self.cover {
            if k == key && *sz == size {
                return pm.clone();
            }
        }
        let resized =
            image::imageops::resize(img, size, size, image::imageops::FilterType::CatmullRom);
        let mut pm = Pixmap::new(size, size).expect("Pixmap");
        for (dst, src) in pm.pixels_mut().iter_mut().zip(resized.pixels()) {
            let [r, g, b, a] = src.0;
            let m = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
            *dst = PremultipliedColorU8::from_rgba(m(r), m(g), m(b), a).expect("gültig");
        }
        self.cover = Some((key.to_string(), size, pm.clone()));
        pm
    }

    pub fn render(&mut self, v: &View, s: f32) -> Pixmap {
        let (x0, x1) = card_bounds(v.cols);
        let mut pm = self.base(s, x0, x1);

        // Rand, beim Überfahren heller
        let half = 0.5 * s;
        let border = rrect(
            x0 * s + half,
            CARD_Y * s + half,
            (x1 - x0) * s - 2.0 * half,
            CARD_H * s - 2.0 * half,
            14.0 * s - half,
        );
        let ba = if v.hover == Hit::None { 28 } else { 70 };
        let stroke = Stroke { width: s.max(1.0), ..Stroke::default() };
        pm.stroke_path(&border, &paint(255, 255, 255, ba), &stroke, Transform::identity(), None);

        // Cover
        let cx = (COVER_X * s).round();
        let cy = (COVER_Y * s).round();
        let csize = (COVER * s).round();
        let cpath = rrect(cx, cy, csize, csize, 8.0 * s);
        match v.cover {
            Some((key, img)) => {
                let cp = self.cover_pixmap(key, img, csize as u32);
                let pat = Pattern::new(
                    cp.as_ref(),
                    SpreadMode::Pad,
                    FilterQuality::Nearest,
                    1.0,
                    Transform::from_translate(cx, cy),
                );
                let mut p = Paint::default();
                p.shader = pat;
                p.anti_alias = true;
                fill(&mut pm, &cpath, &p);
            }
            None => {
                fill(&mut pm, &cpath, &paint(51, 51, 58, 255));
                // Notensymbol als Form
                let u = csize / 84.0;
                let (ox, oy) = (cx + 31.0 * u, cy + 22.0 * u);
                let note = paint(255, 255, 255, 80);
                let mut pb = PathBuilder::new();
                pb.push_oval(tiny_skia::Rect::from_xywh(ox, oy + 30.0 * u, 14.0 * u, 11.0 * u).unwrap());
                if let Some(head) = pb.finish() {
                    fill(&mut pm, &head, &note);
                }
                if let Some(r) = tiny_skia::Rect::from_xywh(ox + 11.0 * u, oy, 3.0 * u, 36.0 * u) {
                    pm.fill_rect(r, &note, Transform::identity(), None);
                }
                let mut pb = PathBuilder::new();
                pb.move_to(ox + 14.0 * u, oy);
                pb.cubic_to(ox + 18.0 * u, oy + 8.0 * u, ox + 26.0 * u, oy + 8.0 * u, ox + 24.0 * u, oy + 20.0 * u);
                pb.cubic_to(ox + 23.0 * u, oy + 13.0 * u, ox + 18.0 * u, oy + 11.0 * u, ox + 14.0 * u, oy + 10.0 * u);
                pb.close();
                if let Some(flag) = pb.finish() {
                    fill(&mut pm, &flag, &note);
                }
            }
        }

        // Griffe: zeigen an, dass am Rand Buttons erscheinen
        for (i, gx) in [(0, x0 + 5.0), (1, x1 - 6.0)] {
            // hauchdünne Linie: 1 Gerätepixel breit, kurz, blass
            let ga = ((1.0 - v.cols[i]) * 45.0) as u8;
            if ga > 2 {
                let h = (14.0 * s).round();
                let gy = ((COVER_Y + COVER / 2.0) * s - h / 2.0).round();
                if let Some(r) = tiny_skia::Rect::from_xywh((gx * s).round(), gy, 1.0, h) {
                    pm.fill_rect(r, &paint(255, 255, 255, ga), Transform::identity(), None);
                }
            }
        }

        // Buttons: links Anpinnen/Monitor, rechts Wiedergabeliste/Ausgabegerät (nur bei Hover am Rand)
        for h in [Hit::Pin, Hit::Monitor, Hit::Queue, Hit::Source] {
            let col = if matches!(h, Hit::Pin | Hit::Monitor) { v.cols[0] } else { v.cols[1] };
            if col <= 0.01 {
                continue;
            }
            let k = |a: u8| (a as f32 * col) as u8;
            let (bx, by, bw, bh) = button_rect(h).unwrap();
            let pinned_lit = h == Hit::Pin && v.pinned;
            let lit = v.hover == h || v.active == h;
            if lit || pinned_lit {
                let a = if lit { 32 } else { 22 };
                fill(&mut pm, &rrect(bx * s, by * s, bw * s, bh * s, 7.0 * s), &paint(255, 255, 255, k(a)));
            }
            let a = k(if lit { 255 } else if pinned_lit { 230 } else { 150 });
            let (icx, icy) = ((bx + bw / 2.0) * s, (by + bh / 2.0) * s);
            match h {
                Hit::Pin => icon_pin(&mut pm, icx, icy, s, v.pinned, a),
                Hit::Monitor => icon_monitor(&mut pm, icx, icy, s, a),
                Hit::Queue => icon_queue(&mut pm, icx, icy, s, a),
                _ => icon_source(&mut pm, icx, icy, s, a),
            }
        }

        // Sterne unter dem Cover
        self.draw_rating(&mut pm, v.rating, v.hover, s);

        // Text
        let tx = TEXT_X * s;
        let maxw = (TEXT_R - TEXT_X) * s;
        let has_row = v.show_progress && (v.length.is_some() || v.elapsed.is_some());
        let off = text_offset(has_row);
        let base_title = (TITLE_B + off) * s;
        let (mut title_x, mut title_w) = (tx, maxw);
        if v.paused {
            let bar_h = 10.0 * s;
            let top = base_title - 11.0 * s;
            for i in 0..2 {
                if let Some(r) = tiny_skia::Rect::from_xywh(tx + i as f32 * 5.0 * s, top, 3.0 * s, bar_h) {
                    pm.fill_rect(r, &paint(242, 242, 244, 150), Transform::identity(), None);
                }
            }
            title_x += 14.0 * s;
            title_w -= 14.0 * s;
        }
        let fg = [242, 242, 244];
        if let Some(f) = &self.fonts {
            let lines: [(&str, usize, f32, f32, f32, f32, f32); 3] = [
                (v.title, 1, 15.0, title_x, base_title, title_w, 1.0),
                (v.artist, 0, 13.0, tx, (ARTIST_B + off) * s, maxw, 0.85),
                (v.album, 0, 12.0, tx, (ALBUM_B + off) * s, maxw, 0.55),
            ];
            for (i, (text, font, size, x, base, w, alpha)) in lines.into_iter().enumerate() {
                let px = size * s;
                let overflow = f.measure(text, font, px) - w;
                match v.marquee {
                    Some((line, t)) if line as usize == i && overflow > 0.0 => {
                        let offset = marquee_offset(t, overflow / s) * s;
                        f.draw_scrolled(&mut pm, text, font, px, x, base, w, offset, fg, alpha);
                    }
                    _ => {
                        f.draw(&mut pm, text, font, px, x, base, w, fg, alpha);
                    }
                }
            }
        }

        // Zeitzeile: Position | Balken | Länge
        self.progress_x = None;
        if has_row {
            let tpx = 11.0 * s;
            let base = TIME_B * s;
            let elapsed = v.elapsed.unwrap_or(0.0).max(0.0);
            let el_txt = crate::model::fmt_time(match v.length {
                Some(l) => elapsed.min(l),
                None => elapsed,
            });
            let len_txt = v.length.map(crate::model::fmt_time);
            // Platz nach der breitesten Ziffernfolge reservieren, damit der Balken nicht springt
            let pattern = |t: &str| t.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect::<String>();
            let width_of = |t: &str| self.fonts.as_ref().map(|f| f.measure(&pattern(t), 0, tpx)).unwrap_or(0.0);
            let reserve = width_of(len_txt.as_deref().unwrap_or(&el_txt)).max(width_of(&el_txt));
            if let Some(f) = &self.fonts {
                f.draw(&mut pm, &el_txt, 0, tpx, tx, base, f32::MAX, fg, 0.6);
                if let Some(l) = &len_txt {
                    let w = f.measure(l, 0, tpx);
                    f.draw(&mut pm, l, 0, tpx, tx + maxw - w, base, f32::MAX, fg, 0.6);
                }
            }
            if let Some(len) = v.length.filter(|l| *l > 0.0) {
                let gap = 8.0 * s;
                let bx = tx + reserve + gap;
                let bw = maxw - 2.0 * (reserve + gap);
                let h = (3.0 * s).max(2.0);
                let y = base - 4.0 * s - h / 2.0;
                if bw > 10.0 {
                    self.progress_x = Some((bx / s, (bx + bw) / s));
                    let hover = v.hover == Hit::Progress;
                    fill(&mut pm, &rrect(bx, y, bw, h, h / 2.0), &paint(255, 255, 255, if hover { 70 } else { 38 }));
                    let fw = bw * (elapsed / len).clamp(0.0, 1.0) as f32;
                    if fw >= h {
                        let a = if v.paused { 130 } else { 255 };
                        fill(&mut pm, &rrect(bx, y, fw, h, h / 2.0), &paint(242, 242, 244, a));
                    }
                }
            }
        }
        if let Some(c) = &v.controls {
            self.draw_controls(&mut pm, c, v.hover, s);
        }
        let _ = Color::TRANSPARENT;
        pm
    }

    /// Anteil 0..1 auf dem Fortschrittsbalken für eine x-Position (logisch); None = kein Balken
    pub fn progress_frac(&self, x: f32) -> Option<f32> {
        let (x0, x1) = self.progress_x?;
        (x1 > x0).then(|| ((x - x0) / (x1 - x0)).clamp(0.0, 1.0))
    }

    /// Überlänge (logische Pixel) einer Textzeile; > 0 heißt: Lauftext möglich
    pub fn line_overflow(&self, v: &View, line: u8) -> f32 {
        let Some(f) = &self.fonts else { return 0.0 };
        let maxw = TEXT_R - TEXT_X;
        let (text, font, size, w) = match line {
            0 => (v.title, 1, 15.0, maxw - if v.paused { 14.0 } else { 0.0 }),
            1 => (v.artist, 0, 13.0, maxw),
            _ => (v.album, 0, 12.0, maxw),
        };
        // in großer Auflösung messen, damit Rundung keine Rolle spielt
        f.measure(text, font, size * 4.0) / 4.0 - w
    }

    fn draw_rating(&self, pm: &mut Pixmap, r: RatingView, hover: Hit, s: f32) {
        let cy = STAR_Y * s;
        match r {
            RatingView::Hidden => {}
            RatingView::NotInLibrary(source) => {
                if let Some(f) = &self.fonts {
                    let t = source.unwrap_or("nicht in Bibliothek");
                    let px = 10.5 * s;
                    let w = f.measure(t, 0, px);
                    let cx = (COVER_X + COVER / 2.0) * s;
                    f.draw(pm, t, 0, px, cx - w / 2.0, cy + 3.5 * s, f32::MAX, [242, 242, 244], 0.45);
                }
            }
            RatingView::Loading | RatingView::Stars(_) => {
                let current = if let RatingView::Stars(Some(n)) = r { n } else { 0 };
                let preview = match (r, hover) {
                    (RatingView::Stars(_), Hit::Star(k)) => Some(k),
                    _ => None,
                };
                draw_stars(pm, STAR_X0, STAR_DX, cy, STAR_R, s, current, preview, r == RatingView::Loading);
            }
        }
    }

    fn draw_controls(&self, pm: &mut Pixmap, c: &Controls, hover: Hit, s: f32) {
        let cy = CTL_Y * s;
        let a = |enabled: bool, h: Hit| if !enabled { 60 } else if hover == h { 255 } else { 190 };
        if hover == Hit::Prev && c.can_prev {
            hover_bg(pm, CTL_PREV_X, CTL_Y, 14.0, s);
        }
        if hover == Hit::Next && c.can_next {
            hover_bg(pm, CTL_NEXT_X, CTL_Y, 14.0, s);
        }
        icon_skip(pm, CTL_PREV_X * s, cy, s, -1.0, a(c.can_prev, Hit::Prev));
        icon_skip(pm, CTL_NEXT_X * s, cy, s, 1.0, a(c.can_next, Hit::Next));

        // Play/Pause: heller Kreis mit dunklem Symbol
        let ca = if !c.can_play_pause { 70 } else if hover == Hit::PlayPause { 255 } else { 225 };
        let r = if hover == Hit::PlayPause && c.can_play_pause { 14.5 } else { 13.5 };
        let mut pb = PathBuilder::new();
        pb.push_circle(CTL_PLAY_X * s, cy, r * s);
        if let Some(circle) = pb.finish() {
            fill(pm, &circle, &paint(242, 242, 244, ca));
        }
        let dark = paint(22, 22, 26, 255);
        let px = CTL_PLAY_X * s;
        if c.playing {
            bar(pm, px - 4.5 * s, cy - 5.5 * s, 3.0 * s, 11.0 * s, &dark);
            bar(pm, px + 1.5 * s, cy - 5.5 * s, 3.0 * s, 11.0 * s, &dark);
        } else {
            tri(pm, [(px - 3.5 * s, cy - 6.0 * s), (px + 6.0 * s, cy), (px - 3.5 * s, cy + 6.0 * s)], &dark);
        }

        // Lautstärke
        let Some(vol) = &c.volume else { return };
        if hover == Hit::Mute {
            hover_bg(pm, CTL_MUTE_X, CTL_Y, 13.0, s);
        }
        icon_speaker(pm, CTL_MUTE_X * s, cy, s, vol.muted, if hover == Hit::Mute { 255 } else { 190 });
        if vol.incremental {
            for (x, plus, h) in [(VOL_DOWN_X, false, Hit::VolDown), (VOL_UP_X, true, Hit::VolUp)] {
                if hover == h {
                    hover_bg(pm, x, CTL_Y, 13.0, s);
                }
                let p = paint(242, 242, 244, if hover == h { 255 } else { 190 });
                bar(pm, (x - 5.0) * s, cy - 0.9 * s, 10.0 * s, 1.8 * s, &p);
                if plus {
                    bar(pm, x * s - 0.9 * s, cy - 5.0 * s, 1.8 * s, 10.0 * s, &p);
                }
            }
            return;
        }
        let (x0, x1) = (VOL_X0 * s, VOL_X1 * s);
        let h = (3.0 * s).max(2.0);
        fill(pm, &rrect(x0, cy - h / 2.0, x1 - x0, h, h / 2.0), &paint(255, 255, 255, 38));
        let fx = x0 + (x1 - x0) * vol.frac.clamp(0.0, 1.0);
        let fa = if vol.muted { 110 } else { 242 };
        if fx - x0 >= h {
            fill(pm, &rrect(x0, cy - h / 2.0, fx - x0, h, h / 2.0), &paint(242, 242, 244, fa));
        }
        let kr = if hover == Hit::Volume { 6.0 } else { 5.0 };
        let mut pb = PathBuilder::new();
        pb.push_circle(fx, cy, kr * s);
        if let Some(k) = pb.finish() {
            fill(pm, &k, &paint(242, 242, 244, if vol.muted { 150 } else { 255 }));
        }
        if let Some(f) = &self.fonts {
            let tpx = 11.0 * s;
            let w = f.measure(&vol.label, 0, tpx);
            f.draw(pm, &vol.label, 0, tpx, TEXT_R * s - w, cy + 4.0 * s, f32::MAX, [242, 242, 244], 0.6);
        }
    }
}

// ---------------------------------------------------------------- Aufklappliste

pub const LIST_ROW: f32 = 30.0;
pub const LIST_HEADER: f32 = 34.0;
/// So weit liegt die Liste hinter dem Panel (dort verschwinden die runden Ecken).
pub const LIST_OVERLAP: f32 = 18.0;
pub const LIST_PAD: f32 = 8.0;
pub const LIST_MAX_ROWS: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// laufender Titel
    Play,
    /// gewählter Eintrag
    Check,
}

#[derive(Clone, Debug)]
pub struct ListRow {
    pub text: String,
    pub detail: String,
    pub marked: bool,
    pub enabled: bool,
    /// Sterne rechts statt `detail` (Wiedergabeverlauf)
    pub rating: Option<RowRating>,
    /// blasser darstellen (schon gespielt)
    pub dim: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowRating {
    /// Bewertung in halben Sternen (None = keine); busy = wird gerade gespeichert
    Stars(Option<u8>, bool),
    /// Nicht in der Bibliothek: Streaminganbieter (falls bekannt)
    NotInLibrary(Option<&'static str>),
    Unknown,
}

const ROW_STAR_DX: f32 = 13.0;
const ROW_STAR_R: f32 = 5.2;

fn list_right(x1: f32, scrolling: bool) -> f32 {
    x1 - 16.0 - if scrolling { 6.0 } else { 0.0 }
}

/// Stern unter dem Mauszeiger in einer Listenzeile (halbe Sterne 1..=10)
pub fn list_star_hit(x: f32, x1: f32, scrolling: bool) -> Option<u8> {
    let right = list_right(x1, scrolling);
    let left = right - 5.0 * ROW_STAR_DX;
    if x < left - 2.0 || x > right + 2.0 {
        return None;
    }
    let k = (((x - left) / ROW_STAR_DX).floor() as i32).clamp(0, 4) as u8;
    let cx = left + (k as f32 + 0.5) * ROW_STAR_DX;
    Some(2 * k + if x < cx { 1 } else { 2 })
}

pub struct ListView<'a> {
    pub header: &'a str,
    pub header_detail: &'a str,
    pub rows: &'a [ListRow],
    /// Anzahl sichtbarer Zeilen
    pub visible: usize,
    pub scroll: usize,
    pub hover: Option<usize>,
    /// (Zeile, Sterne) unter der Maus – Vorschau
    pub star_hover: Option<(usize, u8)>,
    /// Lauftext der Zeile unter der Maus: Sekunden seit Beginn des Hoverns
    pub marquee: Option<f32>,
    pub opens_up: bool,
    pub mark: Mark,
    /// Kartenkanten (wie das Panel)
    pub x0: f32,
    pub x1: f32,
}

pub fn list_card_h(visible: usize) -> f32 {
    LIST_HEADER + visible.max(1) as f32 * LIST_ROW + LIST_PAD + LIST_OVERLAP
}

pub fn list_win_h(visible: usize) -> f32 {
    list_card_h(visible) + 2.0 * CARD_Y
}

fn list_content_top(opens_up: bool) -> f32 {
    CARD_Y + if opens_up { 0.0 } else { LIST_OVERLAP }
}

/// Zeile unter dem Mauszeiger (logische Koordinaten relativ zum Listenfenster).
#[allow(clippy::too_many_arguments)]
pub fn list_hit(x: f32, y: f32, n_rows: usize, visible: usize, scroll: usize, opens_up: bool, x0: f32, x1: f32) -> Option<usize> {
    if x < x0 + 4.0 || x > x1 - 4.0 {
        return None;
    }
    let top = list_content_top(opens_up) + LIST_HEADER;
    if y < top {
        return None;
    }
    let i = ((y - top) / LIST_ROW) as usize;
    if i >= visible || scroll + i >= n_rows {
        return None;
    }
    Some(scroll + i)
}

impl Renderer {
    pub fn render_list(&mut self, v: &ListView, s: f32) -> Pixmap {
        let card_h = list_card_h(v.visible);
        let w = (WIN_W * s).round() as u32;
        let h = (list_win_h(v.visible) * s).round() as u32;
        let key = ((s * 1000.0) as u32, (card_h * 10.0) as u32 ^ ((v.x0 * 10.0) as u32) << 12 ^ ((v.x1 * 10.0) as u32) << 22);
        let mut pm = match &self.list_base {
            Some((k, pm)) if *k == key => pm.clone(),
            _ => {
                let pm = card_with_shadow(w, h, v.x0, v.x1 - v.x0, card_h, s);
                self.list_base = Some((key, pm.clone()));
                pm
            }
        };
        let half = 0.5 * s;
        let border = rrect(
            v.x0 * s + half,
            CARD_Y * s + half,
            (v.x1 - v.x0) * s - 2.0 * half,
            card_h * s - 2.0 * half,
            14.0 * s - half,
        );
        let stroke = Stroke { width: s.max(1.0), ..Stroke::default() };
        pm.stroke_path(&border, &paint(255, 255, 255, 28), &stroke, Transform::identity(), None);

        let fg = [242, 242, 244];
        let top = list_content_top(v.opens_up) * s;
        let left = (v.x0 + 16.0) * s;
        let scrolling = v.rows.len() > v.visible;
        let right = list_right(v.x1, scrolling) * s;

        // Kopfzeile
        if let Some(f) = &self.fonts {
            f.draw(&mut pm, v.header, 1, 11.0 * s, left, top + 22.0 * s, f32::MAX, fg, 0.5);
            if !v.header_detail.is_empty() {
                let w = f.measure(v.header_detail, 0, 11.0 * s);
                f.draw(&mut pm, v.header_detail, 0, 11.0 * s, right - w, top + 22.0 * s, f32::MAX, fg, 0.45);
            }
        }
        if let Some(r) = tiny_skia::Rect::from_xywh((v.x0 + 12.0) * s, top + (LIST_HEADER - 1.0) * s, ((v.x1 - v.x0) - 24.0) * s, s.max(1.0)) {
            pm.fill_rect(r, &paint(255, 255, 255, 20), Transform::identity(), None);
        }

        // Zeilen
        let n = v.rows.len().saturating_sub(v.scroll).min(v.visible);
        for vi in 0..n {
            let idx = v.scroll + vi;
            let row = &v.rows[idx];
            let y0 = top + (LIST_HEADER + vi as f32 * LIST_ROW) * s;
            if v.hover == Some(idx) && row.enabled {
                fill(
                    &mut pm,
                    &rrect((v.x0 + 6.0) * s, y0 + 1.0 * s, ((v.x1 - v.x0) - 12.0) * s, (LIST_ROW - 2.0) * s, 7.0 * s),
                    &paint(255, 255, 255, 26),
                );
            }
            let cy = y0 + LIST_ROW / 2.0 * s;
            if row.marked {
                let p = paint(242, 242, 244, 230);
                let mut pb = PathBuilder::new();
                match v.mark {
                    Mark::Play => {
                        pb.move_to(left, cy - 4.5 * s);
                        pb.line_to(left + 8.0 * s, cy);
                        pb.line_to(left, cy + 4.5 * s);
                        pb.close();
                        if let Some(t) = pb.finish() {
                            fill(&mut pm, &t, &p);
                        }
                    }
                    Mark::Check => {
                        pb.move_to(left, cy);
                        pb.line_to(left + 3.5 * s, cy + 3.5 * s);
                        pb.line_to(left + 10.0 * s, cy - 4.0 * s);
                        if let Some(t) = pb.finish() {
                            let st = Stroke { width: 1.8 * s, line_cap: tiny_skia::LineCap::Round, ..Stroke::default() };
                            pm.stroke_path(&t, &p, &st, Transform::identity(), None);
                        }
                    }
                }
            }
            // Sterne rechts (Verlauf)
            let mut star_w = 0.0;
            if let Some(rr) = row.rating {
                star_w = 5.0 * ROW_STAR_DX * s;
                let x0 = right / s - 5.0 * ROW_STAR_DX + ROW_STAR_DX / 2.0;
                match rr {
                    RowRating::Stars(val, busy) => {
                        let preview = v.star_hover.filter(|(r, _)| *r == idx && !busy).map(|(_, k)| k);
                        draw_stars(&mut pm, x0, ROW_STAR_DX, cy, ROW_STAR_R, s, val.unwrap_or(0), preview, busy);
                    }
                    RowRating::NotInLibrary(_) | RowRating::Unknown => {
                        if let Some(f) = &self.fonts {
                            let t = match rr {
                                RowRating::NotInLibrary(src) => src.unwrap_or("nicht in Bibliothek"),
                                _ => "–",
                            };
                            let w = f.measure(t, 0, 10.5 * s);
                            f.draw(&mut pm, t, 0, 10.5 * s, right - w, y0 + 19.5 * s, f32::MAX, fg, 0.4);
                        }
                    }
                }
            }
            let Some(f) = &self.fonts else { continue };
            let tx = (v.x0 + 34.0) * s;
            let base = y0 + 20.0 * s;
            let cap = (right - tx) * 0.45;
            let dw = if star_w > 0.0 {
                star_w
            } else if row.detail.is_empty() {
                0.0
            } else {
                f.measure(&row.detail, 0, 12.0 * s).min(cap)
            };
            if dw > 0.0 && star_w == 0.0 {
                f.draw(&mut pm, &row.detail, 0, 12.0 * s, right - dw, base, cap, fg, if row.enabled { 0.55 } else { 0.35 });
            }
            let maxw = right - tx - dw - if dw > 0.0 { 14.0 * s } else { 0.0 };
            let alpha = if !row.enabled { 0.5 } else if row.marked { 1.0 } else if row.dim { 0.6 } else { 0.88 };
            let font = if row.marked { 1 } else { 0 };
            let px = 13.0 * s;
            let overflow = f.measure(&row.text, font, px) - maxw;
            match v.marquee {
                // Zu lange Zeile unter der Maus läuft durch, sonst endet sie mit „…“
                Some(t) if v.hover == Some(idx) && overflow > 0.0 => {
                    let offset = marquee_offset(t, overflow / s) * s;
                    f.draw_scrolled(&mut pm, &row.text, font, px, tx, base, maxw, offset, fg, alpha);
                }
                _ => {
                    f.draw(&mut pm, &row.text, font, px, tx, base, maxw, fg, alpha);
                }
            }
        }

        // Scrollbalken
        if scrolling {
            let track_y = top + LIST_HEADER * s + 4.0 * s;
            let track_h = v.visible as f32 * LIST_ROW * s - 8.0 * s;
            let total = v.rows.len() as f32;
            let th = (track_h * v.visible as f32 / total).max(16.0 * s);
            let max_scroll = (v.rows.len() - v.visible) as f32;
            let ty = track_y + (track_h - th) * (v.scroll as f32 / max_scroll).clamp(0.0, 1.0);
            fill(&mut pm, &rrect((v.x1 - 10.0) * s, ty, 3.0 * s, th, 1.5 * s), &paint(255, 255, 255, 70));
        }
        pm
    }
}
