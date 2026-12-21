//! What adapters say: capabilities, frames, scopes, variables and threads.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::local_path;

/// What an adapter supports, from its `initialize` answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub conditions: bool,
    pub hit_counts: bool,
    pub logpoints: bool,
    pub function_breakpoints: bool,
    pub configuration_done: bool,
    pub terminate: bool,
    /// Completes what is typed in the Debug Console.
    pub completions: bool,
    /// Says what an exception it stopped on is (`exceptionInfo`).
    pub exception_info: bool,
    /// Sets a variable's value (`setVariable`), or a watch's (`setExpression`).
    pub set_variable: bool,
    pub set_expression: bool,
    /// The exceptions it can stop on, as it names them.
    pub exception_filters: Vec<ExceptionFilter>,
}

/// The "Rust: on panic" entry's id: a function breakpoint on std's
/// `rust_panic`, where an adapter has no panic filter of its own.
pub const PANIC: &str = "rust_panic";

/// An adapter's filter for panics, if it has one.
pub(super) fn panic_filter(filters: &[ExceptionFilter]) -> Option<&ExceptionFilter> {
    filters.iter().find(|f| {
        f.filter.to_lowercase().contains("panic") || f.label.to_lowercase().contains("panic")
    })
}

/// An exception entry of the Breakpoints section: its id (a filter's, or
/// [`PANIC`]), label and whether it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionEntry {
    pub id: String,
    pub label: String,
    pub on: bool,
}

/// A `stackTrace` answer's frames.
pub(super) fn parse_frames(body: &Value) -> Vec<Frame> {
    body["stackFrames"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| Frame {
            id: f["id"].as_i64().unwrap_or(0),
            name: f["name"].as_str().unwrap_or_default().to_string(),
            faint: matches!(f["presentationHint"].as_str(), Some("subtle" | "label"))
                || f["source"]["path"].as_str().is_none(),
            path: f["source"]["path"].as_str().map(local_path),
            line: (f["line"].as_u64().unwrap_or(1) as usize).saturating_sub(1),
            column: (f["column"].as_u64().unwrap_or(1) as usize).saturating_sub(1),
        })
        .collect()
}

/// The frame shown when stopped: the first in the folder's files (a panic
/// stops in std), else the first whose file is here, else the first with
/// one.
pub(super) fn top_frame(frames: &[Frame], root: &Path) -> Option<usize> {
    let here = |f: &Frame| f.path.as_ref().is_some_and(|p| p.is_file());
    frames
        .iter()
        .position(|f| here(f) && f.path.as_ref().is_some_and(|p| p.starts_with(root)))
        .or_else(|| frames.iter().position(here))
        .or_else(|| frames.iter().position(|f| f.path.is_some()))
}

/// An exception the adapter can stop on: Rust panics, C++ throws...
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExceptionFilter {
    pub filter: String,
    pub label: String,
    /// On unless turned off.
    pub default: bool,
}

impl Capabilities {
    pub fn of(body: &Value) -> Self {
        let flag = |name: &str| body[name] == true;
        Self {
            conditions: flag("supportsConditionalBreakpoints"),
            hit_counts: flag("supportsHitConditionalBreakpoints"),
            logpoints: flag("supportsLogPoints"),
            function_breakpoints: flag("supportsFunctionBreakpoints"),
            configuration_done: flag("supportsConfigurationDoneRequest"),
            terminate: flag("supportsTerminateRequest"),
            completions: flag("supportsCompletionsRequest"),
            exception_info: flag("supportsExceptionInfoRequest"),
            set_variable: flag("supportsSetVariable"),
            set_expression: flag("supportsSetExpression"),
            exception_filters: body["exceptionBreakpointFilters"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| {
                    Some(ExceptionFilter {
                        filter: f["filter"].as_str()?.to_string(),
                        label: f["label"].as_str().unwrap_or_default().to_string(),
                        default: f["default"] == true,
                    })
                })
                .collect(),
        }
    }

    /// The breakpoint kinds it takes: `conditions, hit counts, logpoints`.
    pub fn breakpoints(&self) -> String {
        let kinds: Vec<&str> = [
            (self.conditions, "conditions"),
            (self.hit_counts, "hit counts"),
            (self.logpoints, "logpoints"),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|&(_, kind)| kind)
        .collect();
        match kinds.is_empty() {
            true => "plain breakpoints only".into(),
            false => kinds.join(", "),
        }
    }
}

/// What to debug and how: the adapter's `launch` (or `attach`) request.
#[derive(Clone, Debug, PartialEq)]
pub struct LaunchPlan {
    /// Its name, as launch.json's or `app (bin)`.
    pub label: String,
    /// The adapter it asks for (by `type`), else the first found.
    pub adapter: Option<String>,
    /// `launch` or `attach`.
    pub request: String,
    /// `program`, `args`, `cwd`, `env`... as launch.json has them.
    pub fields: Map<String, Value>,
    /// Rust: the adapter is told, or given its formatters.
    pub rust: bool,
    /// gdb: the terminal to give the program (`set inferior-tty`).
    pub device: Option<PathBuf>,
}

/// A frame of the stopped thread's stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// The adapter's, for its scopes.
    pub id: i64,
    pub name: String,
    /// The adapter marks it `subtle` or `label` (or it has no source): shown
    /// dim.
    pub faint: bool,
    pub path: Option<PathBuf>,
    /// 0-based.
    pub line: usize,
    pub column: usize,
}

/// A frame's scope: Locals, Registers...
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub name: String,
    pub reference: i64,
    /// Slow to fetch: left folded.
    pub expensive: bool,
}

/// A variable, or a watch expression's value: `reference` non-zero when it
/// has children to fetch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub kind: Option<String>,
    pub reference: i64,
    /// Its children by index (an array's elements), as the adapter counts
    /// them: fetched a page at a time when many.
    pub indexed: usize,
    /// Its children by name.
    pub named: usize,
}

impl Variable {
    pub(super) fn of(v: &Value, name: &str, value: &str) -> Self {
        Self {
            name: v[name].as_str().unwrap_or_default().to_string(),
            value: v[value].as_str().unwrap_or_default().to_string(),
            kind: v["type"]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(String::from),
            reference: v["variablesReference"].as_i64().unwrap_or(0),
            indexed: v["indexedVariables"].as_u64().unwrap_or(0) as usize,
            named: v["namedVariables"].as_u64().unwrap_or(0) as usize,
        }
    }
}

/// What Debug: Set Value sets: a variable in its container, or a watch
/// expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetTarget {
    Variable { parent: i64, name: String },
    Watch(String),
}

/// Which of a variable's children: all, those by name, or `count` by
/// index from `start` (a page of an array's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Children {
    All,
    Named,
    Indexed(usize, usize),
}

/// A way to complete the Debug Console's text: `text` (or `label`) put in
/// place of `length` chars from `start` (0-based), or of the word before the
/// cursor if the adapter does not say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub label: String,
    pub text: Option<String>,
    pub start: Option<usize>,
    pub length: Option<usize>,
}

/// A thread of the debugged program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: i64,
    pub name: String,
}

/// Where a session is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Started, not yet configured.
    Starting,
    Running,
    Stopped,
    /// Told to end.
    Ending,
}

/// A breakpoint as sent: its line, and what the adapter made of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub line: usize,
    pub id: Option<i64>,
    pub verified: bool,
}

/// A step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Over,
    Into,
    Out,
}
