//! The Maps page: offline OpenStreetMap through `cascade_cli::osm`.
//!
//! A `.osm.pbf` file imported on the Code page can be added as a region. The area around the centre is drawn into a
//! pixel buffer with Nrl's canvas (one colour and width per road or water class, the route in blue). Buttons pan and
//! zoom. Find lists places, Show centres on one, and Route asks for a start and then a destination and draws the car
//! route with its length and time.

use super::*;
use cascade_cli::osm::{self, Class};
use cascade_cli::se::maps::{Point, Profile};
use nrl::canvas::{Canvas, Paint};
use nrl::pixmap::Pixmap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Mutex;

const WIDTH: f32 = 340.0;
const HEIGHT: f32 = 340.0;

static DONE: Mutex<Option<String>> = Mutex::new(None);

#[derive(Default)]
pub struct Panel {
    regions: Vec<osm::Region>,
    files: Vec<std::path::PathBuf>,
    center: (f64, f64),
    zoom: u32,
    picture: Option<Rc<Pixmap>>,
    query: String,
    places: Vec<(String, f64, f64)>,
    start: Option<(f64, f64)>,
    route: Vec<Point>,
    working: bool,
    note: String,
}

pub fn poll(s: &mut State) -> bool {
    let Some(note) = DONE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return false };
    s.maps.working = false;
    s.maps.note = note;
    s.maps.refresh(&s.workspace);
    true
}

fn colour(class: Class) -> (u32, f32) {
    match class {
        Class::Motorway | Class::Trunk => (0xe8a54b, 3.0),
        Class::Primary | Class::Secondary => (0xd9d9d9, 2.2),
        Class::Tertiary | Class::Minor => (0x9a9a9a, 1.5),
        Class::Service | Class::Path => (0x6a6a6a, 1.0),
        Class::Rail => (0x8a6fb0, 1.0),
        Class::River | Class::Water | Class::Coast => (0x4a7fb5, 1.6),
        Class::Green => (0x4f8a55, 1.2),
        Class::Border => (0x8a8a8a, 0.8),
    }
}

impl Panel {
    pub fn refresh(&mut self, workspace: &Path) {
        self.regions = osm::regions(workspace);
        self.files = std::fs::read_dir(super::code::imports(workspace))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pbf")))
            .collect();
        if self.picture.is_none()
            && let Some(r) = self.regions.first()
        {
            self.center = ((r.south + r.north) / 2.0, (r.west + r.east) / 2.0);
            self.zoom = 14;
            self.draw(workspace);
        }
    }

    fn span(&self) -> (f64, f64) {
        let lon = 360.0 * f64::from(WIDTH) / (256.0 * f64::powi(2.0, self.zoom as i32));
        (lon * self.center.0.to_radians().cos() * f64::from(HEIGHT / WIDTH), lon)
    }

    fn draw(&mut self, workspace: &Path) {
        let (lat, lon) = self.span();
        let (north, west) = (self.center.0 + lat / 2.0, self.center.1 - lon / 2.0);
        let view = match osm::view(workspace, north - lat, west, north, west + lon, self.zoom) {
            Ok(view) => view,
            Err(e) => {
                self.note = format!("{e:#}");
                return;
            }
        };
        let scale = 2.0;
        let place = |la: f64, lo: f64| {
            (((lo - west) / lon) as f32 * WIDTH * scale, ((north - la) / lat) as f32 * HEIGHT * scale)
        };
        let mut pixmap = Pixmap::new((WIDTH * scale) as u32, (HEIGHT * scale) as u32);
        pixmap.fill(Color::hex(0x202020));
        let mut canvas = Canvas::new(&mut pixmap);
        for feature in &view.features {
            let mut path = nrl::path::Path::new();
            for (i, pair) in feature.points.as_chunks::<2>().0.iter().enumerate() {
                let (x, y) = place(f64::from(pair[0]), f64::from(pair[1]));
                if i == 0 {
                    path.move_to(x, y);
                } else {
                    path.line_to(x, y);
                }
            }
            let (rgb, width) = colour(feature.class);
            canvas.stroke_path(&path, width * scale, &Paint::Solid(Color::hex(rgb)));
        }
        let mut path = nrl::path::Path::new();
        for (i, p) in self.route.iter().enumerate() {
            let (x, y) = place(p.lat, p.lon);
            if i == 0 {
                path.move_to(x, y);
            } else {
                path.line_to(x, y);
            }
        }
        canvas.stroke_path(&path, 4.0 * scale, &Paint::Solid(Color::hex(0x3ea6ff)));
        self.picture = Some(Rc::new(pixmap));
    }

    fn step(&mut self, workspace: &Path, dy: f64, dx: f64, dz: i32) {
        let (lat, lon) = self.span();
        self.center = ((self.center.0 + lat * dy).clamp(-85.0, 85.0), (self.center.1 + lon * dx).clamp(-180.0, 180.0));
        self.zoom = self.zoom.saturating_add_signed(dz).clamp(4, 18);
        self.draw(workspace);
    }

    fn import(&mut self, workspace: &Path, file: std::path::PathBuf) {
        if self.working {
            return;
        }
        self.working = true;
        self.picture = None;
        self.note = "Reading the map file…".into();
        let workspace = workspace.to_path_buf();
        std::thread::spawn(move || {
            let note =
                osm::import(&workspace, &file).map_or_else(|e| format!("{e:#}"), |r| format!("{} added", r.name));
            *DONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(note);
        });
    }

    fn search(&mut self, workspace: &Path) {
        match osm::places(workspace, self.query.trim()) {
            Ok(found) => {
                self.places = found
                    .iter()
                    .filter_map(|v| {
                        Some((
                            v["title"].as_str()?.to_string(),
                            v["extra"]["lat"].as_f64()?,
                            v["extra"]["lon"].as_f64()?,
                        ))
                    })
                    .take(20)
                    .collect();
                self.note = if self.places.is_empty() { "No place found".into() } else { String::new() };
            }
            Err(e) => self.note = format!("{e:#}"),
        }
    }

    fn go(&mut self, workspace: &Path, lat: f64, lon: f64) {
        self.center = (lat, lon);
        self.zoom = 15;
        self.draw(workspace);
    }

    fn navigate(&mut self, workspace: &Path, lat: f64, lon: f64) {
        let Some(start) = self.start else {
            self.start = Some((lat, lon));
            self.note = "Start set. Tap Route on the destination.".into();
            return;
        };
        let route = Point::new(start.0, start.1)
            .and_then(|a| Point::new(lat, lon).and_then(|b| osm::route(workspace, &[a, b], Profile::Car)));
        match route {
            Ok(route) => {
                self.note = format!("{:.1} km · {:.0} min by car", route.meters / 1000.0, route.seconds / 60.0);
                self.route = route.points;
                self.start = None;
                self.draw(workspace);
            }
            Err(e) => self.note = format!("{e:#}"),
        }
    }
}

pub fn view(s: &State) -> Div<State> {
    let p = &s.maps;
    let mut body = div().column().gap(8.0).width(Length::Fraction(1.0)).max_width(760.0).child(page_head(
        "Maps",
        "Offline OpenStreetMap. Import a .osm.pbf extract, then everything stays on this device.",
    ));
    if !p.note.is_empty() {
        body = body.child(t(p.note.clone(), 13.0, TEXT2, W::Regular));
    }
    if let Some(picture) = &p.picture {
        let pan = |key: &str, label: &str, dy: f64, dx: f64, dz: i32| {
            button(key, label, false).on_click(move |s: &mut State| s.maps.step(&s.workspace, dy, dx, dz))
        };
        body = body
            .child(div().row().child(nrl::ui::image(picture.clone(), WIDTH, HEIGHT)))
            .child(
                div()
                    .row()
                    .gap(6.0)
                    .child(pan("map:w", "West", 0.0, -0.4, 0))
                    .child(pan("map:n", "North", 0.4, 0.0, 0))
                    .child(pan("map:s", "South", -0.4, 0.0, 0))
                    .child(pan("map:e", "East", 0.0, 0.4, 0))
                    .child(pan("map:in", "+", 0.0, 0.0, 1))
                    .child(pan("map:out", "−", 0.0, 0.0, -1)),
            )
            .child(
                div()
                    .row()
                    .gap(8.0)
                    .child(
                        input("map:query", &p.query, |s: &mut State, v| s.maps.query = v)
                            .placeholder("Find a place")
                            .look(InputLook {
                                background: Some(Color::hex(COMPOSER)),
                                text: Color::hex(TEXT),
                                placeholder: Color::hex(TEXT3),
                                border: Some(Color::hex(LINE)),
                                focus: None,
                                radius: 10.0,
                            })
                            .text_size(14.0)
                            .grow()
                            .height(Length::Px(40.0)),
                    )
                    .child(button("map:find", "Find", true).on_click(|s: &mut State| s.maps.search(&s.workspace))),
            );
        for (i, (name, lat, lon)) in p.places.iter().enumerate() {
            let (lat, lon) = (*lat, *lon);
            body = body.child(
                div()
                    .key(&format!("map:place:{i}"))
                    .row()
                    .gap(8.0)
                    .align_items(Align::Center)
                    .child(div().column().grow().child(t(name.clone(), 14.0, TEXT, W::Book)))
                    .child(
                        button(&format!("map:show:{i}"), "Show", false)
                            .on_click(move |s: &mut State| s.maps.go(&s.workspace, lat, lon)),
                    )
                    .child(
                        button(&format!("map:route:{i}"), "Route", false)
                            .on_click(move |s: &mut State| s.maps.navigate(&s.workspace, lat, lon)),
                    ),
            );
        }
    }
    for region in &p.regions {
        body = body.child(t(format!("{} · {} places", region.name, region.places), 12.0, TEXT3, W::Regular));
    }
    for (i, file) in p.files.iter().enumerate() {
        let name = file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let file = file.clone();
        body = body.child(
            div().row().child(
                button(&format!("map:add:{i}"), &format!("Add {name}"), false)
                    .on_click(move |s: &mut State| s.maps.import(&s.workspace, file.clone())),
            ),
        );
    }
    if p.regions.is_empty() && p.files.is_empty() {
        body = body.child(t("No map yet. Import a .osm.pbf file on the Code page.", 13.0, TEXT3, W::Regular));
    }
    div()
        .column()
        .align_items(Align::Center)
        .grow()
        .padding(edges(20.0, 16.0, 40.0, 16.0))
        .key("map:page")
        .scroll()
        .child(body.no_shrink())
}
