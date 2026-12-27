//! Windows-Dienst: Einrichten, Entfernen und der eigentliche Dienstbetrieb.
//!
//! `install` kopiert die EXE nach %ProgramFiles%\RoonPanelWeb, richtet den Dienst
//! „RoonPanelWeb“ (Konto LocalService, automatischer Start) ein, gibt dem Konto
//! Schreibrechte auf den Datenordner und legt Firewall-Regeln nur für das lokale Subnetz an.

use crate::{Config, data_dir, init_log, log};
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use windows_service::service::{
    ServiceAccess, ServiceAction, ServiceActionType, ServiceControl, ServiceControlAccept, ServiceErrorControl,
    ServiceExitCode, ServiceFailureActions, ServiceFailureResetPeriod, ServiceInfo, ServiceStartType, ServiceState,
    ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use windows_service::{define_windows_service, service_dispatcher};

const NAME: &str = "RoonPanelWeb";
const DISPLAY: &str = "Roon Panel Web";
const DESCRIPTION: &str = "Web-App für Roon (Now Playing, Bewertung, Steuerung) für iPad, Android und Browser im Heimnetz.";
const FIREWALL_RULE: &str = "Roon Panel Web";
/// SID des Kontos „LocalService“ (sprachunabhängig)
const LOCAL_SERVICE_SID: &str = "*S-1-5-19";

define_windows_service!(ffi_service_main, service_main);

/// Vom Dienststeuerungs-Manager gestartet? Dann läuft hier der Dienst bis zum Stopp.
pub fn dispatch() -> windows_service::Result<()> {
    service_dispatcher::start(NAME, ffi_service_main)
}

fn service_main(_args: Vec<OsString>) {
    let dir = data_dir();
    init_log(&dir, false);
    if let Err(e) = run_service(dir) {
        log(&format!("Dienst: {e}"));
    }
}

fn status(state: ServiceState, code: u32) -> ServiceStatus {
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: if state == ServiceState::Running {
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
        } else {
            ServiceControlAccept::empty()
        },
        exit_code: ServiceExitCode::Win32(code),
        checkpoint: 0,
        wait_hint: Duration::from_secs(5),
        process_id: None,
    }
}

fn run_service(dir: PathBuf) -> Result<(), String> {
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let handle = service_control_handler::register(NAME, move |ev| match ev {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = stop_tx.send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    })
    .map_err(|e| e.to_string())?;
    handle.set_service_status(status(ServiceState::StartPending, 0)).map_err(|e| e.to_string())?;

    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let cfg = Config::load(&dir);
    let (async_tx, async_rx) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        let _ = stop_rx.recv();
        let _ = async_tx.send(());
    });
    handle.set_service_status(status(ServiceState::Running, 0)).map_err(|e| e.to_string())?;
    let res = rt.block_on(crate::serve(cfg, dir, false, async move {
        let _ = async_rx.await;
    }));
    let code = match &res {
        Ok(()) => 0,
        Err(e) => {
            log(&format!("Webserver: {e}"));
            1
        }
    };
    log("Dienst wird beendet");
    let _ = handle.set_service_status(status(ServiceState::Stopped, code));
    // Roon-Thread nicht abwarten
    rt.shutdown_timeout(Duration::from_secs(1));
    Ok(())
}

// ---------------------------------------------------------------------------
// Einrichten / Entfernen

fn install_dir() -> PathBuf {
    let pf = std::env::var_os("ProgramFiles").unwrap_or_else(|| OsString::from(r"C:\Program Files"));
    PathBuf::from(pf).join("RoonPanelWeb")
}

fn run(cmd: &str, args: &[&str]) -> bool {
    match Command::new(cmd).args(args).output() {
        Ok(o) => o.status.success(),
        Err(_) => false,
    }
}

/// Dienst anhalten und warten, bis er beendet ist. Hängt er (die Version vom 18.12. wartete beim
/// Beenden auf offene Verbindungen der Seite, z. B. ein offenes iPad), wird der Prozess beendet.
fn stop_and_wait(svc: &windows_service::service::Service) {
    let pid = svc.query_status().ok().and_then(|s| s.process_id);
    let _ = svc.stop();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        match svc.query_status() {
            Ok(s) if s.current_state == ServiceState::Stopped => return,
            Ok(_) => std::thread::sleep(Duration::from_millis(300)),
            Err(_) => return,
        }
    }
    if let Some(pid) = pid {
        println!("Alte Version reagiert nicht – wird beendet …");
        let _ = run("taskkill", &["/F", "/PID", &pid.to_string()]);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            match svc.query_status() {
                Ok(s) if s.current_state == ServiceState::Stopped => return,
                Ok(_) => std::thread::sleep(Duration::from_millis(300)),
                Err(_) => return,
            }
        }
    }
}

fn firewall(exe: &str, port: u16) {
    let _ = run("netsh", &["advfirewall", "firewall", "delete", "rule", &format!("name={FIREWALL_RULE}")]);
    let name = format!("name={FIREWALL_RULE}");
    let program = format!("program={exe}");
    let tcp = run(
        "netsh",
        &[
            "advfirewall", "firewall", "add", "rule", &name, "dir=in", "action=allow", "protocol=TCP",
            &format!("localport={port}"), &program, "remoteip=localsubnet", "profile=any",
        ],
    );
    // Antworten der Roon-Suche (SOOD) und die Verbindung zum Core
    let udp = run(
        "netsh",
        &["advfirewall", "firewall", "add", "rule", &name, "dir=in", "action=allow", "protocol=UDP", &program, "remoteip=localsubnet", "profile=any"],
    );
    if tcp && udp {
        println!("Firewall: eingehende Verbindungen aus dem lokalen Netz erlaubt (Port {port}).");
    } else {
        println!("Hinweis: Firewall-Regel konnte nicht angelegt werden. Port {port}/TCP bei Bedarf selbst freigeben.");
    }
}

/// Doppelklick auf die EXE: als Dienst einrichten bzw. eine vorhandene Installation ersetzen.
/// Ohne Administratorrechte startet sich das Programm mit Rückfrage (UAC) erneut.
pub fn install_interactive() -> i32 {
    use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    println!("Roon Panel Web {} – Einrichten bzw. Aktualisieren", env!("CARGO_PKG_VERSION"));
    if unsafe { IsUserAnAdmin() } == 0 {
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
        let (verb, file, args) = (wide("runas"), wide(&exe), wide("install --pause"));
        let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), args.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
        // Rückgabewert > 32 = gestartet
        if r as usize > 32 {
            return 0;
        }
        println!("Ohne Administratorrechte geht das Einrichten nicht.");
        pause();
        return 1;
    }
    let code = install(None);
    pause();
    code
}

pub fn pause() {
    println!();
    println!("Zum Schließen Enter drücken.");
    let mut s = String::new();
    let _ = std::io::stdin().read_line(&mut s);
}

pub fn install(port: Option<u16>) -> i32 {
    match install_inner(port) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Einrichten fehlgeschlagen: {e}");
            if e.contains("os error 5") || e.contains("Zugriff verweigert") || e.contains("Access is denied") {
                eprintln!("Bitte die Eingabeaufforderung „Als Administrator“ öffnen und erneut versuchen.");
            }
            1
        }
    }
}

fn install_inner(port: Option<u16>) -> Result<(), String> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)
        .map_err(|e| format!("Dienstverwaltung: {e}"))?;
    let access = ServiceAccess::QUERY_STATUS | ServiceAccess::START | ServiceAccess::STOP | ServiceAccess::CHANGE_CONFIG;

    // Läuft schon eine ältere Version: anhalten, damit die EXE ersetzt werden kann
    let existing = manager.open_service(NAME, access).ok();
    if let Some(svc) = &existing {
        if svc.query_status().map(|s| s.current_state != ServiceState::Stopped).unwrap_or(false) {
            println!("Vorhandenen Dienst anhalten …");
            stop_and_wait(svc);
        }
    }

    // EXE an einen festen Ort kopieren
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let exe = dir.join("roonpanel-web.exe");
    let same = std::fs::canonicalize(&me).ok() == std::fs::canonicalize(&exe).ok();
    if !same {
        // Die alte EXE kann nach dem Anhalten noch kurz gesperrt sein: einige Sekunden lang erneut versuchen
        let mut tries = 0;
        loop {
            match std::fs::copy(&me, &exe) {
                Ok(_) => break,
                Err(e) if tries < 30 => {
                    tries += 1;
                    if tries == 1 {
                        println!("Warte, bis die alte Version beendet ist …");
                    }
                    let _ = e;
                    std::thread::sleep(Duration::from_millis(500));
                }
                Err(e) => return Err(format!("Kopieren nach {}: {e}", exe.display())),
            }
        }
    }
    println!("Programm: {}", exe.display());
    if existing.is_some() {
        println!("Vorhandene Installation ersetzt; Einstellungen und Roon-Freigabe bleiben erhalten.");
    }

    // Datenordner mit Schreibrecht für LocalService
    let data = data_dir();
    std::fs::create_dir_all(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    let data_s = data.display().to_string();
    if !run("icacls", &[&data_s, "/grant", &format!("{LOCAL_SERVICE_SID}:(OI)(CI)M"), "/T", "/Q"]) {
        println!("Hinweis: Rechte für den Datenordner konnten nicht gesetzt werden.");
    }
    let mut cfg = Config::load(&data);
    if let Some(p) = port {
        cfg.port = p;
    }
    cfg.save(&data).map_err(|e| format!("Einstellungen: {e}"))?;
    println!("Daten und Einstellungen: {data_s}");

    firewall(&exe.display().to_string(), cfg.port);

    let info = ServiceInfo {
        name: OsString::from(NAME),
        display_name: OsString::from(DISPLAY),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: exe.clone(),
        launch_arguments: vec![],
        dependencies: vec![],
        account_name: Some(OsString::from(r"NT AUTHORITY\LocalService")),
        account_password: None,
    };
    let svc = match existing {
        Some(svc) => {
            svc.change_config(&info).map_err(|e| format!("Dienst ändern: {e}"))?;
            svc
        }
        None => manager.create_service(&info, access).map_err(|e| format!("Dienst anlegen: {e}"))?,
    };
    let _ = svc.set_description(DESCRIPTION);
    // Bei Absturz nach 5 s neu starten
    let _ = svc.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(3600)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![
            ServiceAction { action_type: ServiceActionType::Restart, delay: Duration::from_secs(5) },
            ServiceAction { action_type: ServiceActionType::Restart, delay: Duration::from_secs(30) },
        ]),
    });
    svc.start(&[] as &[&OsStr]).map_err(|e| format!("Dienst starten: {e}"))?;

    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "<Rechnername>".into());
    println!();
    println!("Dienst „{DISPLAY}“ läuft.");
    println!("1. In Roon unter Einstellungen → Erweiterungen „Now Playing Web“ aktivieren.");
    println!("2. Auf dem iPad in Safari öffnen: http://{host}:{}/", cfg.port);
    println!("   (geht der Name nicht, die IP-Adresse dieses Rechners nehmen)");
    println!("3. Teilen → „Zum Home-Bildschirm“.");
    Ok(())
}

pub fn uninstall() -> i32 {
    let res = (|| -> Result<(), String> {
        let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT).map_err(|e| e.to_string())?;
        let svc = manager
            .open_service(NAME, ServiceAccess::QUERY_STATUS | ServiceAccess::STOP | ServiceAccess::DELETE)
            .map_err(|e| format!("Dienst nicht gefunden: {e}"))?;
        if svc.query_status().map(|s| s.current_state != ServiceState::Stopped).unwrap_or(false) {
            stop_and_wait(&svc);
        }
        svc.delete().map_err(|e| format!("Dienst entfernen: {e}"))?;
        Ok(())
    })();
    let _ = run("netsh", &["advfirewall", "firewall", "delete", "rule", &format!("name={FIREWALL_RULE}")]);
    match res {
        Ok(()) => {
            println!("Dienst entfernt. Programm und Daten bleiben liegen:");
            println!("  {}", install_dir().display());
            println!("  {}", data_dir().display());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
