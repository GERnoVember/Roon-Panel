//! Minimal client for Roon's internal protocol (`Sooloos.Broker.Remoting`,
//! TCP 9332) – the protocol the Roon desktop app uses. UNOFFICIAL: Roon may
//! change it with any update.
//!
//! Minimaler Client für Roons internes Protokoll (TCP 9332), das die Roon-App
//! benutzt. INOFFIZIELL: kann mit jedem Roon-Update brechen.
//!
//! Ported from (MIT License, see THIRD_PARTY_NOTICES.md):
//!   - roon-api-reverse-engineering, Copyright (c) 2026 Arthur Soares
//!     https://github.com/arthursoares/roon-api-reverse-engineering
//!   - roon-library-controls, Copyright (c) 2026 Vulkandr
//!     https://github.com/Vulkandr/roon-library-controls
//!
//! Regeln: kurze Verbindungen (verbinden, arbeiten, trennen – das Trennen gibt
//! alle Objekte im Core frei), nichts automatisch wiederholen, alles ins Log,
//! und NIEMALS etwas zur Bibliothek hinzufügen (kein AddToLibrary).

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

pub const PORT: u16 = 9332;

/// Root-Service, über den der Core seinen Objektgraphen schickt (stabile GUID).
const ROOT_SERVICE_GUID: [u8; 16] = [
    0xbc, 0xd3, 0x6e, 0x84, 0x78, 0xa3, 0xe1, 0x11, 0xb2, 0x72, 0x5b, 0x4a, 0x61, 0x88, 0x70, 0x9b,
];

/// ConnectRequest der offiziellen App (Protokollversion 28, production),
/// mitgeschnitten vom Upstream-Projekt; unsere Client-ID wird eingesetzt.
const CONNECT_REQUEST_TEMPLATE: &str = concat!(
    "470181670000000100012c536f6f6c6f6f732e4d73672e446973747269627574656442726f6b65722e436f6e6e6563745265717565737424840e436c69656e7442726f6b65724964",
    "XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX",
    "228110436c69656e7442726f6b65724e616d650000000848512d30303435321b810f50726f746f636f6c56657273696f6e0000000232383e810c50726f746f636f6c48617368000000286161656464323265326536653435323233316537346464333039666662396432376139373531656420810c436c69656e744272616e63680000000a70726f64756374696f6e05030503"
);

const CMD_PING: u8 = 1;
const CMD_GETSVC: u8 = 2;
const CMD_CALL: u8 = 3;
const CMD_DEFTYPE_OUT: u8 = 5;
const CMD_DEFMETHOD: u8 = 6;

/// Name des Wegwerf-Tags für den Schreibtest
pub const TEST_TAG: &str = "Panel-Test";

// Struktur-Schemata (vollständig, in Wire-Reihenfolge). IList-Felder als
// LengthPrefixed (24) – so kodiert die offizielle App alle mitgeschnittenen Listen.
const CREATE_TAG_PARAMS: (&str, &[(&str, u32)]) = ("Sooloos.Broker.Api.CreateTagParameters", &[
    ("string Sooloos.Broker.Api.CreateTagParameters::Name", 20),
    ("string Sooloos.Broker.Api.CreateTagParameters::Description", 20),
    ("Sooloos.Broker.Api.Image Sooloos.Broker.Api.CreateTagParameters::Image", 23),
    ("Sooloos.Broker.Api.Profile Sooloos.Broker.Api.CreateTagParameters::Profile", 23),
    ("bool Sooloos.Broker.Api.CreateTagParameters::AllowDuplicateName", 2),
    ("Sooloos.Broker.Api.SmartTagCriteria Sooloos.Broker.Api.CreateTagParameters::Criteria", 23),
    ("System.Sooid? Sooloos.Broker.Api.CreateTagParameters::TagId", 14),
]);
const EDIT_TAG_PARAMS: (&str, &[(&str, u32)]) = ("Sooloos.Broker.Api.EditTagParameters", &[
    ("string Sooloos.Broker.Api.EditTagParameters::Name", 20),
    ("bool Sooloos.Broker.Api.EditTagParameters::AllowDuplicateName", 2),
    ("bool Sooloos.Broker.Api.EditTagParameters::ClearProfile", 2),
    ("Sooloos.Broker.Api.Profile Sooloos.Broker.Api.EditTagParameters::Profile", 23),
    ("bool Sooloos.Broker.Api.EditTagParameters::ClearDescription", 2),
    ("string Sooloos.Broker.Api.EditTagParameters::Description", 20),
    ("bool Sooloos.Broker.Api.EditTagParameters::ClearImage", 2),
    ("Sooloos.Broker.Api.Image Sooloos.Broker.Api.EditTagParameters::Image", 23),
    ("Sooloos.Broker.Api.EditSmartTagParameters Sooloos.Broker.Api.EditTagParameters::EditSmartTag", 23),
    ("Sooloos.Broker.Api.EditExplicitTagParameters Sooloos.Broker.Api.EditTagParameters::EditExplicitTag", 23),
]);
const EDIT_EXPLICIT_TAG_PARAMS: (&str, &[(&str, u32)]) = ("Sooloos.Broker.Api.EditExplicitTagParameters", &[
    ("bool Sooloos.Broker.Api.EditExplicitTagParameters::ClearAlbums", 2),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.AlbumBase> Sooloos.Broker.Api.EditExplicitTagParameters::RemoveAlbums", 24),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.AlbumBase> Sooloos.Broker.Api.EditExplicitTagParameters::AddAlbums", 24),
    ("bool Sooloos.Broker.Api.EditExplicitTagParameters::ClearTracks", 2),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.TrackBase> Sooloos.Broker.Api.EditExplicitTagParameters::AddTracks", 24),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.TrackBase> Sooloos.Broker.Api.EditExplicitTagParameters::RemoveTracks", 24),
    ("bool Sooloos.Broker.Api.EditExplicitTagParameters::ClearWorks", 2),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.WorkBase> Sooloos.Broker.Api.EditExplicitTagParameters::AddWorks", 24),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.WorkBase> Sooloos.Broker.Api.EditExplicitTagParameters::RemoveWorks", 24),
    ("bool Sooloos.Broker.Api.EditExplicitTagParameters::ClearPerformers", 2),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.PerformerBase> Sooloos.Broker.Api.EditExplicitTagParameters::AddPerformers", 24),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.PerformerBase> Sooloos.Broker.Api.EditExplicitTagParameters::RemovePerformers", 24),
    ("bool Sooloos.Broker.Api.EditExplicitTagParameters::ClearComposers", 2),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.PerformerBase> Sooloos.Broker.Api.EditExplicitTagParameters::AddComposers", 24),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.PerformerBase> Sooloos.Broker.Api.EditExplicitTagParameters::RemoveComposers", 24),
    ("bool Sooloos.Broker.Api.EditExplicitTagParameters::ClearGenres", 2),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.GenreLite> Sooloos.Broker.Api.EditExplicitTagParameters::AddGenres", 24),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.GenreLite> Sooloos.Broker.Api.EditExplicitTagParameters::RemoveGenres", 24),
    ("bool Sooloos.Broker.Api.EditExplicitTagParameters::ClearPlaylists", 2),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.Playlist> Sooloos.Broker.Api.EditExplicitTagParameters::AddPlaylists", 24),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.Playlist> Sooloos.Broker.Api.EditExplicitTagParameters::RemovePlaylists", 24),
    ("bool Sooloos.Broker.Api.EditExplicitTagParameters::ClearTags", 2),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.TagBase> Sooloos.Broker.Api.EditExplicitTagParameters::AddTags", 24),
    ("System.Collections.Generic.IList<Sooloos.Broker.Api.TagBase> Sooloos.Broker.Api.EditExplicitTagParameters::RemoveTags", 24),
]);

const SIG_GET_ALL_TAGS: &str = "Sooloos.Broker.Api.Library::GetAllTagLites(Sooloos.Broker.Api.Profile, Base.ResultCallback<Sooloos.Broker.Api.DataList<Sooloos.Broker.Api.TagLite>>)";
const SIG_GET_TRACK_LITE: &str = "Sooloos.Broker.Api.Library::GetTrackLite(long, Base.ResultCallback<Sooloos.Broker.Api.TrackLite>)";
const SIG_CREATE_TAG: &str = "Sooloos.Broker.Api.Library::CreateTag(Sooloos.Broker.Api.CreateTagParameters, Base.ResultCallback<Sooloos.Broker.Api.CreateTagResult>)";
const SIG_EDIT_TAG: &str = "Sooloos.Broker.Api.Library::EditTag(Sooloos.Broker.Api.TagBase, Sooloos.Broker.Api.EditTagParameters, Base.ResultCallback<Sooloos.Broker.Api.EditTagResult>)";
const SIG_GET_TAG: &str = "Sooloos.Broker.Api.Library::GetTag(Sooloos.Broker.Api.Profile, Sooloos.Broker.Api.TagBase, Base.ResultCallback<Sooloos.Broker.Api.Tag>)";

// ---------------------------------------------------------------- Kodierung

pub fn write_flex_int(out: &mut Vec<u8>, value: u32) {
    let u = value;
    if u <= 0x7f {
        out.push(u as u8);
    } else if u <= 0x3fff {
        out.extend([0x80 | (u >> 7) as u8, (u & 0x7f) as u8]);
    } else if u <= 0x1f_ffff {
        out.extend([0x80 | (u >> 14) as u8, 0x80 | ((u >> 7) & 0x7f) as u8, (u & 0x7f) as u8]);
    } else if u <= 0xfff_ffff {
        out.extend([
            0x80 | (u >> 21) as u8,
            0x80 | ((u >> 14) & 0x7f) as u8,
            0x80 | ((u >> 7) & 0x7f) as u8,
            (u & 0x7f) as u8,
        ]);
    } else {
        out.extend([
            0x80 | (u >> 28) as u8,
            0x80 | ((u >> 21) & 0x7f) as u8,
            0x80 | ((u >> 14) & 0x7f) as u8,
            0x80 | ((u >> 7) & 0x7f) as u8,
            (u & 0x7f) as u8,
        ]);
    }
}

pub fn write_flex_long(out: &mut Vec<u8>, value: u64) {
    if value == 0 {
        out.push(0);
        return;
    }
    let mut groups = Vec::new();
    let mut u = value;
    while u > 0 {
        groups.push((u & 0x7f) as u8);
        u >>= 7;
    }
    groups.reverse();
    let n = groups.len();
    for (i, g) in groups.into_iter().enumerate() {
        out.push(if i == n - 1 { g } else { 0x80 | g });
    }
}

fn write_string(out: &mut Vec<u8>, s: &str) {
    write_flex_int(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

fn encode_request(cmd: u8, body: &[u8], rid: Option<u32>) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 8);
    match rid {
        Some(r) => {
            out.push((cmd & 0x3f) | 0x40);
            write_flex_int(&mut out, r);
        }
        None => out.push(cmd & 0x3f),
    }
    write_flex_int(&mut out, body.len() as u32);
    out.extend_from_slice(body);
    out
}

fn encode_response(rid: u32, body: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | 0x40];
    write_flex_int(&mut out, rid);
    write_flex_int(&mut out, body.len() as u32);
    out.extend_from_slice(body);
    out
}

/// Core-ID ("fafb763c-9ad0-…") → 16 Bytes in .NET-Guid-Reihenfolge.
pub fn broker_id_from_core_id(core_id: &str) -> Option<[u8; 16]> {
    let hex: String = core_id.chars().filter(|c| *c != '-').collect::<String>().to_ascii_lowercase();
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut b = [0u8; 16];
    for i in 0..16 {
        b[i] = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    b[0..4].reverse();
    b[4..6].reverse();
    b[6..8].reverse();
    Some(b)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn from_hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()).collect()
}

// ---------------------------------------------------------------- Lesen

#[derive(Debug)]
pub struct Short;

pub struct Reader<'a> {
    buf: &'a [u8],
    pub pos: usize,
}

type R<T> = Result<T, Short>;

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    pub fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }
    fn byte(&mut self) -> R<u8> {
        let b = *self.buf.get(self.pos).ok_or(Short)?;
        self.pos += 1;
        Ok(b)
    }
    pub fn flex_int(&mut self) -> R<u32> {
        let mut num: u32 = 0;
        loop {
            let b = self.byte()?;
            num = (num << 7) | (b & 0x7f) as u32;
            if b & 0x80 == 0 {
                return Ok(num);
            }
        }
    }
    pub fn integer(&mut self) -> R<i32> {
        Ok(self.flex_int()? as i32)
    }
    pub fn flex_long(&mut self) -> R<u64> {
        let mut num: u64 = 0;
        loop {
            let b = self.byte()?;
            num = (num << 7) | (b & 0x7f) as u64;
            if b & 0x80 == 0 {
                return Ok(num);
            }
        }
    }
    fn bytes(&mut self, n: usize) -> R<&'a [u8]> {
        if self.remaining() < n {
            return Err(Short);
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn len_bytes(&mut self) -> R<Option<&'a [u8]>> {
        let len = self.integer()?;
        if len < 0 {
            return Ok(None);
        }
        Ok(Some(self.bytes(len as usize)?))
    }
    pub fn string(&mut self) -> R<Option<String>> {
        Ok(self.len_bytes()?.map(|b| String::from_utf8_lossy(b).into_owned()))
    }
}

/// Ein dekodierter Wert aus dem Objektgraphen.
#[derive(Clone, Debug)]
pub enum Val {
    Null,
    Int(i64),
    Bool(bool),
    Num(f64),
    Str(String),
    Bytes(Vec<u8>),
    Ref(u64),
    Inline(String, HashMap<String, Val>),
    List(i32, Vec<Val>),
}

#[derive(Clone, Debug)]
struct TypeDef {
    name: String,
    members: Vec<(String, u32)>,
}

#[derive(Clone, Debug)]
pub struct Obj {
    pub type_name: String,
    pub fields: HashMap<String, Val>,
    pub populated: bool,
}

impl Obj {
    /// Feld, dessen Name auf `::suffix` endet (Namen sind voll qualifiziert).
    pub fn field(&self, suffix: &str) -> Option<&Val> {
        let want = format!("::{suffix}");
        self.fields.iter().find(|(k, _)| k.ends_with(&want)).map(|(_, v)| v)
    }
    pub fn str_field(&self, suffix: &str) -> Option<&str> {
        match self.field(suffix) {
            Some(Val::Str(s)) => Some(s),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Graph {
    types: HashMap<u32, TypeDef>,
    pub objects: HashMap<u64, Obj>,
}

fn short_type(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

fn data_list_elem(name: &str) -> Option<&str> {
    let start = name.find("DataList<")?;
    let inner = &name[start + "DataList<".len()..];
    inner.strip_suffix('>')
}

fn is_collection(name: &str) -> bool {
    name.contains("DataList<") || name.contains("Query<") || name.ends_with(".Query")
}

impl Graph {
    pub fn find_type(&self, short: &str) -> Vec<(u64, &Obj)> {
        let mut v: Vec<(u64, &Obj)> = self
            .objects
            .iter()
            .filter(|(_, o)| o.type_name == short || short_type(&o.type_name) == short)
            .map(|(k, o)| (*k, o))
            .collect();
        v.sort_by_key(|(k, _)| *k);
        v
    }

    fn ingest(&mut self, cmd: u8, body: &[u8]) {
        let mut r = Reader::new(body);
        let _ = match cmd {
            7 => self.define_type(&mut r),
            3 | 5 => self.push_obj(&mut r, true),
            4 => self.push_obj(&mut r, false),
            _ => Ok(()),
        };
    }

    fn define_type(&mut self, r: &mut Reader) -> R<()> {
        let id = r.flex_int()?;
        let name = r.string()?.unwrap_or_default();
        let count = r.flex_int()?;
        let mut members = Vec::new();
        for _ in 0..count {
            let m = r.string()?.unwrap_or_default();
            let t = r.integer()? as u32;
            members.push((m, t));
        }
        self.types.insert(id, TypeDef { name, members });
        Ok(())
    }

    fn push_obj(&mut self, r: &mut Reader, populate: bool) -> R<()> {
        let oid = r.flex_long()?;
        let tid = r.flex_int()?;
        let def = self.types.get(&tid).cloned();
        let type_name = def.as_ref().map(|d| d.name.clone()).unwrap_or_else(|| format!("#{tid}"));
        let mut fields = HashMap::new();
        let mut did_populate = false;
        if populate {
            if let Some(def) = &def {
                did_populate = true;
                if let Some(elem) = data_list_elem(&def.name) {
                    let (count, items) = self.read_data_list(r, elem);
                    fields.insert("$list".to_string(), Val::List(count, items));
                } else if is_collection(&def.name) {
                    let mut count = 0;
                    loop {
                        let idx = r.flex_int()?;
                        if idx == 0 {
                            break;
                        }
                        if idx == 1 {
                            count = r.integer()?;
                        } else {
                            break;
                        }
                    }
                    let mut items = Vec::new();
                    for _ in 0..count.max(0) {
                        if r.remaining() == 0 {
                            break;
                        }
                        match self.read_value(r, 23) {
                            Ok(v) => items.push(v),
                            Err(_) => break,
                        }
                    }
                    fields.insert("$list".to_string(), Val::List(count, items));
                } else {
                    loop {
                        let idx = match r.flex_int() {
                            Ok(i) => i,
                            Err(_) => break,
                        };
                        if idx == 0 {
                            break;
                        }
                        let Some((name, t)) = def.members.get(idx as usize - 1).cloned() else { break };
                        match self.read_value(r, t) {
                            Ok(v) => {
                                fields.insert(name, v);
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        }
        match self.objects.get_mut(&oid) {
            Some(o) => {
                if did_populate {
                    o.fields.extend(fields);
                    o.populated = true;
                }
            }
            None => {
                self.objects.insert(oid, Obj { type_name, fields, populated: did_populate });
            }
        }
        Ok(())
    }

    fn read_data_list(&self, r: &mut Reader, elem: &str) -> (i32, Vec<Val>) {
        let codec = match elem {
            "string" => 20,
            "int" => 0,
            "long" => 1,
            "double" => 5,
            "float" => 6,
            "System.DateTime" => 8,
            _ => 23,
        };
        let count = r.integer().unwrap_or(0);
        let mut items = Vec::new();
        for _ in 0..count.max(0) {
            if r.remaining() == 0 {
                break;
            }
            match self.read_value(r, codec) {
                Ok(v) => items.push(v),
                Err(_) => break,
            }
        }
        (count, items)
    }

    fn read_value(&self, r: &mut Reader, t: u32) -> R<Val> {
        Ok(match t {
            0 | 7 | 9 => Val::Int(r.integer()? as i64),
            1 | 8 => Val::Int(r.flex_long()? as i64),
            2 => Val::Bool(r.byte()? != 0),
            3 => Val::Bytes(r.bytes(16)?.to_vec()),
            4 => {
                let len = r.integer()?.max(0) as usize;
                Val::Bytes(r.bytes(len)?.to_vec())
            }
            5 => Val::Num(f64::from_le_bytes(r.bytes(8)?.try_into().map_err(|_| Short)?)),
            6 => Val::Num(f32::from_le_bytes(r.bytes(4)?.try_into().map_err(|_| Short)?) as f64),
            10 | 17 | 19 => {
                if r.byte()? != 0 { Val::Int(r.integer()? as i64) } else { Val::Null }
            }
            11 | 18 => {
                if r.byte()? != 0 { Val::Int(r.flex_long()? as i64) } else { Val::Null }
            }
            12 => match r.byte()? {
                0 => Val::Bool(false),
                1 => Val::Bool(true),
                _ => Val::Null,
            },
            13 => {
                if r.byte()? != 0 { Val::Bytes(r.bytes(16)?.to_vec()) } else { Val::Null }
            }
            14 => match r.len_bytes()? {
                Some(b) => Val::Bytes(b.to_vec()),
                None => Val::Null,
            },
            15 => {
                if r.byte()? != 0 {
                    Val::Num(f64::from_le_bytes(r.bytes(8)?.try_into().map_err(|_| Short)?))
                } else {
                    Val::Null
                }
            }
            16 => {
                if r.byte()? != 0 {
                    Val::Num(f32::from_le_bytes(r.bytes(4)?.try_into().map_err(|_| Short)?) as f64)
                } else {
                    Val::Null
                }
            }
            20 => match r.string()? {
                Some(s) => Val::Str(s),
                None => Val::Null,
            },
            21 | 22 => match r.len_bytes()? {
                Some(b) => Val::Bytes(b.to_vec()),
                None => Val::Null,
            },
            23 => {
                let marker = r.flex_long()?;
                match marker {
                    0 => Val::Null,
                    1 => {
                        let tid = r.integer()? as u32;
                        let len = r.integer()?.max(0) as usize;
                        let sub_bytes = r.bytes(len)?;
                        let mut sub = Reader::new(sub_bytes);
                        let Some(def) = self.types.get(&tid) else {
                            return Ok(Val::Inline(format!("#{tid}"), HashMap::new()));
                        };
                        if let Some(elem) = data_list_elem(&def.name) {
                            let (c, items) = self.read_data_list(&mut sub, elem);
                            return Ok(Val::List(c, items));
                        }
                        let mut obj = HashMap::new();
                        loop {
                            let idx = match sub.flex_int() {
                                Ok(i) => i,
                                Err(_) => break,
                            };
                            if idx == 0 {
                                break;
                            }
                            let Some((name, mt)) = def.members.get(idx as usize - 1) else { break };
                            match self.read_value(&mut sub, *mt) {
                                Ok(v) => {
                                    obj.insert(name.clone(), v);
                                }
                                Err(_) => break,
                            }
                        }
                        Val::Inline(def.name.clone(), obj)
                    }
                    oid => Val::Ref(oid),
                }
            }
            24 => {
                let len = r.integer()?.max(0) as usize;
                Val::Bytes(r.bytes(len)?.to_vec())
            }
            _ => return Err(Short),
        })
    }
}

// ---------------------------------------------------------------- Verbindung

struct Frame {
    is_response: bool,
    cmd: u8,
    rid: Option<u32>,
    is_final: bool,
    body: Vec<u8>,
}

fn try_parse_frame(buf: &[u8]) -> Option<(Frame, usize)> {
    if buf.len() < 2 {
        return None;
    }
    let mut r = Reader::new(buf);
    let b = r.byte().ok()?;
    let is_response = b & 0x80 != 0;
    let mut cmd = 0;
    let mut rid = None;
    let mut is_final = false;
    if !is_response {
        cmd = b & 0x3f;
        if b & 0x40 != 0 {
            rid = Some(r.flex_int().ok()?);
        }
    } else {
        is_final = b & 0x40 != 0;
        rid = Some(r.flex_int().ok()?);
    }
    let len = r.flex_int().ok()? as usize;
    let start = r.pos;
    if buf.len() < start + len {
        return None;
    }
    Some((Frame { is_response, cmd, rid, is_final, body: buf[start..start + len].to_vec() }, start + len))
}

pub struct Session {
    sock: TcpStream,
    inbuf: Vec<u8>,
    pub graph: Graph,
    next_rid: u32,
    next_method: u32,
    methods: HashMap<String, u32>,
    client_types: HashMap<String, u32>,
    responses: HashMap<u32, (Vec<u8>, bool)>,
    log: Box<dyn Fn(&str) + Send>,
}

/// Ergebnis eines Aufrufs: Status ("Success"/"" = OK) und Rückgabebytes.
pub struct CallResult {
    pub status: String,
    pub payload: Vec<u8>,
}

impl CallResult {
    pub fn ok(&self) -> bool {
        self.status == "Success" || self.status.is_empty()
    }
}

fn read_exact_timeout(sock: &mut TcpStream, n: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; n];
    sock.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

impl Session {
    /// TCP-Verbindung, ROON-Handshake und ConnectRequest.
    pub fn connect(host: &str, core_id: &str, log: Box<dyn Fn(&str) + Send>) -> Result<Session, String> {
        let server_id = broker_id_from_core_id(core_id).ok_or_else(|| format!("ungültige Core-ID: {core_id}"))?;
        let addr = (host, PORT)
            .to_socket_addrs()
            .map_err(|e| format!("Adresse {host}: {e}"))?
            .next()
            .ok_or("keine Adresse")?;
        log(&format!("intern: verbinde mit {addr}"));
        let mut sock = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
            .map_err(|e| format!("Port {PORT} nicht erreichbar: {e}"))?;
        sock.set_read_timeout(Some(Duration::from_secs(8))).ok();
        sock.set_nodelay(true).ok();

        let mut client_id = [0u8; 16];
        // Zufällige Client-ID (ohne zusätzliche Abhängigkeit)
        let seed = Instant::now().elapsed().as_nanos() as u64
            ^ std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0)
            ^ (std::process::id() as u64) << 32;
        let mut x = seed | 1;
        for b in client_id.iter_mut() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *b = (x >> 24) as u8;
        }

        let mut hello = b"ROON\x01\x04".to_vec();
        hello.extend_from_slice(&server_id);
        hello.extend_from_slice(&client_id);
        sock.write_all(&hello).map_err(|e| e.to_string())?;
        let ack = read_exact_timeout(&mut sock, 6).map_err(|e| format!("Core hat den Gruß nicht beantwortet ({e}) – falsche Core-ID?"))?;
        if &ack[0..4] != b"ROON" {
            return Err(format!("unerwartete Antwort {}", hex(&ack)));
        }
        if ack[5] != 0x80 {
            return Err(format!("Core lehnt ab (Antwort {:02x}{:02x}) – falsche Core-ID?", ack[4], ack[5]));
        }
        log("intern: Handshake 1/3 ok");
        sock.write_all(b"ROON\x01\x02").map_err(|e| e.to_string())?;
        let sess = read_exact_timeout(&mut sock, 22).map_err(|e| format!("keine Sitzung ({e})"))?;
        if &sess[0..4] != b"ROON" || sess[5] != 0x82 {
            return Err(format!("unerwartete Sitzungsantwort {}", hex(&sess[..6])));
        }
        log("intern: Handshake 2/3 ok");
        let cr = from_hex(&CONNECT_REQUEST_TEMPLATE.replace("XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX", &hex(&client_id)));
        sock.write_all(&cr).map_err(|e| e.to_string())?;
        let mut s = Session {
            sock,
            inbuf: Vec::new(),
            graph: Graph::default(),
            next_rid: 0,
            next_method: 1,
            methods: HashMap::new(),
            client_types: HashMap::new(),
            responses: HashMap::new(),
            log,
        };
        // Erste Antwort abwarten: sonst hat der Core die Anfrage abgelehnt
        s.pump_once(Duration::from_secs(8))
            .map_err(|e| format!("Core hat die Verbindungsanfrage abgelehnt ({e}) – Roon-Version nicht unterstützt?"))?;
        (s.log)("intern: Handshake 3/3 ok");
        Ok(s)
    }

    fn send(&mut self, data: &[u8]) -> Result<(), String> {
        self.sock.write_all(data).map_err(|e| format!("Senden: {e}"))
    }

    /// Liest einmal vom Socket und verarbeitet alle vollständigen Frames.
    fn pump_once(&mut self, timeout: Duration) -> Result<(), String> {
        self.sock.set_read_timeout(Some(timeout.max(Duration::from_millis(10)))).ok();
        let mut tmp = [0u8; 65536];
        match self.sock.read(&mut tmp) {
            Ok(0) => return Err("Verbindung vom Core geschlossen".into()),
            Ok(n) => self.inbuf.extend_from_slice(&tmp[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Ok(()),
            Err(e) => return Err(e.to_string()),
        }
        let mut used = 0;
        while let Some((f, n)) = try_parse_frame(&self.inbuf[used..]) {
            used += n;
            self.handle(f)?;
        }
        self.inbuf.drain(..used);
        Ok(())
    }

    fn handle(&mut self, f: Frame) -> Result<(), String> {
        if f.is_response {
            if let Some(rid) = f.rid {
                let e = self.responses.entry(rid).or_insert_with(|| (Vec::new(), false));
                e.0.extend_from_slice(&f.body);
                if f.is_final {
                    e.1 = true;
                }
            }
            return Ok(());
        }
        if f.cmd == CMD_PING {
            if let Some(rid) = f.rid {
                self.send(&encode_response(rid, &[]))?;
            }
            return Ok(());
        }
        self.graph.ingest(f.cmd, &f.body);
        if let Some(rid) = f.rid {
            self.send(&encode_response(rid, &[]))?;
        }
        Ok(())
    }

    /// Empfängt, bis `done` erfüllt ist oder die Zeit abläuft.
    pub fn pump_until(&mut self, max: Duration, mut done: impl FnMut(&Session) -> bool) -> Result<bool, String> {
        let end = Instant::now() + max;
        loop {
            if done(self) {
                return Ok(true);
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(false);
            }
            self.pump_once(left.min(Duration::from_millis(200)))?;
        }
    }

    fn request(&mut self, cmd: u8, body: &[u8]) -> Result<CallResult, String> {
        self.next_rid = (self.next_rid + 1) & 0x7fff_ffff;
        let rid = self.next_rid;
        self.send(&encode_request(cmd, body, Some(rid)))?;
        let ok = self.pump_until(Duration::from_secs(15), |s| s.responses.get(&rid).is_some_and(|r| r.1))?;
        if !ok {
            return Err(format!("keine Antwort auf Anfrage {rid}"));
        }
        let (bytes, _) = self.responses.remove(&rid).unwrap_or_default();
        let mut r = Reader::new(&bytes);
        let status = r.string().map_err(|_| "kaputte Antwort")?.unwrap_or_default();
        Ok(CallResult { status, payload: bytes[r.pos..].to_vec() })
    }

    /// GETSVC auf den Root-Service: der Core schickt daraufhin seinen Objektgraphen.
    pub fn get_root(&mut self) -> Result<u64, String> {
        let res = self.request(CMD_GETSVC, &ROOT_SERVICE_GUID)?;
        if !res.ok() {
            return Err(format!("GETSVC: {}", res.status));
        }
        Reader::new(&res.payload).flex_long().map_err(|_| "GETSVC: keine Objekt-ID".into())
    }

    /// Methodenaufruf; die Signatur wird beim ersten Mal per DEFMETHOD angemeldet.
    pub fn call(&mut self, oid: u64, signature: &str, args: &[u8]) -> Result<CallResult, String> {
        let mid = match self.methods.get(signature) {
            Some(m) => *m,
            None => {
                let m = self.next_method;
                self.next_method += 1;
                let mut body = Vec::new();
                write_flex_int(&mut body, m);
                write_string(&mut body, signature);
                self.send(&encode_request(CMD_DEFMETHOD, &body, None))?;
                self.methods.insert(signature.to_string(), m);
                m
            }
        };
        let mut body = Vec::new();
        write_flex_long(&mut body, oid);
        write_flex_int(&mut body, mid);
        body.extend_from_slice(args);
        self.request(CMD_CALL, &body)
    }

    /// Struktur-Typ einmal pro Verbindung beim Core anmelden (DEFTYPE).
    fn define_type(&mut self, schema: (&str, &[(&str, u32)])) -> Result<u32, String> {
        if let Some(id) = self.client_types.get(schema.0) {
            return Ok(*id);
        }
        let id = self.client_types.len() as u32 + 1;
        let mut body = Vec::new();
        write_flex_int(&mut body, id);
        write_string(&mut body, schema.0);
        write_flex_int(&mut body, schema.1.len() as u32);
        for (name, pt) in schema.1 {
            write_string(&mut body, name);
            write_flex_int(&mut body, *pt);
        }
        self.send(&encode_request(CMD_DEFTYPE_OUT, &body, None))?;
        self.client_types.insert(schema.0.to_string(), id);
        Ok(id)
    }

    /// Struktur als Inline-Wert: flexLong(1) + Typ-ID + Länge + (Index, Wert)* + 0
    fn inline_struct(&mut self, schema: (&str, &[(&str, u32)]), fields: &[(&str, Vec<u8>)]) -> Result<Vec<u8>, String> {
        let tid = self.define_type(schema)?;
        let mut body = Vec::new();
        for (short, value) in fields {
            let want = format!("::{short}");
            let idx = schema
                .1
                .iter()
                .position(|(n, _)| n.ends_with(&want))
                .ok_or_else(|| format!("Feld {short} fehlt in {}", schema.0))?;
            write_flex_int(&mut body, idx as u32 + 1);
            body.extend_from_slice(value);
        }
        write_flex_int(&mut body, 0);
        let mut out = Vec::new();
        write_flex_long(&mut out, 1);
        write_flex_int(&mut out, tid);
        write_flex_int(&mut out, body.len() as u32);
        out.extend_from_slice(&body);
        Ok(out)
    }

    pub fn decode_return(&self, payload: &[u8]) -> Option<Val> {
        self.graph.read_value(&mut Reader::new(payload), 23).ok()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Trennen gibt alle Objekte dieser Verbindung im Core wieder frei.
        let _ = self.sock.shutdown(std::net::Shutdown::Both);
    }
}

// ---------------------------------------------------------------- Lesetest: Tags

pub struct TagInfo {
    pub name: String,
    pub count: Option<i64>,
}

/// Verbindet sich, liest alle Tags und trennt wieder. Nur lesend.
pub fn read_tags(host: &str, core_id: &str, log: impl Fn(&str) + Send + Clone + 'static) -> Result<Vec<TagInfo>, String> {
    let t0 = Instant::now();
    let mut s = Session::connect(host, core_id, Box::new(log.clone()))?;
    s.get_root()?;
    // Warten, bis Library-Service und Profil im Graphen sind
    let ready = s.pump_until(Duration::from_secs(12), |s| {
        !s.graph.find_type("Library").is_empty() && !s.graph.find_type("Profile").is_empty()
    })?;
    log(&format!(
        "intern: {} Typen, {} Objekte nach {:.1} s",
        s.graph.types.len(),
        s.graph.objects.len(),
        t0.elapsed().as_secs_f32()
    ));
    if !ready {
        return Err("Core hat Bibliothek/Profil nicht geschickt".into());
    }
    let library = s.graph.find_type("Library")[0].0;
    let profiles: Vec<(u64, String)> = s
        .graph
        .find_type("Profile")
        .into_iter()
        .map(|(oid, o)| (oid, o.str_field("Name").unwrap_or("?").to_string()))
        .collect();
    log(&format!("intern: Library #{library}, Profile: {profiles:?}"));
    let profile = profiles[0].0;

    let mut args = Vec::new();
    write_flex_long(&mut args, profile);
    let res = s.call(
        library,
        "Sooloos.Broker.Api.Library::GetAllTagLites(Sooloos.Broker.Api.Profile, Base.ResultCallback<Sooloos.Broker.Api.DataList<Sooloos.Broker.Api.TagLite>>)",
        &args,
    )?;
    log(&format!("intern: GetAllTagLites → Status {:?}, {} Bytes", res.status, res.payload.len()));
    if !res.ok() {
        return Err(format!("GetAllTagLites: {}", res.status));
    }
    let ret = s.decode_return(&res.payload).ok_or("Rückgabe nicht lesbar")?;
    let items: Vec<Val> = match ret {
        Val::List(_, items) => items,
        Val::Ref(oid) => {
            // Liste wird als Objekt nachgeschickt
            s.pump_until(Duration::from_secs(5), |s| s.graph.objects.get(&oid).is_some_and(|o| o.populated))?;
            match s.graph.objects.get(&oid).and_then(|o| o.fields.get("$list")) {
                Some(Val::List(_, items)) => items.clone(),
                _ => return Err("Tag-Liste kam nicht an".into()),
            }
        }
        other => return Err(format!("unerwartete Rückgabe: {other:?}")),
    };
    // Einzelne Tags können ebenfalls nachgeschickt werden
    let refs: Vec<u64> = items.iter().filter_map(|v| if let Val::Ref(o) = v { Some(*o) } else { None }).collect();
    s.pump_until(Duration::from_secs(5), |s| refs.iter().all(|o| s.graph.objects.get(o).is_some_and(|x| x.populated)))?;

    let mut tags = Vec::new();
    let mut logged_fields = false;
    for v in &items {
        let (name, count, fields) = match v {
            Val::Ref(oid) => match s.graph.objects.get(oid) {
                Some(o) => (
                    o.str_field("Name").map(str::to_string),
                    match o.field("ItemCount").or(o.field("Count")) {
                        Some(Val::Int(n)) => Some(*n),
                        _ => None,
                    },
                    o.fields.keys().cloned().collect::<Vec<_>>(),
                ),
                None => (None, None, vec![]),
            },
            Val::Inline(_, f) => (
                f.iter().find(|(k, _)| k.ends_with("::Name")).and_then(|(_, v)| if let Val::Str(s) = v { Some(s.clone()) } else { None }),
                None,
                f.keys().cloned().collect(),
            ),
            _ => (None, None, vec![]),
        };
        if !logged_fields && !fields.is_empty() {
            log(&format!("intern: TagLite-Felder: {fields:?}"));
            logged_fields = true;
        }
        if let Some(name) = name {
            tags.push(TagInfo { name, count });
        }
    }
    tags.sort_by_key(|t| t.name.to_lowercase());
    log(&format!("intern: {} Tags gelesen in {:.1} s, trenne", tags.len(), t0.elapsed().as_secs_f32()));
    Ok(tags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flex_roundtrip() {
        for v in [0u32, 1, 127, 128, 143, 16383, 16384, 0x1f_ffff, 0x20_0000, 0xfff_ffff, 0x1000_0000, 0xffff_ffff] {
            let mut out = Vec::new();
            write_flex_int(&mut out, v);
            assert_eq!(Reader::new(&out).flex_int().unwrap(), v, "{v}");
        }
        let mut out = Vec::new();
        write_flex_int(&mut out, 143);
        assert_eq!(out, vec![0x81, 0x0f]);
        for v in [0u64, 1, 300, 1 << 40, u64::MAX] {
            let mut out = Vec::new();
            write_flex_long(&mut out, v);
            assert_eq!(Reader::new(&out).flex_long().unwrap(), v);
        }
    }

    #[test]
    fn broker_id_order() {
        let b = broker_id_from_core_id("fafb763c-9ad0-4f07-887d-44e19b8374e0").unwrap();
        assert_eq!(hex(&b), "3c76fbfad09a074f887d44e19b8374e0");
    }

    #[test]
    fn graph_decodes_object_and_list() {
        let mut g = Graph::default();
        // DEFTYPE 1 "Sooloos.Broker.Api.TagLite" members: Name(String=20)
        let mut d = Vec::new();
        write_flex_int(&mut d, 1);
        write_string(&mut d, "Sooloos.Broker.Api.TagLite");
        write_flex_int(&mut d, 1);
        write_string(&mut d, "string Sooloos.Broker.Api.TagLite::Name");
        write_flex_int(&mut d, 20);
        g.ingest(7, &d);
        // DEFTYPE 2 DataList<TagLite>
        let mut d = Vec::new();
        write_flex_int(&mut d, 2);
        write_string(&mut d, "Sooloos.Broker.Api.DataList<Sooloos.Broker.Api.TagLite>");
        write_flex_int(&mut d, 0);
        g.ingest(7, &d);
        // PUSHOBJ 500 TagLite Name="★ 4"
        let mut p = Vec::new();
        write_flex_long(&mut p, 500);
        write_flex_int(&mut p, 1);
        write_flex_int(&mut p, 1);
        write_string(&mut p, "★ 4");
        write_flex_int(&mut p, 0);
        g.ingest(3, &p);
        // PUSHOBJ 501 DataList count 1 → ref 500
        let mut p = Vec::new();
        write_flex_long(&mut p, 501);
        write_flex_int(&mut p, 2);
        write_flex_int(&mut p, 1);
        write_flex_long(&mut p, 500);
        g.ingest(3, &p);
        assert_eq!(g.objects[&500].str_field("Name"), Some("★ 4"));
        match g.objects[&501].fields.get("$list") {
            Some(Val::List(1, items)) => assert!(matches!(items[0], Val::Ref(500))),
            other => panic!("{other:?}"),
        }
    }
}

// ---------------------------------------------------------------- Schreibtest

/// Liste von Objekt-Referenzen als LengthPrefixed: integer(len) + flexInt(count) + flexLong(oid)*
fn ref_list(oids: &[u64]) -> Vec<u8> {
    let mut body = Vec::new();
    write_flex_int(&mut body, oids.len() as u32);
    for o in oids {
        write_flex_long(&mut body, *o);
    }
    let mut out = Vec::new();
    write_flex_int(&mut out, body.len() as u32);
    out.extend_from_slice(&body);
    out
}

fn val_ref(v: Option<&Val>) -> Option<u64> {
    match v {
        Some(Val::Ref(o)) => Some(*o),
        _ => None,
    }
}

fn val_int(v: Option<&Val>) -> Option<i64> {
    match v {
        Some(Val::Int(n)) => Some(*n),
        _ => None,
    }
}

/// Kurze, lesbare Darstellung eines Objekts fürs Log
fn describe(o: &Obj) -> String {
    let mut parts: Vec<String> = o
        .fields
        .iter()
        .map(|(k, v)| {
            let short = k.rsplit("::").next().unwrap_or(k);
            let val = match v {
                Val::Null => "null".to_string(),
                Val::Int(n) => n.to_string(),
                Val::Bool(b) => b.to_string(),
                Val::Num(n) => format!("{n}"),
                Val::Str(s) => format!("{:?}", s.chars().take(40).collect::<String>()),
                Val::Bytes(b) => format!("<{} Bytes>", b.len()),
                Val::Ref(r) => format!("#{r}"),
                Val::Inline(t, _) => format!("<{}>", short_type(t)),
                Val::List(c, _) => format!("[{c}]"),
            };
            format!("{short}={val}")
        })
        .collect();
    parts.sort();
    format!("{} {{{}}}", short_type(&o.type_name), parts.join(", "))
}

struct NowTrack {
    oid: u64,
    title: String,
    track_id: Option<i64>,
    library_track_id: Option<i64>,
}

impl Session {
    fn list_items(&self, oid: u64) -> Vec<Val> {
        match self.graph.objects.get(&oid).and_then(|o| o.fields.get("$list")) {
            Some(Val::List(_, items)) => items.clone(),
            _ => Vec::new(),
        }
    }

    /// Zone (ID wie in der Erweiterungs-API) → NowPlaying → Tracks → aktueller Titel
    fn now_track(&self, zone_hex: &str) -> Option<NowTrack> {
        let zone = self.graph.find_type("Zone").into_iter().find(|(_, z)| match z.field("ZoneId") {
            Some(Val::Bytes(b)) => hex(b) == zone_hex.to_ascii_lowercase(),
            _ => false,
        })?;
        let item = val_ref(zone.1.field("NowPlaying"))?;
        let list = val_ref(self.graph.objects.get(&item)?.field("Tracks"))?;
        let tts: Vec<u64> = self.list_items(list).iter().filter_map(|v| val_ref(Some(v))).collect();
        let current = tts
            .iter()
            .find(|o| matches!(self.graph.objects.get(o).and_then(|t| t.field("IsCurrent")), Some(Val::Bool(true))))
            .or(tts.first())?;
        let track = val_ref(self.graph.objects.get(current)?.field("Track"))?;
        let t = self.graph.objects.get(&track)?;
        if !t.populated {
            return None;
        }
        Some(NowTrack {
            oid: track,
            title: t.str_field("Title").unwrap_or("?").to_string(),
            track_id: val_int(t.field("TrackId")),
            library_track_id: val_int(t.field("LibraryTrackId")),
        })
    }

    fn all_tags(&mut self, library: u64, profile: u64) -> Result<Vec<(u64, String)>, String> {
        let mut args = Vec::new();
        write_flex_long(&mut args, profile);
        let res = self.call(library, SIG_GET_ALL_TAGS, &args)?;
        if !res.ok() {
            return Err(format!("GetAllTagLites: {}", res.status));
        }
        let items = match self.decode_return(&res.payload) {
            Some(Val::Ref(oid)) => {
                self.pump_until(Duration::from_secs(5), |s| s.graph.objects.get(&oid).is_some_and(|o| o.populated))?;
                self.list_items(oid)
            }
            Some(Val::List(_, items)) => items,
            other => return Err(format!("unerwartete Rückgabe: {other:?}")),
        };
        let refs: Vec<u64> = items.iter().filter_map(|v| val_ref(Some(v))).collect();
        self.pump_until(Duration::from_secs(5), |s| refs.iter().all(|o| s.graph.objects.get(o).is_some_and(|x| x.populated)))?;
        Ok(refs
            .iter()
            .filter_map(|o| Some((*o, self.graph.objects.get(o)?.str_field("Name")?.to_string())))
            .collect())
    }

    /// Rückgabe eines Aufrufs auflösen (nachgeschicktes Objekt abwarten) und loggen
    fn log_return(&mut self, what: &str, res: &CallResult) {
        let ret = self.decode_return(&res.payload);
        let text = match &ret {
            Some(Val::Ref(oid)) => {
                let oid = *oid;
                let _ = self.pump_until(Duration::from_secs(3), |s| s.graph.objects.get(&oid).is_some_and(|o| o.populated));
                self.graph.objects.get(&oid).map(describe).unwrap_or_else(|| format!("#{oid} (nicht angekommen)"))
            }
            Some(Val::Inline(t, f)) => describe(&Obj { type_name: t.clone(), fields: f.clone(), populated: true }),
            other => format!("{other:?}"),
        };
        (self.log)(&format!("intern: {what} → Status {:?}, Rückgabe {text}", res.status));
    }
}

/// Schreibtest: hängt den laufenden Titel der Zone an den Tag „Panel-Test“
/// (legt ihn bei Bedarf an). Fügt NIEMALS etwas zur Bibliothek hinzu.
pub fn write_test(host: &str, core_id: &str, zone_hex: &str, log: impl Fn(&str) + Send + Clone + 'static) -> Result<Vec<String>, String> {
    let mut s = Session::connect(host, core_id, Box::new(log.clone()))?;
    s.get_root()?;
    s.pump_until(Duration::from_secs(12), |s| {
        !s.graph.find_type("Library").is_empty() && !s.graph.find_type("Profile").is_empty()
    })?;
    let library = s.graph.find_type("Library").first().map(|x| x.0).ok_or("keine Library")?;
    let profile = s.graph.find_type("Profile").first().map(|x| x.0).ok_or("kein Profil")?;

    // Laufender Titel
    let found = s.pump_until(Duration::from_secs(6), |s| s.now_track(zone_hex).is_some())?;
    if !found {
        let zones: Vec<String> = s
            .graph
            .find_type("Zone")
            .iter()
            .map(|(_, z)| match z.field("ZoneId") {
                Some(Val::Bytes(b)) => hex(b),
                _ => "?".into(),
            })
            .collect();
        log(&format!("intern: Zone {zone_hex} nicht gefunden; Zonen im Graphen: {zones:?}"));
        return Err("Laufender Titel im internen Protokoll nicht gefunden".into());
    }
    let t = s.now_track(zone_hex).expect("geprüft");
    log(&format!("intern: Titel {}", s.graph.objects.get(&t.oid).map(describe).unwrap_or_default()));
    let mut out = vec![format!("Titel: {}", t.title)];

    // Nur Titel in der Bibliothek – niemals selbst hinzufügen
    let Some(lib_id) = t.library_track_id else {
        log("intern: Titel ist nicht in der Bibliothek – Abbruch, nichts geändert");
        out.push("Nicht in der Bibliothek – nichts geändert".into());
        return Ok(out);
    };
    let target = if Some(lib_id) == t.track_id {
        t.oid
    } else {
        let mut args = Vec::new();
        write_flex_long(&mut args, lib_id as u64);
        let res = s.call(library, SIG_GET_TRACK_LITE, &args)?;
        if !res.ok() {
            return Err(format!("GetTrackLite: {}", res.status));
        }
        let oid = match s.decode_return(&res.payload) {
            Some(Val::Ref(o)) => o,
            other => return Err(format!("GetTrackLite: unerwartete Rückgabe {other:?}")),
        };
        s.pump_until(Duration::from_secs(5), |s| s.graph.objects.get(&oid).is_some_and(|o| o.populated))?;
        log(&format!("intern: Bibliotheks-Titel {}", s.graph.objects.get(&oid).map(describe).unwrap_or_default()));
        oid
    };

    // Test-Tag suchen oder anlegen
    let mut tag = s.all_tags(library, profile)?.into_iter().find(|(_, n)| n == TEST_TAG).map(|x| x.0);
    if tag.is_none() {
        log(&format!("intern: lege Tag „{TEST_TAG}“ an"));
        let mut name = Vec::new();
        write_string(&mut name, TEST_TAG);
        let mut prof = Vec::new();
        write_flex_long(&mut prof, profile);
        let params = s.inline_struct(CREATE_TAG_PARAMS, &[("Name", name), ("Profile", prof), ("AllowDuplicateName", vec![0])])?;
        let res = s.call(library, SIG_CREATE_TAG, &params)?;
        s.log_return("CreateTag", &res);
        if !res.ok() {
            return Err(format!("CreateTag: {}", res.status));
        }
        s.pump_until(Duration::from_millis(800), |_| false)?;
        tag = s.all_tags(library, profile)?.into_iter().find(|(_, n)| n == TEST_TAG).map(|x| x.0);
        out.push(format!("Tag „{TEST_TAG}“ angelegt"));
    }
    let tag = tag.ok_or("Tag nach dem Anlegen nicht gefunden")?;

    // Titel an den Tag hängen
    let explicit = s.inline_struct(EDIT_EXPLICIT_TAG_PARAMS, &[("AddTracks", ref_list(&[target]))])?;
    let params = s.inline_struct(EDIT_TAG_PARAMS, &[("EditExplicitTag", explicit)])?;
    let mut args = Vec::new();
    write_flex_long(&mut args, tag);
    args.extend_from_slice(&params);
    log(&format!("intern: EditTag(#{tag}, AddTracks=[#{target}])"));
    let res = s.call(library, SIG_EDIT_TAG, &args)?;
    s.log_return("EditTag", &res);
    if !res.ok() {
        return Err(format!("EditTag: {}", res.status));
    }
    out.push(format!("EditTag: {}", if res.status.is_empty() { "Success".to_string() } else { res.status.clone() }));

    // Zurücklesen: Tag und Titel nach der Änderung
    let mut args = Vec::new();
    write_flex_long(&mut args, profile);
    write_flex_long(&mut args, tag);
    if let Ok(res) = s.call(library, SIG_GET_TAG, &args) {
        s.log_return("GetTag", &res);
    }
    s.pump_until(Duration::from_millis(800), |_| false)?;
    log(&format!("intern: Titel danach {}", s.graph.objects.get(&target).map(describe).unwrap_or_default()));
    out.push(format!("Bitte in Roon prüfen: Tag „{TEST_TAG}“"));
    log("intern: Schreibtest fertig, trenne");
    Ok(out)
}

// ---------------------------------------------------------------- Bewertung (Sterne als Tags)

/// Tags heißen „Rating: 1“ … „Rating: 5“
pub const RATING_PREFIX: &str = "Rating: ";

/// Tag-Name zu einer Bewertung in halben Sternen (1 = „Rating: 0.5“ … 10 = „Rating: 5“)
pub fn rating_tag_name(halves: u8) -> String {
    if halves % 2 == 0 {
        format!("{RATING_PREFIX}{}", halves / 2)
    } else {
        format!("{RATING_PREFIX}{}.5", halves / 2)
    }
}

/// Bewertung aus einem Tag-Namen, in halben Sternen (1..=10). Liest auch „3,5“.
pub fn parse_rating(tag_name: &str) -> Option<u8> {
    let v = tag_name.trim().strip_prefix(RATING_PREFIX)?.trim().replace(',', ".");
    let f: f64 = v.parse().ok()?;
    let h = (f * 2.0).round();
    if (f * 2.0 - h).abs() > 1e-6 || !(1.0..=10.0).contains(&h) {
        return None;
    }
    Some(h as u8)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RatingState {
    /// Titel liegt nicht in der Bibliothek – keine Bewertung möglich.
    /// Enthält den Streaminganbieter (z. B. „TIDAL“), falls Roon ihn mitliefert.
    NotInLibrary(#[serde(deserialize_with = "de_source")] SourceName),
    /// Bewertung in halben Sternen 1..=10 (None = keine)
    Rated(Option<u8>),
}

/// Was das Panel gerade anzeigt – zum Abgleich, damit nie der falsche Titel bewertet wird
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Expect {
    pub title: String,
    pub length: Option<f64>,
}

fn same_track(t: &Obj, e: &Expect) -> bool {
    let title = t.str_field("Title").unwrap_or("").trim().to_lowercase();
    let want = e.title.trim().to_lowercase();
    // Der Titel muss passen; ist eine Länge bekannt, muss auch sie passen.
    let title_ok = !want.is_empty() && !title.is_empty() && (title == want || title.contains(&want) || want.contains(&title));
    let len_ok = match (val_int(t.field("LengthSeconds")), e.length) {
        (Some(a), Some(b)) => (a as f64 - b).abs() <= 1.5,
        _ => true,
    };
    title_ok && len_ok
}

struct Ctx {
    s: Session,
    library: u64,
    profile: u64,
    /// Bibliotheksobjekt des Titels (None = nicht in der Bibliothek)
    target: Option<u64>,
    /// Streaminganbieter des laufenden Titels, falls bekannt
    source: Option<&'static str>,
}

/// Verbinden und den laufenden Titel der Zone auf sein Bibliotheksobjekt abbilden.
/// Fügt NIEMALS etwas zur Bibliothek hinzu.
fn open_track(host: &str, core_id: &str, zone_hex: &str, expect: &Expect, log: impl Fn(&str) + Send + Clone + 'static) -> Result<Ctx, String> {
    let mut s = Session::connect(host, core_id, Box::new(log.clone()))?;
    s.get_root()?;
    s.pump_until(Duration::from_secs(12), |s| {
        !s.graph.find_type("Library").is_empty() && !s.graph.find_type("Profile").is_empty()
    })?;
    let library = s.graph.find_type("Library").first().map(|x| x.0).ok_or("keine Library")?;
    let profile = s.graph.find_type("Profile").first().map(|x| x.0).ok_or("kein Profil")?;
    if !s.pump_until(Duration::from_secs(6), |s| s.now_track(zone_hex).is_some())? {
        return Err("laufender Titel nicht gefunden".into());
    }
    let t = s.now_track(zone_hex).expect("geprüft");
    let obj = s.graph.objects.get(&t.oid).cloned().ok_or("Titelobjekt fehlt")?;
    if !same_track(&obj, expect) {
        log(&format!("intern: anderer Titel läuft ({:?} statt {:?}) – nichts getan", t.title, expect.title));
        return Err("anderer Titel läuft".into());
    }
    let source = content_source(&obj);
    let Some(lib_id) = t.library_track_id else {
        if source.is_none() {
            log(&format!("intern: Streaminganbieter unbekannt: {}", describe(&obj)));
        }
        return Ok(Ctx { s, library, profile, target: None, source });
    };
    let target = if Some(lib_id) == t.track_id {
        t.oid
    } else {
        let mut args = Vec::new();
        write_flex_long(&mut args, lib_id as u64);
        let res = s.call(library, SIG_GET_TRACK_LITE, &args)?;
        if !res.ok() {
            return Err(format!("GetTrackLite: {}", res.status));
        }
        let oid = match s.decode_return(&res.payload) {
            Some(Val::Ref(o)) => o,
            other => return Err(format!("GetTrackLite: unerwartete Rückgabe {other:?}")),
        };
        s.pump_until(Duration::from_secs(5), |s| s.graph.objects.get(&oid).is_some_and(|o| o.populated))?;
        oid
    };
    Ok(Ctx { s, library, profile, target: Some(target), source })
}

impl Session {
    /// Tags eines Titels (über sein Feld „Tags“): (Objekt-ID, Name)
    fn track_tags(&mut self, track: u64) -> Result<Vec<(u64, String)>, String> {
        let Some(list) = val_ref(self.graph.objects.get(&track).and_then(|t| t.field("Tags"))) else {
            return Ok(Vec::new()); // Feld fehlt: keine Tags
        };
        self.pump_until(Duration::from_secs(4), |s| s.graph.objects.get(&list).is_some_and(|o| o.populated))?;
        let refs: Vec<u64> = self.list_items(list).iter().filter_map(|v| val_ref(Some(v))).collect();
        self.pump_until(Duration::from_secs(4), |s| refs.iter().all(|o| s.graph.objects.get(o).is_some_and(|x| x.populated)))?;
        Ok(refs
            .iter()
            .filter_map(|o| Some((*o, self.graph.objects.get(o)?.str_field("Name")?.to_string())))
            .collect())
    }

    fn edit_tag_tracks(&mut self, library: u64, tag: u64, track: u64, add: bool) -> Result<(), String> {
        let field = if add { "AddTracks" } else { "RemoveTracks" };
        let explicit = self.inline_struct(EDIT_EXPLICIT_TAG_PARAMS, &[(field, ref_list(&[track]))])?;
        let params = self.inline_struct(EDIT_TAG_PARAMS, &[("EditExplicitTag", explicit)])?;
        let mut args = Vec::new();
        write_flex_long(&mut args, tag);
        args.extend_from_slice(&params);
        let res = self.call(library, SIG_EDIT_TAG, &args)?;
        if !res.ok() {
            return Err(format!("EditTag: {}", res.status));
        }
        Ok(())
    }

    fn create_tag(&mut self, library: u64, profile: u64, name: &str) -> Result<u64, String> {
        let mut n = Vec::new();
        write_string(&mut n, name);
        let mut prof = Vec::new();
        write_flex_long(&mut prof, profile);
        let params = self.inline_struct(CREATE_TAG_PARAMS, &[("Name", n), ("Profile", prof), ("AllowDuplicateName", vec![0])])?;
        let res = self.call(library, SIG_CREATE_TAG, &params)?;
        if !res.ok() {
            return Err(format!("CreateTag: {}", res.status));
        }
        // Rückgabe: CreateTagResult { NewTag = #oid }
        let new_tag = match self.decode_return(&res.payload) {
            Some(Val::Ref(oid)) => {
                self.pump_until(Duration::from_secs(3), |s| s.graph.objects.get(&oid).is_some_and(|o| o.populated))?;
                self.graph.objects.get(&oid).and_then(|o| val_ref(o.field("NewTag")))
            }
            Some(Val::Inline(_, f)) => f.iter().find(|(k, _)| k.ends_with("::NewTag")).and_then(|(_, v)| val_ref(Some(v))),
            _ => None,
        };
        match new_tag {
            Some(t) => Ok(t),
            None => {
                // Notfalls über die Tag-Liste suchen
                self.all_tags(library, self.graph.find_type("Profile").first().map(|x| x.0).unwrap_or(profile))?
                    .into_iter()
                    .find(|(_, n)| n == name)
                    .map(|x| x.0)
                    .ok_or_else(|| format!("Tag „{name}“ nach dem Anlegen nicht gefunden"))
            }
        }
    }
}

fn rating_of(tags: &[(u64, String)]) -> Option<u8> {
    tags.iter().filter_map(|(_, n)| parse_rating(n)).max()
}

/// Liest die Bewertung des laufenden Titels. Nur lesend.
pub fn read_rating(host: &str, core_id: &str, zone_hex: &str, expect: &Expect, log: impl Fn(&str) + Send + Clone + 'static) -> Result<RatingState, String> {
    let mut c = open_track(host, core_id, zone_hex, expect, log.clone())?;
    let Some(target) = c.target else {
        return Ok(RatingState::NotInLibrary(c.source));
    };
    let tags = c.s.track_tags(target)?;
    let r = rating_of(&tags);
    log(&format!("intern: Bewertung „{}“: {:?} (Tags: {:?})", expect.title, r, tags.iter().map(|t| &t.1).collect::<Vec<_>>()));
    Ok(RatingState::Rated(r))
}

/// Setzt (Some) oder entfernt (None) die Bewertung des laufenden Titels (halbe Sterne).
/// Legt fehlende „Rating: …“-Tags an; fügt NIEMALS etwas zur Bibliothek hinzu.
pub fn set_rating(host: &str, core_id: &str, zone_hex: &str, expect: &Expect, stars: Option<u8>, log: impl Fn(&str) + Send + Clone + 'static) -> Result<RatingState, String> {
    let mut c = open_track(host, core_id, zone_hex, expect, log.clone())?;
    let Some(target) = c.target else {
        log("intern: nicht in der Bibliothek – Bewertung nicht gesetzt");
        return Ok(RatingState::NotInLibrary(c.source));
    };
    apply_rating(&mut c.s, c.library, c.profile, target, &expect.title, stars, &log)
}

/// Tags des Bibliotheksobjekts so ändern, dass genau die gewünschte Bewertung übrig bleibt.
fn apply_rating(s: &mut Session, library: u64, profile: u64, target: u64, title: &str, stars: Option<u8>, log: &impl Fn(&str)) -> Result<RatingState, String> {
    let before = s.track_tags(target)?;
    let old: Vec<(u64, String)> = before.iter().filter(|(_, n)| parse_rating(n).is_some()).cloned().collect();

    let mut changed = false;
    if let Some(k) = stars {
        let name = rating_tag_name(k);
        if !old.iter().any(|(_, n)| parse_rating(n) == Some(k)) {
            changed = true;
            let tag = match s.all_tags(library, profile)?.into_iter().find(|(_, n)| *n == name) {
                Some((oid, _)) => oid,
                None => {
                    log(&format!("intern: lege Tag „{name}“ an"));
                    s.create_tag(library, profile, &name)?
                }
            };
            s.edit_tag_tracks(library, tag, target, true)?;
        }
    }
    for (tag, n) in &old {
        if parse_rating(n) != stars {
            changed = true;
            s.edit_tag_tracks(library, *tag, target, false)?;
        }
    }
    if !changed {
        return Ok(RatingState::Rated(rating_of(&before)));
    }
    // Zurücklesen: das Feld „Tags“ zeigt nach der Änderung auf eine neue Liste
    let list_before = val_ref(s.graph.objects.get(&target).and_then(|t| t.field("Tags")));
    s.pump_until(Duration::from_secs(3), |s| {
        val_ref(s.graph.objects.get(&target).and_then(|t| t.field("Tags"))) != list_before
    })?;
    let after = rating_of(&s.track_tags(target)?);
    log(&format!("intern: Bewertung „{title}“: {:?} → {:?}", rating_of(&before), after));
    Ok(RatingState::Rated(after))
}

// ---------------------------------------------------------------- EXPERIMENTELL: Wiedergabeliste der Zone
//
// Nicht dokumentiert. Gelesen wird über Zone.NowPlaying (laufender Eintrag der Wiedergabeliste,
// z. B. ein Album) und seine Titel; gesprungen über Queue::PlayFromHere(TransportTrack).
// Andere Queue-Methoden (RemoveAll, RemoveItems, MoveItems, …) werden NIE aufgerufen.

const SIG_QUEUE_GET_ITEMS: &str = "Sooloos.Broker.Api.Queue::GetItems(Base.ResultCallback<System.Collections.Generic.IList<Sooloos.Broker.Api.TransportItem>>)";
/// So viele kommende Einträge werden höchstens aufgeklappt („Zeige Sätze“)
const MAX_OTHER_ITEMS: usize = 20;
/// So viele Einträge vor dem laufenden werden nach gespielten Titeln durchsucht
const PLAYED_ITEMS: usize = 40;
/// So viele Titel der aufgeklappten Einträge bekommen höchstens ihre Bewertung
const MAX_RATED_ITEM_TRACKS: usize = 150;
/// Gesamtzeit für das Laden der Einträge
const ITEMS_BUDGET: Duration = Duration::from_secs(6);
const SIG_QUEUE_PLAY_FROM_HERE_TRACK: &str = "Sooloos.Broker.Api.Queue::PlayFromHere(Sooloos.Broker.Api.TransportTrack)";

/// Ein Titel der Wiedergabeliste: (Eintrag, Titel), TransportTrack-Objekt, Titelobjekt, läuft gerade
struct QTrack {
    pos: (usize, usize),
    transport: u64,
    track: u64,
    current: bool,
    /// Zuletzt in dieser Wiedergabeliste gespielt (Unix-ms), falls je gespielt
    last_played: Option<i64>,
    seconds_played: i64,
}

fn qtrack(item_id: usize, ti: usize, tt: u64, to: &Obj) -> Option<QTrack> {
    let track = val_ref(to.field("Track"))?;
    let current = matches!(to.field("IsCurrent"), Some(Val::Bool(true)));
    let last_played = val_int(to.field("LastPlayed")).filter(|v| *v > 0).map(dotnet_to_unix_ms);
    let seconds_played = val_int(to.field("SecondsPlayed")).unwrap_or(0);
    Some(QTrack { pos: (item_id, ti), transport: tt, track, current, last_played, seconds_played })
}

impl Session {
    fn zone_obj(&self, zone_hex: &str) -> Option<(u64, Obj)> {
        self.graph
            .find_type("Zone")
            .into_iter()
            .find(|(_, z)| matches!(z.field("ZoneId"), Some(Val::Bytes(b)) if hex(b) == zone_hex.to_ascii_lowercase()))
            .map(|(o, z)| (o, z.clone()))
    }

    /// Queue-Objekt der Zone finden (Feldname unbekannt: erst „Queue“, sonst jedes Feld, das auf eine Queue zeigt)
    fn zone_queue(&self, zone: &Obj) -> Option<u64> {
        if let Some(q) = val_ref(zone.field("Queue")) {
            return Some(q);
        }
        zone.fields.values().find_map(|v| {
            let r = val_ref(Some(v))?;
            self.graph.objects.get(&r).filter(|o| o.type_name.ends_with(".Queue") || o.type_name == "Queue").map(|_| r)
        })
    }

    /// Titel des laufenden Eintrags der Wiedergabeliste (z. B. eines Albums) in Reihenfolge lesen (nur lesend).
    /// Roon führt die Wiedergabeliste als Folge von Einträgen; der laufende hängt an Zone.NowPlaying.
    fn queue_tracks(&mut self, zone_hex: &str, log: &impl Fn(&str), verbose: bool) -> Result<(u64, Vec<QTrack>), String> {
        if !self.pump_until(Duration::from_secs(8), |s| s.zone_obj(zone_hex).is_some_and(|(_, z)| z.populated))? {
            return Err("Zone nicht gefunden".into());
        }
        let (_, zone) = self.zone_obj(zone_hex).expect("geprüft");
        let queue = self.zone_queue(&zone).ok_or("Wiedergabeliste der Zone nicht gefunden")?;
        if verbose {
            if let Some(q) = self.graph.objects.get(&queue) {
                log(&format!("EXPERIMENTELL Queue: {}", describe(q)));
            }
        }
        let item = val_ref(zone.field("NowPlaying")).ok_or("kein laufender Eintrag")?;
        let out = self.item_tracks(item, log, verbose)?;
        if verbose {
            let cur = out.iter().position(|q| q.current);
            log(&format!("EXPERIMENTELL laufender Eintrag: {} Titel, laufender an Position {cur:?}", out.len()));
        }
        Ok((queue, out))
    }
}

impl Session {
    /// Titel eines Eintrags der Wiedergabeliste; Position = (TransportItemId, Index im Eintrag)
    fn item_tracks(&mut self, item: u64, log: &impl Fn(&str), verbose: bool) -> Result<Vec<QTrack>, String> {
        self.pump_until(Duration::from_secs(4), |s| s.graph.objects.get(&item).is_some_and(|o| o.populated))?;
        let io = self.graph.objects.get(&item).cloned().ok_or("Eintrag fehlt")?;
        if verbose {
            log(&format!("EXPERIMENTELL Eintrag ({}): {}", io.type_name, describe(&io)));
        }
        let item_id = val_int(io.field("TransportItemId")).unwrap_or(0).max(0) as usize;
        let list = val_ref(io.field("Tracks")).ok_or("Eintrag ohne Titelliste")?;
        self.pump_until(Duration::from_secs(4), |s| s.graph.objects.get(&list).is_some_and(|o| o.populated))?;
        let tts: Vec<u64> = self.list_items(list).iter().filter_map(|v| val_ref(Some(v))).collect();
        self.pump_until(Duration::from_secs(5), |s| {
            tts.iter().all(|t| {
                let tt = s.graph.objects.get(t);
                let tr = tt.and_then(|x| val_ref(x.field("Track"))).and_then(|r| s.graph.objects.get(&r));
                tt.is_some_and(|x| x.populated) && tr.is_some_and(|x| x.populated)
            })
        })?;
        let mut out = Vec::new();
        for (ti, tt) in tts.iter().enumerate() {
            let Some(to) = self.graph.objects.get(tt) else { continue };
            if verbose && ti < 2 {
                log(&format!("EXPERIMENTELL   Titel {ti} ({}): {}", to.type_name, describe(to)));
            }
            if let Some(q) = qtrack(item_id, ti, *tt, to) {
                out.push(q);
            }
        }
        Ok(out)
    }

    /// Titel mehrerer Einträge auf einmal laden, mit gemeinsamer Zeitgrenze.
    /// Einträge, die bis dahin nicht vollständig da sind, fehlen im Ergebnis.
    fn items_tracks(&mut self, items: &[u64], budget: Duration) -> Result<Vec<(usize, Vec<QTrack>)>, String> {
        let end = Instant::now() + budget;
        let left = || end.saturating_duration_since(Instant::now());
        self.pump_until(left(), |s| items.iter().all(|o| s.graph.objects.get(o).is_some_and(|x| x.populated)))?;
        let lists: Vec<u64> = items
            .iter()
            .filter_map(|o| self.graph.objects.get(o).filter(|x| x.populated).and_then(|x| val_ref(x.field("Tracks"))))
            .collect();
        self.pump_until(left(), |s| lists.iter().all(|l| s.graph.objects.get(l).is_some_and(|x| x.populated)))?;
        let tts: Vec<u64> = lists.iter().flat_map(|l| self.list_items(*l)).filter_map(|v| val_ref(Some(&v))).collect();
        self.pump_until(left(), |s| {
            tts.iter().all(|t| {
                let tt = s.graph.objects.get(t);
                let tr = tt.and_then(|x| val_ref(x.field("Track"))).and_then(|r| s.graph.objects.get(&r));
                tt.is_some_and(|x| x.populated) && tr.is_some_and(|x| x.populated)
            })
        })?;
        let mut out = Vec::new();
        for o in items {
            let Some(io) = self.graph.objects.get(o).filter(|x| x.populated) else { continue };
            let item_id = val_int(io.field("TransportItemId")).unwrap_or(0).max(0) as usize;
            let Some(list) = val_ref(io.field("Tracks")).filter(|l| self.graph.objects.get(l).is_some_and(|x| x.populated)) else { continue };
            let mut ts = Vec::new();
            let mut complete = true;
            for (ti, v) in self.list_items(list).iter().enumerate() {
                let Some(tt) = val_ref(Some(v)) else { continue };
                let ok = self.graph.objects.get(&tt).filter(|x| x.populated).and_then(|to| {
                    let q = qtrack(item_id, ti, tt, to)?;
                    self.graph.objects.get(&q.track).filter(|x| x.populated).map(|_| q)
                });
                match ok {
                    Some(q) => ts.push(q),
                    None => complete = false,
                }
            }
            if complete {
                out.push((item_id, ts));
            }
        }
        Ok(out)
    }

    /// Einträge der Wiedergabeliste als Objekte holen (Queue::GetItems, nur lesend).
    /// Liefert (Objekt, TransportItemId) aller Einträge, die der Core danach geschickt hat –
    /// ohne die laufenden Einträge anderer Zonen.
    fn other_items(&mut self, queue: u64, zone_hex: &str, log: &impl Fn(&str), verbose: bool) -> Vec<(u64, usize)> {
        let count = |s: &Session| s.graph.find_type("TransportItem").len();
        let before = count(self);
        let want = self.graph.objects.get(&queue).and_then(|q| val_int(q.field("Count"))).unwrap_or(0).max(0) as usize;
        match self.call(queue, SIG_QUEUE_GET_ITEMS, &[]) {
            Ok(res) if res.ok() => {
                // Der Core schickt die Einträge nach der Antwort; warten, bis (fast) alle da sind
                let _ = self.pump_until(Duration::from_secs(3), |s| count(s) >= want);
            }
            Ok(res) => log(&format!("EXPERIMENTELL Queue::GetItems: {}", res.status)),
            Err(e) => log(&format!("EXPERIMENTELL Queue::GetItems: {e}")),
        }
        let foreign: Vec<u64> = self
            .graph
            .find_type("Zone")
            .into_iter()
            .filter(|(_, z)| !matches!(z.field("ZoneId"), Some(Val::Bytes(b)) if hex(b) == zone_hex.to_ascii_lowercase()))
            .filter_map(|(_, z)| val_ref(z.field("NowPlaying")))
            .collect();
        let items: Vec<(u64, usize)> = self
            .graph
            .find_type("TransportItem")
            .iter()
            .filter(|(o, _)| !foreign.contains(o))
            .filter_map(|(o, x)| val_int(x.field("TransportItemId")).map(|id| (*o, id.max(0) as usize)))
            .collect();
        if verbose {
            log(&format!(
                "EXPERIMENTELL Einträge: vorher {before}, jetzt {} (Wiedergabeliste: {want}, andere Zonen: {})",
                items.len(),
                foreign.len()
            ));
        }
        items
    }
}

/// EXPERIMENTELL: Titel des laufenden Eintrags (z. B. Album) – gespielte und kommende
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ZoneQueue {
    /// vor dem laufenden Titel, neueste zuerst
    pub played: Vec<HistoryItem>,
    /// laufender Titel
    pub current: Option<HistoryItem>,
    /// nach dem laufenden Titel, in Reihenfolge
    pub upcoming: Vec<HistoryItem>,
    /// Titel weiterer Einträge (TransportItemId → Titel), soweit der Core sie geliefert hat
    pub items: Vec<(usize, Vec<HistoryItem>)>,
}

fn qitem(s: &Session, q: &QTrack) -> Option<HistoryItem> {
    let t = s.graph.objects.get(&q.track)?;
    let album = val_ref(t.field("Album")).and_then(|a| s.graph.objects.get(&a));
    let artist = t.str_field("PerformedBy").or_else(|| album.and_then(|a| a.str_field("PerformedBy"))).unwrap_or("").to_string();
    Some(HistoryItem {
        id: format!("q:{}:{}", q.pos.0, q.pos.1),
        played_at: q.last_played.unwrap_or(0),
        title: t.str_field("Title").unwrap_or("?").to_string(),
        artist,
        album: album.and_then(|a| a.str_field("Title")).unwrap_or("").to_string(),
        length: val_int(t.field("LengthSeconds")).map(|l| l as f64),
        library_id: library_id_of(t),
        source: content_source(t),
        rating: None,
        queue_pos: Some(q.pos),
    })
}

/// EXPERIMENTELL: Titel der Wiedergabeliste der Zone. Gespielt = Titel der Wiedergabeliste, die schon
/// gespielt wurden (neueste zuerst, höchstens `limit`) – also nur solche, zu denen man zurückspringen kann.
/// Dazu laufender und kommende Titel des laufenden Eintrags und die Titel der nächsten Einträge. Nur lesend.
pub fn read_queue_played(host: &str, core_id: &str, zone_hex: &str, _zone_name: &str, limit: usize, log: impl Fn(&str) + Send + Clone + 'static) -> Result<ZoneQueue, String> {
    let mut s = Session::connect(host, core_id, Box::new(log.clone()))?;
    s.get_root()?;
    s.pump_until(Duration::from_secs(12), |s| !s.graph.find_type("Library").is_empty())?;
    let library = s.graph.find_type("Library").first().map(|x| x.0).ok_or("keine Library")?;
    let (queue, tracks) = s.queue_tracks(zone_hex, &log, true)?;
    let Some(cur) = tracks.iter().position(|q| q.current) else {
        return Err("laufender Titel nicht im laufenden Eintrag gefunden".into());
    };
    let cur_id = tracks[cur].pos.0;

    // Einträge vor dem laufenden (gespielte Titel) und danach (zum Aufklappen)
    let all = s.other_items(queue, zone_hex, &log, true);
    let mut before: Vec<(u64, usize)> = all.iter().copied().filter(|(_, id)| *id < cur_id).collect();
    before.sort_by_key(|(_, id)| std::cmp::Reverse(*id));
    before.truncate(PLAYED_ITEMS);
    let mut after: Vec<(u64, usize)> = all.iter().copied().filter(|(_, id)| *id > cur_id).collect();
    after.sort_by_key(|(_, id)| *id);
    after.truncate(MAX_OTHER_ITEMS);
    let oids: Vec<u64> = before.iter().chain(after.iter()).map(|x| x.0).collect();
    let loaded = s.items_tracks(&oids, ITEMS_BUDGET)?;
    log(&format!("EXPERIMENTELL: {} von {} Einträgen geladen", loaded.len(), oids.len()));

    // Gespielt: alle schon gespielten Titel (laufender Eintrag vor dem laufenden Titel + frühere Einträge)
    let mut played_q: Vec<&QTrack> = tracks[..cur].iter().collect();
    for (id, ts) in &loaded {
        if *id < cur_id {
            played_q.extend(ts.iter());
        }
    }
    played_q.retain(|q| q.last_played.is_some() && q.seconds_played >= MIN_SECONDS_PLAYED);
    played_q.sort_by_key(|q| std::cmp::Reverse(q.last_played));
    let mut played: Vec<HistoryItem> = Vec::new();
    for q in played_q {
        let Some(it) = qitem(&s, q) else { continue };
        let dup = played.iter().any(|p| match (p.library_id, it.library_id) {
            (Some(a), Some(b)) => a == b,
            _ => {
                let len_ok = match (p.length, it.length) {
                    (Some(x), Some(y)) => (x - y).abs() <= 1.5,
                    _ => true,
                };
                len_ok && p.title.trim().eq_ignore_ascii_case(it.title.trim())
            }
        });
        if !dup {
            played.push(it);
        }
        if played.len() >= limit {
            break;
        }
    }
    let mut zq = ZoneQueue {
        played,
        current: qitem(&s, &tracks[cur]),
        upcoming: tracks[cur + 1..].iter().filter_map(|q| qitem(&s, q)).collect(),
        items: loaded
            .iter()
            .filter(|(id, _)| *id > cur_id)
            .map(|(id, ts)| (*id, ts.iter().filter_map(|q| qitem(&s, q)).collect()))
            .collect(),
    };
    // Bewertungen für gespielte Titel und alle Titel des laufenden Eintrags
    for it in zq.played.iter_mut().chain(zq.current.iter_mut()).chain(zq.upcoming.iter_mut()) {
        let Some(lib_id) = it.library_id else {
            it.rating = Some(RatingState::NotInLibrary(it.source));
            continue;
        };
        match s.library_track(library, lib_id).and_then(|t| s.track_tags(t)) {
            Ok(tags) => it.rating = Some(RatingState::Rated(rating_of(&tags))),
            Err(e) => log(&format!("intern: Wiedergabeliste, Bewertung „{}“: {e}", it.title)),
        }
    }
    // Bewertungen auch für die aufgeklappten Einträge (Zahl begrenzt, damit das Öffnen schnell bleibt)
    let mut budget = MAX_RATED_ITEM_TRACKS;
    for it in zq.items.iter_mut().flat_map(|(_, ts)| ts.iter_mut()) {
        let Some(lib_id) = it.library_id else {
            it.rating = Some(RatingState::NotInLibrary(it.source));
            continue;
        };
        if budget == 0 {
            break;
        }
        budget -= 1;
        match s.library_track(library, lib_id).and_then(|t| s.track_tags(t)) {
            Ok(tags) => it.rating = Some(RatingState::Rated(rating_of(&tags))),
            Err(e) => log(&format!("intern: Wiedergabeliste, Bewertung „{}“: {e}", it.title)),
        }
    }
    log(&format!(
        "EXPERIMENTELL: {} gespielte Titel, {} kommende im laufenden Eintrag, {} weitere Einträge aufgeklappt",
        zq.played.len(),
        zq.upcoming.len(),
        zq.items.len()
    ));
    Ok(zq)
}

/// EXPERIMENTELL: direkt zu einem Titel der Wiedergabeliste springen (Queue::PlayFromHere).
/// Prüft vorher Titel und Länge an dieser Position. Ok(true) = danach läuft der Titel.
pub fn jump_queue(host: &str, core_id: &str, zone_hex: &str, pos: (usize, usize), expect: &Expect, log: impl Fn(&str) + Send + Clone + 'static) -> Result<bool, String> {
    let mut s = Session::connect(host, core_id, Box::new(log.clone()))?;
    s.get_root()?;
    let (queue, mut tracks) = s.queue_tracks(zone_hex, &log, false)?;
    if !tracks.iter().any(|q| q.pos == pos) {
        // anderer Eintrag der Wiedergabeliste
        if let Some((oid, _)) = s.other_items(queue, zone_hex, &log, false).into_iter().find(|(_, id)| *id == pos.0) {
            tracks = s.items_tracks(&[oid], ITEMS_BUDGET)?.into_iter().next().map(|x| x.1).unwrap_or_default();
        }
    }
    let Some(q) = tracks.iter().find(|q| q.pos == pos) else {
        return Err("Position nicht mehr in der Wiedergabeliste".into());
    };
    let t = s.graph.objects.get(&q.track).cloned().ok_or("Titelobjekt fehlt")?;
    if !same_track(&t, expect) {
        log(&format!("EXPERIMENTELL Sprung: an {pos:?} steht {:?} statt {:?} – nichts getan", t.str_field("Title"), expect.title));
        return Err("Wiedergabeliste hat sich geändert".into());
    }
    let mut args = Vec::new();
    write_flex_long(&mut args, q.transport);
    log(&format!("EXPERIMENTELL Queue::PlayFromHere(TransportTrack #{}) für „{}“", q.transport, expect.title));
    s.call_noreply(queue, SIG_QUEUE_PLAY_FROM_HERE_TRACK, &args)?;
    // Prüfen, ob der Titel jetzt läuft
    let ok = s.pump_until(Duration::from_secs(4), |s| {
        s.now_track(zone_hex).is_some_and(|n| s.graph.objects.get(&n.oid).is_some_and(|o| same_track(o, expect)))
    })?;
    log(&format!("EXPERIMENTELL Sprung: {}", if ok { "läuft" } else { "Titel läuft danach nicht" }));
    Ok(ok)
}

// ---------------------------------------------------------------- Wiedergabeverlauf

const SIG_VIRTUAL_HISTORY: &str = "Sooloos.Broker.Api.Library::VirtualHistoryQuery(System.Sooid, Sooloos.Broker.Api.HistoryQueryCriteria, Sooloos.Broker.Api.VirtualQueryParameters, Base.ResultCallback<Sooloos.Broker.Api.VirtualHistoryPlayQuery>)";
const SIG_HISTORY_RETAIN: &str = "Sooloos.Broker.Api.VirtualHistoryPlayQuery::RetainPage(int, Base.ResultCallback)";
const SIG_HISTORY_RELEASE: &str = "Sooloos.Broker.Api.VirtualHistoryPlayQuery::ReleasePage(int, Base.ResultCallback)";
const SIG_HISTORY_DISPOSE: &str = "Sooloos.Broker.Api.VirtualHistoryPlayQuery::Dispose()";
const HISTORY_CRITERIA: (&str, &[(&str, u32)]) = ("Sooloos.Broker.Api.HistoryQueryCriteria", &[]);
const VIRTUAL_QUERY_PARAMS: (&str, &[(&str, u32)]) = ("Sooloos.Broker.Api.VirtualQueryParameters", &[
    ("int Sooloos.Broker.Api.VirtualQueryParameters::PageSize", 0),
    ("object Sooloos.Broker.Api.VirtualQueryParameters::CopySelectionState", 23),
]);
const HISTORY_PAGE: u32 = 50;
/// Abspielvorgänge unter dieser Dauer (Sekunden) gelten als übersprungen
const MIN_SECONDS_PLAYED: i64 = 5;

/// Ein gespielter Titel aus Roons Verlauf
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryItem {
    /// Stabile Kennung des Abspielvorgangs
    pub id: String,
    /// Zeitpunkt (Unix-Millisekunden)
    pub played_at: i64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub length: Option<f64>,
    /// Bibliotheks-ID des Titels (None = nicht in der Bibliothek)
    pub library_id: Option<i64>,
    /// Streaminganbieter (nur bei Titeln außerhalb der Bibliothek von Bedeutung)
    #[serde(deserialize_with = "de_source")]
    pub source: SourceName,
    /// Bewertung; None = konnte nicht gelesen werden
    pub rating: Option<RatingState>,
    /// EXPERIMENTELL: Position in Roons Wiedergabeliste der Zone (Eintrag, Titel) – nur bei
    /// Titeln, die noch in der Wiedergabeliste stehen; erlaubt den direkten Sprung dorthin
    pub queue_pos: Option<(usize, usize)>,
}

impl Session {
    /// Aufruf ohne Antwort (der Core antwortet auf ReleasePage/Dispose nicht)
    fn call_noreply(&mut self, oid: u64, signature: &str, args: &[u8]) -> Result<(), String> {
        let mid = match self.methods.get(signature) {
            Some(m) => *m,
            None => {
                let m = self.next_method;
                self.next_method += 1;
                let mut body = Vec::new();
                write_flex_int(&mut body, m);
                write_string(&mut body, signature);
                self.send(&encode_request(CMD_DEFMETHOD, &body, None))?;
                self.methods.insert(signature.to_string(), m);
                m
            }
        };
        let mut body = Vec::new();
        write_flex_long(&mut body, oid);
        write_flex_int(&mut body, mid);
        body.extend_from_slice(args);
        self.send(&encode_request(CMD_CALL, &body, None))
    }

    /// Bibliotheksobjekt zu einer Bibliotheks-ID holen (GetTrackLite)
    fn library_track(&mut self, library: u64, lib_id: i64) -> Result<u64, String> {
        let mut args = Vec::new();
        write_flex_long(&mut args, lib_id as u64);
        let res = self.call(library, SIG_GET_TRACK_LITE, &args)?;
        if !res.ok() {
            return Err(format!("GetTrackLite: {}", res.status));
        }
        let oid = match self.decode_return(&res.payload) {
            Some(Val::Ref(o)) => o,
            other => return Err(format!("GetTrackLite: unerwartete Rückgabe {other:?}")),
        };
        self.pump_until(Duration::from_secs(5), |s| s.graph.objects.get(&oid).is_some_and(|o| o.populated))?;
        Ok(oid)
    }
}

fn history_identity(v: Option<&Val>) -> Option<String> {
    match v? {
        Val::Int(n) => Some(format!("n:{n}")),
        Val::Str(s) => Some(format!("s:{s}")),
        Val::Bytes(b) => Some(format!("b:{}", hex(b))),
        _ => None,
    }
}

/// .NET-DateTime (Kind-Bits + Ticks seit 0001-01-01) → Unix-Millisekunden
fn dotnet_to_unix_ms(raw: i64) -> i64 {
    let ticks = (raw as u64 & ((1u64 << 62) - 1)) as i64;
    (ticks - 621_355_968_000_000_000) / 10_000
}

/// Streaminganbieter als fester Name. Als Alias, damit serde keine Bindung an `'static` ableitet.
pub type SourceName = Option<&'static str>;

/// Anzeigenamen der Streaminganbieter (feste Liste, damit sie `&'static str` bleiben)
const SOURCE_NAMES: [&str; 7] = ["TIDAL", "Qobuz", "KKBOX", "nugs.net", "iHeartRadio", "Hiro", "Streaming"];

/// Streaminganbieter aus JSON (Web-App-Dienst) zurück auf einen der festen Namen abbilden
fn de_source<'de, D: Deserializer<'de>>(d: D) -> Result<Option<&'static str>, D::Error> {
    let s: Option<String> = Option::deserialize(d)?;
    Ok(s.map(|s| SOURCE_NAMES.iter().copied().find(|n| *n == s).unwrap_or("Streaming")))
}

/// Streaminganbieter eines Titels. Roon liefert ihn im Feld „ContentSource“
/// (Aufzählung MediaSource, Bitwerte); notfalls verrät ihn „DebugType“.
pub fn content_source(t: &Obj) -> Option<&'static str> {
    const NAMES: [(i64, &str); 7] = [
        (128, "TIDAL"),
        (256, "Qobuz"),
        (2048, "KKBOX"),
        (4096, "nugs.net"),
        (32, "iHeartRadio"),
        (1024, "Hiro"),
        (512, "Streaming"),
    ];
    if let Some(v) = val_int(t.field("ContentSource")).or_else(|| val_int(t.field("Source"))) {
        if let Some((_, n)) = NAMES.iter().find(|(bit, _)| v & bit != 0) {
            return Some(n);
        }
    }
    let d = t.str_field("DebugType").unwrap_or("").to_lowercase();
    [("tidal", "TIDAL"), ("qobuz", "Qobuz"), ("kkbox", "KKBOX"), ("nugs", "nugs.net")]
        .iter()
        .find(|(k, _)| d.contains(k))
        .map(|(_, n)| *n)
}

fn library_id_of(t: &Obj) -> Option<i64> {
    if let Some(id) = val_int(t.field("LibraryTrackId")) {
        return Some(id);
    }
    // Manche Titelobjekte sind selbst Bibliotheksobjekte
    let lib = t.str_field("DebugType").is_some_and(|d| d.contains("Library")) || t.type_name.contains("LibraryTrack");
    if lib { val_int(t.field("TrackId")) } else { None }
}

/// Die letzten `limit` gespielten Titel aus Roons Verlauf (neueste zuerst), mit Bewertung.
/// Nur lesend. Ablauf nach roon-api-reverse-engineering (examples/play-history.ts).
pub fn read_history(host: &str, core_id: &str, limit: usize, log: impl Fn(&str) + Send + Clone + 'static) -> Result<Vec<HistoryItem>, String> {
    read_history_for(host, core_id, limit, None, log)
}

/// Wie `read_history`, optional nur Abspielvorgänge einer Zone (Zonen-ID, Zonenname) – sofern Roon
/// das am Abspielvorgang erkennen lässt (EXPERIMENTELL; sonst ungefiltert).
pub fn read_history_for(host: &str, core_id: &str, limit: usize, zone: Option<(&str, &str)>, log: impl Fn(&str) + Send + Clone + 'static) -> Result<Vec<HistoryItem>, String> {
    let mut s = Session::connect(host, core_id, Box::new(log.clone()))?;
    s.get_root()?;
    s.pump_until(Duration::from_secs(12), |s| {
        !s.graph.find_type("Library").is_empty() && !s.graph.find_type("Profile").is_empty()
    })?;
    let library = s.graph.find_type("Library").first().map(|x| x.0).ok_or("keine Library")?;
    let profile_id = s
        .graph
        .find_type("Profile")
        .iter()
        .find_map(|(_, p)| match p.field("ProfileId") {
            Some(Val::Bytes(b)) => Some(b.clone()),
            _ => None,
        })
        .ok_or("keine Profil-ID")?;

    let mut args = Vec::new();
    write_flex_int(&mut args, profile_id.len() as u32);
    args.extend_from_slice(&profile_id);
    let criteria = s.inline_struct(HISTORY_CRITERIA, &[])?;
    let mut ps = Vec::new();
    write_flex_int(&mut ps, HISTORY_PAGE);
    let params = s.inline_struct(VIRTUAL_QUERY_PARAMS, &[("PageSize", ps)])?;
    args.extend_from_slice(&criteria);
    args.extend_from_slice(&params);
    let res = s.call(library, SIG_VIRTUAL_HISTORY, &args)?;
    if !res.ok() {
        return Err(format!("VirtualHistoryQuery: {}", res.status));
    }
    let query = match s.decode_return(&res.payload) {
        Some(Val::Ref(o)) => o,
        _ => Reader::new(&res.payload).flex_long().map_err(|_| "VirtualHistoryQuery: keine Objekt-ID")?,
    };
    let result = read_history_pages(&mut s, query, limit, zone, &log);
    let _ = s.call_noreply(query, SIG_HISTORY_DISPOSE, &[]);
    let mut items = result?;

    // Bewertungen über das Bibliotheksobjekt lesen (wie beim laufenden Titel)
    for it in items.iter_mut() {
        let Some(lib_id) = it.library_id else {
            it.rating = Some(RatingState::NotInLibrary(it.source));
            continue;
        };
        match s.library_track(library, lib_id).and_then(|t| s.track_tags(t)) {
            Ok(tags) => it.rating = Some(RatingState::Rated(rating_of(&tags))),
            Err(e) => log(&format!("intern: Verlauf, Bewertung „{}“: {e}", it.title)),
        }
    }
    log(&format!("intern: Verlauf: {} Titel gelesen", items.len()));
    Ok(items)
}

fn read_history_pages(s: &mut Session, query: u64, limit: usize, zone: Option<(&str, &str)>, log: &impl Fn(&str)) -> Result<Vec<HistoryItem>, String> {
    s.pump_until(Duration::from_secs(6), |s| {
        s.graph.objects.get(&query).is_some_and(|q| matches!(q.field("Count"), Some(Val::Int(_))))
    })?;
    let total = val_int(s.graph.objects.get(&query).and_then(|q| q.field("Count"))).ok_or("Verlauf: keine Anzahl")?;
    if total <= 0 || limit == 0 {
        return Ok(Vec::new());
    }
    let total = total as u32;
    // Seite 0 und letzte Seite holen: so stimmt es unabhängig von der Sortierrichtung
    let last = (total - 1) / HISTORY_PAGE;
    let mut pages = vec![0u32];
    if last > 0 {
        pages.push(last);
    }
    let mut expected = 0usize;
    for page in pages {
        let mut a = Vec::new();
        write_flex_int(&mut a, page);
        let res = s.call(query, SIG_HISTORY_RETAIN, &a)?;
        if !res.ok() {
            return Err(format!("RetainPage({page}): {}", res.status));
        }
        let in_page = (total - page * HISTORY_PAGE).min(HISTORY_PAGE) as usize;
        expected += in_page;
        s.pump_until(Duration::from_secs(5), |s| s.graph.find_type("HistoryPlay").len() >= expected)?;
        // Titel- und Albumobjekte nachladen lassen
        s.pump_until(Duration::from_secs(4), |s| {
            s.graph.find_type("HistoryPlay").iter().all(|(_, p)| {
                let t = val_ref(p.field("Track")).and_then(|t| s.graph.objects.get(&t));
                let al = t.and_then(|t| val_ref(t.field("Album"))).and_then(|a| s.graph.objects.get(&a));
                t.is_some_and(|t| t.populated) && al.is_some_and(|a| a.populated)
            })
        })?;
        // Genau einmal freigeben (der Core antwortet darauf nicht)
        s.call_noreply(query, SIG_HISTORY_RELEASE, &a)?;
    }

    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    let mut first_logged = false;
    // EXPERIMENTELL: Zone des Abspielvorgangs (Verweis auf ein Zone-Objekt oder Zonenname)
    let zone_oid = zone.and_then(|(hex, _)| s.zone_obj(hex)).map(|(o, _)| o);
    let zone_name = zone.map(|(_, n)| n.trim().to_lowercase());
    let (mut kept, mut dropped, mut unknown) = (0, 0, 0);
    for (_, p) in s.graph.find_type("HistoryPlay") {
        if zone.is_some() {
            if !first_logged {
                log(&format!("EXPERIMENTELL Verlauf, Abspielvorgang: {}", describe(p)));
            }
            let by_ref = p.fields.values().find_map(|v| {
                let r = val_ref(Some(v))?;
                s.graph.objects.get(&r).filter(|o| o.type_name.ends_with(".Zone")).map(|_| Some(r) == zone_oid)
            });
            let by_name = p.fields.iter().find_map(|(k, v)| match v {
                Val::Str(n) if k.to_lowercase().contains("zone") => zone_name.as_ref().map(|z| n.trim().to_lowercase() == *z),
                _ => None,
            });
            match by_ref.or(by_name) {
                Some(true) => kept += 1,
                Some(false) => {
                    dropped += 1;
                    continue;
                }
                None => unknown += 1,
            }
        }
        let Some(id) = history_identity(p.field("HistoryPlayId")) else { continue };
        let Some(time) = val_int(p.field("Time")) else { continue };
        // Nur kurz angespielte Titel (übersprungen, beim Zurückspringen durchlaufen) weglassen
        if val_int(p.field("SecondsPlayed")).is_some_and(|sec| sec < MIN_SECONDS_PLAYED) {
            continue;
        }
        let Some(t) = val_ref(p.field("Track")).and_then(|t| s.graph.objects.get(&t)) else { continue };
        let Some(title) = t.str_field("Title") else { continue };
        if !first_logged {
            log(&format!("intern: Verlauf, Beispiel-Titel: {}", describe(t)));
            first_logged = true;
        }
        let album = val_ref(t.field("Album")).and_then(|a| s.graph.objects.get(&a));
        if !seen.insert(id.clone()) {
            continue;
        }
        items.push(HistoryItem {
            id,
            played_at: dotnet_to_unix_ms(time),
            title: title.to_string(),
            artist: album.and_then(|a| a.str_field("PerformedBy")).unwrap_or("").to_string(),
            album: album.and_then(|a| a.str_field("Title")).unwrap_or("").to_string(),
            length: val_int(t.field("LengthSeconds")).map(|l| l as f64),
            library_id: library_id_of(t),
            source: content_source(t),
            rating: None,
            queue_pos: None,
        });
    }
    if zone.is_some() {
        log(&format!("EXPERIMENTELL Verlauf nach Zone: {kept} passend, {dropped} andere Zone, {unknown} ohne Zonenangabe"));
    }
    items.sort_by(|a, b| b.played_at.cmp(&a.played_at));
    // Jeden Titel nur einmal (der letzte Abspielvorgang zählt)
    let mut seen_tracks = std::collections::HashSet::new();
    items.retain(|it| {
        let key = match it.library_id {
            Some(id) => format!("l:{id}"),
            None => format!("t:{}:{:?}", it.title.trim().to_lowercase(), it.length.map(|l| l.round() as i64)),
        };
        seen_tracks.insert(key)
    });
    items.truncate(limit);
    Ok(items)
}

/// Bewertung eines Titels aus dem Verlauf setzen (über seine Bibliotheks-ID).
/// Prüft vorher Titel und Länge; fügt NIEMALS etwas zur Bibliothek hinzu.
pub fn set_rating_by_library_id(host: &str, core_id: &str, library_id: i64, expect: &Expect, stars: Option<u8>, log: impl Fn(&str) + Send + Clone + 'static) -> Result<RatingState, String> {
    let mut s = Session::connect(host, core_id, Box::new(log.clone()))?;
    s.get_root()?;
    s.pump_until(Duration::from_secs(12), |s| {
        !s.graph.find_type("Library").is_empty() && !s.graph.find_type("Profile").is_empty()
    })?;
    let library = s.graph.find_type("Library").first().map(|x| x.0).ok_or("keine Library")?;
    let profile = s.graph.find_type("Profile").first().map(|x| x.0).ok_or("kein Profil")?;
    let target = s.library_track(library, library_id)?;
    let obj = s.graph.objects.get(&target).cloned().ok_or("Titelobjekt fehlt")?;
    if !same_track(&obj, expect) {
        log(&format!("intern: Verlauf: Titel passt nicht ({:?} statt {:?}) – nichts getan", obj.str_field("Title"), expect.title));
        return Err("Titel passt nicht".into());
    }
    apply_rating(&mut s, library, profile, target, &expect.title, stars, &log)
}

#[cfg(test)]
mod rating_tests {
    use super::*;
    #[test]
    fn parse() {
        assert_eq!(parse_rating("Rating: 4"), Some(8));
        assert_eq!(parse_rating("Rating: 3.5"), Some(7));
        assert_eq!(parse_rating("Rating: 3,5"), Some(7));
        assert_eq!(parse_rating("Rating: 0.5"), Some(1));
        assert_eq!(parse_rating("Rating: 0"), None);
        assert_eq!(parse_rating("Rating: 6"), None);
        assert_eq!(parse_rating("Rating: 2.3"), None);
        assert_eq!(parse_rating("Panel-Test"), None);
        assert_eq!(rating_tag_name(6), "Rating: 3");
        assert_eq!(rating_tag_name(7), "Rating: 3.5");
        assert_eq!(rating_tag_name(1), "Rating: 0.5");
        assert_eq!(dotnet_to_unix_ms(621_355_968_000_000_000 | (1 << 62)), 0);
    }
}
