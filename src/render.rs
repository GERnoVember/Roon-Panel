//! Zeichnet die Now-Playing-Karte in eine RGBA-Pixmap (vormultipliertes Alpha).
use ab_glyph::{Font, FontVec, GlyphId, PxScale, point};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use tiny_skia::{
    Color, FillRule, FilterQuality, Paint, Path as SkPath, PathBuilder, Pattern, Pixmap,
    PremultipliedColorU8, SpreadMode, Stroke, Transform,
};

/// Fenstergröße in logischen Pixeln (die Karte plus Platz für den Schatten).
pub const WIN_W: f32 = 420.0;
pub const WIN_H: f32 = 140.0;
pub const CARD_X: f32 = 20.0;
pub const CARD_Y: f32 = 20.0;
pub const CARD_W: f32 = 380.0;
pub const CARD_H: f32 = 100.0;
/// Wie weit die Karte beim Ein-/Ausblenden gleitet (logische Pixel).
pub const SLIDE: f32 = 12.0;

const COVER: f32 = 84.0;
const PAD: f32 = 8.0;
const GAP: f32 = 14.0;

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

pub struct View<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    /// (Bildschlüssel, Bild)
    pub cover: Option<(&'a str, &'a image::RgbaImage)>,
    /// 0..1, None = keine Länge bekannt (Radio)
    pub progress: Option<f32>,
    pub paused: bool,
    pub show_progress: bool,
}

pub struct Renderer {
    pub fonts: Option<Fonts>,
    base: Option<(u32, Pixmap)>,
    cover: Option<(String, u32, Pixmap)>,
}

pub fn size_for(scale: f32) -> (u32, u32) {
    ((WIN_W * scale).round() as u32, (WIN_H * scale).round() as u32)
}

impl Renderer {
    pub fn new(fonts: Option<Fonts>) -> Self {
        Self { fonts, base: None, cover: None }
    }

    fn base(&mut self, s: f32) -> Pixmap {
        let key = (s * 1000.0) as u32;
        if let Some((k, pm)) = &self.base {
            if *k == key {
                return pm.clone();
            }
        }
        let (w, h) = size_for(s);
        let mut pm = Pixmap::new(w, h).expect("Pixmap");

        // Schatten: Karte als Maske, weichgezeichnet, leicht nach unten versetzt
        let mut mask = Pixmap::new(w, h).expect("Pixmap");
        mask.fill_path(
            &rrect(CARD_X * s, (CARD_Y + 5.0) * s, CARD_W * s, CARD_H * s, 14.0 * s),
            &paint(0, 0, 0, 255),
            FillRule::Winding,
            Transform::identity(),
            None,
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

        let card = rrect(CARD_X * s, CARD_Y * s, CARD_W * s, CARD_H * s, 14.0 * s);
        pm.fill_path(&card, &paint(22, 22, 26, 238), FillRule::Winding, Transform::identity(), None);
        let half = 0.5 * s;
        let border = rrect(
            CARD_X * s + half,
            CARD_Y * s + half,
            CARD_W * s - 2.0 * half,
            CARD_H * s - 2.0 * half,
            14.0 * s - half,
        );
        let stroke = Stroke { width: s.max(1.0), ..Stroke::default() };
        pm.stroke_path(&border, &paint(255, 255, 255, 28), &stroke, Transform::identity(), None);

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
                pm.fill_path(&cpath, &p, FillRule::Winding, Transform::identity(), None);
            }
            None => {
                pm.fill_path(&cpath, &paint(51, 51, 58, 255), FillRule::Winding, Transform::identity(), None);
                // Notensymbol als Form
                let u = csize / 84.0;
                let (ox, oy) = (cx + 31.0 * u, cy + 22.0 * u);
                let note = paint(255, 255, 255, 80);
                let mut pb = PathBuilder::new();
                pb.push_oval(tiny_skia::Rect::from_xywh(ox, oy + 30.0 * u, 14.0 * u, 11.0 * u).unwrap());
                let head = pb.finish().unwrap();
                pm.fill_path(&head, &note, FillRule::Winding, Transform::identity(), None);
                if let Some(r) = tiny_skia::Rect::from_xywh(ox + 11.0 * u, oy, 3.0 * u, 36.0 * u) {
                    pm.fill_rect(r, &note, Transform::identity(), None);
                }
                let mut pb = PathBuilder::new();
                pb.move_to(ox + 14.0 * u, oy);
                pb.cubic_to(ox + 18.0 * u, oy + 8.0 * u, ox + 26.0 * u, oy + 8.0 * u, ox + 24.0 * u, oy + 20.0 * u);
                pb.cubic_to(ox + 23.0 * u, oy + 13.0 * u, ox + 18.0 * u, oy + 11.0 * u, ox + 14.0 * u, oy + 10.0 * u);
                pb.close();
                if let Some(flag) = pb.finish() {
                    pm.fill_path(&flag, &note, FillRule::Winding, Transform::identity(), None);
                }
            }
        }

        // Text
        let tx = (CARD_X + PAD + COVER + GAP) * s;
        let maxw = (CARD_X + CARD_W - GAP) * s - tx;
        let has_bar = v.show_progress && v.progress.is_some();
        let off = if has_bar { 0.0 } else { 5.0 };
        let base_title = (52.0 + off) * s;
        let (mut title_x, mut title_w) = (tx, maxw);
        if v.paused {
            let bar_h = 10.0 * s;
            let top = base_title - 11.0 * s;
            for i in 0..2 {
                let r = tiny_skia::Rect::from_xywh(tx + i as f32 * 5.0 * s, top, 3.0 * s, bar_h);
                if let Some(r) = r {
                    pm.fill_rect(r, &paint(242, 242, 244, 150), Transform::identity(), None);
                }
            }
            title_x += 14.0 * s;
            title_w -= 14.0 * s;
        }
        if let Some(f) = &self.fonts {
            let fg = [242, 242, 244];
            f.draw(&mut pm, v.title, 1, 15.0 * s, title_x, base_title, title_w, fg, 1.0);
            f.draw(&mut pm, v.artist, 0, 13.0 * s, tx, (71.0 + off) * s, maxw, fg, 0.85);
            f.draw(&mut pm, v.album, 0, 12.0 * s, tx, (88.0 + off) * s, maxw, fg, 0.55);
        }

        // Fortschrittsbalken
        if has_bar {
            let frac = v.progress.unwrap_or(0.0).clamp(0.0, 1.0);
            let y = 98.0 * s;
            let h = (3.0 * s).max(2.0);
            pm.fill_path(&rrect(tx, y, maxw, h, h / 2.0), &paint(255, 255, 255, 38), FillRule::Winding, Transform::identity(), None);
            let fw = maxw * frac;
            if fw >= h {
                let a = if v.paused { 130 } else { 255 };
                pm.fill_path(&rrect(tx, y, fw, h, h / 2.0), &paint(242, 242, 244, a), FillRule::Winding, Transform::identity(), None);
            }
        }
        let _ = Color::TRANSPARENT;
        pm
    }
}
