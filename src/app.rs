//! Windows-Oberfläche: Overlay-Fenster (Layered Window), Tray-Symbol, Menü, Hotkey.
use crate::roon;
use roon_nowplaying::config::{Config, Corner, Mode};
use roon_nowplaying::demo::{self, DEMO_ZONE_ID, Demo};
use roon_nowplaying::model::{Msg, PlayState, ZoneInfo};
use roon_nowplaying::render::{self, Fonts, Renderer, SLIDE, View};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const WM_APP_ROON: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const TIMER_TICK: usize = 1;
const TIMER_ANIM: usize = 2;
const HOTKEY_ID: i32 = 1;
const CMD_BASE: usize = 1000;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "Roon Now Playing Overlay";
const APP_NAME: &str = "Roon Now Playing Overlay";

// ---------------------------------------------------------------- Hilfen

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide(dst: &mut [u16], s: &str) {
    let mut n = 0;
    for (d, c) in dst.iter_mut().zip(s.encode_utf16()) {
        *d = c;
        n += 1;
    }
    let n = n.min(dst.len() - 1);
    dst[n] = 0;
}

static LOG: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();

fn init_log(dir: &Path) {
    let path = dir.join("log.txt");
    let _ = std::fs::create_dir_all(dir);
    if std::fs::metadata(&path).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    let f = std::fs::OpenOptions::new().create(true).append(true).open(path).ok();
    let _ = LOG.set(Mutex::new(f));
}

pub fn log(msg: &str) {
    if let Some(m) = LOG.get() {
        if let Ok(mut g) = m.lock() {
            if let Some(f) = g.as_mut() {
                let t = unsafe { GetLocalTime() };
                let _ = writeln!(
                    f,
                    "{:04}-{:02}-{:02} {:02}:{:02}:{:02}  {}",
                    t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, msg
                );
            }
        }
    }
}

fn data_dir() -> PathBuf {
    // Portabler Betrieb: liegt eine config.json neben der EXE, wird dieser Ordner benutzt.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("config.json").exists() {
                return dir.to_path_buf();
            }
        }
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    base.join("RoonNowPlayingOverlay")
}

fn load_fonts() -> Option<Fonts> {
    let windir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let fd = windir.join("Fonts");
    let p = |names: &[&str]| names.iter().map(|n| fd.join(n)).collect::<Vec<_>>();
    Fonts::load(
        &p(&["segoeui.ttf", "arial.ttf", "tahoma.ttf"]),
        &p(&["seguisb.ttf", "segoeuib.ttf", "arialbd.ttf", "tahomabd.ttf"]),
        p(&[
            "seguisym.ttf", "YuGothM.ttc", "msyh.ttc", "malgun.ttf", "Nirmala.ttc", "Nirmala.ttf",
            "seguihis.ttf", "simsun.ttc", "seguiemj.ttf",
        ]),
    )
}

fn parse_hotkey(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut vk = None;
    for part in s.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "ctrl" | "strg" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" | "umschalt" => mods |= MOD_SHIFT,
            "win" => mods |= MOD_WIN,
            k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => {
                vk = Some(k.to_ascii_uppercase().as_bytes()[0] as u32)
            }
            k if k.starts_with('f') => {
                let n: u32 = k[1..].parse().ok()?;
                if (1..=24).contains(&n) {
                    vk = Some(0x70 + n - 1);
                }
            }
            _ => return None,
        }
    }
    Some((mods, vk?))
}

fn hotkey_label(s: &str) -> String {
    s.split('+')
        .map(|p| match p.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "strg" => "Strg".to_string(),
            "shift" => "Umschalt".to_string(),
            other => {
                let mut c = other.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

fn autostart_enabled() -> bool {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(RUN_NAME))
        .is_ok()
}

fn set_autostart(on: bool) {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY) else { return };
    if on {
        if let Ok(exe) = std::env::current_exe() {
            let _ = key.set_value(RUN_NAME, &format!("\"{}\"", exe.display()));
        }
    } else {
        let _ = key.delete_value(RUN_NAME);
    }
}

// ---------------------------------------------------------------- Monitore

struct Mon {
    work: RECT,
    name: String,
    primary: bool,
    hmon: HMONITOR,
}

fn monitors() -> Vec<Mon> {
    unsafe extern "system" fn cb(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows::core::BOOL {
        unsafe {
            let v = &mut *(data.0 as *mut Vec<Mon>);
            let mut mi = MONITORINFOEXW::default();
            mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(h, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO).as_bool() {
                let len = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
                v.push(Mon {
                    work: mi.monitorInfo.rcWork,
                    name: String::from_utf16_lossy(&mi.szDevice[..len]),
                    primary: mi.monitorInfo.dwFlags & 1 != 0,
                    hmon: h,
                });
            }
        }
        true.into()
    }
    let mut v: Vec<Mon> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut Vec<Mon> as isize));
    }
    // Hauptmonitor zuerst, dann von links nach rechts
    v.sort_by_key(|m| (!m.primary, m.work.left, m.work.top));
    v
}

// ---------------------------------------------------------------- Zeichenfläche

struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Surface {
    fn new(w: i32, h: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h; // von oben nach unten
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let old = SelectObject(dc, HGDIOBJ(bmp.0));
            Some(Self { dc, bmp, old, bits: bits as *mut u8, w, h })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

// ---------------------------------------------------------------- App-Zustand

#[derive(Clone, Copy, Default)]
struct Placement {
    x: i32,
    y: i32,
    scale: f32,
    vdir: i32,
}

struct Anim {
    from: f32,
    to: f32,
    start: Instant,
    dur: f32,
    value: f32,
}

struct Entry {
    z: ZoneInfo,
    seek_at: Instant,
}

#[derive(Clone)]
enum Cmd {
    ShowNow,
    Mode(Mode),
    Corner(Corner),
    Monitor(Option<String>),
    Zone(Option<String>),
    ToastSecs(u32),
    Size(u32),
    Margin(i32),
    Progress,
    HidePaused,
    Autostart,
    Demo,
    OpenFolder,
    Quit,
}

struct App {
    ctrl: HWND,
    overlay: HWND,
    icon: HICON,
    cfg: Config,
    cfg_path: PathBuf,
    dir: PathBuf,
    rx: Receiver<Msg>,
    cover_tx: tokio::sync::mpsc::UnboundedSender<String>,
    zones: Vec<Entry>,
    current: Option<String>,
    shown_key: Option<String>,
    covers: HashMap<String, Option<image::RgbaImage>>,
    pending: HashSet<String>,
    toast_until: Option<Instant>,
    hidden: bool,
    status: String,
    auth_hint_shown: bool,
    renderer: Renderer,
    surface: Option<Surface>,
    anim: Anim,
    place: Placement,
    demo: Option<Demo>,
    ticks: u64,
    hotkey_ok: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Führt `f` mit dem App-Zustand aus; bei verschachteltem Aufruf passiert nichts.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| match a.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

impl App {
    fn save_cfg(&self) {
        if let Err(e) = self.cfg.save(&self.cfg_path) {
            log(&format!("Einstellungen nicht gespeichert: {e}"));
        }
    }

    fn entry(&self, id: &str) -> Option<&Entry> {
        self.zones.iter().find(|e| e.z.id == id)
    }

    fn current_entry(&self) -> Option<&Entry> {
        self.current.as_deref().and_then(|id| self.entry(id))
    }

    fn select_zone(&self) -> Option<String> {
        if self.demo.is_some() {
            return Some(DEMO_ZONE_ID.into());
        }
        let real = |e: &&Entry| e.z.id != DEMO_ZONE_ID;
        if let Some(name) = &self.cfg.zone {
            return self.zones.iter().filter(real).find(|e| &e.z.name == name).map(|e| e.z.id.clone());
        }
        let playing = |e: &&Entry| e.z.state == PlayState::Playing && e.z.track.is_some();
        if let Some(cur) = self.current_entry() {
            if playing(&cur) {
                return Some(cur.z.id.clone());
            }
        }
        if let Some(e) = self.zones.iter().filter(real).find(playing) {
            return Some(e.z.id.clone());
        }
        if let Some(cur) = self.current_entry() {
            if cur.z.track.is_some() {
                return Some(cur.z.id.clone());
            }
        }
        self.zones.iter().filter(real).find(|e| e.z.track.is_some()).map(|e| e.z.id.clone())
    }

    fn upsert(&mut self, z: ZoneInfo) {
        let now = Instant::now();
        match self.zones.iter_mut().find(|e| e.z.id == z.id) {
            Some(e) => {
                e.z = z;
                e.seek_at = now;
            }
            None => self.zones.push(Entry { z, seek_at: now }),
        }
    }

    fn request_cover(&mut self, key: &str) {
        if self.covers.contains_key(key) || self.pending.contains(key) {
            return;
        }
        if key.starts_with("demo:") {
            self.covers.insert(key.to_string(), demo::cover(key));
            return;
        }
        if self.covers.len() > 40 {
            self.covers.clear();
        }
        self.pending.insert(key.to_string());
        let _ = self.cover_tx.send(key.to_string());
    }

    fn refresh(&mut self) {
        self.current = self.select_zone();
        let (key, img, playing) = match self.current_entry() {
            Some(e) => (
                e.z.track_key(),
                e.z.track.as_ref().and_then(|t| t.image_key.clone()),
                e.z.state == PlayState::Playing,
            ),
            None => (None, None, false),
        };
        if key != self.shown_key {
            let is_track = key.is_some();
            self.shown_key = key;
            if let Some(k) = img {
                self.request_cover(&k);
            }
            if is_track && playing && self.cfg.mode == Mode::Toast {
                self.toast_until = Some(Instant::now() + Duration::from_secs(self.cfg.toast_seconds as u64));
            }
        }
        if self.anim.value > 0.0 {
            self.redraw();
        }
        self.update_visibility();
    }

    fn want_visible(&self) -> bool {
        match self.cfg.mode {
            Mode::Toast => self.toast_until.is_some_and(|t| Instant::now() < t),
            Mode::Persistent => {
                let Some(e) = self.current_entry() else { return false };
                e.z.track.is_some()
                    && !self.hidden
                    && !(self.cfg.hide_when_paused && e.z.state != PlayState::Playing)
            }
        }
    }

    fn toggle_now(&mut self) {
        match self.cfg.mode {
            Mode::Toast => {
                if self.want_visible() {
                    self.toast_until = None;
                } else {
                    self.toast_until = Some(Instant::now() + Duration::from_secs(self.cfg.toast_seconds as u64));
                }
            }
            Mode::Persistent => self.hidden = !self.hidden,
        }
        self.update_visibility();
    }

    // ------------------------------------------------ Position & Zeichnen

    fn compute_placement(&self) -> Placement {
        let mons = monitors();
        let mon = self
            .cfg
            .monitor
            .as_ref()
            .and_then(|n| mons.iter().find(|m| &m.name == n))
            .or_else(|| mons.iter().find(|m| m.primary))
            .or(mons.first());
        let (work, hmon) = match mon {
            Some(m) => (m.work, Some(m.hmon)),
            None => (RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, None),
        };
        let mut dpi = 96u32;
        if let Some(h) = hmon {
            let (mut dx, mut dy) = (96u32, 96u32);
            if unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) }.is_ok() {
                dpi = dx;
            }
        }
        let scale = dpi as f32 / 96.0 * self.cfg.size_percent as f32 / 100.0;
        let (w, h) = render::size_for(scale);
        let (w, h) = (w as i32, h as i32);
        let m = ((self.cfg.margin as f32 - render::CARD_X) * scale).round() as i32;
        let c = self.cfg.corner;
        let x = match c.h() {
            -1 => work.left + m,
            1 => work.right - w - m,
            _ => work.left + (work.right - work.left - w) / 2,
        };
        let y = match c.v() {
            -1 => work.top + m,
            1 => work.bottom - h - m,
            _ => work.top + (work.bottom - work.top - h) / 2,
        };
        Placement { x, y, scale, vdir: c.v() }
    }

    fn redraw(&mut self) {
        self.place = self.compute_placement();
        let s = self.place.scale;
        let status = self.status.clone();
        let entry = self.current.as_deref().and_then(|id| self.zones.iter().find(|e| e.z.id == id));
        let pm = match entry.and_then(|e| e.z.track.as_ref().map(|t| (e, t))) {
            Some((e, t)) => {
                let cover = t
                    .image_key
                    .as_deref()
                    .and_then(|k| self.covers.get(k).and_then(|c| c.as_ref()).map(|img| (k, img)));
                let progress = t.length.filter(|l| *l > 0.0).map(|len| {
                    let mut pos = e.z.seek.unwrap_or(0.0);
                    if e.z.state == PlayState::Playing {
                        pos += e.seek_at.elapsed().as_secs_f64();
                    }
                    (pos / len) as f32
                });
                let view = View {
                    title: &t.title,
                    artist: &t.artist,
                    album: &t.album,
                    cover,
                    progress,
                    paused: matches!(e.z.state, PlayState::Paused | PlayState::Stopped),
                    show_progress: self.cfg.show_progress,
                };
                self.renderer.render(&view, s)
            }
            None => {
                let view = View {
                    title: "Keine Wiedergabe",
                    artist: &status,
                    album: "",
                    cover: None,
                    progress: None,
                    paused: false,
                    show_progress: false,
                };
                self.renderer.render(&view, s)
            }
        };
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        if self.surface.as_ref().map(|sf| (sf.w, sf.h)) != Some((w, h)) {
            self.surface = Surface::new(w, h);
        }
        let Some(sf) = &self.surface else { return };
        let dst = unsafe { std::slice::from_raw_parts_mut(sf.bits, (w * h * 4) as usize) };
        for (d, s) in dst.chunks_exact_mut(4).zip(pm.data().chunks_exact(4)) {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }
        self.present();
    }

    fn present(&self) {
        let Some(sf) = &self.surface else { return };
        let v = self.anim.value.clamp(0.0, 1.0);
        let e = v * v * (3.0 - 2.0 * v);
        let dy = (self.place.vdir as f32 * (1.0 - e) * SLIDE * self.place.scale).round() as i32;
        let pt = POINT { x: self.place.x, y: self.place.y + dy };
        let size = SIZE { cx: sf.w, cy: sf.h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (e * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            if let Err(err) = UpdateLayeredWindow(
                self.overlay,
                None,
                Some(&pt),
                Some(&size),
                Some(sf.dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            ) {
                log(&format!("UpdateLayeredWindow: {err}"));
            }
        }
    }

    fn bring_to_top(&self) {
        unsafe {
            let _ = SetWindowPos(
                self.overlay,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    fn update_visibility(&mut self) {
        let target = if self.want_visible() { 1.0 } else { 0.0 };
        if self.anim.to == target {
            return;
        }
        if target > 0.0 && self.anim.value <= 0.0 {
            self.anim.value = 0.0;
            self.redraw();
            unsafe {
                let _ = ShowWindow(self.overlay, SW_SHOWNOACTIVATE);
            }
            self.bring_to_top();
        }
        self.anim.from = self.anim.value;
        self.anim.to = target;
        self.anim.start = Instant::now();
        self.anim.dur = if target > 0.0 { 0.30 } else { 0.45 };
        unsafe {
            SetTimer(Some(self.ctrl), TIMER_ANIM, 15, None);
        }
    }

    fn anim_step(&mut self) {
        let t = (self.anim.start.elapsed().as_secs_f32() / self.anim.dur).clamp(0.0, 1.0);
        self.anim.value = self.anim.from + (self.anim.to - self.anim.from) * t;
        self.present();
        if t >= 1.0 {
            unsafe {
                let _ = KillTimer(Some(self.ctrl), TIMER_ANIM);
                if self.anim.to <= 0.0 {
                    let _ = ShowWindow(self.overlay, SW_HIDE);
                }
            }
        }
    }

    fn tick(&mut self) {
        self.ticks += 1;
        if self.ticks % 4 == 0 {
            if let Some(d) = self.demo.as_mut() {
                d.tick();
                let z = d.zone();
                self.upsert(z);
                self.refresh();
            }
        }
        self.update_visibility();
        let visible = self.anim.value > 0.0;
        if visible && self.anim.to > 0.0 && self.ticks % 2 == 0 && self.cfg.show_progress {
            self.redraw();
        }
        if visible && self.ticks % 20 == 0 {
            self.bring_to_top();
        }
    }

    fn handle(&mut self, m: Msg) {
        match m {
            Msg::Status(s) => {
                log(&s);
                self.status = s;
                if self.anim.value > 0.0 && self.current_entry().is_none() {
                    self.redraw();
                }
            }
            Msg::NeedsAuth(_) => {
                if !self.auth_hint_shown {
                    self.auth_hint_shown = true;
                    self.balloon(
                        "Freigabe in Roon nötig",
                        "Roon Core gefunden. Bitte in Roon unter Einstellungen → Erweiterungen bei „Now Playing Overlay“ auf „Aktivieren“ klicken.",
                    );
                }
            }
            Msg::Reset => {
                self.zones.retain(|e| e.z.id == DEMO_ZONE_ID);
                self.refresh();
            }
            Msg::Zone(z) => {
                self.upsert(z);
                self.refresh();
            }
            Msg::Removed(id) => {
                self.zones.retain(|e| e.z.id != id);
                self.refresh();
            }
            Msg::Seek(id, pos) => {
                if let Some(e) = self.zones.iter_mut().find(|e| e.z.id == id) {
                    e.z.seek = pos;
                    e.seek_at = Instant::now();
                }
            }
            Msg::Cover(key, img) => {
                self.pending.remove(&key);
                self.covers.insert(key.clone(), img);
                let is_current = self
                    .current_entry()
                    .and_then(|e| e.z.track.as_ref())
                    .and_then(|t| t.image_key.as_deref())
                    == Some(key.as_str());
                if is_current && self.anim.value > 0.0 {
                    self.redraw();
                }
            }
        }
    }

    // ------------------------------------------------ Tray

    fn tray_data(&self) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.ctrl;
        nid.uID = 1;
        nid
    }

    fn add_tray(&self) {
        let mut nid = self.tray_data();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = self.icon;
        copy_wide(&mut nid.szTip, APP_NAME);
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                log("Tray-Symbol konnte nicht angelegt werden");
            }
        }
    }

    fn remove_tray(&self) {
        let nid = self.tray_data();
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    fn balloon(&self, title: &str, text: &str) {
        let mut nid = self.tray_data();
        nid.uFlags = NIF_INFO;
        copy_wide(&mut nid.szInfoTitle, title);
        copy_wide(&mut nid.szInfo, text);
        nid.dwInfoFlags = NIIF_INFO;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    fn register_hotkey(&mut self) {
        unsafe {
            let _ = UnregisterHotKey(Some(self.ctrl), HOTKEY_ID);
        }
        self.hotkey_ok = match parse_hotkey(&self.cfg.hotkey) {
            Some((mods, vk)) => unsafe { RegisterHotKey(Some(self.ctrl), HOTKEY_ID, mods, vk) }.is_ok(),
            None => false,
        };
        if !self.hotkey_ok {
            log(&format!("Tastenkürzel {} nicht verfügbar", self.cfg.hotkey));
        }
    }

    fn build_menu(&self) -> (HMENU, Vec<Cmd>) {
        let mut cmds: Vec<Cmd> = Vec::new();
        unsafe {
            let root = CreatePopupMenu().unwrap_or_default();
            let mut add = |menu: HMENU, text: &str, cmd: Option<Cmd>, checked: bool, radio: bool, enabled: bool| {
                let mut flags = MF_STRING;
                if checked {
                    flags |= MF_CHECKED;
                }
                if radio {
                    flags |= MENU_ITEM_FLAGS(MFT_RADIOCHECK.0);
                }
                if !enabled {
                    flags |= MF_GRAYED;
                }
                let id = match cmd {
                    Some(c) => {
                        cmds.push(c);
                        CMD_BASE + cmds.len() - 1
                    }
                    None => 0,
                };
                let t = wide(text);
                let _ = AppendMenuW(menu, flags, id, PCWSTR(t.as_ptr()));
            };
            let sep = |menu: HMENU| {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            };
            let sub = |parent: HMENU, text: &str| -> HMENU {
                let m = CreatePopupMenu().unwrap_or_default();
                let t = wide(text);
                let _ = AppendMenuW(parent, MF_POPUP, m.0 as usize, PCWSTR(t.as_ptr()));
                m
            };

            add(root, &self.status, None, false, false, false);
            sep(root);
            let hk = if self.hotkey_ok { format!("\t{}", hotkey_label(&self.cfg.hotkey)) } else { String::new() };
            add(root, &format!("Jetzt anzeigen / ausblenden{hk}"), Some(Cmd::ShowNow), false, false, true);
            sep(root);

            let m = sub(root, "Modus");
            add(m, "Bei neuem Titel einblenden", Some(Cmd::Mode(Mode::Toast)), self.cfg.mode == Mode::Toast, true, true);
            add(m, "Dauerhaft anzeigen", Some(Cmd::Mode(Mode::Persistent)), self.cfg.mode == Mode::Persistent, true, true);

            let m = sub(root, "Position");
            for (c, label) in Corner::ALL {
                add(m, label, Some(Cmd::Corner(c)), self.cfg.corner == c, true, true);
            }

            let m = sub(root, "Monitor");
            add(m, "Hauptmonitor", Some(Cmd::Monitor(None)), self.cfg.monitor.is_none(), true, true);
            for (i, mon) in monitors().iter().enumerate() {
                let w = mon.work.right - mon.work.left;
                let h = mon.work.bottom - mon.work.top;
                let label = format!("Monitor {} ({}×{}{})", i + 1, w, h, if mon.primary { ", Haupt" } else { "" });
                let checked = self.cfg.monitor.as_deref() == Some(mon.name.as_str());
                add(m, &label, Some(Cmd::Monitor(Some(mon.name.clone()))), checked, true, true);
            }

            let m = sub(root, "Zone");
            add(m, "Automatisch (spielende Zone)", Some(Cmd::Zone(None)), self.cfg.zone.is_none(), true, true);
            let mut names: Vec<(String, bool)> = self
                .zones
                .iter()
                .filter(|e| e.z.id != DEMO_ZONE_ID)
                .map(|e| (e.z.name.clone(), e.z.state == PlayState::Playing))
                .collect();
            if let Some(z) = &self.cfg.zone {
                if !names.iter().any(|(n, _)| n == z) {
                    names.push((z.clone(), false));
                }
            }
            for (n, playing) in names {
                let label = if playing { format!("{n}  ▶") } else { n.clone() };
                let checked = self.cfg.zone.as_deref() == Some(n.as_str());
                add(m, &label, Some(Cmd::Zone(Some(n))), checked, true, true);
            }

            let m = sub(root, "Einblenddauer");
            for s in [3, 5, 7, 10, 15, 30] {
                add(m, &format!("{s} Sekunden"), Some(Cmd::ToastSecs(s)), self.cfg.toast_seconds == s, true, true);
            }
            let m = sub(root, "Größe");
            for (p, l) in [(85, "Klein"), (100, "Normal"), (125, "Groß"), (150, "Sehr groß")] {
                add(m, &format!("{l} ({p} %)"), Some(Cmd::Size(p)), self.cfg.size_percent == p, true, true);
            }
            let m = sub(root, "Abstand zum Rand");
            for px in [8, 16, 24, 40, 64, 96] {
                add(m, &format!("{px} px"), Some(Cmd::Margin(px)), self.cfg.margin == px, true, true);
            }
            sep(root);
            add(root, "Fortschrittsbalken", Some(Cmd::Progress), self.cfg.show_progress, false, true);
            add(root, "Bei Pause ausblenden (Dauerhaft-Modus)", Some(Cmd::HidePaused), self.cfg.hide_when_paused, false, true);
            add(root, "Mit Windows starten", Some(Cmd::Autostart), autostart_enabled(), false, true);
            add(root, "Demo-Modus (ohne Roon)", Some(Cmd::Demo), self.demo.is_some(), false, true);
            add(root, "Einstellungsordner öffnen", Some(Cmd::OpenFolder), false, false, true);
            sep(root);
            add(root, "Beenden", Some(Cmd::Quit), false, false, true);
            (root, cmds)
        }
    }

    fn exec(&mut self, cmd: Cmd) {
        let mut changed = true;
        match cmd {
            Cmd::ShowNow => {
                self.toggle_now();
                changed = false;
            }
            Cmd::Mode(m) => {
                self.cfg.mode = m;
                self.hidden = false;
                // Beim Umschalten einmal kurz zeigen, damit man das Ergebnis sieht
                self.toast_until = Some(Instant::now() + Duration::from_secs(self.cfg.toast_seconds as u64));
            }
            Cmd::Corner(c) => self.cfg.corner = c,
            Cmd::Monitor(m) => self.cfg.monitor = m,
            Cmd::Zone(z) => {
                self.cfg.zone = z;
                self.shown_key = None;
            }
            Cmd::ToastSecs(s) => self.cfg.toast_seconds = s,
            Cmd::Size(p) => self.cfg.size_percent = p,
            Cmd::Margin(px) => self.cfg.margin = px,
            Cmd::Progress => self.cfg.show_progress = !self.cfg.show_progress,
            Cmd::HidePaused => self.cfg.hide_when_paused = !self.cfg.hide_when_paused,
            Cmd::Autostart => {
                set_autostart(!autostart_enabled());
                changed = false;
            }
            Cmd::Demo => {
                if self.demo.take().is_some() {
                    self.zones.retain(|e| e.z.id != DEMO_ZONE_ID);
                } else {
                    let d = Demo::default();
                    self.upsert(d.zone());
                    self.demo = Some(d);
                }
                self.shown_key = None;
                changed = false;
            }
            Cmd::OpenFolder => {
                let d = wide(&self.dir.display().to_string());
                unsafe {
                    ShellExecuteW(None, w!("open"), PCWSTR(d.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
                }
                return;
            }
            Cmd::Quit => {
                self.remove_tray();
                unsafe { PostQuitMessage(0) };
                return;
            }
        }
        if changed {
            self.save_cfg();
            // Position/Größe sofort zeigen: kurz einblenden
            if self.cfg.mode == Mode::Toast && !self.want_visible() {
                self.toast_until = Some(Instant::now() + Duration::from_secs(3));
            }
        }
        self.refresh();
        if self.anim.value > 0.0 {
            self.redraw();
        }
    }
}

// ---------------------------------------------------------------- Fensterprozeduren

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_DPICHANGED => LRESULT(0),
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

fn show_menu(hwnd: HWND) {
    let Some((menu, cmds)) = with_app(|a| a.build_menu()) else { return };
    let mut pt = POINT::default();
    let id = unsafe {
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let r = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, pt.x, pt.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        r.0 as usize
    };
    if id >= CMD_BASE {
        if let Some(cmd) = cmds.get(id - CMD_BASE).cloned() {
            with_app(|a| a.exec(cmd));
        }
    }
}

unsafe extern "system" fn ctrl_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = match msg {
        WM_APP_ROON => with_app(|a| {
            while let Ok(m) = a.rx.try_recv() {
                a.handle(m);
            }
        })
        .is_some(),
        WM_APP_TRAY => {
            match lp.0 as u32 {
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                WM_LBUTTONUP => {
                    with_app(|a| a.toggle_now());
                }
                _ => {}
            }
            true
        }
        WM_HOTKEY => with_app(|a| a.toggle_now()).is_some(),
        WM_TIMER => match wp.0 {
            TIMER_TICK => with_app(|a| a.tick()).is_some(),
            TIMER_ANIM => with_app(|a| a.anim_step()).is_some(),
            _ => false,
        },
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            with_app(|a| {
                if a.anim.value > 0.0 {
                    a.redraw();
                }
            });
            false
        }
        WM_QUERYENDSESSION => {
            with_app(|a| a.remove_tray());
            false
        }
        m if Some(&m) == TASKBAR_CREATED.get() => with_app(|a| a.add_tray()).is_some(),
        _ => false,
    };
    if handled && msg != WM_DISPLAYCHANGE {
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

// ---------------------------------------------------------------- Start

fn fatal(text: &str) {
    let t = wide(text);
    let c = wide(APP_NAME);
    unsafe {
        MessageBoxW(None, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONERROR);
    }
}

pub fn run() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Nur eine Instanz
    let _mutex = unsafe { CreateMutexW(None, true, w!("Local\\RoonNowPlayingOverlay")) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let t = wide("Roon Now Playing Overlay läuft bereits.\n\nDas Symbol findest du im Infobereich der Taskleiste (ggf. über den Pfeil ^).");
        let c = wide(APP_NAME);
        unsafe {
            MessageBoxW(None, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONINFORMATION);
        }
        return;
    }

    let dir = data_dir();
    init_log(&dir);
    log(&format!("Start, Version {}", env!("CARGO_PKG_VERSION")));
    let cfg_path = dir.join("config.json");
    let (cfg, existed) = Config::load(&cfg_path);
    let start_demo = std::env::args().any(|a| a == "--demo");

    // Autostart-Eintrag auf aktuellen Pfad nachziehen, falls die EXE verschoben wurde
    if autostart_enabled() {
        set_autostart(true);
    }

    unsafe {
        let hinst: HINSTANCE = match GetModuleHandleW(None) {
            Ok(h) => h.into(),
            Err(_) => return fatal("Start fehlgeschlagen (GetModuleHandle)."),
        };
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));

        let wc = WNDCLASSW {
            lpfnWndProc: Some(ctrl_proc),
            hInstance: hinst,
            lpszClassName: w!("RoonNowPlayingCtrl"),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let wc2 = WNDCLASSW {
            lpfnWndProc: Some(overlay_proc),
            hInstance: hinst,
            lpszClassName: w!("RoonNowPlayingOverlay"),
            ..Default::default()
        };
        RegisterClassW(&wc2);

        let Ok(ctrl) = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("RoonNowPlayingCtrl"),
            w!("Roon Now Playing Overlay"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst),
            None,
        ) else {
            return fatal("Fenster konnte nicht erstellt werden.");
        };
        let Ok(overlay) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("RoonNowPlayingOverlay"),
            w!("Roon Now Playing"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst),
            None,
        ) else {
            return fatal("Overlay-Fenster konnte nicht erstellt werden.");
        };

        // Symbol aus den Ressourcen (ID 1), sonst Standardsymbol
        let cx = GetSystemMetrics(SM_CXSMICON);
        let cy = GetSystemMetrics(SM_CYSMICON);
        let icon = LoadImageW(Some(hinst), PCWSTR(1 as *const u16), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();

        let fonts = load_fonts();
        if fonts.is_none() {
            log("Keine Schrift gefunden – Text wird nicht angezeigt");
        }

        let (tx, rx): (Sender<Msg>, Receiver<Msg>) = channel();
        let (cover_tx, cover_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let h = ctrl.0 as isize;
        let notify: roon::Notify = Arc::new(move |m: Msg| {
            let _ = tx.send(m);
            let _ = PostMessageW(Some(HWND(h as *mut c_void)), WM_APP_ROON, WPARAM(0), LPARAM(0));
        });
        roon::spawn(notify, cover_rx, dir.join("roon-pairing.json"));

        let mut app = App {
            ctrl,
            overlay,
            icon,
            cfg,
            cfg_path,
            dir,
            rx,
            cover_tx,
            zones: Vec::new(),
            current: None,
            shown_key: None,
            covers: HashMap::new(),
            pending: HashSet::new(),
            toast_until: None,
            hidden: false,
            status: "Starte …".into(),
            auth_hint_shown: false,
            renderer: Renderer::new(fonts),
            surface: None,
            anim: Anim { from: 0.0, to: 0.0, start: Instant::now(), dur: 0.3, value: 0.0 },
            place: Placement::default(),
            demo: None,
            ticks: 0,
            hotkey_ok: false,
        };
        app.add_tray();
        app.register_hotkey();
        if !existed {
            app.save_cfg();
            let hk = hotkey_label(&app.cfg.hotkey);
            app.balloon(
                "Now Playing Overlay läuft",
                &format!("Rechtsklick auf das Symbol im Infobereich öffnet die Einstellungen. {hk} blendet das Overlay ein. In Roon unter Einstellungen → Erweiterungen „Now Playing Overlay“ aktivieren."),
            );
        }
        if start_demo {
            let d = Demo::default();
            app.upsert(d.zone());
            app.demo = Some(d);
            app.refresh();
        }
        APP.with(|a| *a.borrow_mut() = Some(app));
        SetTimer(Some(ctrl), TIMER_TICK, 250, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        with_app(|a| a.remove_tray());
        log("Beendet");
    }
}
