//! The user's own health data, imported from phone health apps and kept encrypted on this computer:
//! Apple Health (the export.zip or export.xml from Health > profile > Export All Health Data) and
//! Samsung Health (the folder or zip from Settings > Download personal data). Neither app offers a
//! cloud API, so the export is the connection; importing again adds the new days.
//!
//! Records become one row per day: steps, active energy, walking distance, resting and average heart
//! rate, heart rate variability, sleep, weight and workouts. Phones and watches both count steps, so
//! per day the larger source wins instead of adding them twice. The assistant reads summaries
//! through the health connector, only when the user allows it.

use anyhow::{Context, Result, bail, ensure};
use chrono::{DateTime, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const PURPOSE: &str = "wellness";
const MAX_DAYS: usize = 20 * 366;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Day {
    pub steps: Option<f64>,
    pub active_kcal: Option<f64>,
    pub distance_km: Option<f64>,
    pub resting_hr: Option<f64>,
    pub avg_hr: Option<f64>,
    pub hrv_ms: Option<f64>,
    pub sleep_hours: Option<f64>,
    pub weight_kg: Option<f64>,
    pub workouts: Option<f64>,
    pub workout_minutes: Option<f64>,
}

pub const METRICS: [(&str, &str, &str); 10] = [
    ("steps", "Steps", ""),
    ("active_kcal", "Active energy", "kcal"),
    ("distance_km", "Walking distance", "km"),
    ("resting_hr", "Resting heart rate", "bpm"),
    ("avg_hr", "Average heart rate", "bpm"),
    ("hrv_ms", "Heart rate variability", "ms"),
    ("sleep_hours", "Sleep", "h"),
    ("weight_kg", "Weight", "kg"),
    ("workouts", "Workouts", ""),
    ("workout_minutes", "Workout time", "min"),
];

impl Day {
    pub fn get(&self, metric: &str) -> Option<f64> {
        match metric {
            "steps" => self.steps,
            "active_kcal" => self.active_kcal,
            "distance_km" => self.distance_km,
            "resting_hr" => self.resting_hr,
            "avg_hr" => self.avg_hr,
            "hrv_ms" => self.hrv_ms,
            "sleep_hours" => self.sleep_hours,
            "weight_kg" => self.weight_kg,
            "workouts" => self.workouts,
            "workout_minutes" => self.workout_minutes,
            _ => None,
        }
    }

    fn slot(&mut self, metric: &str) -> &mut Option<f64> {
        match metric {
            "steps" => &mut self.steps,
            "active_kcal" => &mut self.active_kcal,
            "distance_km" => &mut self.distance_km,
            "resting_hr" => &mut self.resting_hr,
            "avg_hr" => &mut self.avg_hr,
            "hrv_ms" => &mut self.hrv_ms,
            "sleep_hours" => &mut self.sleep_hours,
            "weight_kg" => &mut self.weight_kg,
            "workouts" => &mut self.workouts,
            _ => &mut self.workout_minutes,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Store {
    pub days: BTreeMap<String, Day>,
    pub sources: Vec<String>,
}

static LOCK: Mutex<()> = Mutex::new(());

fn path(workspace: &Path) -> PathBuf {
    workspace.join(".cascade").join("wellness.vault")
}

pub fn load(workspace: &Path) -> Result<Store> {
    let file = path(workspace);
    if !file.exists() {
        return Ok(Store::default());
    }
    let key = crate::vault::master_key(workspace)?;
    Ok(serde_json::from_slice(&crate::vault::open(
        &key,
        PURPOSE,
        "days",
        &crate::vault::read_bounded(&file, 64 << 20)?,
    )?)?)
}

fn save(workspace: &Path, store: &Store) -> Result<()> {
    std::fs::create_dir_all(workspace.join(".cascade"))?;
    let key = crate::vault::master_key(workspace)?;
    crate::config::write_atomic(
        &path(workspace),
        &crate::vault::seal(&key, PURPOSE, "days", &serde_json::to_vec(store)?)?,
    )
}

pub fn forget(workspace: &Path) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::fs::remove_file(path(workspace));
    Ok(())
}

/// Collects records per day before they are merged into the store.
#[derive(Default)]
pub struct Collector {
    /// (day, metric, source) -> sum, for metrics that add up over a day.
    sums: HashMap<(String, &'static str, String), f64>,
    /// (day, metric) -> (sum, count), for averages.
    means: HashMap<(String, &'static str), (f64, f64)>,
    /// (day, metric) -> (time, value), latest wins.
    latest: HashMap<(String, &'static str), (String, f64)>,
    pub records: usize,
}

impl Collector {
    fn add_sum(&mut self, day: &str, metric: &'static str, source: &str, value: f64) {
        *self.sums.entry((day.to_string(), metric, source.to_string())).or_default() += value;
        self.records += 1;
    }

    fn add_mean(&mut self, day: &str, metric: &'static str, value: f64) {
        let entry = self.means.entry((day.to_string(), metric)).or_default();
        entry.0 += value;
        entry.1 += 1.0;
        self.records += 1;
    }

    fn add_latest(&mut self, day: &str, at: &str, metric: &'static str, value: f64) {
        let entry = self.latest.entry((day.to_string(), metric)).or_insert((String::new(), value));
        if at >= entry.0.as_str() {
            *entry = (at.to_string(), value);
        }
        self.records += 1;
    }

    /// One row per day; summed metrics take the source with the largest total that day.
    pub fn days(self) -> BTreeMap<String, Day> {
        let mut out: BTreeMap<String, Day> = BTreeMap::new();
        let mut best: HashMap<(String, &'static str), f64> = HashMap::new();
        for ((day, metric, _), value) in self.sums {
            let slot = best.entry((day, metric)).or_insert(0.0);
            *slot = slot.max(value);
        }
        for ((day, metric), value) in best {
            *out.entry(day).or_default().slot(metric) = Some((value * 100.0).round() / 100.0);
        }
        for ((day, metric), (sum, count)) in self.means {
            *out.entry(day).or_default().slot(metric) = Some((sum / count * 10.0).round() / 10.0);
        }
        for ((day, metric), (_, value)) in self.latest {
            *out.entry(day).or_default().slot(metric) = Some((value * 10.0).round() / 10.0);
        }
        out
    }
}

/// The day of an Apple timestamp such as `2024-03-02 07:15:00 +0300` (in its own time zone).
fn day_of(stamp: &str) -> Option<String> {
    let day = stamp.get(..10)?;
    NaiveDate::parse_from_str(day, "%Y-%m-%d").ok().map(|_| day.to_string())
}

fn seconds_between(start: &str, end: &str) -> Option<f64> {
    let parse = |s: &str| {
        DateTime::parse_from_str(s.trim(), "%Y-%m-%d %H:%M:%S %z").ok().map(|d| d.timestamp()).or_else(|| {
            NaiveDateTime::parse_from_str(s.trim().get(..19)?, "%Y-%m-%d %H:%M:%S")
                .ok()
                .map(|d| d.and_utc().timestamp())
        })
    };
    Some((parse(end)? - parse(start)?) as f64)
}

fn attributes(tag: &str) -> HashMap<&str, String> {
    let mut out = HashMap::new();
    let mut rest = tag;
    while let Some(eq) = rest.find("=\"") {
        let name = rest[..eq].rsplit(|c: char| c.is_whitespace()).next().unwrap_or("");
        let after = &rest[eq + 2..];
        let Some(end) = after.find('"') else { break };
        out.insert(
            name,
            after[..end]
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'"),
        );
        rest = &after[end + 1..];
    }
    out
}

/// Reads Apple Health's export.xml line by line (it can be gigabytes).
pub fn read_apple(reader: impl Read, collector: &mut Collector) -> Result<()> {
    let mut reader = BufReader::with_capacity(1 << 20, reader);
    let mut line = String::new();
    let mut tag = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim_start();
        if tag.is_empty() && !(trimmed.starts_with("<Record ") || trimmed.starts_with("<Workout ")) {
            continue;
        }
        tag.push_str(trimmed);
        if !tag.contains('>') {
            continue;
        }
        let whole = std::mem::take(&mut tag);
        let head = &whole[..whole.find('>').unwrap_or(whole.len())];
        let a = attributes(head);
        let start = a.get("startDate").cloned().unwrap_or_default();
        let end = a.get("endDate").cloned().unwrap_or_else(|| start.clone());
        let source = a.get("sourceName").cloned().unwrap_or_default();
        let unit = a.get("unit").map(String::as_str).unwrap_or("");
        let value = a.get("value").and_then(|v| v.parse::<f64>().ok());
        if head.starts_with("<Workout") {
            if let Some(day) = day_of(&start) {
                let minutes = a
                    .get("duration")
                    .and_then(|d| d.parse::<f64>().ok())
                    .map(|d| match a.get("durationUnit").map(String::as_str) {
                        Some("s") => d / 60.0,
                        Some("hr") => d * 60.0,
                        _ => d,
                    })
                    .or_else(|| seconds_between(&start, &end).map(|s| s / 60.0))
                    .unwrap_or(0.0);
                collector.add_sum(&day, "workouts", "all", 1.0);
                collector.add_sum(&day, "workout_minutes", "all", minutes);
            }
            continue;
        }
        let kind = a.get("type").map(String::as_str).unwrap_or("");
        match kind {
            "HKCategoryTypeIdentifierSleepAnalysis" => {
                let stage = a.get("value").map(String::as_str).unwrap_or("");
                if stage.contains("Asleep")
                    && let (Some(day), Some(seconds)) = (day_of(&end), seconds_between(&start, &end))
                {
                    collector.add_sum(&day, "sleep_hours", &source, seconds / 3600.0);
                }
            }
            _ => {
                let (Some(day), Some(value)) = (day_of(&start), value) else { continue };
                match kind {
                    "HKQuantityTypeIdentifierStepCount" => collector.add_sum(&day, "steps", &source, value),
                    "HKQuantityTypeIdentifierActiveEnergyBurned" => collector.add_sum(
                        &day,
                        "active_kcal",
                        &source,
                        if unit == "kJ" { value / 4.184 } else { value },
                    ),
                    "HKQuantityTypeIdentifierDistanceWalkingRunning" => collector.add_sum(
                        &day,
                        "distance_km",
                        &source,
                        match unit {
                            "mi" => value * 1.609_344,
                            "m" => value / 1000.0,
                            _ => value,
                        },
                    ),
                    "HKQuantityTypeIdentifierRestingHeartRate" => collector.add_mean(&day, "resting_hr", value),
                    "HKQuantityTypeIdentifierHeartRate" => collector.add_mean(&day, "avg_hr", value),
                    "HKQuantityTypeIdentifierHeartRateVariabilitySDNN" => collector.add_mean(&day, "hrv_ms", value),
                    "HKQuantityTypeIdentifierBodyMass" => collector.add_latest(
                        &day,
                        &start,
                        "weight_kg",
                        if unit == "lb" { value * 0.453_592 } else { value },
                    ),
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

fn samsung_time(value: &str) -> Option<(String, i64)> {
    let value = value.trim();
    if let Ok(ms) = value.parse::<i64>() {
        let at = DateTime::from_timestamp_millis(ms)?;
        return Some((at.format("%Y-%m-%d").to_string(), at.timestamp()));
    }
    let at = NaiveDateTime::parse_from_str(value.get(..19)?, "%Y-%m-%d %H:%M:%S").ok()?;
    Some((at.format("%Y-%m-%d").to_string(), at.and_utc().timestamp()))
}

/// Reads one CSV of a Samsung Health export, recognized by its file name.
pub fn read_samsung_csv(name: &str, text: &str, collector: &mut Collector) -> Result<bool> {
    let kind = if name.contains("pedometer_day_summary") || name.contains("step_daily_trend") {
        "steps"
    } else if name.contains("health.heart_rate.") {
        "heart"
    } else if name.contains("health.sleep.") {
        "sleep"
    } else if name.contains("health.weight.") {
        "weight"
    } else if name.contains("shealth.exercise.") {
        "exercise"
    } else if name.contains("health.hrv") {
        "hrv"
    } else {
        return Ok(false);
    };
    let mut lines = text.lines();
    // The first line names the data type; the second holds the columns, often with prefixes.
    let mut header = lines.next().unwrap_or("");
    if !header.contains("time") && !header.contains("count") {
        header = lines.next().unwrap_or("");
    }
    let columns: Vec<String> =
        header.split(',').map(|c| c.trim().rsplit('.').next().unwrap_or("").to_string()).collect();
    let at = |names: &[&str]| names.iter().find_map(|n| columns.iter().position(|c| c == n));
    let time_col = at(&["day_time", "start_time", "create_time"]).context("the Samsung file has no time column")?;
    let end_col = at(&["end_time"]);
    let source_col = at(&["deviceuuid", "pkg_name"]);
    let value_col = match kind {
        "steps" => at(&["step_count", "count"]),
        "heart" => at(&["heart_rate"]),
        "weight" => at(&["weight"]),
        "exercise" => at(&["duration"]),
        "hrv" => at(&["rmssd", "sdnn"]),
        _ => None,
    };
    let distance_col = at(&["distance"]);
    let energy_col = at(&["calorie"]);
    for row in lines {
        let cells: Vec<&str> = row.split(',').collect();
        let Some((day, start)) = cells.get(time_col).and_then(|t| samsung_time(t)) else { continue };
        let source = source_col.and_then(|c| cells.get(c)).copied().unwrap_or("phone");
        let number = |c: Option<usize>| c.and_then(|c| cells.get(c)).and_then(|v| v.trim().parse::<f64>().ok());
        match kind {
            "steps" => {
                if let Some(v) = number(value_col) {
                    collector.add_sum(&day, "steps", source, v);
                }
                if let Some(v) = number(distance_col) {
                    collector.add_sum(&day, "distance_km", source, v / 1000.0);
                }
                if let Some(v) = number(energy_col) {
                    collector.add_sum(&day, "active_kcal", source, v);
                }
            }
            "heart" => {
                if let Some(v) = number(value_col) {
                    collector.add_mean(&day, "avg_hr", v);
                }
            }
            "hrv" => {
                if let Some(v) = number(value_col) {
                    collector.add_mean(&day, "hrv_ms", v);
                }
            }
            "weight" => {
                if let Some(v) = number(value_col) {
                    collector.add_latest(&day, &start.to_string(), "weight_kg", v);
                }
            }
            "exercise" => {
                collector.add_sum(&day, "workouts", "all", 1.0);
                if let Some(ms) = number(value_col) {
                    collector.add_sum(&day, "workout_minutes", "all", ms / 60_000.0);
                }
            }
            _ => {
                if let Some((end_day, end)) = end_col.and_then(|c| cells.get(c)).and_then(|t| samsung_time(t)) {
                    collector.add_sum(&end_day, "sleep_hours", source, (end - start).max(0) as f64 / 3600.0);
                }
            }
        }
    }
    Ok(true)
}

#[derive(Debug, Clone, Serialize)]
pub struct Imported {
    pub source: String,
    pub records: usize,
    pub days: usize,
}

/// Imports an export file or folder: Apple's export.zip / export.xml, or Samsung's zip, folder or CSV.
pub fn import(workspace: &Path, file: &Path) -> Result<Imported> {
    let mut collector = Collector::default();
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    let source;
    if file.is_dir() {
        source = "Samsung Health".to_string();
        let mut any = false;
        for entry in walkdir_csv(file) {
            let text = std::fs::read_to_string(&entry).unwrap_or_default();
            any |= read_samsung_csv(&entry.file_name().unwrap_or_default().to_string_lossy(), &text, &mut collector)?;
        }
        ensure!(any, "no Samsung Health files were found in that folder");
    } else if name.ends_with(".xml") {
        source = "Apple Health".to_string();
        read_apple(std::fs::File::open(file)?, &mut collector)?;
    } else if name.ends_with(".csv") {
        source = "Samsung Health".to_string();
        ensure!(
            read_samsung_csv(&name, &std::fs::read_to_string(file)?, &mut collector)?,
            "this CSV is not a Samsung Health file Cascade reads (steps, heart rate, sleep, weight, exercise)"
        );
    } else if name.ends_with(".zip") {
        let mut archive = extras::zip::Archive::open(file).context("the file is not a valid zip")?;
        let entries = archive.entries.clone();
        if let Some(xml) = entries.iter().find(|e| e.name.ends_with("export.xml") && !e.name.contains("cda")) {
            source = "Apple Health".to_string();
            // Apple's export can be several gigabytes, so it is streamed rather than read whole.
            read_apple(archive.stream(xml)?, &mut collector)?;
        } else {
            source = "Samsung Health".to_string();
            let mut any = false;
            for entry in entries.iter().filter(|e| e.name.ends_with(".csv")) {
                let text = String::from_utf8_lossy(&archive.read(entry, 256 << 20)?).into_owned();
                any |= read_samsung_csv(entry.name.rsplit('/').next().unwrap_or(&entry.name), &text, &mut collector)?;
            }
            ensure!(any, "the zip has neither Apple's export.xml nor Samsung Health files");
        }
    } else {
        bail!("choose Apple Health's export.zip or export.xml, or Samsung Health's export folder, zip or CSV");
    }
    let records = collector.records;
    let days = collector.days();
    let count = days.len();
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = load(workspace)?;
    for (day, values) in days {
        let row = store.days.entry(day).or_default();
        for (metric, _, _) in METRICS {
            if let Some(v) = values.get(metric) {
                *row.slot(metric) = Some(v);
            }
        }
    }
    while store.days.len() > MAX_DAYS {
        let first = store.days.keys().next().cloned().expect("not empty");
        store.days.remove(&first);
    }
    if !store.sources.contains(&source) {
        store.sources.push(source.clone());
    }
    save(workspace, &store)?;
    Ok(Imported { source, records, days: count })
}

fn walkdir_csv(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
                out.push(path);
            }
        }
    }
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct Trend {
    pub metric: String,
    pub label: String,
    pub unit: String,
    pub recent: Option<f64>,
    pub before: Option<f64>,
    pub latest: Option<f64>,
}

/// Averages of the last `days` days against the `days` before, per metric.
pub fn trends(store: &Store, days: usize) -> Vec<Trend> {
    let rows: Vec<&Day> = store.days.values().rev().collect();
    let mean = |slice: &[&Day], metric: &str| {
        let values: Vec<f64> = slice.iter().filter_map(|d| d.get(metric)).collect();
        (!values.is_empty()).then(|| (values.iter().sum::<f64>() / values.len() as f64 * 10.0).round() / 10.0)
    };
    let days = days.max(1);
    METRICS
        .iter()
        .map(|(metric, label, unit)| Trend {
            metric: metric.to_string(),
            label: label.to_string(),
            unit: unit.to_string(),
            recent: mean(&rows[..rows.len().min(days)], metric),
            before: mean(&rows[rows.len().min(days)..rows.len().min(days * 2)], metric),
            latest: rows.iter().find_map(|d| d.get(metric)),
        })
        .filter(|t| t.recent.is_some() || t.latest.is_some())
        .collect()
}

/// A short text summary for the assistant.
pub fn summary(workspace: &Path, days: usize) -> Result<String> {
    let store = load(workspace)?;
    ensure!(!store.days.is_empty(), "no health data has been imported yet");
    let first = store.days.keys().next().cloned().unwrap_or_default();
    let last = store.days.keys().last().cloned().unwrap_or_default();
    let mut out = format!(
        "Health data from {} covering {first} to {last}. Daily averages, last {days} days (previous {days} days in brackets):\n",
        store.sources.join(" and ")
    );
    for t in trends(&store, days) {
        let show = |v: Option<f64>| {
            v.map(|v| format!("{v}{}", if t.unit.is_empty() { String::new() } else { format!(" {}", t.unit) }))
                .unwrap_or_else(|| "–".into())
        };
        out.push_str(&format!("- {}: {} ({})\n", t.label, show(t.recent), show(t.before)));
    }
    out.push_str("This is the user's own tracker data, not a diagnosis; suggest a clinician for medical questions.");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_export_becomes_days_without_double_counting() {
        let xml = r#"<?xml version="1.0"?>
<HealthData locale="en_US">
 <Record type="HKQuantityTypeIdentifierStepCount" sourceName="iPhone" unit="count" startDate="2024-03-02 08:00:00 +0300" endDate="2024-03-02 08:10:00 +0300" value="4000"/>
 <Record type="HKQuantityTypeIdentifierStepCount" sourceName="iPhone" unit="count" startDate="2024-03-02 18:00:00 +0300" endDate="2024-03-02 18:10:00 +0300" value="2000"/>
 <Record type="HKQuantityTypeIdentifierStepCount" sourceName="Apple Watch" unit="count" startDate="2024-03-02 08:00:00 +0300" endDate="2024-03-02 08:10:00 +0300" value="6500"/>
 <Record type="HKQuantityTypeIdentifierHeartRate" sourceName="Apple Watch" unit="count/min" startDate="2024-03-02 09:00:00 +0300" endDate="2024-03-02 09:00:00 +0300" value="60">
  <MetadataEntry key="HKMetadataKeyHeartRateMotionContext" value="1"/>
 </Record>
 <Record type="HKQuantityTypeIdentifierHeartRate" sourceName="Apple Watch" unit="count/min" startDate="2024-03-02 10:00:00 +0300" endDate="2024-03-02 10:00:00 +0300" value="80"/>
 <Record type="HKQuantityTypeIdentifierBodyMass" sourceName="Scale" unit="lb" startDate="2024-03-02 07:00:00 +0300" endDate="2024-03-02 07:00:00 +0300" value="154"/>
 <Record type="HKCategoryTypeIdentifierSleepAnalysis" sourceName="Apple Watch" startDate="2024-03-01 23:30:00 +0300" endDate="2024-03-02 06:30:00 +0300" value="HKCategoryValueSleepAnalysisAsleepCore"/>
 <Record type="HKCategoryTypeIdentifierSleepAnalysis" sourceName="Apple Watch" startDate="2024-03-01 23:00:00 +0300" endDate="2024-03-02 07:00:00 +0300" value="HKCategoryValueSleepAnalysisInBed"/>
 <Workout workoutActivityType="HKWorkoutActivityTypeRunning" duration="32.5" durationUnit="min" sourceName="Apple Watch" startDate="2024-03-02 17:00:00 +0300" endDate="2024-03-02 17:32:30 +0300"/>
</HealthData>"#;
        let mut collector = Collector::default();
        read_apple(xml.as_bytes(), &mut collector).unwrap();
        let days = collector.days();
        let day = &days["2024-03-02"];
        assert_eq!(day.steps, Some(6500.0), "the watch's 6500 beats the phone's 6000; they are not added");
        assert_eq!(day.avg_hr, Some(70.0));
        assert_eq!(day.weight_kg, Some(69.9));
        assert_eq!(day.sleep_hours, Some(7.0));
        assert_eq!(day.workouts, Some(1.0));
        assert_eq!(day.workout_minutes, Some(32.5));
    }

    #[test]
    fn samsung_files_are_read_by_name() {
        let steps = "com.samsung.shealth.tracker.pedometer_day_summary,6313001,9\nday_time,step_count,distance,calorie,deviceuuid\n1709337600000,8123,6100.5,310.2,phone\n1709337600000,9000,6900,350,watch\n";
        let sleep = "com.samsung.health.sleep,6313001,4\ncom.samsung.health.sleep.start_time,com.samsung.health.sleep.end_time,com.samsung.health.sleep.deviceuuid\n2024-03-01 23:00:00.000,2024-03-02 06:00:00.000,watch\n";
        let mut collector = Collector::default();
        assert!(
            read_samsung_csv("com.samsung.shealth.tracker.pedometer_day_summary.20240302.csv", steps, &mut collector)
                .unwrap()
        );
        assert!(read_samsung_csv("com.samsung.health.sleep.20240302.csv", sleep, &mut collector).unwrap());
        assert!(!read_samsung_csv("com.samsung.health.food_info.csv", "a,b\n", &mut collector).unwrap());
        let days = collector.days();
        let day = &days["2024-03-02"];
        assert_eq!(day.steps, Some(9000.0));
        assert_eq!(day.distance_km, Some(6.9));
        assert_eq!(day.sleep_hours, Some(7.0));
    }

    #[test]
    fn imports_merge_into_the_encrypted_store() {
        let dir = extras::tmp::tempdir().unwrap();
        let file = dir.path().join("export.xml");
        std::fs::write(&file, r#"<Record type="HKQuantityTypeIdentifierStepCount" sourceName="iPhone" unit="count" startDate="2024-03-02 08:00:00 +0000" endDate="2024-03-02 08:10:00 +0000" value="5000"/>"#).unwrap();
        let report = import(dir.path(), &file).unwrap();
        assert_eq!((report.days, report.records), (1, 1));
        let raw = std::fs::read(path(dir.path())).unwrap();
        assert!(crate::vault::is_sealed(&raw));
        let text = summary(dir.path(), 7).unwrap();
        assert!(text.contains("Steps: 5000"), "{text}");
    }
}
