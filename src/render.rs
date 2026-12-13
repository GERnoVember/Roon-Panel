//! Zeichnet die Now-Playing-Karte in eine RGBA-Pixmap (vormultipliertes Alpha).
use ab_glyph::{Font, FontVec, GlyphId, PxScale, point};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, Path as SkPath, PathBuilder, Pattern, Pixmap,
    PremultipliedColorU8, SpreadMode, Stroke, Transform,
};

/// Fenstergröße in logischen Pixeln (die Karte plus Platz für den Schatten).
pub const WIN_W: f32 = 460.0;
pub const WIN_H: f32 = 144.0;
pub const CARD_X: f32 = 20.0;
pub const CARD_Y: f32 = 20.0;
pub const CARD_W: f32 = 420.0;
pub const CARD_H: f32 = 104.0;
/// Wie weit die Karte beim Ein-/Ausblenden gleitet (logische Pixel).
pub const SLIDE: f32 = 12.0;

const COVER: f32 = 84.0;
const PAD: f32 = 10.0;
const GAP: f32 = 14.0;
const BTN: f32 = 28.0;
const BTN_X: f32 = CARD_X + CARD_W - 12.0 - BTN;
const BTN_QUEUE_Y: f32 = CARD_Y + CARD_H / 2.0 - BTN - 4.0;
const BTN_SOURCE_Y: f32 = CARD_Y + CARD_H / 2.0 + 4.0;
const TEXT_X: f32 = CARD_X + PAD + COVER + GAP;
const TEXT_R: f32 = BTN_X - 10.0;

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
                    // leichte Gamma-Anpassung: helle Schrift auf dunklem Grund wirkt sonst zu dünn
                    let a = (cov.clamp(0.0, 1.0).powf(0.8) * alpha).clamp(0.0, 1.0);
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
        width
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
}

/// Trefferprüfung in logischen Koordinaten (relativ zur Fensterecke).
pub fn hit_test(x: f32, y: f32) -> Hit {
    let inside = |rx: f32, ry: f32, w: f32, h: f32| x >= rx && x < rx + w && y >= ry && y < ry + h;
    if !inside(CARD_X, CARD_Y, CARD_W, CARD_H) {
        return Hit::None;
    }
    if inside(BTN_X - 3.0, BTN_QUEUE_Y - 3.0, BTN + 6.0, BTN + 6.0) {
        return Hit::Queue;
    }
    if inside(BTN_X - 3.0, BTN_SOURCE_Y - 3.0, BTN + 6.0, BTN + 6.0) {
        return Hit::Source;
    }
    Hit::Card
}

/// Bildschirmrechteck eines Buttons in logischen Koordinaten (x, y, w, h).
pub fn button_rect(h: Hit) -> Option<(f32, f32, f32, f32)> {
    match h {
        Hit::Queue => Some((BTN_X, BTN_QUEUE_Y, BTN, BTN)),
        Hit::Source => Some((BTN_X, BTN_SOURCE_Y, BTN, BTN)),
        _ => None,
    }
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
}

pub struct Renderer {
    pub fonts: Option<Fonts>,
    base: Option<(u32, Pixmap)>,
    cover: Option<(String, u32, Pixmap)>,
    list_base: Option<((u32, u32), Pixmap)>,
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
fn card_with_shadow(w: u32, h: u32, card_h: f32, s: f32) -> Pixmap {
    let mut pm = Pixmap::new(w, h).expect("Pixmap");
    let mut mask = Pixmap::new(w, h).expect("Pixmap");
    fill(
        &mut mask,
        &rrect(CARD_X * s, (CARD_Y + 5.0) * s, CARD_W * s, card_h * s, 14.0 * s),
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
    let card = rrect(CARD_X * s, CARD_Y * s, CARD_W * s, card_h * s, 14.0 * s);
    fill(&mut pm, &card, &paint(22, 22, 26, 240));
    pm
}

impl Renderer {
    pub fn new(fonts: Option<Fonts>) -> Self {
        Self { fonts, base: None, cover: None, list_base: None }
    }

    fn base(&mut self, s: f32) -> Pixmap {
        let key = (s * 1000.0) as u32;
        if let Some((k, pm)) = &self.base {
            if *k == key {
                return pm.clone();
            }
        }
        let (w, h) = size_for(s);
        let pm = card_with_shadow(w, h, CARD_H, s);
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
        let mut pm = self.base(s);

        // Rand, beim Überfahren heller
        let half = 0.5 * s;
        let border = rrect(
            CARD_X * s + half,
            CARD_Y * s + half,
            CARD_W * s - 2.0 * half,
            CARD_H * s - 2.0 * half,
            14.0 * s - half,
        );
        let ba = if v.hover == Hit::None { 28 } else { 70 };
        let stroke = Stroke { width: s.max(1.0), ..Stroke::default() };
        pm.stroke_path(&border, &paint(255, 255, 255, ba), &stroke, Transform::identity(), None);

        // Cover
        let cx = ((CARD_X + PAD) * s).round();
        let cy = ((CARD_Y + PAD) * s).round();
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

        // Buttons
        for h in [Hit::Queue, Hit::Source] {
            let (bx, by, bw, bh) = button_rect(h).unwrap();
            let hovered = v.hover == h || v.active == h;
            if hovered {
                fill(&mut pm, &rrect(bx * s, by * s, bw * s, bh * s, 7.0 * s), &paint(255, 255, 255, 32));
            }
            let a = if hovered { 255 } else { 150 };
            let (icx, icy) = ((bx + bw / 2.0) * s, (by + bh / 2.0) * s);
            match h {
                Hit::Queue => icon_queue(&mut pm, icx, icy, s, a),
                _ => icon_source(&mut pm, icx, icy, s, a),
            }
        }

        // Text
        let tx = TEXT_X * s;
        let maxw = (TEXT_R - TEXT_X) * s;
        let has_row = v.show_progress && (v.length.is_some() || v.elapsed.is_some());
        let off = if has_row { 0.0 } else { 8.0 };
        let base_title = (50.0 + off) * s;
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
            f.draw(&mut pm, v.title, 1, 15.0 * s, title_x, base_title, title_w, fg, 1.0);
            f.draw(&mut pm, v.artist, 0, 13.0 * s, tx, (69.0 + off) * s, maxw, fg, 0.85);
            f.draw(&mut pm, v.album, 0, 12.0 * s, tx, (86.0 + off) * s, maxw, fg, 0.55);
        }

        // Zeitzeile: Position | Balken | Länge
        if has_row {
            let tpx = 11.0 * s;
            let base = 112.0 * s;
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
                    fill(&mut pm, &rrect(bx, y, bw, h, h / 2.0), &paint(255, 255, 255, 38));
                    let fw = bw * (elapsed / len).clamp(0.0, 1.0) as f32;
                    if fw >= h {
                        let a = if v.paused { 130 } else { 255 };
                        fill(&mut pm, &rrect(bx, y, fw, h, h / 2.0), &paint(242, 242, 244, a));
                    }
                }
            }
        }
        let _ = Color::TRANSPARENT;
        pm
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
}

pub struct ListView<'a> {
    pub header: &'a str,
    pub header_detail: &'a str,
    pub rows: &'a [ListRow],
    /// Anzahl sichtbarer Zeilen
    pub visible: usize,
    pub scroll: usize,
    pub hover: Option<usize>,
    pub opens_up: bool,
    pub mark: Mark,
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
pub fn list_hit(x: f32, y: f32, n_rows: usize, visible: usize, scroll: usize, opens_up: bool) -> Option<usize> {
    if x < CARD_X + 4.0 || x > CARD_X + CARD_W - 4.0 {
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
        let key = ((s * 1000.0) as u32, (card_h * 10.0) as u32);
        let mut pm = match &self.list_base {
            Some((k, pm)) if *k == key => pm.clone(),
            _ => {
                let pm = card_with_shadow(w, h, card_h, s);
                self.list_base = Some((key, pm.clone()));
                pm
            }
        };
        let half = 0.5 * s;
        let border = rrect(
            CARD_X * s + half,
            CARD_Y * s + half,
            CARD_W * s - 2.0 * half,
            card_h * s - 2.0 * half,
            14.0 * s - half,
        );
        let stroke = Stroke { width: s.max(1.0), ..Stroke::default() };
        pm.stroke_path(&border, &paint(255, 255, 255, 28), &stroke, Transform::identity(), None);

        let fg = [242, 242, 244];
        let top = list_content_top(v.opens_up) * s;
        let left = (CARD_X + 16.0) * s;
        let scrolling = v.rows.len() > v.visible;
        let right = (CARD_X + CARD_W - 16.0 - if scrolling { 6.0 } else { 0.0 }) * s;

        // Kopfzeile
        if let Some(f) = &self.fonts {
            f.draw(&mut pm, v.header, 1, 11.0 * s, left, top + 22.0 * s, f32::MAX, fg, 0.5);
            if !v.header_detail.is_empty() {
                let w = f.measure(v.header_detail, 0, 11.0 * s);
                f.draw(&mut pm, v.header_detail, 0, 11.0 * s, right - w, top + 22.0 * s, f32::MAX, fg, 0.45);
            }
        }
        if let Some(r) = tiny_skia::Rect::from_xywh((CARD_X + 12.0) * s, top + (LIST_HEADER - 1.0) * s, (CARD_W - 24.0) * s, s.max(1.0)) {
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
                    &rrect((CARD_X + 6.0) * s, y0 + 1.0 * s, (CARD_W - 12.0) * s, (LIST_ROW - 2.0) * s, 7.0 * s),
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
            let Some(f) = &self.fonts else { continue };
            let tx = (CARD_X + 34.0) * s;
            let base = y0 + 20.0 * s;
            let cap = (right - tx) * 0.45;
            let dw = if row.detail.is_empty() { 0.0 } else { f.measure(&row.detail, 0, 12.0 * s).min(cap) };
            if dw > 0.0 {
                f.draw(&mut pm, &row.detail, 0, 12.0 * s, right - dw, base, cap, fg, if row.enabled { 0.55 } else { 0.35 });
            }
            let maxw = right - tx - dw - if dw > 0.0 { 14.0 * s } else { 0.0 };
            let alpha = if !row.enabled { 0.5 } else if row.marked { 1.0 } else { 0.88 };
            f.draw(&mut pm, &row.text, if row.marked { 1 } else { 0 }, 13.0 * s, tx, base, maxw, fg, alpha);
        }

        // Scrollbalken
        if scrolling {
            let track_y = top + LIST_HEADER * s + 4.0 * s;
            let track_h = v.visible as f32 * LIST_ROW * s - 8.0 * s;
            let total = v.rows.len() as f32;
            let th = (track_h * v.visible as f32 / total).max(16.0 * s);
            let max_scroll = (v.rows.len() - v.visible) as f32;
            let ty = track_y + (track_h - th) * (v.scroll as f32 / max_scroll).clamp(0.0, 1.0);
            fill(&mut pm, &rrect((CARD_X + CARD_W - 10.0) * s, ty, 3.0 * s, th, 1.5 * s), &paint(255, 255, 255, 70));
        }
        pm
    }
}
