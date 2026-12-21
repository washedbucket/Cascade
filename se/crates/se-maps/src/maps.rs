//! Maps: points and distances, routing profiles, and offline shortest paths.

use anyhow::{Context, Result, bail, ensure};
use netwrd::{Destination, Policy, check_url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

pub const MAX_WAYPOINTS: usize = 50;
pub const MAX_BOX_DEGREES: f64 = 0.25;
pub const MAX_GRAPH_NODES: usize = 600_000;
const EARTH_METERS: f64 = 6_371_008.8;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub lat: f64,
    pub lon: f64,
}

impl Point {
    pub fn new(lat: f64, lon: f64) -> Result<Self> {
        ensure!(
            lat.is_finite() && lon.is_finite() && (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon),
            "{lat},{lon} is not a coordinate"
        );
        Ok(Self { lat, lon })
    }
}

pub fn distance(a: Point, b: Point) -> f64 {
    let (p1, p2) = (a.lat.to_radians(), b.lat.to_radians());
    let dp = (b.lat - a.lat).to_radians();
    let dl = (b.lon - a.lon).to_radians();
    let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_METERS * h.sqrt().min(1.0).asin()
}

pub fn length(points: &[Point]) -> f64 {
    points.windows(2).map(|w| distance(w[0], w[1])).sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    #[default]
    Car,
    Bike,
    Foot,
}

impl Profile {
    fn speed_mps(self) -> f64 {
        match self {
            Self::Car => 13.9,
            Self::Bike => 4.5,
            Self::Foot => 1.35,
        }
    }

    fn top_speed(self) -> f64 {
        match self {
            Self::Car => 36.0,
            other => other.speed_mps(),
        }
    }

    pub fn speed(self, highway: &str, tags: &Value) -> f64 {
        if self != Self::Car {
            return if highway == "steps" { self.speed_mps() * 0.5 } else { self.speed_mps() };
        }
        let posted = tags.get("maxspeed").and_then(Value::as_str).and_then(|s| {
            let number: f64 = s.split(|c: char| !c.is_ascii_digit() && c != '.').next()?.parse().ok()?;
            Some(if s.contains("mph") { number * 0.447 } else { number / 3.6 })
        });
        let typical = match highway {
            "motorway" => 30.5,
            "trunk" => 24.0,
            "motorway_link" | "trunk_link" => 16.7,
            "primary" => 18.0,
            "secondary" | "primary_link" => 15.3,
            "tertiary" | "secondary_link" | "tertiary_link" => 12.5,
            "unclassified" | "road" => 10.0,
            "residential" => 8.3,
            "service" => 4.2,
            "living_street" => 2.8,
            _ => 8.3,
        };
        posted.filter(|v| *v > 1.0 && *v < 40.0).map_or(typical, |v| v * 0.85).min(self.top_speed())
    }

    pub fn direction(self, highway: &str, tags: &Value) -> (bool, bool) {
        let oneway = matches!(tags.get("oneway").and_then(Value::as_str), Some("yes" | "1" | "true"));
        let roundabout = tags.get("junction").and_then(Value::as_str) == Some("roundabout");
        let reverse = tags.get("oneway").and_then(Value::as_str) == Some("-1");
        match self {
            Self::Car => (oneway || highway.starts_with("motorway") || roundabout, reverse),
            Self::Bike => {
                ((oneway && tags.get("oneway:bicycle").and_then(Value::as_str) != Some("no")) || roundabout, reverse)
            }
            Self::Foot => (false, false),
        }
    }

    pub fn allows(self, highway: &str, tags: &Value) -> bool {
        let access = |key: &str| tags.get(key).and_then(Value::as_str);
        if matches!(access("access"), Some("no" | "private")) {
            return false;
        }
        match self {
            Self::Car => {
                matches!(
                    highway,
                    "motorway"
                        | "motorway_link"
                        | "trunk"
                        | "trunk_link"
                        | "primary"
                        | "primary_link"
                        | "secondary"
                        | "secondary_link"
                        | "tertiary"
                        | "tertiary_link"
                        | "unclassified"
                        | "residential"
                        | "living_street"
                        | "service"
                        | "road"
                ) && access("motor_vehicle") != Some("no")
            }
            Self::Bike => {
                !matches!(highway, "motorway" | "motorway_link" | "trunk" | "trunk_link" | "steps")
                    && access("bicycle") != Some("no")
            }
            Self::Foot => {
                !matches!(highway, "motorway" | "motorway_link" | "trunk" | "trunk_link")
                    && access("foot") != Some("no")
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub text: String,
    pub turn: String,
    pub meters: f64,
    pub seconds: f64,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Route {
    pub points: Vec<Point>,
    pub meters: f64,
    pub seconds: f64,
    pub source: String,
    #[serde(default)]
    pub steps: Vec<Step>,
}

fn bearing(a: Point, b: Point) -> f64 {
    let (p1, p2) = (a.lat.to_radians(), b.lat.to_radians());
    let dl = (b.lon - a.lon).to_radians();
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

fn compass(degrees: f64) -> &'static str {
    ["north", "northeast", "east", "southeast", "south", "southwest", "west", "northwest"]
        [((degrees + 22.5) / 45.0) as usize % 8]
}

fn turn_of(change: f64) -> (&'static str, &'static str) {
    let d = ((change + 540.0) % 360.0) - 180.0;
    match d.abs() {
        a if a < 25.0 => ("straight", "Continue"),
        a if a < 60.0 => {
            if d > 0.0 {
                ("slight_right", "Keep right")
            } else {
                ("slight_left", "Keep left")
            }
        }
        a if a < 135.0 => {
            if d > 0.0 {
                ("right", "Turn right")
            } else {
                ("left", "Turn left")
            }
        }
        a if a < 165.0 => {
            if d > 0.0 {
                ("sharp_right", "Turn sharp right")
            } else {
                ("sharp_left", "Turn sharp left")
            }
        }
        _ => ("uturn", "Make a U-turn"),
    }
}

fn onto(name: &str) -> String {
    if name.is_empty() { String::new() } else { format!(" onto {name}") }
}

pub async fn route_online(policy: &Policy, waypoints: &[Point], profile: Profile) -> Result<Route> {
    ensure!(waypoints.len() >= 2 && waypoints.len() <= MAX_WAYPOINTS, "a route needs 2 to {MAX_WAYPOINTS} points");
    let service = match profile {
        Profile::Car => "routed-car",
        Profile::Bike => "routed-bike",
        Profile::Foot => "routed-foot",
    };
    let coordinates = waypoints.iter().map(|p| format!("{:.6},{:.6}", p.lon, p.lat)).collect::<Vec<_>>().join(";");
    let mut url = netwrd::compat::Url::parse(&format!(
        "https://routing.openstreetmap.de/{service}/route/v1/driving/{coordinates}"
    ))?;
    url.query_pairs_mut()
        .append_pair("overview", "full")
        .append_pair("geometries", "geojson")
        .append_pair("steps", "true");
    check_url(policy, &url, Destination::Public)?;
    let data: Value =
        netwrd::request_json(policy, Destination::Public, netwrd::compat::Method::GET, url.as_str(), None, None)
            .await?;
    ensure!(data.get("code").and_then(Value::as_str) == Some("Ok"), "the routing service found no route");
    let route = data.pointer("/routes/0").context("the routing service found no route")?;
    let points = route
        .pointer("/geometry/coordinates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| Some(Point { lon: c.get(0)?.as_f64()?, lat: c.get(1)?.as_f64()? }))
        .collect();
    let steps = route
        .get("legs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|leg| leg.get("steps").and_then(Value::as_array).cloned().unwrap_or_default())
        .filter_map(|step| {
            let kind = step.pointer("/maneuver/type")?.as_str()?.to_string();
            let modifier = step.pointer("/maneuver/modifier").and_then(Value::as_str).unwrap_or("");
            let name = step.get("name").and_then(Value::as_str).unwrap_or("");
            let location = step.pointer("/maneuver/location").and_then(Value::as_array)?;
            let (lon, lat) = (location.first()?.as_f64()?, location.get(1)?.as_f64()?);
            let turn = match (kind.as_str(), modifier) {
                ("depart", _) => "depart".to_string(),
                ("arrive", _) => "arrive".to_string(),
                (_, "") => "straight".to_string(),
                (_, m) => m.replace(' ', "_"),
            };
            let text = match turn.as_str() {
                "depart" => format!("Head out{}", if name.is_empty() { String::new() } else { format!(" on {name}") }),
                "arrive" => "Arrive at your destination".to_string(),
                "uturn" => format!("Make a U-turn{}", onto(name)),
                "straight" => format!("Continue{}", onto(name)),
                t => format!(
                    "{} {}{}",
                    if kind == "turn" || kind == "end of road" { "Turn" } else { "Keep" },
                    t.replace('_', " "),
                    onto(name)
                ),
            };
            Some(Step {
                text,
                turn,
                meters: step.get("distance").and_then(Value::as_f64).unwrap_or(0.0),
                seconds: step.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
                lat,
                lon,
            })
        })
        .take(500)
        .collect();
    Ok(Route {
        points,
        meters: route.get("distance").and_then(Value::as_f64).unwrap_or(0.0),
        seconds: route.get("duration").and_then(Value::as_f64).unwrap_or(0.0),
        source: "routing.openstreetmap.de".into(),
        steps,
    })
}

#[derive(Debug, Clone, Copy)]
pub struct Edge {
    pub to: u32,
    pub meters: f32,
    pub seconds: f32,
    pub name: u32,
}

#[derive(Default)]
pub struct Graph {
    nodes: Vec<Point>,
    edges: Vec<Vec<Edge>>,
    names: Vec<String>,
}

pub struct Names(HashMap<String, u32>, Vec<String>);

impl Default for Names {
    fn default() -> Self {
        Self(HashMap::from([(String::new(), 0)]), vec![String::new()])
    }
}

impl Names {
    pub fn of(&mut self, tags: &Value) -> u32 {
        let name =
            tags.get("name").or_else(|| tags.get("ref")).and_then(Value::as_str).unwrap_or("").trim().to_string();
        if let Some(id) = self.0.get(&name) {
            return *id;
        }
        let id = self.1.len() as u32;
        self.0.insert(name.clone(), id);
        self.1.push(name);
        id
    }
}

type Leg = (u32, usize, usize, f64, f64);

impl Graph {
    pub fn from_parts(nodes: Vec<Point>, edges: Vec<Vec<Edge>>, names: Names) -> Self {
        Self { nodes, edges, names: names.1 }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn link(edges: &mut [Vec<Edge>], nodes: &[Point], ends: (u32, u32), both: bool, speed: f64, name: u32) {
        let meters = distance(nodes[ends.0 as usize], nodes[ends.1 as usize]);
        let seconds = (meters / speed) as f32;
        edges[ends.0 as usize].push(Edge { to: ends.1, meters: meters as f32, seconds, name });
        if both {
            edges[ends.1 as usize].push(Edge { to: ends.0, meters: meters as f32, seconds, name });
        }
    }

    pub fn from_overpass(data: &Value, profile: Profile) -> Result<Self> {
        let elements = data.get("elements").and_then(Value::as_array).context("the map data has no elements")?;
        let mut ids: HashMap<i64, u32> = HashMap::new();
        let mut graph = Graph::default();
        let mut names = Names::default();
        for element in elements.iter().filter(|e| e.get("type").and_then(Value::as_str) == Some("node")) {
            let (Some(id), Some(lat), Some(lon)) = (
                element.get("id").and_then(Value::as_i64),
                element.get("lat").and_then(Value::as_f64),
                element.get("lon").and_then(Value::as_f64),
            ) else {
                continue;
            };
            ensure!(graph.nodes.len() < MAX_GRAPH_NODES, "the map area is too large to route in");
            ids.insert(id, graph.nodes.len() as u32);
            graph.nodes.push(Point { lat, lon });
            graph.edges.push(Vec::new());
        }
        for way in elements.iter().filter(|e| e.get("type").and_then(Value::as_str) == Some("way")) {
            let tags = way.get("tags").cloned().unwrap_or(Value::Null);
            let Some(highway) = tags.get("highway").and_then(Value::as_str) else { continue };
            if !profile.allows(highway, &tags) {
                continue;
            }
            let (oneway, reverse) = profile.direction(highway, &tags);
            let speed = profile.speed(highway, &tags);
            let name = names.of(&tags);
            let refs: Vec<u32> = way
                .get("nodes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|n| ids.get(&n.as_i64()?).copied())
                .collect();
            for pair in refs.windows(2) {
                let ends = if reverse { (pair[1], pair[0]) } else { (pair[0], pair[1]) };
                Self::link(&mut graph.edges, &graph.nodes, ends, !oneway && !reverse, speed, name);
            }
        }
        graph.names = names.1;
        Ok(graph)
    }

    pub fn nearest(&self, point: Point) -> Option<u32> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.edges[*i].is_empty())
            .min_by(|a, b| distance(*a.1, point).total_cmp(&distance(*b.1, point)))
            .map(|(i, _)| i as u32)
    }

    pub fn shortest(&self, from: u32, to: u32, profile: Profile) -> Option<Vec<(u32, Edge)>> {
        #[derive(PartialEq)]
        struct State(f64, u32);
        impl Eq for State {}
        impl Ord for State {
            fn cmp(&self, other: &Self) -> Ordering {
                other.0.total_cmp(&self.0)
            }
        }
        impl PartialOrd for State {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }
        let target = *self.nodes.get(to as usize)?;
        let top = profile.top_speed();
        let mut best = vec![f64::INFINITY; self.nodes.len()];
        let mut previous: Vec<Option<(u32, Edge)>> = vec![None; self.nodes.len()];
        let mut open = BinaryHeap::new();
        best[from as usize] = 0.0;
        open.push(State(distance(self.nodes[from as usize], target) / top, from));
        while let Some(State(_, node)) = open.pop() {
            if node == to {
                let mut path = Vec::new();
                let mut cursor = to;
                while let Some((before, edge)) = previous[cursor as usize] {
                    path.push((before, edge));
                    cursor = before;
                }
                path.reverse();
                return Some(path);
            }
            for edge in &self.edges[node as usize] {
                let candidate = best[node as usize] + edge.seconds as f64;
                if candidate < best[edge.to as usize] {
                    best[edge.to as usize] = candidate;
                    previous[edge.to as usize] = Some((node, *edge));
                    open.push(State(candidate + distance(self.nodes[edge.to as usize], target) / top, edge.to));
                }
            }
        }
        None
    }

    fn directions(&self, path: &[(u32, Edge)], last_leg: bool, stop: usize, steps: &mut Vec<Step>) {
        let mut legs: Vec<Leg> = Vec::new();
        for (i, (_, edge)) in path.iter().enumerate() {
            match legs.last_mut() {
                Some(leg) if leg.0 == edge.name => {
                    leg.2 = i;
                    leg.3 += edge.meters as f64;
                    leg.4 += edge.seconds as f64;
                }
                _ => legs.push((edge.name, i, i, edge.meters as f64, edge.seconds as f64)),
            }
        }
        let mut merged: Vec<Leg> = Vec::new();
        for leg in legs {
            match merged.last_mut() {
                Some(prev) if leg.3 < 25.0 || (leg.0 == 0 && leg.3 < 60.0) => {
                    prev.2 = leg.2;
                    prev.3 += leg.3;
                    prev.4 += leg.4;
                }
                _ => merged.push(leg),
            }
        }
        let point = |i: u32| self.nodes[i as usize];
        for (k, leg) in merged.iter().enumerate() {
            let (from, first) = path[leg.1];
            let start = point(from);
            let name = self.names.get(leg.0 as usize).map(String::as_str).unwrap_or("");
            let heading = bearing(start, point(first.to));
            let on = if name.is_empty() { String::new() } else { format!(" on {name}") };
            let (turn, text) = if k == 0 && stop == 0 {
                ("depart", format!("Head {}{on}", compass(heading)))
            } else if k == 0 {
                ("depart", format!("Leave stop {}{on}", stop + 1))
            } else {
                let (before, edge) = path[merged[k - 1].2];
                let incoming = bearing(point(before), point(edge.to));
                let (turn, verb) = turn_of(heading - incoming);
                (turn, format!("{verb}{}", onto(name)))
            };
            steps.push(Step { text, turn: turn.into(), meters: leg.3, seconds: leg.4, lat: start.lat, lon: start.lon });
        }
        if let Some((_, edge)) = path.last() {
            let end = point(edge.to);
            let text = if last_leg {
                "Arrive at your destination".to_string()
            } else {
                format!("Arrive at stop {}", stop + 2)
            };
            steps.push(Step { text, turn: "arrive".into(), meters: 0.0, seconds: 0.0, lat: end.lat, lon: end.lon });
        }
    }

    pub fn route(&self, waypoints: &[Point], profile: Profile) -> Result<Route> {
        ensure!(waypoints.len() >= 2 && waypoints.len() <= MAX_WAYPOINTS, "a route needs 2 to {MAX_WAYPOINTS} points");
        let mut points: Vec<Point> = Vec::new();
        let (mut meters, mut seconds) = (0.0, 0.0);
        let mut steps = Vec::new();
        let legs = waypoints.len() - 1;
        for (stop, pair) in waypoints.windows(2).enumerate() {
            let from = self.nearest(pair[0]).context("no road near the start point")?;
            let to = self.nearest(pair[1]).context("no road near the end point")?;
            let path =
                self.shortest(from, to, profile).context("the points are not connected by roads in this area")?;
            if points.is_empty() {
                points.push(self.nodes[from as usize]);
            }
            for (_, edge) in &path {
                points.push(self.nodes[edge.to as usize]);
                meters += edge.meters as f64;
                seconds += edge.seconds as f64;
            }
            self.directions(&path, stop + 1 == legs, stop, &mut steps);
        }
        Ok(Route { seconds, points, meters, source: "Cascade on OpenStreetMap data".into(), steps })
    }
}

pub fn bounding_box(points: &[Point], margin: f64) -> Result<(f64, f64, f64, f64)> {
    ensure!(!points.is_empty(), "no points");
    let south = points.iter().map(|p| p.lat).fold(f64::INFINITY, f64::min) - margin;
    let north = points.iter().map(|p| p.lat).fold(f64::NEG_INFINITY, f64::max) + margin;
    let west = points.iter().map(|p| p.lon).fold(f64::INFINITY, f64::min) - margin;
    let east = points.iter().map(|p| p.lon).fold(f64::NEG_INFINITY, f64::max) + margin;
    ensure!(
        north - south <= MAX_BOX_DEGREES && east - west <= MAX_BOX_DEGREES,
        "the area is too large for offline routing; use online routing for long trips"
    );
    Ok((south, west, north, east))
}

pub async fn road_graph(policy: &Policy, waypoints: &[Point], profile: Profile) -> Result<Graph> {
    let (south, west, north, east) = bounding_box(waypoints, 0.01)?;
    let query =
        format!("[out:json][timeout:25];way[\"highway\"]({south:.5},{west:.5},{north:.5},{east:.5});(._;>;);out body;");
    let url = netwrd::compat::Url::parse("https://overpass-api.de/api/interpreter")?;
    check_url(policy, &url, Destination::Public)?;
    let response = netwrd::client(Destination::Public)
        .post(url)
        .timeout(std::time::Duration::from_secs(40))
        .form(&[("data", query)])
        .send()
        .await?;
    let body = netwrd::read_limited(netwrd::ensure_success(response).await?, 96 * 1024 * 1024).await?;
    let data: Value = serde_json::from_slice(&body).context("the map service sent invalid data")?;
    Graph::from_overpass(&data, profile)
}

pub async fn route_offline(policy: &Policy, waypoints: &[Point], profile: Profile) -> Result<Route> {
    let graph = road_graph(policy, waypoints, profile).await?;
    if graph.is_empty() {
        bail!("no roads were found in this area");
    }
    graph.route(waypoints, profile)
}

pub fn drawn(points: &[Point], profile: Profile) -> Result<Route> {
    ensure!(points.len() >= 2 && points.len() <= 5000, "draw 2 to 5000 points");
    let meters = length(points);
    Ok(Route {
        points: points.to_vec(),
        meters,
        seconds: meters / profile.speed_mps(),
        source: "drawn by you".into(),
        steps: Vec::new(),
    })
}

pub fn gpx(route: &Route, name: &str) -> String {
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"Cascade\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n<trk><name>{}</name><trkseg>\n",
        escape(name)
    );
    for p in &route.points {
        out.push_str(&format!("<trkpt lat=\"{:.7}\" lon=\"{:.7}\"/>\n", p.lat, p.lon));
    }
    out.push_str("</trkseg></trk>\n</gpx>\n");
    out
}
