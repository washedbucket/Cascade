//! Offline maps: OpenStreetMap extracts imported into Cascade's own compact format, drawn as views with labels,
//! searched for places and routed on this computer.

use crate::se::maps::{self, Graph, Point, Profile, Route};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAGIC: &[u8; 8] = b"CASCMAP1";
const MAX_BLOB: usize = 64 * 1024 * 1024;
const MAX_NODES: usize = 200_000_000;
const CELL: f64 = 50.0;
const MAX_VIEW_POINTS: usize = 120_000;
const ROUTE_TAGS: [&str; 7] = ["access", "motor_vehicle", "bicycle", "foot", "oneway", "junction", "highway"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[repr(u8)]
pub enum Class {
    Motorway,
    Trunk,
    Primary,
    Secondary,
    Tertiary,
    Minor,
    Service,
    Path,
    Rail,
    River,
    Water,
    Green,
    Coast,
    /// Country borders (the built-in world map).
    Border,
}

impl Class {
    fn from_u8(value: u8) -> Option<Self> {
        use Class::*;
        [Motorway, Trunk, Primary, Secondary, Tertiary, Minor, Service, Path, Rail, River, Water, Green, Coast, Border]
            .get(value as usize)
            .copied()
    }

    fn road(self) -> bool {
        (self as u8) <= Class::Path as u8
    }

    fn area(self) -> bool {
        matches!(self, Class::Water | Class::Green)
    }

    fn min_zoom(self) -> u32 {
        match self {
            Class::Motorway | Class::Trunk | Class::Coast | Class::Border => 0,
            Class::Primary | Class::Water => 8,
            Class::Secondary | Class::Rail | Class::River => 10,
            Class::Tertiary | Class::Green => 11,
            Class::Minor => 13,
            Class::Service | Class::Path => 15,
        }
    }
}

fn classify(tags: &HashMap<&str, &str>) -> Option<Class> {
    if let Some(highway) = tags.get("highway") {
        return Some(match *highway {
            "motorway" | "motorway_link" => Class::Motorway,
            "trunk" | "trunk_link" => Class::Trunk,
            "primary" | "primary_link" => Class::Primary,
            "secondary" | "secondary_link" => Class::Secondary,
            "tertiary" | "tertiary_link" => Class::Tertiary,
            "residential" | "unclassified" | "living_street" | "road" => Class::Minor,
            "service" => Class::Service,
            "footway" | "cycleway" | "path" | "pedestrian" | "steps" | "track" | "bridleway" => Class::Path,
            _ => return None,
        });
    }
    if matches!(tags.get("railway"), Some(&("rail" | "light_rail" | "subway" | "tram"))) {
        return Some(Class::Rail);
    }
    if matches!(tags.get("natural"), Some(&"coastline")) {
        return Some(Class::Coast);
    }
    if matches!(tags.get("natural"), Some(&"water"))
        || matches!(tags.get("waterway"), Some(&"riverbank"))
        || matches!(tags.get("landuse"), Some(&("reservoir" | "basin")))
    {
        return Some(Class::Water);
    }
    if matches!(tags.get("waterway"), Some(&("river" | "canal" | "stream"))) {
        return Some(Class::River);
    }
    if matches!(tags.get("leisure"), Some(&("park" | "garden" | "nature_reserve" | "pitch")))
        || matches!(
            tags.get("landuse"),
            Some(&("forest" | "grass" | "meadow" | "recreation_ground" | "village_green" | "cemetery"))
        )
        || matches!(tags.get("natural"), Some(&("wood" | "scrub" | "heath")))
    {
        return Some(Class::Green);
    }
    None
}

fn place_rank(tags: &HashMap<&str, &str>) -> Option<(u8, String)> {
    tags.get("name")?;
    if let Some(place) = tags.get("place") {
        let rank = match *place {
            "city" => 1,
            "town" => 2,
            "suburb" | "borough" => 3,
            "village" => 4,
            "quarter" | "neighbourhood" | "hamlet" => 5,
            _ => 6,
        };
        return Some((rank, (*place).to_string()));
    }
    for key in ["amenity", "tourism", "shop", "historic", "leisure", "office", "craft"] {
        if let Some(value) = tags.get(key) {
            return Some((7, format!("{key} {value}").replace('_', " ")));
        }
    }
    if let Some(station) = tags.get("railway").filter(|v| matches!(**v, "station" | "halt" | "tram_stop")) {
        return Some((6, format!("railway {station}")));
    }
    None
}

struct Pb<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Pb<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn varint(&mut self) -> Result<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = *self.data.get(self.at).context("the map file is cut short")?;
            self.at += 1;
            value |= ((byte & 0x7f) as u64) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        bail!("the map file has a broken number")
    }

    fn next(&mut self) -> Result<Option<(u32, u8)>> {
        if self.at >= self.data.len() {
            return Ok(None);
        }
        let key = self.varint()?;
        Ok(Some(((key >> 3) as u32, (key & 7) as u8)))
    }

    fn bytes(&mut self) -> Result<&'a [u8]> {
        let len = self.varint()? as usize;
        let end = self
            .at
            .checked_add(len)
            .filter(|e| *e <= self.data.len())
            .context("the map file has a field past its end")?;
        let out = &self.data[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn skip(&mut self, wire: u8) -> Result<()> {
        match wire {
            0 => {
                self.varint()?;
            }
            1 => self.at += 8,
            2 => {
                self.bytes()?;
            }
            5 => self.at += 4,
            _ => bail!("the map file uses an unknown field type"),
        }
        ensure!(self.at <= self.data.len(), "the map file is cut short");
        Ok(())
    }
}

fn zigzag(value: u64) -> i64 {
    ((value >> 1) as i64) ^ -((value & 1) as i64)
}

fn packed(data: &[u8]) -> Result<Vec<u64>> {
    let mut reader = Pb::new(data);
    let mut out = Vec::new();
    while reader.at < data.len() {
        out.push(reader.varint()?);
    }
    Ok(out)
}

struct Block<'a> {
    strings: Vec<&'a str>,
    groups: Vec<&'a [u8]>,
    granularity: i64,
    lat_offset: i64,
    lon_offset: i64,
}

impl<'a> Block<'a> {
    fn parse(data: &'a [u8]) -> Result<Self> {
        let mut block =
            Block { strings: Vec::new(), groups: Vec::new(), granularity: 100, lat_offset: 0, lon_offset: 0 };
        let mut reader = Pb::new(data);
        while let Some((field, wire)) = reader.next()? {
            match (field, wire) {
                (1, 2) => {
                    let mut table = Pb::new(reader.bytes()?);
                    while let Some((f, w)) = table.next()? {
                        if (f, w) == (1, 2) {
                            block.strings.push(std::str::from_utf8(table.bytes()?).unwrap_or(""));
                        } else {
                            table.skip(w)?;
                        }
                    }
                }
                (2, 2) => block.groups.push(reader.bytes()?),
                (17, 0) => block.granularity = reader.varint()? as i64,
                (19, 0) => block.lat_offset = reader.varint()? as i64,
                (20, 0) => block.lon_offset = reader.varint()? as i64,
                (_, w) => reader.skip(w)?,
            }
        }
        Ok(block)
    }

    fn coord(&self, offset: i64, value: i64) -> i32 {
        ((offset + self.granularity * value) / 100) as i32
    }

    fn text(&self, index: u64) -> &'a str {
        self.strings.get(index as usize).copied().unwrap_or("")
    }
}

fn read_blobs(path: &Path, mut each: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let mut file =
        BufReader::with_capacity(1 << 20, File::open(path).with_context(|| format!("cannot open {}", path.display()))?);
    let mut head = Vec::new();
    let mut blob = Vec::new();
    let mut plain = Vec::new();
    loop {
        let mut size = [0u8; 4];
        match file.read_exact(&mut size) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(e.into()),
        }
        let size = u32::from_be_bytes(size) as usize;
        ensure!(size <= 64 * 1024, "this is not an OpenStreetMap .osm.pbf file");
        head.resize(size, 0);
        file.read_exact(&mut head)?;
        let mut reader = Pb::new(&head);
        let (mut kind, mut length) = (String::new(), 0usize);
        while let Some((field, wire)) = reader.next()? {
            match (field, wire) {
                (1, 2) => kind = String::from_utf8_lossy(reader.bytes()?).into_owned(),
                (3, 0) => length = reader.varint()? as usize,
                (_, w) => reader.skip(w)?,
            }
        }
        ensure!(length <= MAX_BLOB, "a block in the map file is too large");
        blob.resize(length, 0);
        file.read_exact(&mut blob)?;
        let mut reader = Pb::new(&blob);
        plain.clear();
        while let Some((field, wire)) = reader.next()? {
            match (field, wire) {
                (1, 2) => plain.extend_from_slice(reader.bytes()?),
                (3, 2) => {
                    let mut decoder = extras::flate::read::ZlibDecoder::new(reader.bytes()?).take(MAX_BLOB as u64 + 1);
                    decoder.read_to_end(&mut plain)?;
                    ensure!(plain.len() <= MAX_BLOB, "a block in the map file is too large");
                }
                (4..=7, 2) => {
                    bail!("this map file uses a compression Cascade does not read; use a standard .osm.pbf extract")
                }
                (_, w) => reader.skip(w)?,
            }
        }
        if kind == "OSMData" {
            each(&plain)?;
        }
    }
}

fn tags<'a>(block: &Block<'a>, keys: &[u64], values: &[u64]) -> HashMap<&'a str, &'a str> {
    keys.iter().zip(values).map(|(k, v)| (block.text(*k), block.text(*v))).collect()
}

type DraftWay = (u8, u32, Vec<(u32, u32)>, Vec<i64>);

struct Draft {
    strings: Vec<String>,
    lookup: HashMap<String, u32>,
    ways: Vec<DraftWay>,
    places: Vec<(u32, u32, u8, i32, i32)>,
}

impl Draft {
    fn intern(&mut self, text: &str) -> u32 {
        if let Some(id) = self.lookup.get(text) {
            return *id;
        }
        let id = self.strings.len() as u32;
        self.strings.push(text.to_string());
        self.lookup.insert(text.to_string(), id);
        id
    }
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct Region {
    pub id: String,
    pub name: String,
    pub south: f64,
    pub west: f64,
    pub north: f64,
    pub east: f64,
    pub ways: usize,
    pub places: usize,
    pub bytes: u64,
    pub imported: chrono::DateTime<chrono::Utc>,
}

fn directory(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("maps").join("local")
}

pub fn regions(workspace: &Path) -> Vec<Region> {
    let mut out: Vec<Region> = std::fs::read_dir(directory(workspace))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice(&b).ok()))
        .collect();
    out.sort_by(|a: &Region, b| a.name.cmp(&b.name));
    out
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn remove(workspace: &Path, id: &str) -> Result<()> {
    ensure!(valid_id(id), "invalid map id");
    let dir = directory(workspace);
    let _ = std::fs::remove_file(dir.join(format!("{id}.cascademap")));
    let _ = std::fs::remove_file(dir.join(format!("{id}.json")));
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    Ok(())
}

/// Puts the maps that ship in the app's files into the workspace, once each: built maps (.cascademap with its
/// .json) are copied as they are, .osm.pbf extracts are imported. A map you removed is not brought back.
pub fn seed(workspace: &Path, bundled: &Path) -> Result<()> {
    let dir = directory(workspace);
    std::fs::create_dir_all(&dir)?;
    let Ok(entries) = std::fs::read_dir(bundled) else { return Ok(()) };
    for path in entries.filter_map(|e| e.ok()).map(|e| e.path()) {
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        let marker = dir.join(format!(".seeded-{name}"));
        if marker.exists() {
            continue;
        }
        if name.ends_with(".cascademap") {
            let json = path.with_extension("json");
            if !json.is_file() {
                continue;
            }
            std::fs::copy(&path, dir.join(&name))?;
            std::fs::copy(&json, dir.join(json.file_name().unwrap_or_default()))?;
        } else if name.ends_with(".osm.pbf") {
            import(workspace, &path)?;
        } else {
            continue;
        }
        std::fs::write(&marker, b"")?;
        CACHE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    Ok(())
}

pub fn import(workspace: &Path, source: &Path) -> Result<Region> {
    let meta = std::fs::metadata(source).with_context(|| format!("cannot read {}", source.display()))?;
    ensure!(meta.is_file(), "choose an .osm.pbf file");
    let mut draft = Draft { strings: Vec::new(), lookup: HashMap::new(), ways: Vec::new(), places: Vec::new() };
    draft.intern("");
    read_blobs(source, |data| {
        let block = Block::parse(data)?;
        for group in &block.groups {
            let mut reader = Pb::new(group);
            while let Some((field, wire)) = reader.next()? {
                if (field, wire) != (3, 2) {
                    reader.skip(wire)?;
                    continue;
                }
                let mut way = Pb::new(reader.bytes()?);
                let (mut keys, mut values, mut refs) = (Vec::new(), Vec::new(), Vec::new());
                while let Some((f, w)) = way.next()? {
                    match (f, w) {
                        (2, 2) => keys = packed(way.bytes()?)?,
                        (3, 2) => values = packed(way.bytes()?)?,
                        (8, 2) => refs = packed(way.bytes()?)?,
                        (_, w) => way.skip(w)?,
                    }
                }
                let map = tags(&block, &keys, &values);
                let Some(class) = classify(&map) else { continue };
                if refs.len() < 2 {
                    continue;
                }
                let mut id = 0i64;
                let ids: Vec<i64> = refs
                    .iter()
                    .map(|r| {
                        id += zigzag(*r);
                        id
                    })
                    .collect();
                let name = map.get("name").map(|n| draft.intern(n)).unwrap_or(0);
                let kept: Vec<(u32, u32)> = if class.road() {
                    ROUTE_TAGS
                        .iter()
                        .filter_map(|k| map.get(k).map(|v| (*k, *v)))
                        .collect::<Vec<_>>()
                        .into_iter()
                        .map(|(k, v)| (draft.intern(k), draft.intern(v)))
                        .collect()
                } else {
                    Vec::new()
                };
                draft.ways.push((class as u8, name, kept, ids));
            }
        }
        Ok(())
    })?;
    let mut needed: Vec<i64> = draft.ways.iter().flat_map(|w| w.3.iter().copied()).collect();
    needed.sort_unstable();
    needed.dedup();
    ensure!(needed.len() <= MAX_NODES, "this map file is too large; use a smaller region extract");
    let mut lat = vec![i32::MIN; needed.len()];
    let mut lon = vec![i32::MIN; needed.len()];
    read_blobs(source, |data| {
        let block = Block::parse(data)?;
        for group in &block.groups {
            let mut reader = Pb::new(group);
            while let Some((field, wire)) = reader.next()? {
                match (field, wire) {
                    (2, 2) => {
                        let mut dense = Pb::new(reader.bytes()?);
                        let (mut ids, mut lats, mut lons, mut kv) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                        while let Some((f, w)) = dense.next()? {
                            match (f, w) {
                                (1, 2) => ids = packed(dense.bytes()?)?,
                                (8, 2) => lats = packed(dense.bytes()?)?,
                                (9, 2) => lons = packed(dense.bytes()?)?,
                                (10, 2) => kv = packed(dense.bytes()?)?,
                                (_, w) => dense.skip(w)?,
                            }
                        }
                        let (mut id, mut la, mut lo, mut at) = (0i64, 0i64, 0i64, 0usize);
                        for i in 0..ids.len().min(lats.len()).min(lons.len()) {
                            id += zigzag(ids[i]);
                            la += zigzag(lats[i]);
                            lo += zigzag(lons[i]);
                            let (y, x) = (block.coord(block.lat_offset, la), block.coord(block.lon_offset, lo));
                            if let Ok(slot) = needed.binary_search(&id) {
                                lat[slot] = y;
                                lon[slot] = x;
                            }
                            let start = at;
                            while at < kv.len() && kv[at] != 0 {
                                at += 2;
                            }
                            let pairs = &kv[start.min(kv.len())..at.min(kv.len())];
                            at += 1;
                            if pairs.len() >= 2 {
                                let keys: Vec<u64> = pairs.iter().step_by(2).copied().collect();
                                let values: Vec<u64> = pairs.iter().skip(1).step_by(2).copied().collect();
                                let map = tags(&block, &keys, &values);
                                if let Some((rank, kind)) = place_rank(&map) {
                                    let name = draft.intern(map["name"]);
                                    let kind = draft.intern(&kind);
                                    draft.places.push((name, kind, rank, y, x));
                                }
                            }
                        }
                    }
                    (1, 2) => {
                        let mut node = Pb::new(reader.bytes()?);
                        let (mut id, mut la, mut lo, mut keys, mut values) = (0i64, 0i64, 0i64, Vec::new(), Vec::new());
                        while let Some((f, w)) = node.next()? {
                            match (f, w) {
                                (1, 0) => id = zigzag(node.varint()?),
                                (2, 2) => keys = packed(node.bytes()?)?,
                                (3, 2) => values = packed(node.bytes()?)?,
                                (8, 0) => la = zigzag(node.varint()?),
                                (9, 0) => lo = zigzag(node.varint()?),
                                (_, w) => node.skip(w)?,
                            }
                        }
                        let (y, x) = (block.coord(block.lat_offset, la), block.coord(block.lon_offset, lo));
                        if let Ok(slot) = needed.binary_search(&id) {
                            lat[slot] = y;
                            lon[slot] = x;
                        }
                        let map = tags(&block, &keys, &values);
                        if let Some((rank, kind)) = place_rank(&map) {
                            let name = draft.intern(map["name"]);
                            let kind = draft.intern(&kind);
                            draft.places.push((name, kind, rank, y, x));
                        }
                    }
                    (_, w) => reader.skip(w)?,
                }
            }
        }
        Ok(())
    })?;
    let mut streets: HashSet<u32> = HashSet::new();
    let mut extra = Vec::new();
    for (class, name, _, ids) in &draft.ways {
        if *name == 0 || !Class::from_u8(*class).is_some_and(Class::road) || !streets.insert(*name) {
            continue;
        }
        if let Ok(slot) = needed.binary_search(&ids[ids.len() / 2])
            && lat[slot] != i32::MIN
        {
            extra.push((*name, 0u32, 8u8, lat[slot], lon[slot]));
        }
    }
    let street = draft.intern("street");
    draft.places.extend(extra.into_iter().map(|(n, _, r, y, x)| (n, street, r, y, x)));
    let (mut south, mut west, mut north, mut east) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for (y, x) in lat.iter().zip(&lon).filter(|(y, _)| **y != i32::MIN) {
        south = south.min(*y);
        north = north.max(*y);
        west = west.min(*x);
        east = east.max(*x);
    }
    ensure!(south <= north, "this file has no roads, water or parks Cascade can draw");
    let stem = source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let name = stem.trim_end_matches(".osm.pbf").trim_end_matches(".pbf").replace(['-', '_'], " ").trim().to_string();
    let base: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let id = if base.is_empty() { "region".to_string() } else { base.chars().take(48).collect() };
    let dir = directory(workspace);
    std::fs::create_dir_all(&dir)?;
    let target = dir.join(format!("{id}.cascademap"));
    let temp = dir.join(format!(".{id}.cascademap.tmp"));
    {
        let mut out = BufWriter::new(File::create(&temp)?);
        out.write_all(MAGIC)?;
        let u32w = |out: &mut BufWriter<File>, v: u32| out.write_all(&v.to_le_bytes());
        u32w(&mut out, draft.strings.len() as u32)?;
        for s in &draft.strings {
            let bytes = &s.as_bytes()[..s.len().min(u16::MAX as usize)];
            out.write_all(&(bytes.len() as u16).to_le_bytes())?;
            out.write_all(bytes)?;
        }
        u32w(&mut out, needed.len() as u32)?;
        for i in 0..needed.len() {
            out.write_all(&lat[i].to_le_bytes())?;
            out.write_all(&lon[i].to_le_bytes())?;
        }
        u32w(&mut out, draft.ways.len() as u32)?;
        for (class, name, kept, ids) in &draft.ways {
            out.write_all(&[*class, kept.len().min(255) as u8])?;
            u32w(&mut out, *name)?;
            for (k, v) in kept.iter().take(255) {
                u32w(&mut out, *k)?;
                u32w(&mut out, *v)?;
            }
            u32w(&mut out, ids.len() as u32)?;
            for id in ids {
                u32w(&mut out, needed.binary_search(id).map(|i| i as u32).unwrap_or(u32::MAX))?;
            }
        }
        u32w(&mut out, draft.places.len() as u32)?;
        for (name, kind, rank, y, x) in &draft.places {
            u32w(&mut out, *name)?;
            u32w(&mut out, *kind)?;
            out.write_all(&[*rank])?;
            out.write_all(&y.to_le_bytes())?;
            out.write_all(&x.to_le_bytes())?;
        }
        out.flush()?;
    }
    std::fs::rename(&temp, &target)?;
    let region = Region {
        id: id.clone(),
        name: if name.is_empty() { id.clone() } else { name },
        south: south as f64 / 1e7,
        west: west as f64 / 1e7,
        north: north as f64 / 1e7,
        east: east as f64 / 1e7,
        ways: draft.ways.len(),
        places: draft.places.len(),
        bytes: std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0),
        imported: chrono::Utc::now(),
    };
    crate::config::write_atomic(&dir.join(format!("{id}.json")), &serde_json::to_vec_pretty(&region)?)?;
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).clear();
    Ok(region)
}

struct Way {
    class: Class,
    /// The class's zoom, or the way's own `cascade:minzoom` tag (the world map's roads, rivers and lakes).
    min_zoom: u32,
    /// South, west, north, east in 1e-7 degrees, so wide views skip ways outside them without a grid walk.
    bounds: (i32, i32, i32, i32),
    tags: (u32, u16),
    refs: (u32, u32),
}

struct Place {
    name: u32,
    kind: u32,
    rank: u8,
    lat: i32,
    lon: i32,
}

struct Loaded {
    strings: Vec<String>,
    lat: Vec<i32>,
    lon: Vec<i32>,
    ways: Vec<Way>,
    tags: Vec<(u32, u32)>,
    refs: Vec<u32>,
    places: Vec<Place>,
    grid: HashMap<(i32, i32), Vec<u32>>,
}

static CACHE: Mutex<Vec<(String, Arc<Loaded>)>> = Mutex::new(Vec::new());

struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let end = self
            .at
            .checked_add(n)
            .filter(|e| *e <= self.data.len())
            .context("the local map file is damaged; import it again")?;
        let out = &self.data[self.at..end];
        self.at = end;
        Ok(out)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
}

fn load(path: &Path) -> Result<Loaded> {
    let data = std::fs::read(path)?;
    let mut c = Cursor { data: &data, at: 0 };
    ensure!(c.take(8)? == MAGIC, "the local map file is from another version; import it again");
    let count = c.u32()? as usize;
    let mut strings = Vec::with_capacity(count);
    for _ in 0..count {
        let len = u16::from_le_bytes(c.take(2)?.try_into()?) as usize;
        strings.push(String::from_utf8_lossy(c.take(len)?).into_owned());
    }
    let nodes = c.u32()? as usize;
    ensure!(nodes <= MAX_NODES, "the local map file is damaged");
    let (mut lat, mut lon) = (Vec::with_capacity(nodes), Vec::with_capacity(nodes));
    for _ in 0..nodes {
        lat.push(c.i32()?);
        lon.push(c.i32()?);
    }
    let count = c.u32()? as usize;
    let (mut ways, mut tags, mut refs) = (Vec::with_capacity(count), Vec::new(), Vec::new());
    let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for index in 0..count {
        let class = Class::from_u8(c.u8()?).context("the local map file is damaged")?;
        let kept = c.u8()? as usize;
        c.u32()?;
        let tag_start = tags.len() as u32;
        for _ in 0..kept {
            tags.push((c.u32()?, c.u32()?));
        }
        let n = c.u32()? as usize;
        let start = refs.len() as u32;
        let mut cells: Vec<(i32, i32)> = Vec::new();
        let mut bounds = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for _ in 0..n {
            let r = c.u32()?;
            if (r as usize) < nodes && lat[r as usize] != i32::MIN {
                refs.push(r);
                let (y, x) = (lat[r as usize], lon[r as usize]);
                bounds = (bounds.0.min(y), bounds.1.min(x), bounds.2.max(y), bounds.3.max(x));
                let cell = (
                    (lat[r as usize] as f64 / 1e7 * CELL).floor() as i32,
                    (lon[r as usize] as f64 / 1e7 * CELL).floor() as i32,
                );
                if cells.last() != Some(&cell) {
                    cells.push(cell);
                }
            }
        }
        cells.sort_unstable();
        cells.dedup();
        for cell in cells {
            grid.entry(cell).or_default().push(index as u32);
        }
        let own = tags[tag_start as usize..]
            .iter()
            .find(|(k, _)| strings.get(*k as usize).is_some_and(|k| k == "cascade:minzoom"))
            .and_then(|(_, v)| strings.get(*v as usize)?.parse().ok());
        ways.push(Way {
            class,
            min_zoom: own.unwrap_or_else(|| class.min_zoom()),
            bounds,
            tags: (tag_start, kept as u16),
            refs: (start, refs.len() as u32 - start),
        });
    }
    let count = c.u32()? as usize;
    let mut places = Vec::with_capacity(count);
    for _ in 0..count {
        places.push(Place { name: c.u32()?, kind: c.u32()?, rank: c.u8()?, lat: c.i32()?, lon: c.i32()? });
    }
    Ok(Loaded { strings, lat, lon, ways, tags, refs, places, grid })
}

fn loaded(workspace: &Path) -> Result<Vec<(Region, Arc<Loaded>)>> {
    let list = regions(workspace);
    let mut out = Vec::new();
    for region in list {
        let hit = CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|(id, _)| *id == region.id)
            .map(|(_, m)| m.clone());
        let map = match hit {
            Some(map) => map,
            None => {
                let map = Arc::new(load(&directory(workspace).join(format!("{}.cascademap", region.id)))?);
                CACHE.lock().unwrap_or_else(|e| e.into_inner()).push((region.id.clone(), map.clone()));
                map
            }
        };
        out.push((region, map));
    }
    Ok(out)
}

#[derive(Debug, Serialize)]
pub struct Feature {
    pub class: Class,
    pub area: bool,
    pub points: Vec<f32>,
}

#[derive(Debug, Serialize)]
pub struct Label {
    pub name: String,
    pub rank: u8,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Serialize, Default)]
pub struct View {
    pub features: Vec<Feature>,
    pub labels: Vec<Label>,
    pub truncated: bool,
}

pub fn view(workspace: &Path, south: f64, west: f64, north: f64, east: f64, zoom: u32) -> Result<View> {
    ensure!(
        south.is_finite()
            && west.is_finite()
            && north.is_finite()
            && east.is_finite()
            && south <= north
            && west <= east,
        "invalid map area"
    );
    let zoom = zoom.min(19);
    let mut out = View::default();
    let tolerance = 360.0 / (256.0 * f64::powi(2.0, zoom as i32)) * 1.2;
    let cells = ((north - south) * CELL).ceil() * ((east - west) * CELL).ceil();
    let mut budget = MAX_VIEW_POINTS;
    for (region, map) in loaded(workspace)? {
        if region.north < south || region.south > north || region.east < west || region.west > east {
            continue;
        }
        let mut seen: HashSet<u32> = HashSet::new();
        let (s, w, n, e) =
            (south.max(region.south), west.max(region.west), north.min(region.north), east.min(region.east));
        let mut candidates: Vec<u32> = Vec::new();
        if cells > 40_000.0 {
            let (bs, bw, bn, be) = ((s * 1e7) as i32, (w * 1e7) as i32, (n * 1e7) as i32, (e * 1e7) as i32);
            candidates.extend((0..map.ways.len() as u32).filter(|i| {
                let way = &map.ways[*i as usize];
                way.min_zoom <= zoom.min(9)
                    && way.bounds.0 <= bn
                    && way.bounds.2 >= bs
                    && way.bounds.1 <= be
                    && way.bounds.3 >= bw
            }));
        } else {
            for cy in (s * CELL).floor() as i32..=(n * CELL).floor() as i32 {
                for cx in (w * CELL).floor() as i32..=(e * CELL).floor() as i32 {
                    if let Some(list) = map.grid.get(&(cy, cx)) {
                        candidates.extend(list.iter().copied().filter(|i| seen.insert(*i)));
                    }
                }
            }
        }
        candidates.sort_by_key(|i| std::cmp::Reverse(map.ways[*i as usize].class as u8));
        for index in candidates {
            let way = &map.ways[index as usize];
            if way.min_zoom > zoom {
                continue;
            }
            let refs = &map.refs[way.refs.0 as usize..(way.refs.0 + way.refs.1) as usize];
            let mut points = Vec::with_capacity(refs.len() * 2);
            let (mut last_y, mut last_x) = (f64::NAN, f64::NAN);
            for (i, r) in refs.iter().enumerate() {
                let (y, x) = (map.lat[*r as usize] as f64 / 1e7, map.lon[*r as usize] as f64 / 1e7);
                if i + 1 != refs.len() && (y - last_y).abs() < tolerance && (x - last_x).abs() < tolerance {
                    continue;
                }
                points.push(y as f32);
                points.push(x as f32);
                last_y = y;
                last_x = x;
            }
            if points.len() < 4 || points.len() / 2 > budget {
                out.truncated |= points.len() / 2 > budget;
                continue;
            }
            budget -= points.len() / 2;
            let closed = refs.first() == refs.last();
            out.features.push(Feature { class: way.class, area: way.class.area() && closed, points });
        }
        // Rank 0 is a country name (the world map), the only labels when the whole world is in view.
        let max_rank = match zoom {
            0..=3 => 0,
            4..=7 => 1,
            8..=9 => 2,
            10..=11 => 3,
            12..=13 => 5,
            14..=15 => 6,
            _ => 7,
        };
        for place in map.places.iter().filter(|p| p.rank <= max_rank) {
            let (y, x) = (place.lat as f64 / 1e7, place.lon as f64 / 1e7);
            if y >= south && y <= north && x >= west && x <= east && out.labels.len() < 400 {
                out.labels.push(Label {
                    name: map.strings[place.name as usize].clone(),
                    rank: place.rank,
                    lat: y,
                    lon: x,
                });
            }
        }
        let _ = region;
    }
    out.labels.sort_by_key(|l| l.rank);
    Ok(out)
}

fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'ı' | 'î' | 'ï' | 'í' | 'ì' => 'i',
            'ş' => 's',
            'ğ' => 'g',
            'ç' => 'c',
            'ö' | 'ó' | 'ò' | 'ô' => 'o',
            'ü' | 'ú' | 'ù' | 'û' => 'u',
            'â' | 'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            other => other,
        })
        .collect()
}

pub fn places(workspace: &Path, query: &str) -> Result<Vec<Value>> {
    let needle = fold(query.trim());
    ensure!(needle.chars().count() >= 2, "type at least two letters");
    let words: Vec<&str> = needle.split_whitespace().collect();
    let mut hits: Vec<(u8, usize, Value)> = Vec::new();
    for (region, map) in loaded(workspace)? {
        for place in &map.places {
            let name = &map.strings[place.name as usize];
            let folded = fold(name);
            if !words.iter().all(|w| folded.contains(w)) {
                continue;
            }
            let exact = if folded == needle {
                0
            } else if folded.starts_with(&needle) {
                1
            } else {
                2
            };
            let (lat, lon) = (place.lat as f64 / 1e7, place.lon as f64 / 1e7);
            let kind = map.strings.get(place.kind as usize).cloned().unwrap_or_default();
            hits.push((place.rank, exact, json!({ "title": name, "url": "", "snippet": format!("{kind} \u{b7} {}", region.name), "engines": ["local"], "extra": { "lat": lat, "lon": lon } })));
            if hits.len() > 5000 {
                break;
            }
        }
    }
    hits.sort_by_key(|(rank, exact, _)| (*exact, *rank));
    let mut seen = HashSet::new();
    Ok(hits
        .into_iter()
        .map(|h| h.2)
        .filter(|v| {
            seen.insert(format!(
                "{}{:.3}{:.3}",
                v["title"],
                v["extra"]["lat"].as_f64().unwrap_or(0.0),
                v["extra"]["lon"].as_f64().unwrap_or(0.0)
            ))
        })
        .take(15)
        .collect())
}

pub fn route(workspace: &Path, waypoints: &[Point], profile: Profile) -> Result<Route> {
    ensure!(
        waypoints.len() >= 2 && waypoints.len() <= maps::MAX_WAYPOINTS,
        "a route needs 2 to {} points",
        maps::MAX_WAYPOINTS
    );
    let pad = 0.03;
    let south = waypoints.iter().map(|p| p.lat).fold(f64::INFINITY, f64::min) - pad;
    let north = waypoints.iter().map(|p| p.lat).fold(f64::NEG_INFINITY, f64::max) + pad;
    let west = waypoints.iter().map(|p| p.lon).fold(f64::INFINITY, f64::min) - pad;
    let east = waypoints.iter().map(|p| p.lon).fold(f64::NEG_INFINITY, f64::max) + pad;
    let mut index: HashMap<(usize, u32), u32> = HashMap::new();
    let mut nodes: Vec<Point> = Vec::new();
    let mut edges: Vec<Vec<maps::Edge>> = Vec::new();
    let mut names = maps::Names::default();
    let mut found = false;
    for (slot, (region, map)) in loaded(workspace)?.into_iter().enumerate() {
        if region.north < south || region.south > north || region.east < west || region.west > east {
            continue;
        }
        found = true;
        for way in map.ways.iter().filter(|w| w.class.road()) {
            let mut tags = Map::new();
            for (k, v) in &map.tags[way.tags.0 as usize..way.tags.0 as usize + way.tags.1 as usize] {
                tags.insert(map.strings[*k as usize].clone(), Value::String(map.strings[*v as usize].clone()));
            }
            let tags = Value::Object(tags);
            let Some(highway) = tags.get("highway").and_then(Value::as_str) else { continue };
            if !profile.allows(highway, &tags) {
                continue;
            }
            let refs = &map.refs[way.refs.0 as usize..(way.refs.0 + way.refs.1) as usize];
            let inside = refs.iter().any(|r| {
                let (y, x) = (map.lat[*r as usize] as f64 / 1e7, map.lon[*r as usize] as f64 / 1e7);
                y >= south && y <= north && x >= west && x <= east
            });
            if !inside {
                continue;
            }
            let (oneway, reverse) = profile.direction(highway, &tags);
            let speed = profile.speed(highway, &tags);
            let name = names.of(&tags);
            let ids: Vec<u32> = refs
                .iter()
                .map(|r| {
                    *index.entry((slot, *r)).or_insert_with(|| {
                        nodes.push(Point {
                            lat: map.lat[*r as usize] as f64 / 1e7,
                            lon: map.lon[*r as usize] as f64 / 1e7,
                        });
                        edges.push(Vec::new());
                        (nodes.len() - 1) as u32
                    })
                })
                .collect();
            ensure!(nodes.len() <= maps::MAX_GRAPH_NODES * 4, "the stops are too far apart to route on this computer");
            for pair in ids.windows(2) {
                let ends = if reverse { (pair[1], pair[0]) } else { (pair[0], pair[1]) };
                Graph::link(&mut edges, &nodes, ends, !oneway && !reverse, speed, name);
            }
        }
    }
    ensure!(found, "no imported map covers these stops; import the OpenStreetMap file for this region first");
    let graph = Graph::from_parts(nodes, edges, names);
    ensure!(!graph.is_empty(), "no roads were found around these stops");
    let mut route = graph.route(waypoints, profile)?;
    route.source = "Cascade on your local OpenStreetMap data".into();
    Ok(route)
}
