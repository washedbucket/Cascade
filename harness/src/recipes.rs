//! Synthetic datasets designed column by column (Recipe Studio): sampled columns (categories, numbers), templates
//! that combine other columns, and columns a model writes or scores from a prompt that names other columns as
//! `{{column}}`. Rows are written as JSON lines; a chat layout turns two columns into `prompt`/`response` pairs that
//! Train reads directly.

use anyhow::{Context, Result, bail, ensure};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

pub const MAX_ROWS: usize = 100_000;
const MAX_COLUMNS: usize = 64;
const PARALLEL: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Column {
    /// One of `values`, picked with the given weights (equal when empty).
    Category {
        name: String,
        values: Vec<String>,
        #[serde(default)]
        weights: Vec<f64>,
    },
    /// A number between `min` and `max`.
    Number {
        name: String,
        min: f64,
        max: f64,
        #[serde(default)]
        integer: bool,
    },
    /// Text with `{{column}}` filled in, no model involved.
    Template { name: String, template: String },
    /// What the model answers to the prompt (with `{{column}}` filled in).
    Llm {
        name: String,
        prompt: String,
        #[serde(default)]
        system: String,
    },
    /// A 1..=`scale` score the model gives, from a prompt that says what to judge.
    Judge {
        name: String,
        prompt: String,
        #[serde(default = "five")]
        scale: u32,
    },
}

fn five() -> u32 {
    5
}

impl Column {
    pub fn name(&self) -> &str {
        match self {
            Column::Category { name, .. }
            | Column::Number { name, .. }
            | Column::Template { name, .. }
            | Column::Llm { name, .. }
            | Column::Judge { name, .. } => name,
        }
    }

    fn uses_model(&self) -> bool {
        matches!(self, Column::Llm { .. } | Column::Judge { .. })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Layout {
    /// Every column as a field.
    Raw,
    /// `{"prompt": <prompt column>, "response": <response column>}` for training.
    Chat { prompt: String, response: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recipe {
    pub columns: Vec<Column>,
    pub rows: usize,
    /// The model for `llm` and `judge` columns (a model reference as in the model menu).
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub seed: u64,
    #[serde(default = "raw")]
    pub layout: Layout,
    /// Keep only rows whose judge column scored at least this much: (column, minimum).
    #[serde(default)]
    pub keep_if: Option<(String, f64)>,
}

fn raw() -> Layout {
    Layout::Raw
}

/// Checks names, references and order: a column may only use columns before it.
pub fn validate(recipe: &Recipe) -> Result<()> {
    ensure!(
        !recipe.columns.is_empty() && recipe.columns.len() <= MAX_COLUMNS,
        "a recipe has 1 to {MAX_COLUMNS} columns"
    );
    ensure!((1..=MAX_ROWS).contains(&recipe.rows), "make 1 to {MAX_ROWS} rows");
    let mut seen = HashSet::new();
    for column in &recipe.columns {
        let name = column.name();
        ensure!(
            !name.is_empty() && name.len() <= 64 && name.chars().all(|c| c.is_alphanumeric() || c == '_'),
            "column names are letters, digits and _ ({name:?} is not)"
        );
        for used in references(column) {
            ensure!(seen.contains(&used), "{name} uses {{{{{used}}}}}, which is not a column before it");
        }
        match column {
            Column::Category { values, weights, .. } => {
                ensure!(!values.is_empty(), "{name} has no values");
                ensure!(
                    weights.is_empty()
                        || (weights.len() == values.len()
                            && weights.iter().all(|w| w.is_finite() && *w >= 0.0)
                            && weights.iter().sum::<f64>() > 0.0),
                    "{name} needs one non-negative weight per value"
                );
            }
            Column::Number { min, max, .. } => ensure!(
                min.is_finite() && max.is_finite() && min <= max,
                "{name}: the lowest number must not be above the highest"
            ),
            Column::Judge { scale, .. } => ensure!((2..=100).contains(scale), "{name}: scores go up to 2..100"),
            _ => {}
        }
        ensure!(seen.insert(name.to_string()), "two columns are called {name}");
    }
    if recipe.columns.iter().any(Column::uses_model) {
        ensure!(!recipe.model.trim().is_empty(), "choose a model for the columns it writes");
    }
    if let Layout::Chat { prompt, response } = &recipe.layout {
        ensure!(
            seen.contains(prompt) && seen.contains(response),
            "the chat layout needs existing prompt and response columns"
        );
    }
    if let Some((column, _)) = &recipe.keep_if {
        ensure!(
            recipe.columns.iter().any(|c| matches!(c, Column::Judge { name, .. } if name == column)),
            "rows can only be kept by a judge column"
        );
    }
    Ok(())
}

fn references(column: &Column) -> Vec<String> {
    let text = match column {
        Column::Template { template, .. } => template.clone(),
        Column::Llm { prompt, system, .. } => format!("{prompt}{system}"),
        Column::Judge { prompt, .. } => prompt.clone(),
        _ => return Vec::new(),
    };
    let mut out = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("{{") {
        let Some(end) = rest[at + 2..].find("}}") else { break };
        out.push(rest[at + 2..at + 2 + end].trim().to_string());
        rest = &rest[at + 2 + end + 2..];
    }
    out
}

/// `{{column}}` replaced by the row's values.
pub fn render(template: &str, row: &Map<String, Value>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        let Some(end) = rest[at + 2..].find("}}") else {
            out.push_str(&rest[at..]);
            return out;
        };
        let name = rest[at + 2..at + 2 + end].trim();
        match row.get(name) {
            Some(Value::String(s)) => out.push_str(s),
            Some(v) => out.push_str(&v.to_string()),
            None => {}
        }
        rest = &rest[at + 2 + end + 2..];
    }
    out.push_str(rest);
    out
}

/// A small deterministic random stream so a recipe with a seed makes the same sampled columns every time.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xd1b5_4a32_d192_ed03 | 1)
    }
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn sample(column: &Column, rng: &mut Rng) -> Option<Value> {
    match column {
        Column::Category { values, weights, .. } => {
            let total: f64 = if weights.is_empty() { values.len() as f64 } else { weights.iter().sum() };
            let mut pick = rng.next() * total;
            for (i, v) in values.iter().enumerate() {
                pick -= if weights.is_empty() { 1.0 } else { weights[i] };
                if pick < 0.0 {
                    return Some(Value::String(v.clone()));
                }
            }
            values.last().cloned().map(Value::String)
        }
        Column::Number { min, max, integer, .. } => {
            let x = min + rng.next() * (max - min);
            Some(if *integer {
                Value::from((x.floor() as i64).clamp(min.ceil() as i64, max.floor() as i64))
            } else {
                Value::from((x * 1000.0).round() / 1000.0)
            })
        }
        _ => None,
    }
}

/// The first number in a judge's reply, within 1..=scale.
fn score(reply: &str, scale: u32) -> Option<f64> {
    let digits: String =
        reply.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    digits.trim_end_matches('.').parse::<f64>().ok().filter(|s| *s >= 1.0 && *s <= scale as f64)
}

async fn make_row(workspace: &Path, recipe: &Recipe, sampled: Map<String, Value>) -> Result<Map<String, Value>> {
    let mut row = sampled;
    for column in &recipe.columns {
        let value = match column {
            Column::Category { .. } | Column::Number { .. } => continue,
            Column::Template { template, .. } => Value::String(render(template, &row)),
            Column::Llm { prompt, system, .. } => {
                let reply = crate::model::adapter::complete(
                    workspace,
                    &recipe.model,
                    &render(system, &row),
                    &render(prompt, &row),
                )
                .await?;
                Value::String(reply.trim().to_string())
            }
            Column::Judge { prompt, scale, .. } => {
                let ask = format!(
                    "{}\n\nAnswer with one whole number from 1 (worst) to {scale} (best) and nothing else.",
                    render(prompt, &row)
                );
                let reply =
                    crate::model::adapter::complete(workspace, &recipe.model, "You are a strict, fair grader.", &ask)
                        .await?;
                score(&reply, *scale).map(Value::from).unwrap_or(Value::Null)
            }
        };
        row.insert(column.name().to_string(), value);
    }
    Ok(row)
}

fn kept(recipe: &Recipe, row: &Map<String, Value>) -> bool {
    match &recipe.keep_if {
        Some((column, minimum)) => row.get(column).and_then(Value::as_f64).is_some_and(|s| s >= *minimum),
        None => true,
    }
}

fn shaped(recipe: &Recipe, row: Map<String, Value>) -> Value {
    match &recipe.layout {
        Layout::Raw => Value::Object(row),
        Layout::Chat { prompt, response } => {
            serde_json::json!({ "prompt": row.get(prompt).cloned().unwrap_or(Value::Null), "response": row.get(response).cloned().unwrap_or(Value::Null) })
        }
    }
}

/// A few rows to look at before generating the whole set (unfiltered, in the raw layout).
pub async fn preview(workspace: &Path, recipe: &Recipe, rows: usize) -> Result<Vec<Value>> {
    validate(recipe)?;
    let mut rng = Rng::new(recipe.seed);
    let mut out = Vec::new();
    for _ in 0..rows.clamp(1, 20) {
        let sampled =
            recipe.columns.iter().filter_map(|c| sample(c, &mut rng).map(|v| (c.name().to_string(), v))).collect();
        out.push(Value::Object(make_row(workspace, recipe, sampled).await?));
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub written: usize,
    pub failed: usize,
}

/// Makes every row and writes the kept ones to `output` as JSON lines. A row whose model call fails is skipped and
/// counted; ten failures in a row stop the run.
pub async fn run(
    workspace: &Path,
    recipe: &Recipe,
    output: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(&Progress),
) -> Result<Progress> {
    validate(recipe)?;
    let mut rng = Rng::new(recipe.seed);
    let samples: Vec<Map<String, Value>> = (0..recipe.rows)
        .map(|_| recipe.columns.iter().filter_map(|c| sample(c, &mut rng).map(|v| (c.name().to_string(), v))).collect())
        .collect();
    let part = output.with_extension("jsonl.part");
    let mut out = std::io::BufWriter::new(
        std::fs::File::create(&part).with_context(|| format!("cannot write {}", part.display()))?,
    );
    let mut state = Progress { total: recipe.rows, ..Default::default() };
    let mut streak = 0usize;
    let mut rows =
        futures_util::stream::iter(samples.into_iter().map(|s| make_row(workspace, recipe, s))).buffered(PARALLEL);
    while let Some(row) = rows.next().await {
        if cancel.load(Ordering::Relaxed) {
            bail!("stopped");
        }
        state.done += 1;
        match row {
            Ok(row) => {
                streak = 0;
                if kept(recipe, &row) {
                    writeln!(out, "{}", shaped(recipe, row))?;
                    state.written += 1;
                }
            }
            Err(error) => {
                state.failed += 1;
                streak += 1;
                if streak >= 10 {
                    return Err(error.context("ten rows in a row failed"));
                }
            }
        }
        progress(&state);
    }
    out.flush()?;
    drop(out);
    std::fs::rename(&part, output)?;
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(columns: Vec<Column>) -> Recipe {
        Recipe { columns, rows: 3, model: String::new(), seed: 7, layout: Layout::Raw, keep_if: None }
    }

    #[tokio::test]
    async fn samples_and_templates_without_a_model() {
        let r = recipe(vec![
            Column::Category { name: "topic".into(), values: vec!["tea".into(), "rain".into()], weights: vec![] },
            Column::Number { name: "n".into(), min: 1.0, max: 3.0, integer: true },
            Column::Template { name: "ask".into(), template: "Write {{n}} lines about {{ topic }}.".into() },
        ]);
        let rows = preview(Path::new("."), &r, 3).await.unwrap();
        assert_eq!(rows, preview(Path::new("."), &r, 3).await.unwrap());
        for row in rows {
            let ask = row["ask"].as_str().unwrap();
            assert!(ask.starts_with("Write ") && (ask.ends_with("tea.") || ask.ends_with("rain.")), "{ask}");
        }
        assert!(validate(&recipe(vec![Column::Template { name: "a".into(), template: "{{b}}".into() }])).is_err());
        assert_eq!(score("Score: 4/5", 5), Some(4.0));
    }
}
