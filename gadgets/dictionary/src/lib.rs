// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The dictionary gadget: a German and English dictionary over the Ding
//! word list.
//!
//! This is the data layer and the minimum of gadget around it that the
//! import needs to be measured through the real runtime. A change of the
//! `data-file` setting imports the file it names, in a task that works in
//! short steps and sleeps between them, and a query behind `dict ` answers
//! from the imported tables.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use torchsnap_gadget_sdk::prelude::*;

pub mod display;
pub mod fold;
pub mod import;
pub mod parser;
pub mod rows;
pub mod search;
pub mod source;
pub mod sql;

use import::{Import, Outcome, SourceInfo, SystemClock};
use sql::SqlValue;

/// The task that runs the import. One import runs at a time, and a new
/// one under the same key replaces the old.
const IMPORT_TASK: &str = "import";

/// The task that removes the data after the setting is cleared.
const REMOVAL_TASK: &str = "removal";

/// The settings key that names the word list to import.
const DATA_FILE_KEY: &str = "data-file";

/// How long the task sleeps between two steps. The host rounds a sleep up
/// to at least 50 ms, which is also the time a keystroke of the launcher
/// gets to reach the gadget between two steps.
const PAUSE_BETWEEN_STEPS: Duration = Duration::from_millis(50);

/// How many hits one query shows.
const SHOWN_HITS: usize = 20;

pub struct Dictionary;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Msg {
    /// Copy this text to the clipboard.
    Copy(String),
    /// The import task ended.
    ImportEnded(ImportReport),
    /// The removal task ended.
    RemovalEnded(RemovalReport),
}

/// How a removal went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemovalReport {
    pub result: Result<(), String>,
    pub rows_ms: u64,
    pub vacuum_ms: u64,
}

/// How an import went and where its time went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportReport {
    pub result: Result<ImportedCounts, String>,
    pub steps: u64,
    pub wall_ms: u64,
    pub sql_ms: u64,
    pub other_ms: u64,
    pub statements: u64,
    pub longest_step_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedCounts {
    pub generation: i64,
    pub lines: u64,
    pub parts: u64,
    pub terms: u64,
    pub words: u64,
}

impl Gadget for Dictionary {
    type Msg = Msg;

    const PREFIXES: &'static [&'static str] = &["dict "];

    fn start(_ctx: StartContext) -> Result<(Self, Cmd<Msg>), String> {
        Ok((Dictionary, Cmd::none()))
    }

    fn update(&mut self, event: GadgetEvent<Msg>) -> Cmd<Msg> {
        match event {
            GadgetEvent::SettingChanged { key, value } if key == DATA_FILE_KEY => {
                match value.as_str().filter(|path| !path.is_empty()) {
                    Some(path) => {
                        let path = path.to_owned();
                        Cmd::task(IMPORT_TASK, async move {
                            Msg::ImportEnded(run_import(path).await)
                        })
                    }
                    None => Cmd::batch([
                        Cmd::cancel(IMPORT_TASK),
                        Cmd::task(REMOVAL_TASK, async {
                            Msg::RemovalEnded(run_removal().await)
                        }),
                    ]),
                }
            }
            GadgetEvent::Msg(Msg::Copy(text)) => match clipboard::write_text(&text) {
                Ok(()) => Cmd::dismiss(),
                Err(error) => Cmd::show_message(format!("copy to clipboard: {error}")),
            },
            GadgetEvent::Msg(Msg::ImportEnded(report)) => {
                info!("dictionary import ended: {report:?}");
                Cmd::none()
            }
            GadgetEvent::Msg(Msg::RemovalEnded(report)) => {
                info!("dictionary removal ended: {report:?}");
                Cmd::none()
            }
            _ => Cmd::none(),
        }
    }

    fn query(&self, request: &QueryRequest) -> (QueryResponse<Msg>, Cmd<Msg>) {
        let started = Instant::now();
        let db = sql_storage::connection();
        let result = match search::search(&db, request.query.trim(), search::MAX_HITS) {
            Ok(result) => result,
            Err(error) => {
                warn!("dictionary search failed: {error}");
                return (QueryResponse::nothing(), Cmd::none());
            }
        };
        let searched = started.elapsed();
        let rows = match shown_rows(&db, &result.hits) {
            Ok(rows) => rows,
            Err(error) => {
                warn!("dictionary entries failed: {error}");
                return (QueryResponse::nothing(), Cmd::none());
            }
        };
        let trace: Vec<String> = result
            .trace
            .iter()
            .map(|class| {
                format!(
                    "{:?}{}={}rows/{}us",
                    class.class,
                    if class.variant { "~" } else { "" },
                    class.rows,
                    class.time.as_micros()
                )
            })
            .collect();
        info!(
            "dictionary search {:?}: {} hits, search {}us, with entries {}us, classes {}",
            request.query,
            result.hits.len(),
            searched.as_micros(),
            started.elapsed().as_micros(),
            trace.join(" ")
        );
        (QueryResponse::results(rows), Cmd::none())
    }
}

/// The rows of the first hits, with their parts as written in the file.
/// A part is cut at ` | ` without looking at brackets, which is enough to
/// measure; the view of the gadget parses the entry properly.
fn shown_rows(db: &impl sql::Sql, hits: &[search::Hit]) -> Result<Vec<Scored<Msg>>, sql::SqlError> {
    let shown = &hits[..hits.len().min(SHOWN_HITS)];
    if shown.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; shown.len()].join(", ");
    let params: Vec<SqlValue> = shown
        .iter()
        .map(|hit| SqlValue::Integer(hit.entry_id))
        .collect();
    let entries = db.query(
        &format!("SELECT id, de, en FROM entry WHERE id IN ({placeholders})"),
        &params,
    )?;
    let part_of = |text: &str, index: i64| -> String {
        text.split(" | ")
            .nth(usize::try_from(index).unwrap_or(0))
            .unwrap_or_default()
            .to_owned()
    };
    let mut rows = Vec::new();
    for (rank, hit) in shown.iter().enumerate() {
        let Some(entry) = entries
            .iter()
            .find(|row| matches!(row[0], SqlValue::Integer(id) if id == hit.entry_id))
        else {
            continue;
        };
        let (SqlValue::Text(german), SqlValue::Text(english)) = (&entry[1], &entry[2]) else {
            continue;
        };
        let title = part_of(german, hit.part);
        let subtitle = part_of(english, hit.part);
        rows.push(
            ui::item(format!("{}-{}", hit.entry_id, hit.part), title)
                .subtitle(subtitle.as_str())
                .primary("Copy", Msg::Copy(subtitle.clone()))
                .scored(1000_u32.saturating_sub(rank as u32)),
        );
    }
    Ok(rows)
}

/// The import as a task: reads the file, then steps and sleeps until the
/// state machine ends.
async fn run_import(path: String) -> ImportReport {
    let started = Instant::now();
    let report = |result, steps, import: Option<&Import<SystemClock>>| {
        let timings = import.map(Import::timings).unwrap_or_default();
        ImportReport {
            result,
            steps,
            wall_ms: started.elapsed().as_millis() as u64,
            sql_ms: timings.sql.as_millis() as u64,
            other_ms: timings.other.as_millis() as u64,
            statements: timings.statements,
            longest_step_ms: timings.longest_step.as_millis() as u64,
        }
    };
    let bytes = match filesystem::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => return report(Err(format!("read {path}: {error}")), 0, None),
    };
    let info = SourceInfo {
        name: path.rsplit('/').next().unwrap_or(&path).to_owned(),
        size: bytes.len() as u64,
        imported_at: time::now_unix_seconds(),
    };
    let mut import = Import::new(source::open(bytes), SystemClock::new(), info);
    let db = sql_storage::connection();
    let mut steps = 0;
    loop {
        steps += 1;
        match import.step(&db) {
            Outcome::Working(_) => {
                // A refused sleep only shortens the pause.
                let _ = time::sleep(PAUSE_BETWEEN_STEPS).await;
            }
            Outcome::Finished(summary) => {
                let counts = ImportedCounts {
                    generation: summary.generation,
                    lines: summary.counts.lines,
                    parts: summary.counts.parts,
                    terms: summary.counts.terms,
                    words: summary.counts.words,
                };
                return report(Ok(counts), steps, Some(&import));
            }
            Outcome::Failed(error) => {
                return report(Err(error.to_string()), steps, Some(&import));
            }
        }
    }
}

/// The removal as a task: the dictionary stops answering at once, then the
/// rows go in chunks between sleeps, and the file shrinks in a call of its
/// own at the end.
async fn run_removal() -> RemovalReport {
    let started = Instant::now();
    let db = sql_storage::connection();
    let rows = async {
        import::deactivate(&db).map_err(|error| error.to_string())?;
        loop {
            let step = Instant::now();
            loop {
                let removed = import::clean_up(&db, import::Leftovers::Below(i64::MAX))
                    .map_err(|error| error.to_string())?;
                if removed == 0 {
                    return Ok(());
                }
                if step.elapsed() >= import::STEP_BUDGET {
                    break;
                }
            }
            // A refused sleep only shortens the pause.
            let _ = time::sleep(PAUSE_BETWEEN_STEPS).await;
        }
    };
    let result: Result<(), String> = rows.await;
    let rows_ms = started.elapsed().as_millis() as u64;
    let vacuumed = Instant::now();
    let result = result.and_then(|()| db.vacuum().map_err(|error| error.to_string()));
    RemovalReport {
        result,
        rows_ms,
        vacuum_ms: vacuumed.elapsed().as_millis() as u64,
    }
}

define_gadget!(Dictionary);

#[cfg(test)]
mod gadget_tests;
#[cfg(test)]
mod real_file_tests;
