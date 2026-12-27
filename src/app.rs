//! Windows-Oberfläche: Overlay-Fenster (Layered Window), Tray-Symbol, Menü, Hotkey.
use roon_nowplaying::roon;
use roon_nowplaying::config::{Config, Corner, Mode, Source};
use roon_nowplaying::relay;
use roon_nowplaying::demo::{self, DEMO_ZONE_ID, Demo};
use roon_nowplaying::model::{Ctl, Msg, OutputVol, PlayState, QueueEntry, Req, VolKind, ZoneInfo, fmt_time};
use roon_nowplaying::internal::{Expect, HistoryItem, RatingState, ZoneQueue};
use roon_nowplaying::render::{self, Controls, Fonts, Hit, ListRow, ListView, Mark, RatingView, Renderer, RowRating, SLIDE, View, VolView};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, PCSTR, PCWSTR, PWSTR, w};

const WM_APP_ROON: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const WM_APP_CLOSEDRAWER: u32 = WM_APP + 3;
// Nicht in der windows-Crate enthalten
const WM_MOUSELEAVE_: u32 = 0x02A3;
const NIN_KEYSELECT_: u32 = WM_USER + 1;
const TIMER_TICK: usize = 1;
const TIMER_ANIM: usize = 2;
const TIMER_MARQUEE: usize = 3;
const TIMER_FADE: usize = 4;
const TIMER_DR_MARQUEE: usize = 5;
const TIMER_JUMP: usize = 6;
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
    roon_nowplaying::log::set_sink(log);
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

// ---------------------------------------------------------------- Dunkle Menüs

/// Undokumentierte uxtheme-Funktionen (seit Windows 10 1903), die auch Explorer & Co. nutzen:
/// Menüs folgen damit dem hellen/dunklen Windows-Design.
fn uxtheme_fn(ordinal: usize) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe {
        let h = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        GetProcAddress(h, PCSTR(ordinal as *const u8))
    }
}

fn enable_dark_menus(hwnd: HWND) {
    unsafe {
        if let Some(f) = uxtheme_fn(135) {
            // SetPreferredAppMode(AllowDark = 1)
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            f(1);
        }
        if let Some(f) = uxtheme_fn(133) {
            // AllowDarkModeForWindow(hwnd, TRUE)
            let f: unsafe extern "system" fn(HWND, i32) -> i32 = std::mem::transmute(f);
            f(hwnd, 1);
        }
    }
    flush_menu_themes();
}

fn flush_menu_themes() {
    if let Some(f) = uxtheme_fn(136) {
        unsafe {
            let f: unsafe extern "system" fn() = std::mem::transmute(f);
            f();
        }
    }
}

// ---------------------------------------------------------------- Roon-Fenster

fn find_roon_window() -> Option<HWND> {
    unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> windows::core::BOOL {
        unsafe {
            let out = &mut *(lp.0 as *mut Option<HWND>);
            if !IsWindowVisible(h).as_bool() || GetWindowTextLengthW(h) == 0 {
                return true.into();
            }
            if GetWindow(h, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false) {
                return true.into();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == 0 {
                return true.into();
            }
            if let Ok(ph) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut buf = [0u16; 1024];
                let mut len = buf.len() as u32;
                let ok = QueryFullProcessImageNameW(ph, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
                let _ = CloseHandle(ph);
                if ok {
                    let path = String::from_utf16_lossy(&buf[..len as usize]);
                    let name = path.rsplit('\\').next().unwrap_or("");
                    if name.eq_ignore_ascii_case("Roon.exe") {
                        *out = Some(h);
                        return false.into();
                    }
                }
            }
            true.into()
        }
    }
    let mut found: Option<HWND> = None;
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut Option<HWND> as isize));
    }
    found
}

fn key_input(up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_MENU,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS::default() },
                ..Default::default()
            },
        },
    }
}

fn activate_window(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        if !SetForegroundWindow(h).as_bool() {
            // Kurzes Antippen der Alt-Taste erlaubt Windows den Fokuswechsel
            SendInput(&[key_input(false), key_input(true)], std::mem::size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(h);
        }
        let _ = BringWindowToTop(h);
    }
}

/// Holt Roon in den Vordergrund oder startet es. Liefert false, wenn Roon nicht gefunden wurde.
fn bring_roon() -> bool {
    if let Some(h) = find_roon_window() {
        activate_window(h);
        return true;
    }
    let mut candidates = Vec::new();
    for var in ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(var) {
            candidates.push(PathBuf::from(base).join("Roon").join("Application").join("Roon.exe"));
        }
    }
    for exe in candidates {
        if exe.exists() {
            let e = wide(&exe.display().to_string());
            let r = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(e.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
            if r.0 as isize > 32 {
                log(&format!("Roon gestartet: {}", exe.display()));
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------- Monitore

struct Mon {
    work: RECT,
    full: RECT,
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
                    full: mi.monitorInfo.rcMonitor,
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

/// Kopiert eine RGBA-Pixmap in die (ggf. neu angelegte) BGRA-Zeichenfläche.
fn blit(pm: &tiny_skia::Pixmap, surface: &mut Option<Surface>) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    if surface.as_ref().map(|sf| (sf.w, sf.h)) != Some((w, h)) {
        *surface = Surface::new(w, h);
    }
    let Some(sf) = surface.as_ref() else { return };
    let dst = unsafe { std::slice::from_raw_parts_mut(sf.bits, (w * h * 4) as usize) };
    for (d, s) in dst.chunks_exact_mut(4).zip(pm.data().chunks_exact(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

// ---------------------------------------------------------------- Klick daneben schließt die Liste

thread_local! {
    /// ctrl, overlay, drawer
    static HOOK_WINS: Cell<[isize; 3]> = const { Cell::new([0; 3]) };
}

unsafe extern "system" fn ll_mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 && matches!(wp.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
            let info = &*(lp.0 as *const MSLLHOOKSTRUCT);
            let [ctrl, ov, dr] = HOOK_WINS.with(|c| c.get());
            let inside = [ov, dr].iter().any(|&h| {
                let mut r = RECT::default();
                GetWindowRect(HWND(h as *mut c_void), &mut r).is_ok()
                    && info.pt.x >= r.left
                    && info.pt.x < r.right
                    && info.pt.y >= r.top
                    && info.pt.y < r.bottom
            });
            if !inside {
                let _ = PostMessageW(Some(HWND(ctrl as *mut c_void)), WM_APP_CLOSEDRAWER, WPARAM(0), LPARAM(0));
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

// ---------------------------------------------------------------- App-Zustand

#[derive(Clone, Copy, Default)]
struct Placement {
    x: i32,
    y: i32,
    scale: f32,
    vdir: i32,
    work: RECT,
    /// So weit muss das Panel nach rechts/links rücken, wenn die linke/rechte
    /// Button-Spalte ausgeklappt ist und sonst aus dem Bildschirm ragen würde
    push_l: i32,
    push_r: i32,
}

struct Anim {
    from: f32,
    to: f32,
    start: Instant,
    dur: f32,
    value: f32,
    running: bool,
}

impl Anim {
    fn new() -> Self {
        Anim { from: 0.0, to: 0.0, start: Instant::now(), dur: 0.3, value: 0.0, running: false }
    }
    fn go(&mut self, to: f32, dur: f32) {
        self.from = self.value;
        self.to = to;
        self.start = Instant::now();
        self.dur = dur;
        self.running = true;
    }
    /// Schritt; true, wenn fertig
    fn step(&mut self) -> bool {
        let t = (self.start.elapsed().as_secs_f32() / self.dur).clamp(0.0, 1.0);
        self.value = self.from + (self.to - self.from) * t;
        if t >= 1.0 {
            self.running = false;
        }
        !self.running
    }
    fn eased(&self) -> f32 {
        let v = self.value.clamp(0.0, 1.0);
        v * v * (3.0 - 2.0 * v)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DrawerKind {
    Queue,
    Zones,
    Monitors,
}

/// Aufklappliste (Wiedergabeliste bzw. Wiedergabegeräte)
/// So viele gespielte Titel zeigt die Wiedergabeliste
const HISTORY_ROWS: usize = 20;
/// Höchstens so oft „Zurück“ beim Zurückspringen zu einem gespielten Titel
const JUMP_MAX_STEPS: u32 = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum JumpPhase {
    /// Erst pausieren, damit die Titel dazwischen nicht anspielen
    Pausing,
    /// „Zurück“ gesendet, warten auf den Titelwechsel
    Stepping,
}

/// Zurückspringen zu einem gespielten Titel: Schritt für Schritt „Zurück“,
/// nach jedem Schritt prüfen, ob der gewünschte Titel läuft.
struct Jump {
    zone: String,
    title: String,
    length: Option<f64>,
    was_playing: bool,
    phase: JumpPhase,
    steps: u32,
    misses: u32,
    key_at_send: Option<String>,
    sent_at: Instant,
}

struct Drawer {
    kind: DrawerKind,
    rows: Vec<ListRow>,
    actions: Vec<Option<PanelCmd>>,
    header_detail: String,
    visible: usize,
    scroll: usize,
    hover: Option<usize>,
    /// (Zeile, Sterne) unter der Maus – Vorschau der Bewertung im Verlauf
    star_hover: Option<(usize, u8)>,
    /// Beginn des Lauftexts der Zeile unter der Maus
    marquee_at: Option<Instant>,
    /// Zeile → Index im Verlauf (None = keine Verlaufszeile)
    hist_index: Vec<Option<usize>>,
    pressed: Option<usize>,
    opens_up: bool,
    x: i32,
    y: i32,
    scale: f32,
    surface: Option<Surface>,
    anim: Anim,
    open: bool,
    tracking: bool,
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
    Source(Source),
    About,
    Quit,
}

#[derive(Clone)]
enum PanelCmd {
    Monitor(Option<String>),
    Play(String, u64),
    /// EXPERIMENTELL: zu einem Titel eines weiteren Eintrags springen
    QueueJump(String, (usize, usize), String, Option<f64>),
    DemoJump(u64),
    Zone(Option<String>),
}

struct App {
    ctrl: HWND,
    overlay: HWND,
    drawer_hwnd: HWND,
    hinst: HINSTANCE,
    hook: Option<HHOOK>,
    dr: Drawer,
    queue_wanted: bool,
    /// Letztes Ergebnis der Wiedergabeliste (für den Neuaufbau, wenn der Verlauf eintrifft)
    queue_res: Option<Result<Vec<QueueEntry>, String>>,
    /// Zuletzt gespielte Titel (neueste zuerst); None = wird geladen
    history: Option<Vec<HistoryItem>>,
    history_err: Option<String>,
    /// Bibliotheks-IDs, deren Bewertung gerade gespeichert wird
    history_busy: HashSet<i64>,
    /// Anzahl Verlaufszeilen in der offenen Liste (für die Scrollposition)
    hist_rows_shown: usize,
    jump: Option<Jump>,
    /// EXPERIMENTELL: laufender Eintrag der Wiedergabeliste (gespielte/kommende Titel)
    zone_q: Option<ZoneQueue>,
    /// EXPERIMENTELL: laufender und kommende Titel mit Bewertung (Index in der Liste = history.len() + i)
    rated_extra: Vec<HistoryItem>,
    /// Bewertung des angezeigten Titels
    rating_view: RatingView,
    rating_read: Option<Instant>,
    rating_busy: bool,
    demo_ratings: HashMap<String, u8>,
    /// Überlänge der drei Textzeilen (für den Lauftext)
    line_overflow: [f32; 3],
    marquee: Option<(u8, Instant)>,
    /// Sichtbarkeit der Button-Spalten links/rechts (Überblenden)
    cols: [f32; 2],
    fade_at: Instant,
    /// Regler wird gezogen (Anteil 0..1)
    vol_drag: Option<f32>,
    /// nach dem Loslassen kurz den gezogenen Wert zeigen, bis Roon nachzieht
    vol_hold: Option<(f32, Instant)>,
    vol_sent: Instant,
    icon: HICON,
    cfg: Config,
    cfg_path: PathBuf,
    dir: PathBuf,
    rx: Receiver<Msg>,
    req_tx: tokio::sync::mpsc::UnboundedSender<Req>,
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
    /// Bereich unter dem Mauszeiger
    hover: Hit,
    pressed: Hit,
    tracking: bool,
    /// Maus schwebt über dem Tray-Symbol
    tray_hover: bool,
    tray_miss: u32,
    fast_hide: bool,
    queue_for: Option<String>,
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
        let _ = self.req_tx.send(Req::Cover(key.to_string()));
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
            if self.dr.open && self.dr.kind == DrawerKind::Queue {
                self.request_queue(); // neuer Titel → Liste neu laden
            }
            // Bewertung des neuen Titels laden
            self.marquee = None;
            self.rating_busy = false;
            self.rating_view = if is_track && self.demo.is_none() { RatingView::Loading } else { RatingView::Hidden };
            self.request_rating();
        }
        if self.dr.open && self.dr.kind == DrawerKind::Zones {
            let (rows, actions) = self.zone_rows();
            self.set_drawer_rows(rows, actions, String::new());
        }
        if self.anim.value > 0.0 {
            self.redraw();
        }
        self.update_visibility();
    }

    fn want_visible(&self) -> bool {
        if self.tray_hover || self.hover != Hit::None || self.dr.open {
            return true;
        }
        match self.cfg.mode {
            Mode::Toast => self.toast_until.is_some_and(|t| Instant::now() < t),
            // Angepinnt: immer sichtbar, auch ohne laufenden Titel („Keine Wiedergabe“).
            // Ausnahmen: per Tastenkürzel/Tray-Linksklick ausgeblendet oder „Bei Pause ausblenden“.
            Mode::Persistent => {
                if self.hidden {
                    return false;
                }
                let playing = self.current_entry().is_some_and(|e| e.z.state == PlayState::Playing);
                !(self.cfg.hide_when_paused && !playing)
            }
        }
    }

    fn toggle_now(&mut self) {
        if self.dr.open {
            self.close_drawer();
        }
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
        // Abstand gilt für die eingeklappte Karte (Ruhezustand)
        let margin = (self.cfg.margin as f32 * scale).round() as i32;
        let cx0 = (render::CARD_X0_MIN * scale).round() as i32;
        let cx1 = (render::CARD_X1_MIN * scale).round() as i32;
        let c = self.cfg.corner;
        let x = match c.h() {
            -1 => work.left + margin - cx0,
            1 => work.right - margin - cx1,
            _ => work.left + (work.right - work.left) / 2 - (cx0 + cx1) / 2,
        };
        // Ausgeklappt reicht die Karte von CARD_X bis CARD_X + CARD_W
        let edge = (4.0 * scale).round() as i32;
        let full_l = x + (render::CARD_X * scale).round() as i32;
        let full_r = x + ((render::CARD_X + render::CARD_W) * scale).round() as i32;
        let push_l = (work.left + edge - full_l).max(0);
        let push_r = (full_r - (work.right - edge)).max(0);
        let m = ((self.cfg.margin as f32 - render::CARD_Y) * scale).round() as i32;
        let y = match c.v() {
            -1 => work.top + m,
            1 => work.bottom - h - m,
            _ => work.top + (work.bottom - work.top - h) / 2,
        };
        let _ = w;
        Placement { x, y, scale, vdir: c.v(), work, push_l, push_r }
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
                let elapsed = e.z.seek.map(|pos| {
                    if e.z.state == PlayState::Playing {
                        pos + e.seek_at.elapsed().as_secs_f64()
                    } else {
                        pos
                    }
                });
                let view = View {
                    title: &t.title,
                    artist: &t.artist,
                    album: &t.album,
                    cover,
                    elapsed,
                    length: t.length,
                    paused: matches!(e.z.state, PlayState::Paused | PlayState::Stopped),
                    show_progress: self.cfg.show_progress,
                    hover: self.hover,
                    active: self.active_button(),
                    controls: Some(self.controls_view(&e.z)),
                    pinned: self.cfg.mode == Mode::Persistent,
                    rating: self.rating_view,
                    marquee: self.marquee.map(|(l, t0)| (l, t0.elapsed().as_secs_f32())),
                    cols: self.cols,
                };
                let ov = [0u8, 1, 2].map(|l| self.renderer.line_overflow(&view, l));
                let pm = self.renderer.render(&view, s);
                self.line_overflow = ov;
                pm
            }
            None => {
                let view = View {
                    title: "Keine Wiedergabe",
                    artist: &status,
                    album: "",
                    cover: None,
                    elapsed: None,
                    length: None,
                    paused: false,
                    show_progress: false,
                    hover: self.hover,
                    active: self.active_button(),
                    controls: None,
                    pinned: self.cfg.mode == Mode::Persistent,
                    rating: RatingView::Hidden,
                    marquee: None,
                    cols: self.cols,
                };
                self.renderer.render(&view, s)
            }
        };
        blit(&pm, &mut self.surface);
        self.present();
    }

    /// Seitliche Verschiebung, damit ausgeklappte Spalten im Bildschirm bleiben
    fn shift_x(&self) -> i32 {
        (self.place.push_l as f32 * self.cols[0] - self.place.push_r as f32 * self.cols[1]).round() as i32
    }

    fn present(&self) {
        let Some(sf) = &self.surface else { return };
        let e = self.anim.eased();
        let dy = (self.place.vdir as f32 * (1.0 - e) * SLIDE * self.place.scale).round() as i32;
        let pt = POINT { x: self.place.x + self.shift_x(), y: self.place.y + dy };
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
        if self.cfg.mode == Mode::Persistent {
            let state = self.current_entry().map(|e| format!("{:?}, Titel: {}", e.z.state, e.z.track.is_some()));
            log(&format!(
                "Angepinnt: {} (ausgeblendet: {}, bei Pause ausblenden: {}, Zone: {})",
                if target > 0.0 { "einblenden" } else { "ausblenden" },
                self.hidden,
                self.cfg.hide_when_paused,
                state.as_deref().unwrap_or("keine")
            ));
        }
        if target > 0.0 && self.anim.value <= 0.0 {
            self.anim.value = 0.0;
            let stale = self.rating_read.is_none_or(|t| t.elapsed() > Duration::from_secs(20));
            if stale && !self.rating_busy && matches!(self.rating_view, RatingView::Stars(_) | RatingView::NotInLibrary(_)) {
                self.request_rating();
            }
            self.redraw();
            unsafe {
                let _ = ShowWindow(self.overlay, SW_SHOWNOACTIVATE);
            }
            self.bring_to_top();
        }
        let dur = if target > 0.0 {
            0.30
        } else if self.fast_hide {
            0.12
        } else {
            0.45
        };
        self.fast_hide = false;
        self.anim.go(target, dur);
        self.start_anim_timer();
    }

    fn start_anim_timer(&self) {
        unsafe {
            SetTimer(Some(self.ctrl), TIMER_ANIM, 15, None);
        }
    }

    fn anim_step(&mut self) {
        if self.anim.running {
            let done = self.anim.step();
            self.present();
            if done && self.anim.to <= 0.0 {
                unsafe {
                    let _ = ShowWindow(self.overlay, SW_HIDE);
                }
            }
        }
        if self.dr.anim.running {
            let done = self.dr.anim.step();
            self.drawer_present();
            if done && self.dr.anim.to <= 0.0 {
                unsafe {
                    let _ = ShowWindow(self.drawer_hwnd, SW_HIDE);
                }
            }
        }
        if !self.anim.running && !self.dr.anim.running {
            unsafe {
                let _ = KillTimer(Some(self.ctrl), TIMER_ANIM);
            }
        }
    }

    fn tick(&mut self) {
        self.ticks += 1;
        // Sicherheitsnetz: Maus hat das Tray-Symbol verlassen, ohne dass Windows es gemeldet hat
        if self.tray_hover {
            let id = NOTIFYICONIDENTIFIER {
                cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: self.ctrl,
                uID: 1,
                guidItem: GUID::zeroed(),
            };
            let mut pt = POINT::default();
            if let (Ok(r), Ok(())) = (unsafe { Shell_NotifyIconGetRect(&id) }, unsafe { GetCursorPos(&mut pt) }) {
                let inside = pt.x >= r.left - 2 && pt.x < r.right + 2 && pt.y >= r.top - 2 && pt.y < r.bottom + 2;
                self.tray_miss = if inside { 0 } else { self.tray_miss + 1 };
                if self.tray_miss >= 2 {
                    self.set_tray_hover(false);
                }
            }
        }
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
                    let ext = if self.cfg.source == Source::Service { "Now Playing Web" } else { "Now Playing Overlay" };
                    self.balloon(
                        "Freigabe in Roon nötig",
                        &format!("Roon Core gefunden. Bitte in Roon unter Einstellungen → Erweiterungen bei „{ext}“ auf „Aktivieren“ klicken."),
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
            Msg::Rating(key, res) => self.on_rating(key, res),
            Msg::Queue(zone, res) => {
                if self.queue_for.as_deref() == Some(zone.as_str()) {
                    self.on_queue(res);
                }
            }
            Msg::History(res) => {
                match res {
                    Ok(items) => {
                        self.history = Some(items);
                        self.history_err = None;
                    }
                    Err(e) => {
                        self.history = Some(Vec::new());
                        self.history_err = Some(e);
                    }
                }
                if self.dr.open && self.dr.kind == DrawerKind::Queue {
                    self.build_queue_drawer();
                }
            }
            Msg::HistoryRating(lib_id, res) => self.on_history_rating(lib_id, res),
            Msg::ZoneQueue(zone, res) => {
                if self.queue_for.as_deref() == Some(zone.as_str()) || self.current.as_deref() == Some(zone.as_str()) {
                    match res {
                        Ok(zq) => {
                            self.history = Some(zq.played.clone());
                            self.history_err = None;
                            // laufender + kommende Titel des Eintrags, danach die Titel der aufgeklappten Einträge
                            self.rated_extra = zq
                                .current
                                .iter()
                                .chain(zq.upcoming.iter())
                                .chain(zq.items.iter().flat_map(|(_, ts)| ts.iter()))
                                .cloned()
                                .collect();
                            self.zone_q = Some(zq);
                        }
                        Err(e) => {
                            self.history = Some(Vec::new());
                            self.history_err = Some(e);
                            self.zone_q = None;
                            self.rated_extra.clear();
                        }
                    }
                    if self.dr.open && self.dr.kind == DrawerKind::Queue {
                        self.build_queue_drawer();
                    }
                }
            }
            Msg::JumpQueue(expect, res) => {
                // Kein Zurückspringen Schritt für Schritt mehr: das konnte weit an alten Titeln vorbeilaufen
                match res {
                    Ok(true) => {}
                    Ok(false) => self.balloon("Sprung nicht bestätigt", &format!("„{}“ läuft danach nicht – bitte in Roon prüfen.", expect.title)),
                    Err(e) => self.balloon("Sprung nicht möglich", &format!("„{}“: {e}", expect.title)),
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
        // Ohne NIF_SHOWTIP: statt des Standard-Tooltips meldet Windows Ein-/Austritt
        // der Maus (NIN_POPUPOPEN/-CLOSE) – dann zeigen wir das Panel.
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = self.icon;
        copy_wide(&mut nid.szTip, APP_NAME);
        unsafe {
            if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                log("Tray-Symbol konnte nicht angelegt werden");
            }
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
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

    fn set_tray_hover(&mut self, on: bool) {
        if self.tray_hover == on {
            return;
        }
        self.tray_hover = on;
        self.tray_miss = 0;
        if !on {
            self.fast_hide = true;
        }
        self.update_visibility();
        self.fast_hide = false;
    }

    // ------------------------------------------------ Maus auf dem Panel

    fn lp_logical(&self, lp: LPARAM) -> (f32, f32) {
        let x = (lp.0 & 0xFFFF) as i16 as f32;
        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
        let s = self.place.scale.max(0.1);
        (x / s, y / s)
    }

    fn hit_at(&self, lp: LPARAM) -> Hit {
        let (x, y) = self.lp_logical(lp);
        let zone = self.current_entry().filter(|e| e.z.track.is_some()).map(|e| &e.z);
        let has_row = self.cfg.show_progress
            && zone.and_then(|z| z.track.as_ref()).is_some_and(|t| t.length.is_some())
            || self.cfg.show_progress && zone.is_some_and(|z| z.seek.is_some());
        let h = render::hit_test(x, y, render::text_offset(has_row), self.cols);
        match h {
            Hit::Prev | Hit::PlayPause | Hit::Next if zone.is_none() => Hit::Card,
            Hit::Star(_) if !matches!(self.rating_view, RatingView::Stars(_)) || self.rating_busy => Hit::Card,
            Hit::Progress if self.seek_target(x).is_none() => Hit::Card,
            Hit::Mute | Hit::Volume => match zone.and_then(|z| z.outputs.first()) {
                None => Hit::Card,
                Some(o) if h == Hit::Volume && o.kind == VolKind::Incremental => render::vol_button_hit(x),
                Some(_) => h,
            },
            other => other,
        }
    }

    fn controls_view(&self, z: &ZoneInfo) -> Controls {
        let playing = z.state == PlayState::Playing;
        let volume = z.outputs.first().map(|o| {
            let frac = self
                .vol_drag
                .or_else(|| self.vol_hold.filter(|(_, t)| Instant::now() < *t).map(|(f, _)| f))
                .unwrap_or_else(|| o.frac());
            VolView {
                incremental: o.kind == VolKind::Incremental,
                frac,
                label: o.label_for(if self.vol_drag.is_some() || self.vol_hold.is_some_and(|(_, t)| Instant::now() < t) {
                    o.value_for(frac)
                } else {
                    o.value
                }),
                muted: o.muted,
            }
        });
        Controls {
            can_prev: z.can_prev,
            can_next: z.can_next,
            can_play_pause: if playing { z.can_pause } else { z.can_play },
            playing,
            volume,
        }
    }

    fn current_outputs(&self) -> Vec<OutputVol> {
        self.current_entry().map(|e| e.z.outputs.clone()).unwrap_or_default()
    }

    fn demo_changed(&mut self) {
        if let Some(d) = &self.demo {
            let z = d.zone();
            self.upsert(z);
        }
        self.refresh();
    }

    /// Zielposition (Sekunden) für einen Klick auf den Fortschrittsbalken bei x (logisch)
    fn seek_target(&self, x: f32) -> Option<f64> {
        let z = &self.current_entry()?.z;
        let len = z.track.as_ref()?.length.filter(|l| *l > 0.0)?;
        z.seek?;
        let f = self.renderer.progress_frac(x)?;
        Some(len * f as f64)
    }

    fn seek_click(&mut self, lp: LPARAM) {
        let (x, _) = self.lp_logical(lp);
        let Some(secs) = self.seek_target(x) else { return };
        if let Some(d) = self.demo.as_mut() {
            d.seek_to(secs);
            self.demo_changed();
            return;
        }
        let Some(id) = self.current.clone() else { return };
        // sofort anzeigen, Roon bestätigt per Seek-Nachricht
        if let Some(e) = self.zones.iter_mut().find(|e| e.z.id == id) {
            e.z.seek = Some(secs);
            e.seek_at = Instant::now();
        }
        let _ = self.req_tx.send(Req::SeekTo(id, secs));
        self.redraw();
    }

    fn control(&mut self, c: Ctl) {
        if let Some(d) = self.demo.as_mut() {
            d.control(c);
            self.demo_changed();
            return;
        }
        if let Some(id) = self.current.clone() {
            let _ = self.req_tx.send(Req::Control(id, c));
        }
    }

    fn set_volume(&mut self, frac: f32) {
        let outs = self.current_outputs();
        if let Some(d) = self.demo.as_mut() {
            if let Some(o) = outs.first() {
                d.set_volume(o.value_for(frac));
            }
            self.demo_changed();
            return;
        }
        let list: Vec<(String, f64)> = outs
            .iter()
            .filter(|o| o.kind != VolKind::Incremental)
            .map(|o| (o.id.clone(), o.value_for(frac)))
            .collect();
        if !list.is_empty() {
            let _ = self.req_tx.send(Req::Volume(list));
        }
    }

    fn step_volume(&mut self, n: i32) {
        if n == 0 {
            return;
        }
        if let Some(d) = self.demo.as_mut() {
            d.step_volume(n);
            self.demo_changed();
            return;
        }
        let ids: Vec<String> = self.current_outputs().into_iter().map(|o| o.id).collect();
        if !ids.is_empty() {
            let _ = self.req_tx.send(Req::VolumeStep(ids, n));
        }
    }

    fn toggle_mute(&mut self) {
        let outs = self.current_outputs();
        let Some(first) = outs.first() else { return };
        let on = !first.muted;
        if let Some(d) = self.demo.as_mut() {
            d.set_muted(on);
            self.demo_changed();
            return;
        }
        let _ = self.req_tx.send(Req::Mute(outs.into_iter().map(|o| o.id).collect(), on));
    }

    fn drag_volume(&mut self, lp: LPARAM, force_send: bool) {
        let (x, _) = self.lp_logical(lp);
        let f = render::volume_frac(x);
        self.vol_drag = Some(f);
        if force_send || self.vol_sent.elapsed() >= Duration::from_millis(70) {
            self.vol_sent = Instant::now();
            self.set_volume(f);
        }
        self.redraw();
    }

    fn end_drag(&mut self, lp: Option<LPARAM>) {
        if self.vol_drag.is_none() {
            return;
        }
        if let Some(lp) = lp {
            self.drag_volume(lp, true);
        }
        if let Some(f) = self.vol_drag.take() {
            self.vol_hold = Some((f, Instant::now() + Duration::from_millis(1200)));
        }
        unsafe {
            let _ = ReleaseCapture();
        }
        self.redraw();
    }

    fn wheel(&mut self, wp: WPARAM) {
        let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
        let notches = (delta as f32 / 120.0).round() as i32;
        let n = if notches == 0 { delta.signum() } else { notches };
        if self.current_entry().is_some_and(|e| !e.z.outputs.is_empty()) {
            self.vol_hold = None;
            self.step_volume(n);
        }
    }

    fn mouse_move(&mut self, lp: LPARAM) {
        if self.vol_drag.is_some() {
            self.drag_volume(lp, false);
            return;
        }
        if !self.tracking {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.overlay,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            self.tracking = true;
        }
        let h = self.hit_at(lp);
        if h != self.hover {
            self.hover = h;
            self.update_marquee();
            self.update_cols();
            self.redraw();
            self.update_visibility();
        }
    }

    /// Nach einem Wechsel des Monitors oder der Bildschirm-Anordnung: neu platzieren,
    /// wieder ganz nach oben holen und Sichtbarkeit neu prüfen.
    fn after_move(&mut self) {
        log(&format!("Monitor/Anordnung geändert, Ziel: {}", self.cfg.monitor.as_deref().unwrap_or("Hauptmonitor")));
        self.grace();
        if self.anim.value > 0.0 {
            self.redraw();
            unsafe {
                let _ = ShowWindow(self.overlay, SW_SHOWNOACTIVATE);
            }
            self.bring_to_top();
        }
        self.update_visibility();
    }

    /// Nach dem Verlassen noch kurz stehen lassen, damit es nicht abrupt verschwindet
    fn grace(&mut self) {
        if self.cfg.mode == Mode::Toast {
            let t = Instant::now() + Duration::from_millis(1500);
            if self.toast_until.is_none_or(|u| u < t) {
                self.toast_until = Some(t);
            }
        }
    }

    fn mouse_leave(&mut self) {
        self.tracking = false;
        if self.hover != Hit::None {
            self.hover = Hit::None;
            self.update_marquee();
            self.update_cols();
            self.grace();
            self.redraw();
            self.update_visibility();
        }
    }

    fn mouse_down(&mut self, lp: LPARAM) {
        self.pressed = self.hit_at(lp);
        if self.pressed == Hit::Volume {
            unsafe {
                SetCapture(self.overlay);
            }
            self.drag_volume(lp, true);
        }
    }

    fn mouse_up(&mut self, lp: LPARAM) {
        if self.vol_drag.is_some() {
            self.pressed = Hit::None;
            self.end_drag(Some(lp));
            return;
        }
        let h = self.hit_at(lp);
        let pressed = std::mem::take(&mut self.pressed);
        if h != pressed {
            return;
        }
        match h {
            Hit::Star(k) => self.set_rating(k),
            Hit::Card | Hit::Line(_) => {
                self.close_drawer();
                if !bring_roon() {
                    self.balloon("Roon nicht gefunden", "Roon läuft nicht und wurde nicht am Standardort gefunden.");
                }
            }
            Hit::Queue => {
                if self.dr.open && self.dr.kind == DrawerKind::Queue {
                    self.close_drawer();
                } else {
                    self.queue_wanted = true;
                    self.request_queue();
                }
            }
            Hit::Source => {
                if self.dr.open && self.dr.kind == DrawerKind::Zones {
                    self.close_drawer();
                } else {
                    let (rows, actions) = self.zone_rows();
                    self.open_drawer(DrawerKind::Zones, rows, actions, String::new());
                }
            }
            Hit::Pin => self.toggle_pin(),
            Hit::Monitor => {
                if self.dr.open && self.dr.kind == DrawerKind::Monitors {
                    self.close_drawer();
                } else {
                    let (rows, actions) = self.monitor_rows();
                    self.open_drawer(DrawerKind::Monitors, rows, actions, String::new());
                }
            }
            Hit::Prev => {
                self.cancel_jump();
                self.control(Ctl::Prev)
            }
            Hit::Progress => self.seek_click(lp),
            Hit::PlayPause => {
                self.cancel_jump();
                self.control(Ctl::PlayPause)
            }
            Hit::Next => {
                self.cancel_jump();
                self.control(Ctl::Next)
            }
            Hit::Mute => self.toggle_mute(),
            Hit::VolDown => self.step_volume(-1),
            Hit::VolUp => self.step_volume(1),
            Hit::Volume | Hit::None | Hit::EdgeL | Hit::EdgeR => {}
        }
    }

    fn request_queue(&mut self) {
        if let Some(d) = &self.demo {
            self.queue_for = Some(DEMO_ZONE_ID.into());
            self.history = Some(Vec::new());
            self.history_err = None;
            let q = d.queue();
            self.on_queue(Ok(q));
            return;
        }
        // EXPERIMENTELL: gespielte Titel aus der Wiedergabeliste der Zone (nur noch erreichbare)
        self.history = None;
        self.history_err = None;
        self.zone_q = None;
        if let Some(z) = self.current.clone() {
            let name = self.current_entry().map(|e| e.z.name.clone()).unwrap_or_default();
            let _ = self.req_tx.send(Req::QueuePlayed(z, name, HISTORY_ROWS));
        }
        match self.current.clone() {
            Some(zone) => {
                self.queue_for = Some(zone.clone());
                let _ = self.req_tx.send(Req::Queue(zone));
            }
            None => {
                self.queue_for = None;
                self.on_queue(Ok(Vec::new()));
            }
        }
    }

    fn on_queue(&mut self, res: Result<Vec<QueueEntry>, String>) {
        let showing = self.dr.open && self.dr.kind == DrawerKind::Queue;
        if !self.queue_wanted && !showing {
            return;
        }
        self.queue_wanted = false;
        self.queue_res = Some(res);
        self.build_queue_drawer();
    }

    /// Liste aufbauen: gespielte Titel (älteste oben, mit Sternen), dann laufender und kommende Titel
    fn build_queue_drawer(&mut self) {
        let Some(res) = self.queue_res.clone() else { return };
        let showing = self.dr.open && self.dr.kind == DrawerKind::Queue;
        let zone = self.queue_for.clone().unwrap_or_default();
        let demo = zone == DEMO_ZONE_ID;
        let mut rows = Vec::new();
        let mut actions = Vec::new();
        let mut hist_index = Vec::new();
        let mut detail = String::new();
        let info = |t: &str| ListRow { text: t.into(), detail: String::new(), marked: false, enabled: false, rating: None, dim: true };

        // Verlauf
        match (&self.history, &self.history_err) {
            (None, _) if !demo => {
                rows.push(info("Gespielte Titel werden geladen …"));
                actions.push(None);
                hist_index.push(None);
            }
            (Some(_), Some(_)) => {
                rows.push(info("Gespielte Titel nicht verfügbar"));
                actions.push(None);
                hist_index.push(None);
            }
            (Some(items), None) => {
                // Roon trägt den laufenden Titel schon beim Start in den Verlauf ein – nicht doppelt zeigen
                let cur = self.current_entry().and_then(|e| e.z.track.clone());
                let skip_newest = match (items.first(), &cur) {
                    // EXPERIMENTELL: aus der Wiedergabeliste gelesen – der laufende Titel ist nie dabei
                    _ if self.zone_q.is_some() => false,
                    (Some(h), Some(t)) => {
                        let len_ok = match (h.length, t.length) {
                            (Some(a), Some(b)) => (a - b).abs() <= 1.5,
                            _ => true,
                        };
                        len_ok && h.title.trim().eq_ignore_ascii_case(t.title.trim())
                    }
                    _ => false,
                };
                for (i, it) in items.iter().enumerate().rev() {
                    if i == 0 && skip_newest {
                        continue;
                    }
                    let mut text = it.title.clone();
                    if !it.artist.is_empty() {
                        text += &format!(" – {}", it.artist);
                    }
                    let busy = it.library_id.is_some_and(|id| self.history_busy.contains(&id));
                    let rating = match it.rating {
                        Some(RatingState::NotInLibrary(src)) => RowRating::NotInLibrary(src),
                        Some(RatingState::Rated(r)) => RowRating::Stars(r, busy),
                        None => RowRating::Unknown,
                    };
                    rows.push(ListRow { text, detail: String::new(), marked: false, enabled: true, rating: Some(rating), dim: true });
                    actions.push(None);
                    hist_index.push(Some(i));
                }
            }
            _ => {}
        }
        let hist_rows = rows.len();

        // EXPERIMENTELL: laufender Titel und kommende Titel des laufenden Eintrags (z. B. Album) einzeln,
        // danach die weiteren Einträge der offiziellen Wiedergabeliste (ohne ihren ersten = laufenden Eintrag)
        let res = match (&self.zone_q, res) {
            (Some(zq), Ok(items)) if zq.current.is_some() && !demo => {
                // Laufender und kommende Titel des Eintrags, mit Sternen
                let base = self.history.as_ref().map(|h| h.len()).unwrap_or(0);
                let in_item = zq.current.iter().count() + zq.upcoming.len();
                let row_of = |u: &HistoryItem, busy: &std::collections::HashSet<i64>| {
                    let mut text = u.title.clone();
                    if !u.artist.is_empty() {
                        text += &format!(" – {}", u.artist);
                    }
                    let busy = u.library_id.is_some_and(|id| busy.contains(&id));
                    let rating = match u.rating {
                        Some(RatingState::NotInLibrary(src)) => RowRating::NotInLibrary(src),
                        Some(RatingState::Rated(r)) => RowRating::Stars(r, busy),
                        None => RowRating::Unknown,
                    };
                    (text, rating)
                };
                // Startindex der aufgeklappten Einträge in rated_extra
                let mut starts = Vec::new();
                let mut pos = in_item;
                for (id, ts) in &zq.items {
                    starts.push((*id, pos));
                    pos += ts.len();
                }
                for (j, u) in self.rated_extra.iter().take(in_item).enumerate() {
                    let mut text = u.title.clone();
                    if !u.artist.is_empty() {
                        text += &format!(" – {}", u.artist);
                    }
                    let busy = u.library_id.is_some_and(|id| self.history_busy.contains(&id));
                    let rating = match u.rating {
                        Some(RatingState::NotInLibrary(src)) => RowRating::NotInLibrary(src),
                        Some(RatingState::Rated(r)) => RowRating::Stars(r, busy),
                        None => RowRating::Unknown,
                    };
                    rows.push(ListRow { text, detail: String::new(), marked: j == 0, enabled: true, rating: Some(rating), dim: false });
                    actions.push(None);
                    hist_index.push(Some(base + j));
                }
                let rest: Vec<QueueEntry> = items.into_iter().skip(1).collect();
                let mut count = in_item.saturating_sub(1);
                for it in rest {
                    // EXPERIMENTELL: Eintrag aufgeklappt („Zeige Sätze“), wenn der Core seine Titel geliefert hat –
                    // jeder Titel mit Sternen; ein Klick daneben springt direkt dorthin
                    if let Some((_, start)) = starts.iter().find(|(id, _)| *id as u64 == it.id) {
                        let n = zq.items.iter().find(|(id, _)| *id as u64 == it.id).map(|x| x.1.len()).unwrap_or(0);
                        for k in *start..*start + n {
                            let Some(t) = self.rated_extra.get(k) else { continue };
                            let (text, rating) = row_of(t, &self.history_busy);
                            rows.push(ListRow { text, detail: String::new(), marked: false, enabled: true, rating: Some(rating), dim: false });
                            actions.push(t.queue_pos.map(|p| PanelCmd::QueueJump(zone.clone(), p, t.title.clone(), t.length)));
                            hist_index.push(Some(base + k));
                        }
                        count += n;
                        continue;
                    }
                    count += 1;
                    let mut text = it.title.clone();
                    if !it.artist.is_empty() {
                        text += &format!(" – {}", it.artist);
                    }
                    rows.push(ListRow { text, detail: it.length.map(fmt_time).unwrap_or_default(), marked: false, enabled: true, rating: None, dim: false });
                    actions.push(Some(PanelCmd::Play(zone.clone(), it.id)));
                    hist_index.push(None);
                }
                detail = format!("{count} Titel");
                None
            }
            (_, r) => Some(r),
        };
        match res {
            None => {}
            Some(Ok(items)) if items.is_empty() => {
                rows.push(info("Die Wiedergabeliste ist leer"));
                actions.push(None);
                hist_index.push(None);
            }
            Some(Ok(items)) => {
                detail = if items.len() == 1 { "1 Titel".into() } else { format!("{} Titel", items.len()) };
                for (i, it) in items.iter().enumerate() {
                    let mut text = it.title.clone();
                    if !it.artist.is_empty() {
                        text += &format!(" – {}", it.artist);
                    }
                    rows.push(ListRow {
                        text,
                        detail: it.length.map(fmt_time).unwrap_or_default(),
                        marked: i == 0, // erster Eintrag = laufender Titel
                        enabled: true,
                        rating: None,
                        dim: false,
                    });
                    actions.push(if i == 0 {
                        None
                    } else if demo {
                        Some(PanelCmd::DemoJump(it.id))
                    } else {
                        Some(PanelCmd::Play(zone.clone(), it.id))
                    });
                    hist_index.push(None);
                }
            }
            Some(Err(_)) => {
                rows.push(info("Wiedergabeliste nicht verfügbar"));
                actions.push(None);
                hist_index.push(None);
            }
        }
        self.dr.hist_index = hist_index;
        if showing {
            // Kommen Verlaufszeilen oben dazu, Ansicht entsprechend mitschieben
            let grow = hist_rows as isize - self.hist_rows_shown as isize;
            self.dr.scroll = (self.dr.scroll as isize + grow).max(0) as usize;
            self.set_drawer_rows(rows, actions, detail);
        } else {
            self.open_drawer(DrawerKind::Queue, rows, actions, detail);
            // Start: laufender Titel sichtbar, darüber die letzten zwei gespielten
            self.dr.scroll = hist_rows.saturating_sub(2);
            self.layout_drawer();
            self.drawer_redraw();
        }
        self.hist_rows_shown = hist_rows;
    }

    /// Bewertung eines gespielten Titels setzen (halbe Sterne); Tipp auf den aktuellen Wert entfernt sie
    /// Eintrag mit Sternen in der Liste: gespielte Titel, danach (EXPERIMENTELL) laufender und kommende
    fn rated_get(&self, idx: usize) -> Option<&HistoryItem> {
        let h = self.history.as_deref().unwrap_or(&[]);
        if idx < h.len() { h.get(idx) } else { self.rated_extra.get(idx - h.len()) }
    }

    fn rated_all_mut(&mut self) -> impl Iterator<Item = &mut HistoryItem> {
        self.history.iter_mut().flat_map(|h| h.iter_mut()).chain(self.rated_extra.iter_mut())
    }

    fn rate_history(&mut self, idx: usize, k: u8) {
        let Some(it) = self.rated_get(idx) else { return };
        let Some(lib_id) = it.library_id else { return }; // nie etwas zur Bibliothek hinzufügen
        let Some(RatingState::Rated(cur)) = it.rating else { return };
        if self.history_busy.contains(&lib_id) {
            return;
        }
        let new = if cur == Some(k) { None } else { Some(k) };
        let expect = Expect { title: it.title.clone(), length: it.length };
        log(&format!("Verlauf: Bewertung „{}“ → {:?}", it.title, new));
        self.history_busy.insert(lib_id);
        for x in self.rated_all_mut().filter(|x| x.library_id == Some(lib_id)) {
            x.rating = Some(RatingState::Rated(new));
        }
        let _ = self.req_tx.send(Req::SetHistoryRating { library_id: lib_id, expect, stars: new });
        self.build_queue_drawer();
    }

    // ------------------------------------------------ Zurückspringen zu einem gespielten Titel

    fn is_target(&self, title: &str, length: Option<f64>) -> bool {
        let Some(t) = self.current_entry().and_then(|e| e.z.track.as_ref()) else { return false };
        let len_ok = match (t.length, length) {
            (Some(a), Some(b)) => (a - b).abs() <= 1.5,
            _ => true,
        };
        len_ok && t.title.trim().eq_ignore_ascii_case(title.trim())
    }

    fn start_jump(&mut self, title: &str, length: Option<f64>) {
        if self.is_target(title, length) {
            return;
        }
        let Some(e) = self.current_entry() else { return };
        if self.demo.is_none() && !e.z.can_prev {
            self.balloon("Zurückspringen nicht möglich", "Roon kann in dieser Wiedergabeliste nicht zurück.");
            return;
        }
        let was_playing = e.z.state == PlayState::Playing;
        let zone = e.z.id.clone();
        log(&format!("Zurückspringen zu „{title}“ (läuft: {was_playing})"));
        self.jump = Some(Jump {
            zone,
            title: title.to_string(),
            length,
            was_playing,
            phase: JumpPhase::Pausing,
            steps: 0,
            misses: 0,
            key_at_send: None,
            sent_at: Instant::now(),
        });
        if was_playing {
            self.control(Ctl::PlayPause);
        }
        unsafe {
            SetTimer(Some(self.ctrl), TIMER_JUMP, 120, None);
        }
    }

    fn cancel_jump(&mut self) {
        if self.jump.take().is_some() {
            log("Zurückspringen abgebrochen (Bedienung)");
            unsafe {
                let _ = KillTimer(Some(self.ctrl), TIMER_JUMP);
            }
        }
    }

    fn jump_send_prev(&mut self) {
        let key = self.current_entry().and_then(|e| e.z.track_key());
        if let Some(j) = self.jump.as_mut() {
            j.key_at_send = key;
            j.sent_at = Instant::now();
            j.phase = JumpPhase::Stepping;
        }
        self.control(Ctl::Prev);
    }

    /// Ende: Wiedergabezustand wie vorher (lief es, wieder starten)
    fn jump_finish(&mut self, ok: bool) {
        let Some(j) = self.jump.take() else { return };
        unsafe {
            let _ = KillTimer(Some(self.ctrl), TIMER_JUMP);
        }
        let playing = self.current_entry().is_some_and(|e| e.z.state == PlayState::Playing);
        if self.current.as_deref() == Some(j.zone.as_str()) && playing != j.was_playing {
            self.control(Ctl::PlayPause);
        }
        log(&format!("Zurückspringen zu „{}“: {} nach {} Schritten", j.title, if ok { "erreicht" } else { "abgebrochen" }, j.steps));
        if !ok {
            self.balloon(
                "Titel nicht erreichbar",
                &format!("„{}“ ist nicht mehr in der aktuellen Wiedergabeliste dieser Zone.", j.title),
            );
        }
    }

    fn jump_step(&mut self) {
        let Some(j) = self.jump.as_ref() else {
            unsafe {
                let _ = KillTimer(Some(self.ctrl), TIMER_JUMP);
            }
            return;
        };
        // Zone gewechselt oder verschwunden: aufhören
        if self.current.as_deref() != Some(j.zone.as_str()) {
            self.jump = None;
            unsafe {
                let _ = KillTimer(Some(self.ctrl), TIMER_JUMP);
            }
            return;
        }
        let (title, length, phase, sent, key_at_send) = (j.title.clone(), j.length, j.phase, j.sent_at, j.key_at_send.clone());
        let Some(e) = self.current_entry() else { return };
        let (state, key, can_prev) = (e.z.state, e.z.track_key(), e.z.can_prev || self.demo.is_some());
        match phase {
            JumpPhase::Pausing => {
                if state != PlayState::Playing || sent.elapsed() > Duration::from_millis(1500) {
                    self.jump_send_prev();
                }
            }
            JumpPhase::Stepping => {
                if key != key_at_send {
                    // Titel gewechselt
                    if let Some(j) = self.jump.as_mut() {
                        j.steps += 1;
                        j.misses = 0;
                    }
                    if self.is_target(&title, length) {
                        self.jump_finish(true);
                    } else if self.jump.as_ref().is_some_and(|j| j.steps >= JUMP_MAX_STEPS) || !can_prev {
                        self.jump_finish(false);
                    } else {
                        self.jump_send_prev();
                    }
                } else if sent.elapsed() > Duration::from_millis(2000) {
                    // Kein Wechsel: erster Druck hat nur an den Titelanfang gesprungen – noch einmal
                    let misses = self.jump.as_mut().map(|j| {
                        j.misses += 1;
                        j.misses
                    });
                    if misses.unwrap_or(9) >= 2 || !can_prev {
                        self.jump_finish(false);
                    } else {
                        self.jump_send_prev();
                    }
                }
            }
        }
    }

    /// Neue Bewertung des laufenden Titels auch im Verlauf zeigen (Abgleich über Titel und Länge)
    fn sync_history_rating(&mut self, r: Option<u8>) {
        let Some(t) = self.current_entry().and_then(|e| e.z.track.clone()) else { return };
        let mut hit = false;
        for x in self.rated_all_mut() {
            let same_len = match (x.length, t.length) {
                (Some(a), Some(b)) => (a - b).abs() <= 1.5,
                _ => true,
            };
            if matches!(x.rating, Some(RatingState::Rated(_))) && same_len && x.title.trim().eq_ignore_ascii_case(t.title.trim()) {
                x.rating = Some(RatingState::Rated(r));
                hit = true;
            }
        }
        if hit && self.dr.open && self.dr.kind == DrawerKind::Queue {
            self.build_queue_drawer();
        }
    }

    fn on_history_rating(&mut self, lib_id: i64, res: Result<RatingState, String>) {
        self.history_busy.remove(&lib_id);
        let mut title = None;
        for x in self.rated_all_mut().filter(|x| x.library_id == Some(lib_id)) {
            match &res {
                Ok(r) => x.rating = Some(*r),
                Err(_) => x.rating = None, // Stand unbekannt → „–“
            }
            title = Some((x.title.clone(), x.length));
        }
        if self.dr.open && self.dr.kind == DrawerKind::Queue {
            self.build_queue_drawer();
        }
        // Gleicher Titel läuft gerade? Dann die Sterne im Panel neu lesen
        if let (Some((t, _)), Some(cur)) = (title, self.current_entry().and_then(|e| e.z.track.as_ref())) {
            if t.trim().eq_ignore_ascii_case(cur.title.trim()) && !self.rating_busy {
                self.request_rating();
            }
        }
    }

    // ------------------------------------------------ Bewertung

    fn request_rating(&mut self) {
        let Some(e) = self.current_entry() else {
            self.rating_view = RatingView::Hidden;
            return;
        };
        let (Some(t), Some(key)) = (e.z.track.clone(), e.z.track_key()) else {
            self.rating_view = RatingView::Hidden;
            return;
        };
        if self.demo.is_some() {
            self.rating_view = RatingView::Stars(self.demo_ratings.get(&key).copied());
            return;
        }
        let zone = e.z.id.clone();
        self.rating_read = Some(Instant::now());
        let _ = self.req_tx.send(Req::ReadRating { zone, key, expect: Expect { title: t.title, length: t.length } });
    }

    fn set_rating(&mut self, k: u8) {
        let RatingView::Stars(cur) = self.rating_view else { return };
        if self.rating_busy {
            return;
        }
        let new = if cur == Some(k) { None } else { Some(k) };
        let Some(e) = self.current_entry() else { return };
        let (Some(t), Some(key)) = (e.z.track.clone(), e.z.track_key()) else { return };
        let zone = e.z.id.clone();
        self.rating_view = RatingView::Stars(new);
        if self.demo.is_some() {
            match new {
                Some(n) => self.demo_ratings.insert(key, n),
                None => self.demo_ratings.remove(&key),
            };
        } else {
            self.rating_busy = true;
            let _ = self.req_tx.send(Req::SetRating { zone, key, expect: Expect { title: t.title, length: t.length }, stars: new });
        }
        self.redraw();
    }

    fn on_rating(&mut self, key: String, res: Result<RatingState, String>) {
        if self.shown_key.as_deref() != Some(key.as_str()) {
            return; // Antwort zu einem älteren Titel
        }
        let was_busy = std::mem::take(&mut self.rating_busy);
        match res {
            Ok(RatingState::NotInLibrary(src)) => self.rating_view = RatingView::NotInLibrary(src),
            Ok(RatingState::Rated(r)) => {
                self.rating_view = RatingView::Stars(r);
                if was_busy {
                    self.sync_history_rating(r);
                }
            }
            Err(_) if was_busy => {
                // Setzen fehlgeschlagen: echten Stand neu lesen
                self.rating_view = RatingView::Loading;
                self.request_rating();
            }
            Err(_) => self.rating_view = RatingView::Hidden,
        }
        if self.anim.value > 0.0 {
            self.redraw();
        }
    }

    // ------------------------------------------------ Button-Spalten am Rand

    fn col_targets(&self) -> [f32; 2] {
        let open = |k: DrawerKind| self.dr.open && self.dr.kind == k;
        let left = matches!(self.hover, Hit::Pin | Hit::Monitor | Hit::EdgeL) || open(DrawerKind::Monitors);
        let right = matches!(self.hover, Hit::Queue | Hit::Source | Hit::EdgeR)
            || open(DrawerKind::Queue)
            || open(DrawerKind::Zones);
        [left as u8 as f32, right as u8 as f32]
    }

    fn update_cols(&mut self) {
        if self.col_targets() != self.cols {
            self.fade_at = Instant::now();
            unsafe {
                SetTimer(Some(self.ctrl), TIMER_FADE, 16, None);
            }
        }
    }

    fn fade_step(&mut self) {
        let step = self.fade_at.elapsed().as_secs_f32() / 0.15;
        self.fade_at = Instant::now();
        let target = self.col_targets();
        for i in 0..2 {
            let d = target[i] - self.cols[i];
            self.cols[i] += d.clamp(-step, step);
        }
        if self.cols == target || self.anim.value <= 0.0 {
            self.cols = target;
            unsafe {
                let _ = KillTimer(Some(self.ctrl), TIMER_FADE);
            }
        }
        if self.anim.value > 0.0 {
            self.redraw();
        }
        if self.dr.open || self.dr.anim.running {
            self.drawer_redraw();
        }
    }

    // ------------------------------------------------ Lauftext

    fn update_marquee(&mut self) {
        let want = match self.hover {
            Hit::Line(i) if self.line_overflow[i as usize] > 0.5 => Some(i),
            _ => None,
        };
        if want == self.marquee.map(|m| m.0) {
            return;
        }
        self.marquee = want.map(|i| (i, Instant::now()));
        unsafe {
            if want.is_some() {
                SetTimer(Some(self.ctrl), TIMER_MARQUEE, 33, None);
            } else {
                let _ = KillTimer(Some(self.ctrl), TIMER_MARQUEE);
            }
        }
    }

    fn marquee_step(&mut self) {
        if self.marquee.is_none() || self.anim.value <= 0.0 {
            self.marquee = None;
            unsafe {
                let _ = KillTimer(Some(self.ctrl), TIMER_MARQUEE);
            }
        }
        self.redraw();
    }

    /// Automatisch ausblenden an/aus
    fn toggle_pin(&mut self) {
        self.cfg.mode = match self.cfg.mode {
            Mode::Toast => Mode::Persistent,
            Mode::Persistent => Mode::Toast,
        };
        self.hidden = false;
        self.save_cfg();
        self.grace();
        self.redraw();
        self.update_visibility();
    }

    fn monitor_rows(&self) -> (Vec<ListRow>, Vec<Option<PanelCmd>>) {
        let mut rows = vec![ListRow {
            text: "Hauptmonitor".into(),
            detail: "folgt Windows".into(),
            marked: self.cfg.monitor.is_none(),
            enabled: true,
            rating: None,
            dim: false,
        }];
        let mut actions = vec![Some(PanelCmd::Monitor(None))];
        for (i, m) in monitors().iter().enumerate() {
            let w = m.full.right - m.full.left;
            let h = m.full.bottom - m.full.top;
            rows.push(ListRow {
                text: format!("Monitor {}", i + 1),
                detail: format!("{w}×{h}{}", if m.primary { " · Haupt" } else { "" }),
                marked: self.cfg.monitor.as_deref() == Some(m.name.as_str()),
                enabled: true,
                rating: None,
                dim: false,
            });
            actions.push(Some(PanelCmd::Monitor(Some(m.name.clone()))));
        }
        (rows, actions)
    }

    fn zone_rows(&self) -> (Vec<ListRow>, Vec<Option<PanelCmd>>) {
        let mut rows = vec![ListRow {
            text: "Automatisch".into(),
            detail: "spielende Zone".into(),
            marked: self.cfg.zone.is_none(),
            enabled: true,
            rating: None,
            dim: false,
        }];
        let mut actions = vec![Some(PanelCmd::Zone(None))];
        for e in self.zones.iter().filter(|e| e.z.id != DEMO_ZONE_ID) {
            let detail = match &e.z.track {
                Some(t) => {
                    let sym = match e.z.state {
                        PlayState::Playing => "▶ ",
                        PlayState::Paused => "❚❚ ",
                        _ => "",
                    };
                    format!("{sym}{}", t.title)
                }
                None => String::new(),
            };
            rows.push(ListRow {
                text: e.z.name.clone(),
                detail,
                marked: self.cfg.zone.as_deref() == Some(e.z.name.as_str()),
                enabled: true,
                rating: None,
                dim: false,
            });
            actions.push(Some(PanelCmd::Zone(Some(e.z.name.clone()))));
        }
        if self.demo.is_some() {
            rows.push(ListRow {
                text: "Demo-Modus aktiv – zeigt die Demo-Zone".into(),
                detail: String::new(),
                marked: false,
                enabled: false,
                rating: None,
                dim: false,
            });
            actions.push(None);
        }
        (rows, actions)
    }

    // ------------------------------------------------ Aufklappliste

    fn active_button(&self) -> Hit {
        if !self.dr.open {
            return Hit::None;
        }
        match self.dr.kind {
            DrawerKind::Queue => Hit::Queue,
            DrawerKind::Zones => Hit::Source,
            DrawerKind::Monitors => Hit::Monitor,
        }
    }

    fn layout_drawer(&mut self) {
        let s = self.place.scale.max(0.1);
        let opens_up = self.place.vdir != -1;
        let card_top = self.place.y as f32 + render::CARD_Y * s;
        let card_bot = card_top + render::CARD_H * s;
        let work = self.place.work;
        let avail = if opens_up { card_top - work.top as f32 } else { work.bottom as f32 - card_bot } / s;
        let max_rows = ((avail - 8.0 - render::LIST_HEADER - render::LIST_PAD) / render::LIST_ROW).floor().max(1.0) as usize;
        let visible = self.dr.rows.len().clamp(1, render::LIST_MAX_ROWS).min(max_rows);
        self.dr.visible = visible;
        self.dr.scroll = self.dr.scroll.min(self.dr.rows.len().saturating_sub(visible));
        self.dr.opens_up = opens_up;
        self.dr.scale = s;
        self.dr.x = self.place.x;
        let card_h = render::list_card_h(visible);
        self.dr.y = if opens_up {
            (card_top + render::LIST_OVERLAP * s - (render::CARD_Y + card_h) * s).round() as i32
        } else {
            (card_bot - render::LIST_OVERLAP * s - render::CARD_Y * s).round() as i32
        };
    }

    fn drawer_redraw(&mut self) {
        let header = match self.dr.kind {
            DrawerKind::Queue => "WIEDERGABELISTE",
            DrawerKind::Zones => "WIEDERGABEGERÄT",
            DrawerKind::Monitors => "MONITOR",
        };
        let view = ListView {
            header,
            header_detail: &self.dr.header_detail,
            rows: &self.dr.rows,
            visible: self.dr.visible,
            scroll: self.dr.scroll,
            hover: self.dr.hover,
            star_hover: self.dr.star_hover,
            marquee: self.dr.marquee_at.map(|t| t.elapsed().as_secs_f32()),
            opens_up: self.dr.opens_up,
            mark: if self.dr.kind == DrawerKind::Queue { Mark::Play } else { Mark::Check },
            x0: render::card_bounds(self.cols).0,
            x1: render::card_bounds(self.cols).1,
        };
        let pm = self.renderer.render_list(&view, self.dr.scale);
        blit(&pm, &mut self.dr.surface);
        self.drawer_present();
    }

    /// Fährt hinter dem Panel heraus: sichtbar ist ein wachsender Ausschnitt,
    /// dessen dem Panel zugewandte Kante fest bleibt.
    fn drawer_present(&self) {
        let Some(sf) = &self.dr.surface else { return };
        let e = self.dr.anim.eased();
        let full = sf.h;
        let vis = ((full as f32) * e).round().max(1.0) as i32;
        let dx = self.dr.x + self.shift_x();
        let (pt, src) = if self.dr.opens_up {
            (POINT { x: dx, y: self.dr.y + full - vis }, POINT { x: 0, y: 0 })
        } else {
            (POINT { x: dx, y: self.dr.y }, POINT { x: 0, y: full - vis })
        };
        let size = SIZE { cx: sf.w, cy: vis };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (e * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                self.drawer_hwnd,
                None,
                Some(&pt),
                Some(&size),
                Some(sf.dc),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    fn set_drawer_rows(&mut self, rows: Vec<ListRow>, actions: Vec<Option<PanelCmd>>, detail: String) {
        self.dr.rows = rows;
        self.dr.actions = actions;
        self.dr.header_detail = detail;
        if self.dr.hover.is_some_and(|h| h >= self.dr.rows.len()) {
            self.dr.hover = None;
        }
        self.layout_drawer();
        self.drawer_redraw();
    }

    fn open_drawer(&mut self, kind: DrawerKind, rows: Vec<ListRow>, actions: Vec<Option<PanelCmd>>, detail: String) {
        let switching = self.dr.open && self.dr.kind != kind;
        self.dr.kind = kind;
        self.dr.scroll = 0;
        // Verlaufszeilen gibt es nur in der Wiedergabeliste (sonst greifen alte Zuordnungen)
        if kind != DrawerKind::Queue {
            self.dr.hist_index.clear();
        }
        self.set_drawer_rows(rows, actions, detail);
        if !self.dr.open || switching {
            self.dr.open = true;
            if switching {
                self.dr.anim.value = 0.0;
            }
            unsafe {
                let _ = ShowWindow(self.drawer_hwnd, SW_SHOWNOACTIVATE);
            }
            self.dr.anim.go(1.0, 0.22);
            self.start_anim_timer();
            if self.hook.is_none() {
                self.hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse), Some(self.hinst), 0) }.ok();
            }
        }
        self.redraw();
        self.update_visibility();
        self.update_cols();
    }

    fn close_drawer(&mut self) {
        if let Some(h) = self.hook.take() {
            unsafe {
                let _ = UnhookWindowsHookEx(h);
            }
        }
        if !self.dr.open {
            return;
        }
        self.dr.open = false;
        self.dr.hover = None;
        self.dr.anim.go(0.0, 0.18);
        self.start_anim_timer();
        self.update_cols();
        self.grace();
        if self.anim.value > 0.0 {
            self.redraw();
        }
        self.update_visibility();
    }

    fn dr_hit(&self, lp: LPARAM) -> Option<usize> {
        if self.dr.anim.running || !self.dr.open {
            return None;
        }
        let x = (lp.0 & 0xFFFF) as i16 as f32 / self.dr.scale;
        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / self.dr.scale;
        let (x0, x1) = render::card_bounds(self.cols);
        render::list_hit(x, y, self.dr.rows.len(), self.dr.visible, self.dr.scroll, self.dr.opens_up, x0, x1)
            .filter(|&i| self.dr.rows[i].enabled)
    }

    fn dr_mouse_move(&mut self, lp: LPARAM) {
        if !self.dr.tracking {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.drawer_hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            self.dr.tracking = true;
        }
        let h = self.dr_hit(lp);
        let sh = h.and_then(|i| self.dr_star_hit(i, lp).map(|k| (i, k)));
        if h != self.dr.hover || sh != self.dr.star_hover {
            if h != self.dr.hover {
                self.set_dr_marquee(h.is_some());
            }
            self.dr.hover = h;
            self.dr.star_hover = sh;
            self.drawer_redraw();
        }
    }

    /// Lauftext für die Zeile unter der Maus starten bzw. stoppen
    fn set_dr_marquee(&mut self, on: bool) {
        self.dr.marquee_at = on.then(Instant::now);
        unsafe {
            if on {
                SetTimer(Some(self.ctrl), TIMER_DR_MARQUEE, 33, None);
            } else {
                let _ = KillTimer(Some(self.ctrl), TIMER_DR_MARQUEE);
            }
        }
    }

    fn dr_marquee_step(&mut self) {
        if !self.dr.open || self.dr.hover.is_none() {
            self.set_dr_marquee(false);
            return;
        }
        self.drawer_redraw();
    }

    /// Stern unter der Maus in einer Verlaufszeile (nur wenn dort Sterne stehen)
    fn dr_star_hit(&self, row: usize, lp: LPARAM) -> Option<u8> {
        if !matches!(self.dr.rows.get(row).and_then(|r| r.rating), Some(RowRating::Stars(_, false))) {
            return None;
        }
        let x = (lp.0 & 0xFFFF) as i16 as f32 / self.dr.scale;
        let (_, x1) = render::card_bounds(self.cols);
        render::list_star_hit(x, x1, self.dr.rows.len() > self.dr.visible)
    }

    fn dr_mouse_leave(&mut self) {
        self.dr.tracking = false;
        self.set_dr_marquee(false);
        if self.dr.hover.is_some() || self.dr.star_hover.is_some() {
            self.dr.hover = None;
            self.dr.star_hover = None;
            if self.dr.open {
                self.drawer_redraw();
            }
        }
    }

    fn dr_mouse_up(&mut self, lp: LPARAM) {
        let h = self.dr_hit(lp);
        let pressed = self.dr.pressed.take();
        if h.is_none() || h != pressed {
            return;
        }
        let i = h.unwrap();
        // Verlaufszeile: nur die Sterne reagieren, die Liste bleibt offen
        if let Some(Some(hidx)) = self.dr.hist_index.get(i).copied().filter(|_| self.dr.kind == DrawerKind::Queue) {
            if let Some(k) = self.dr_star_hit(i, lp) {
                self.dr.star_hover = None;
                self.rate_history(hidx, k);
            } else if let Some(it) = self.rated_get(hidx).cloned() {
                if self.dr.rows.get(i).is_some_and(|r| r.marked) {
                    return; // laufender Titel
                }
                self.close_drawer();
                match (it.queue_pos, self.queue_for.clone()) {
                    // EXPERIMENTELL: direkter Sprung; klappt er nicht, Schritt für Schritt
                    (Some(pos), Some(zone)) if self.demo.is_none() => {
                        log(&format!("EXPERIMENTELL direkter Sprung zu „{}“ {pos:?}", it.title));
                        let expect = Expect { title: it.title.clone(), length: it.length };
                        let _ = self.req_tx.send(Req::JumpQueue { zone, pos, expect });
                    }
                    _ if self.demo.is_some() => self.start_jump(&it.title, it.length),
                    _ => self.balloon("Sprung nicht möglich", &format!("„{}“ steht nicht mehr in der Wiedergabeliste.", it.title)),
                }
            }
            return;
        }
        let act = self.dr.actions.get(i).cloned().flatten();
        self.close_drawer();
        if let Some(a) = act {
            self.exec_panel(a);
        }
    }

    fn dr_wheel(&mut self, wp: WPARAM) {
        let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
        let n = self.dr.rows.len();
        if n <= self.dr.visible || delta == 0 {
            return;
        }
        let steps = -(delta as f32 / 120.0 * 3.0).round() as i32;
        let max = (n - self.dr.visible) as i32;
        let new = (self.dr.scroll as i32 + steps).clamp(0, max) as usize;
        if new != self.dr.scroll {
            self.dr.scroll = new;
            self.dr.hover = None;
            self.drawer_redraw();
        }
    }

    fn exec_panel(&mut self, cmd: PanelCmd) {
        match cmd {
            PanelCmd::Monitor(m) => {
                self.cfg.monitor = m;
                self.save_cfg();
                self.after_move();
            }
            PanelCmd::Play(zone, id) => {
                let _ = self.req_tx.send(Req::PlayFromHere(zone, id));
            }
            PanelCmd::QueueJump(zone, pos, title, length) => {
                log(&format!("EXPERIMENTELL direkter Sprung zu „{title}“ {pos:?}"));
                let _ = self.req_tx.send(Req::JumpQueue { zone, pos, expect: Expect { title, length } });
            }
            PanelCmd::DemoJump(id) => {
                if let Some(d) = self.demo.as_mut() {
                    d.jump(id);
                    let z = d.zone();
                    self.upsert(z);
                }
                self.refresh();
            }
            PanelCmd::Zone(z) => {
                self.cfg.zone = z;
                self.shown_key = None;
                self.save_cfg();
                self.refresh();
                if self.anim.value > 0.0 {
                    self.redraw();
                }
            }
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
            let m = sub(root, "Verbindung");
            add(m, "Direkt mit Roon", Some(Cmd::Source(Source::Direct)), self.cfg.source == Source::Direct, true, true);
            add(m, "Über den Web-App-Dienst", Some(Cmd::Source(Source::Service)), self.cfg.source == Source::Service, true, true);
            sep(root);
            add(root, "Fortschrittsbalken", Some(Cmd::Progress), self.cfg.show_progress, false, true);
            add(root, "Bei Pause ausblenden (Dauerhaft-Modus)", Some(Cmd::HidePaused), self.cfg.hide_when_paused, false, true);
            add(root, "Mit Windows starten", Some(Cmd::Autostart), autostart_enabled(), false, true);
            add(root, "Demo-Modus (ohne Roon)", Some(Cmd::Demo), self.demo.is_some(), false, true);
            add(root, "Einstellungsordner öffnen", Some(Cmd::OpenFolder), false, false, true);
            add(root, &format!("Info (Version {})", env!("CARGO_PKG_VERSION")), Some(Cmd::About), false, false, true);
            sep(root);
            add(root, "Beenden", Some(Cmd::Quit), false, false, true);
            (root, cmds)
        }
    }

    fn exec(&mut self, cmd: Cmd) {
        self.close_drawer();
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
            Cmd::Monitor(m) => {
                self.cfg.monitor = m;
                self.after_move();
            }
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
            Cmd::About => {
                show_about();
                return;
            }
            Cmd::Source(src) => {
                if src == self.cfg.source {
                    return;
                }
                self.cfg.source = src;
                self.save_cfg();
                log(&format!("Verbindung umgestellt auf {src:?} – Neustart"));
                restart_self();
                self.remove_tray();
                unsafe { PostQuitMessage(0) };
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
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_DPICHANGED => LRESULT(0),
        WM_MOUSEMOVE => {
            with_app(|a| a.mouse_move(lp));
            LRESULT(0)
        }
        WM_MOUSELEAVE_ => {
            with_app(|a| a.mouse_leave());
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with_app(|a| a.mouse_down(lp));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with_app(|a| a.mouse_up(lp));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            with_app(|a| a.wheel(wp));
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with_app(|a| a.end_drag(None));
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over = with_app(|a| !matches!(a.hover, Hit::None | Hit::EdgeL | Hit::EdgeR)).unwrap_or(false);
            if over {
                unsafe {
                    if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(c));
                    }
                }
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
            }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

unsafe extern "system" fn drawer_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_DPICHANGED => LRESULT(0),
        WM_MOUSEMOVE => {
            with_app(|a| a.dr_mouse_move(lp));
            LRESULT(0)
        }
        WM_MOUSELEAVE_ => {
            with_app(|a| a.dr_mouse_leave());
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with_app(|a| a.dr.pressed = a.dr_hit(lp));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with_app(|a| a.dr_mouse_up(lp));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            with_app(|a| a.dr_wheel(wp));
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let over = with_app(|a| a.dr.hover.is_some()).unwrap_or(false);
            if over {
                unsafe {
                    if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(c));
                    }
                }
                LRESULT(1)
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
            }
        }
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
            // NOTIFYICON_VERSION_4: Ereignis im unteren Wort von lParam
            match (lp.0 as u32) & 0xFFFF {
                WM_CONTEXTMENU => {
                    with_app(|a| a.set_tray_hover(false));
                    show_menu(hwnd);
                }
                NIN_SELECT | NIN_KEYSELECT_ => {
                    with_app(|a| a.toggle_now());
                }
                NIN_POPUPOPEN => {
                    with_app(|a| a.set_tray_hover(true));
                }
                NIN_POPUPCLOSE => {
                    with_app(|a| a.set_tray_hover(false));
                }
                _ => {}
            }
            true
        }
        WM_APP_CLOSEDRAWER => with_app(|a| a.close_drawer()).is_some(),
        WM_HOTKEY => with_app(|a| a.toggle_now()).is_some(),
        WM_TIMER => match wp.0 {
            TIMER_TICK => with_app(|a| a.tick()).is_some(),
            TIMER_ANIM => with_app(|a| a.anim_step()).is_some(),
            TIMER_MARQUEE => with_app(|a| a.marquee_step()).is_some(),
            TIMER_FADE => with_app(|a| a.fade_step()).is_some(),
            TIMER_DR_MARQUEE => with_app(|a| a.dr_marquee_step()).is_some(),
            TIMER_JUMP => with_app(|a| a.jump_step()).is_some(),
            _ => false,
        },
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            if msg == WM_SETTINGCHANGE {
                flush_menu_themes(); // z. B. Wechsel hell/dunkel
            }
            with_app(|a| {
                if msg == WM_SETTINGCHANGE {
                    if a.anim.value > 0.0 {
                        a.redraw();
                    }
                } else {
                    a.after_move();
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

/// Startet die EXE neu (z. B. nach dem Umstellen der Verbindung)
fn restart_self() {
    let Ok(exe) = std::env::current_exe() else { return };
    let e = wide(&exe.display().to_string());
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(e.as_ptr()), w!("--restart"), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

const PROJECT_URL: &str = "https://github.com/GERnoVember/Roon-Panel";

/// Info-Fenster mit Versionsnummer; „Ja“ öffnet die Projektseite.
fn show_about() {
    let text = format!(
        "{APP_NAME}\nVersion {}\n\nAnzeige und Bewertung des laufenden Titels in Roon.\nLizenz: MIT\n\n{PROJECT_URL}\n\nProjektseite im Browser öffnen?",
        env!("CARGO_PKG_VERSION")
    );
    let t = wide(&text);
    let c = wide(&format!("Info – {APP_NAME}"));
    unsafe {
        let r = MessageBoxW(None, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), MB_YESNO | MB_ICONINFORMATION | MB_SETFOREGROUND | MB_TOPMOST);
        if r == IDYES {
            let u = wide(PROJECT_URL);
            ShellExecuteW(None, w!("open"), PCWSTR(u.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
        }
    }
}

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

    // Nur eine Instanz. Nach einem Neustart aus dem Menü (--restart) kurz warten, bis die alte beendet ist.
    let restarting = std::env::args().any(|a| a == "--restart");
    let mut _mutex = unsafe { CreateMutexW(None, true, w!("Local\\RoonNowPlayingOverlay")) };
    let mut tries = 0;
    while restarting && tries < 50 && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if let Ok(h) = _mutex {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        tries += 1;
        _mutex = unsafe { CreateMutexW(None, true, w!("Local\\RoonNowPlayingOverlay")) };
    }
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
        let wc3 = WNDCLASSW {
            lpfnWndProc: Some(drawer_proc),
            hInstance: hinst,
            lpszClassName: w!("RoonNowPlayingDrawer"),
            ..Default::default()
        };
        RegisterClassW(&wc3);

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
        let Ok(drawer_hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("RoonNowPlayingDrawer"),
            w!("Roon Now Playing Liste"),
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
            return fatal("Listen-Fenster konnte nicht erstellt werden.");
        };
        // Das Panel gehört der Liste: ein Fenster liegt immer über seinem Besitzer,
        // so schiebt sich das Panel über die aufgeklappte Liste.
        let Ok(overlay) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("RoonNowPlayingOverlay"),
            w!("Roon Now Playing"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            Some(drawer_hwnd),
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
        let (req_tx, req_rx) = tokio::sync::mpsc::unbounded_channel::<Req>();
        let h = ctrl.0 as isize;
        let notify: roon::Notify = Arc::new(move |m: Msg| {
            let _ = tx.send(m);
            let _ = PostMessageW(Some(HWND(h as *mut c_void)), WM_APP_ROON, WPARAM(0), LPARAM(0));
        });
        match cfg.source {
            Source::Direct => roon::spawn(notify, req_rx, dir.join("roon-pairing.json"), Default::default()),
            Source::Service => {
                log("Verbindung über den Web-App-Dienst");
                relay::spawn_client(notify, req_rx, cfg.service_address.clone(), roon::Extension::default().cover_px)
            }
        }

        HOOK_WINS.with(|c| c.set([ctrl.0 as isize, overlay.0 as isize, drawer_hwnd.0 as isize]));
        let mut app = App {
            ctrl,
            overlay,
            drawer_hwnd,
            hinst,
            hook: None,
            dr: Drawer {
                kind: DrawerKind::Queue,
                rows: Vec::new(),
                actions: Vec::new(),
                header_detail: String::new(),
                visible: 1,
                scroll: 0,
                hover: None,
                star_hover: None,
                marquee_at: None,
                hist_index: Vec::new(),
                pressed: None,
                opens_up: true,
                x: 0,
                y: 0,
                scale: 1.0,
                surface: None,
                anim: Anim::new(),
                open: false,
                tracking: false,
            },
            queue_wanted: false,
            queue_res: None,
            history: None,
            history_err: None,
            history_busy: HashSet::new(),
            hist_rows_shown: 0,
            jump: None,
            zone_q: None,
            rated_extra: Vec::new(),
            rating_view: RatingView::Hidden,
            rating_read: None,
            rating_busy: false,
            demo_ratings: HashMap::new(),
            line_overflow: [0.0; 3],
            marquee: None,
            cols: [0.0; 2],
            fade_at: Instant::now(),
            vol_drag: None,
            vol_hold: None,
            vol_sent: Instant::now(),
            icon,
            cfg,
            cfg_path,
            dir,
            rx,
            req_tx,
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
            anim: Anim::new(),
            place: Placement::default(),
            demo: None,
            ticks: 0,
            hotkey_ok: false,
            hover: Hit::None,
            pressed: Hit::None,
            tracking: false,
            tray_hover: false,
            tray_miss: 0,
            fast_hide: false,
            queue_for: None,
        };
        enable_dark_menus(ctrl);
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
        with_app(|a| {
            a.close_drawer();
            a.remove_tray();
        });
        log("Beendet");
    }
}
