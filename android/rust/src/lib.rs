//! JNI-Brücke für die Android-App: startet die Roon-Anbindung aus `roon_nowplaying`
//! und reicht Ereignisse an Kotlin (`de.gernovember.roonpanel.Bridge`) weiter.
//!
//! Kotlin-Seite: `de.gernovember.roonpanel.Native` (statische `external`-Funktionen).
//! Ereignisse kommen auf beliebigen Threads an; Kotlin verteilt sie selbst auf den UI-Thread.

use jni::objects::{GlobalRef, JClass, JObject, JObjectArray, JString, JValue};
use jni::sys::{jboolean, jdouble, jint, jlong};
use jni::{JNIEnv, JavaVM};
use roon_nowplaying::internal::{Expect, HistoryItem, RatingState};
use roon_nowplaying::model::{Ctl, Msg, PlayState, QueueEntry, Req, VolKind, ZoneInfo};
use roon_nowplaying::roon::{self, Extension};
use serde_json::json;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::mpsc::UnboundedSender;

static VM: OnceLock<JavaVM> = OnceLock::new();
static BRIDGE: Mutex<Option<GlobalRef>> = Mutex::new(None);
static REQ: OnceLock<UnboundedSender<Req>> = OnceLock::new();

// ---------------------------------------------------------------------------
// Rückrufe nach Kotlin

/// Ruft eine Methode des Bridge-Objekts auf. Jeder Aufruf bekommt einen eigenen
/// Local-Frame, weil die Threads dauerhaft angehängt bleiben.
fn call<F>(f: F)
where
    F: for<'a> FnOnce(&mut JNIEnv<'a>, &JObject<'a>) -> jni::errors::Result<()>,
{
    let Some(vm) = VM.get() else { return };
    let bridge = match BRIDGE.lock() {
        Ok(g) => match g.as_ref() {
            Some(b) => b.clone(),
            None => return,
        },
        Err(_) => return,
    };
    let Ok(mut env) = vm.attach_current_thread_permanently() else { return };
    let _ = env.with_local_frame(32, |env| -> jni::errors::Result<()> {
        let obj = bridge.as_obj();
        // as_obj() liefert eine Referenz mit 'static-ähnlicher Lebensdauer; für f umwandeln
        let local = env.new_local_ref(obj)?;
        if let Err(e) = f(env, &local) {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_describe();
                let _ = env.exception_clear();
            }
            return Err(e);
        }
        Ok(())
    });
}

fn jstr<'a>(env: &mut JNIEnv<'a>, s: &str) -> jni::errors::Result<JObject<'a>> {
    Ok(env.new_string(s)?.into())
}

fn cb_str(method: &'static str, s: String) {
    call(move |env, obj| {
        let a = jstr(env, &s)?;
        env.call_method(obj, method, "(Ljava/lang/String;)V", &[JValue::Object(&a)])?;
        Ok(())
    });
}

fn log(msg: &str) {
    cb_str("onLog", msg.to_string());
}

fn zone_json(z: &ZoneInfo) -> String {
    let state = match z.state {
        PlayState::Playing => "playing",
        PlayState::Paused => "paused",
        PlayState::Loading => "loading",
        PlayState::Stopped => "stopped",
    };
    let outputs: Vec<_> = z
        .outputs
        .iter()
        .map(|o| {
            json!({
                "id": o.id,
                "kind": match o.kind { VolKind::Number => "number", VolKind::Db => "db", VolKind::Incremental => "incremental" },
                "min": o.min, "max": o.max, "value": o.value, "step": o.step, "muted": o.muted,
                "label": o.label_for(o.value),
            })
        })
        .collect();
    json!({
        "id": z.id,
        "name": z.name,
        "state": state,
        "seek": z.seek,
        "key": z.track_key(),
        "track": z.track.as_ref().map(|t| json!({
            "title": t.title, "artist": t.artist, "album": t.album,
            "image_key": t.image_key, "length": t.length,
        })),
        "outputs": outputs,
        "can_prev": z.can_prev, "can_next": z.can_next, "can_play": z.can_play, "can_pause": z.can_pause,
    })
    .to_string()
}

fn queue_json(q: &[QueueEntry]) -> String {
    serde_json::Value::Array(
        q.iter().map(|e| json!({ "id": e.id, "title": e.title, "artist": e.artist, "length": e.length })).collect(),
    )
    .to_string()
}

fn rating_int(r: &Option<RatingState>) -> i32 {
    match r {
        Some(RatingState::NotInLibrary(_)) => -1,
        Some(RatingState::Rated(s)) => s.map(|v| v as i32).unwrap_or(0),
        None => -2,
    }
}

fn history_json(items: &[HistoryItem]) -> String {
    serde_json::Value::Array(
        items
            .iter()
            .map(|h| {
                json!({
                    "id": h.id, "played_at": h.played_at, "title": h.title, "artist": h.artist,
                    "album": h.album, "length": h.length, "library_id": h.library_id,
                    "rating": rating_int(&h.rating),
                })
            })
            .collect(),
    )
    .to_string()
}

fn dispatch(m: Msg) {
    match m {
        Msg::Status(s) => cb_str("onStatus", s),
        Msg::NeedsAuth(s) => cb_str("onNeedsAuth", s),
        Msg::Reset => call(|env, obj| {
            env.call_method(obj, "onReset", "()V", &[])?;
            Ok(())
        }),
        Msg::Zone(z) => cb_str("onZone", zone_json(&z)),
        Msg::Removed(id) => cb_str("onRemoved", id),
        Msg::Seek(zone, seek) => call(move |env, obj| {
            let z = jstr(env, &zone)?;
            env.call_method(obj, "onSeek", "(Ljava/lang/String;D)V", &[JValue::Object(&z), JValue::Double(seek.unwrap_or(f64::NAN))])?;
            Ok(())
        }),
        Msg::Cover(key, img) => call(move |env, obj| {
            let k = jstr(env, &key)?;
            let (w, h, arr): (i32, i32, JObject) = match &img {
                Some(img) => {
                    let (w, h) = (img.width() as i32, img.height() as i32);
                    let px: Vec<i32> = img
                        .as_raw()
                        .chunks_exact(4)
                        .map(|p| ((p[3] as u32) << 24 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32) as i32)
                        .collect();
                    let a = env.new_int_array(px.len() as i32)?;
                    env.set_int_array_region(&a, 0, &px)?;
                    (w, h, a.into())
                }
                None => (0, 0, JObject::null()),
            };
            env.call_method(
                obj,
                "onCover",
                "(Ljava/lang/String;II[I)V",
                &[JValue::Object(&k), JValue::Int(w), JValue::Int(h), JValue::Object(&arr)],
            )?;
            Ok(())
        }),
        Msg::Queue(zone, res) => call(move |env, obj| {
            let z = jstr(env, &zone)?;
            let (j, e) = match &res {
                Ok(q) => (jstr(env, &queue_json(q))?, JObject::null()),
                Err(e) => (JObject::null(), jstr(env, e)?),
            };
            env.call_method(
                obj,
                "onQueue",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
                &[JValue::Object(&z), JValue::Object(&j), JValue::Object(&e)],
            )?;
            Ok(())
        }),
        Msg::History(res) => call(move |env, obj| {
            let (j, e) = match &res {
                Ok(items) => (jstr(env, &history_json(items))?, JObject::null()),
                Err(e) => (JObject::null(), jstr(env, e)?),
            };
            env.call_method(obj, "onHistory", "(Ljava/lang/String;Ljava/lang/String;)V", &[JValue::Object(&j), JValue::Object(&e)])?;
            Ok(())
        }),
        Msg::HistoryRating(lib_id, res) => call(move |env, obj| {
            let (stars, e) = match &res {
                Ok(r) => (rating_int(&Some(*r)), JObject::null()),
                Err(e) => (-2, jstr(env, e)?),
            };
            env.call_method(
                obj,
                "onHistoryRating",
                "(JILjava/lang/String;)V",
                &[JValue::Long(lib_id), JValue::Int(stars), JValue::Object(&e)],
            )?;
            Ok(())
        }),
        // Nur in der experimentellen Windows-Fassung benutzt
        Msg::JumpQueue(..) | Msg::ZoneQueue(..) => {}
        Msg::Rating(key, res) => call(move |env, obj| {
            let k = jstr(env, &key)?;
            let (stars, e) = match &res {
                Ok(RatingState::NotInLibrary(_)) => (-1, JObject::null()),
                Ok(RatingState::Rated(s)) => (s.map(|v| v as i32).unwrap_or(0), JObject::null()),
                Err(e) => (-2, jstr(env, e)?),
            };
            env.call_method(
                obj,
                "onRating",
                "(Ljava/lang/String;ILjava/lang/String;)V",
                &[JValue::Object(&k), JValue::Int(stars), JValue::Object(&e)],
            )?;
            Ok(())
        }),
    }
}

// ---------------------------------------------------------------------------
// Aufrufe aus Kotlin

fn get(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(|s| s.into()).unwrap_or_default()
}

fn strings(env: &mut JNIEnv, arr: &JObjectArray) -> Vec<String> {
    let n = env.get_array_length(arr).unwrap_or(0);
    let mut v = Vec::with_capacity(n as usize);
    for i in 0..n {
        if let Ok(o) = env.get_object_array_element(arr, i) {
            let s: JString = o.into();
            v.push(get(env, &s));
            let _ = env.delete_local_ref(s);
        }
    }
    v
}

fn send(r: Req) {
    if let Some(tx) = REQ.get() {
        let _ = tx.send(r);
    }
}

fn length(l: jdouble) -> Option<f64> {
    if l.is_finite() && l > 0.0 { Some(l) } else { None }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_start<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    data_dir: JString<'l>,
    bridge: JObject<'l>,
) {
    if VM.get().is_none() {
        if let Ok(vm) = env.get_java_vm() {
            let _ = VM.set(vm);
        }
    }
    if let Ok(g) = env.new_global_ref(&bridge) {
        if let Ok(mut b) = BRIDGE.lock() {
            *b = Some(g);
        }
    }
    if REQ.get().is_some() {
        log("Native: läuft bereits");
        return;
    }
    let dir = PathBuf::from(get(&mut env, &data_dir));
    roon_nowplaying::log::set_sink(log);
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Req>();
    let _ = REQ.set(tx);
    let notify: roon::Notify = Arc::new(dispatch);
    roon::spawn(
        notify,
        rx,
        dir.join("roon-pairing.json"),
        Extension { id: "local.roon.nowplaying.android".into(), name: "Now Playing Widget (Android)".into(), cover_px: 480 },
    );
    log(&format!("Native gestartet, Version {}", env!("CARGO_PKG_VERSION")));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_cover<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, key: JString<'l>) {
    send(Req::Cover(get(&mut env, &key)));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_control<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, zone: JString<'l>, ctl: jint) {
    let ctl = match ctl {
        1 => Ctl::Prev,
        2 => Ctl::Next,
        _ => Ctl::PlayPause,
    };
    send(Req::Control(get(&mut env, &zone), ctl));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_volumeStep<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    outputs: JObjectArray<'l>,
    steps: jint,
) {
    let o = strings(&mut env, &outputs);
    send(Req::VolumeStep(o, steps));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_volume<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    outputs: JObjectArray<'l>,
    values: jni::objects::JDoubleArray<'l>,
) {
    let o = strings(&mut env, &outputs);
    let mut v = vec![0.0f64; o.len()];
    if env.get_double_array_region(&values, 0, &mut v).is_ok() {
        send(Req::Volume(o.into_iter().zip(v).collect()));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_mute<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    outputs: JObjectArray<'l>,
    on: jboolean,
) {
    let o = strings(&mut env, &outputs);
    send(Req::Mute(o, on != 0));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_readRating<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    zone: JString<'l>,
    key: JString<'l>,
    title: JString<'l>,
    len: jdouble,
) {
    let zone = get(&mut env, &zone);
    let key = get(&mut env, &key);
    let title = get(&mut env, &title);
    send(Req::ReadRating { zone, key, expect: Expect { title, length: length(len) } });
}

/// stars: 0 = Bewertung entfernen, 1..10 = halbe Sterne
#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_setRating<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    zone: JString<'l>,
    key: JString<'l>,
    title: JString<'l>,
    len: jdouble,
    stars: jint,
) {
    let zone = get(&mut env, &zone);
    let key = get(&mut env, &key);
    let title = get(&mut env, &title);
    let stars = if (1..=10).contains(&stars) { Some(stars as u8) } else { None };
    send(Req::SetRating { zone, key, expect: Expect { title, length: length(len) }, stars });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_history<'l>(_env: JNIEnv<'l>, _c: JClass<'l>, limit: jint) {
    send(Req::History(limit.max(0) as usize));
}

/// stars: 0 = Bewertung entfernen, 1..10 = halbe Sterne
#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_setHistoryRating<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    library_id: jlong,
    title: JString<'l>,
    len: jdouble,
    stars: jint,
) {
    let title = get(&mut env, &title);
    let stars = if (1..=10).contains(&stars) { Some(stars as u8) } else { None };
    send(Req::SetHistoryRating { library_id, expect: Expect { title, length: length(len) }, stars });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_queue<'l>(mut env: JNIEnv<'l>, _c: JClass<'l>, zone: JString<'l>) {
    send(Req::Queue(get(&mut env, &zone)));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_de_gernovember_roonpanel_Native_playFromHere<'l>(
    mut env: JNIEnv<'l>,
    _c: JClass<'l>,
    zone: JString<'l>,
    id: jlong,
) {
    send(Req::PlayFromHere(get(&mut env, &zone), id as u64));
}
