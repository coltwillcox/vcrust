//! Code lenses (`editor.codeLens`): asked for whenever a shown file changes,
//! resolved as they come into view, run by a click or Show CodeLens Commands
//! for Current Line. rust-analyzer's `▶ Run` types its cargo command into a
//! new terminal; its `N implementations` peek at them.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{App, PeekKind};
use crate::{
    editor::CodeLens,
    lsp::{self, Request},
    quick::{Item, QuickOpen, Target},
};

impl App {
    /// Asks for `path`'s lenses unless asked at `revision`; resolves those
    /// near the view. Off, clears them.
    pub(super) fn refresh_code_lens(&mut self, path: &Path, revision: u64) {
        let Some(index) = self.doc_index(path) else {
            return;
        };
        let ed = &self.workspace.docs()[index];
        if !ed.settings().code_lens {
            if !ed.code_lenses().is_empty() || ed.code_lens_revision().is_some() {
                self.workspace.docs_mut()[index].set_code_lenses(None, Vec::new());
            }
            return;
        }
        if !self.lsp.has_server(path) || self.lsp.capability(path, "codeLensProvider").is_none() {
            return;
        }
        if ed.code_lens_revision() == Some(revision)
            || self
                .lsp
                .waiting(|r| matches!(r, Request::CodeLens { path: p, .. } if p == path))
        {
            self.resolve_code_lenses(path);
            return;
        }
        let params = json!({"textDocument": {"uri": lsp::path_to_uri(path)}});
        let request = Request::CodeLens {
            path: path.to_path_buf(),
            revision,
        };
        self.lsp
            .request(path, "textDocument/codeLens", params, request);
    }

    /// Resolves `path`'s untitled lenses within a screen of the view.
    fn resolve_code_lenses(&mut self, path: &Path) {
        let Some(index) = self.doc_index(path) else {
            return;
        };
        let ed = &self.workspace.docs()[index];
        let height = ed.viewport_height();
        let near = ed.scroll_line().saturating_sub(height)..ed.scroll_line() + 2 * height;
        let generation = ed.code_lens_generation();
        let unresolved: Vec<(usize, Value)> = ed
            .code_lenses()
            .iter()
            .enumerate()
            .filter(|(_, lens)| lens.command.is_none() && near.contains(&lens.line))
            .map(|(i, lens)| (i, lens.raw.clone()))
            .collect();
        for (i, raw) in unresolved {
            let asked = self.lsp.waiting(|r| {
                matches!(r, Request::CodeLensResolve { path: p, generation: g, index }
                    if p == path && *g == generation && *index == i)
            });
            if asked {
                continue;
            }
            let request = Request::CodeLensResolve {
                path: path.to_path_buf(),
                generation,
                index: i,
            };
            self.lsp.request(path, "codeLens/resolve", raw, request);
        }
    }

    /// Lenses arrived (`None`: refused) for `revision`; dropped if the file
    /// changed meanwhile (the next sync asks again). Without a way to
    /// resolve them, those that come without a command are left out.
    pub(super) fn code_lens_came(&mut self, path: &Path, revision: u64, result: Option<&Value>) {
        let Some(index) = self.doc_index(path) else {
            return;
        };
        if self.workspace.docs()[index].buffer.revision() != revision {
            return;
        }
        let resolves = self
            .lsp
            .capability(path, "codeLensProvider")
            .is_some_and(|c| c["resolveProvider"] == true);
        let lenses = result
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|raw| CodeLens::from_server(raw.clone()))
            .filter(|lens| resolves || lens.command.is_some())
            .collect();
        self.workspace.docs_mut()[index].set_code_lenses(Some(revision), lenses);
        self.resolve_code_lenses(path);
    }

    /// A lens resolved (`None`: refused, left untitled).
    pub(super) fn code_lens_resolved(
        &mut self,
        path: &Path,
        generation: u64,
        index: usize,
        result: Option<&Value>,
    ) {
        let (Some(doc), Some(result)) = (self.doc_index(path), result) else {
            return;
        };
        self.workspace.docs_mut()[doc].resolve_code_lens(generation, index, result.clone());
    }

    /// `workspace/codeLens/refresh`: asks again for every file's lenses,
    /// keeping those shown meanwhile.
    pub(super) fn code_lenses_changed(&mut self) {
        self.prepared_language.clear();
        for ed in self.workspace.docs_mut() {
            if ed.code_lens_revision().is_some() {
                let lenses = ed.code_lenses().to_vec();
                ed.set_code_lenses(None, lenses);
            }
        }
    }

    /// Runs lens `index` of `path`: a runnable in a new terminal, a list of
    /// places in a peek, else the server's command.
    pub(super) fn run_code_lens(&mut self, path: &Path, index: usize) {
        let Some(doc) = self.doc_index(path) else {
            return;
        };
        let Some(lens) = self.workspace.docs()[doc].code_lenses().get(index).cloned() else {
            return;
        };
        let Some(command) = lens.command else {
            return;
        };
        let title = lens.title.unwrap_or_default();
        let arguments = command["arguments"].as_array().cloned().unwrap_or_default();
        match command["command"].as_str().unwrap_or_default() {
            // A lens to read, as `0 implementations`.
            "" => {}
            "rust-analyzer.runSingle" => match arguments.first().and_then(runnable_command) {
                Some((dir, line)) => self.run_in_new_terminal(&dir, &line),
                None => self.message = Some(format!("{title}: nothing to run")),
            },
            "rust-analyzer.debugSingle" => match arguments.first() {
                Some(runnable) => self.debug_runnable(&runnable.clone()),
                None => self.message = Some(format!("{title}: nothing to debug")),
            },
            "rust-analyzer.showReferences" => {
                let places = arguments.get(2).cloned().unwrap_or(json!([]));
                let encoding = self.lsp.encoding(path);
                self.focus = super::Focus::Editor;
                self.peek_locations(
                    PeekKind::References,
                    path.to_path_buf(),
                    lens.line,
                    &places,
                    encoding,
                );
            }
            name => {
                let offered = self
                    .lsp
                    .capability(path, "executeCommandProvider")
                    .and_then(|c| c["commands"].as_array())
                    .is_some_and(|commands| commands.iter().any(|c| c == name));
                if !offered {
                    self.message = Some(format!("{title}: {name} is not supported"));
                    return;
                }
                let params = json!({"command": name, "arguments": arguments});
                let request = Request::ExecuteCommand { title };
                self.lsp
                    .request(path, "workspace/executeCommand", params, request);
            }
        }
    }

    /// Types `line` into a new shell in `dir`, the panel shown; the editor
    /// keeps focus.
    fn run_in_new_terminal(&mut self, dir: &Path, line: &str) {
        if !self.start_shell(dir) {
            return;
        }
        if let Some(shell) = self.panel.active_mut() {
            shell.write(format!("{line}\r").as_bytes());
        }
        self.panel.problems = false;
        self.panel.console = false;
    }

    /// Show CodeLens Commands for Current Line: the cursor line's lenses to
    /// pick from.
    pub(super) fn show_code_lens_commands(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
            return;
        };
        let line = ed.cursor().line;
        let items: Vec<Item> = ed
            .code_lenses()
            .iter()
            .enumerate()
            .filter(|(_, lens)| lens.line == line && lens.command.is_some())
            .map(|(index, lens)| Item {
                label: lens.title.clone().unwrap_or_default(),
                label_hits: Vec::new(),
                description: String::new(),
                description_hits: Vec::new(),
                key: String::new(),
                target: Target::CodeLens {
                    path: path.clone(),
                    index,
                },
            })
            .collect();
        if items.is_empty() {
            self.message = Some("No CodeLens commands on this line".into());
            return;
        }
        self.prompt = None;
        self.quick = Some(QuickOpen::list(
            self.workspace.root(),
            "Select a command",
            items,
        ));
    }
}

/// A rust-analyzer runnable as a folder and a shell line: `cargo` (or its
/// `overrideCargo`) with its cargo arguments, then `--` and the test binary's
/// own; or a `shell` runnable's program and arguments.
pub fn runnable_command(runnable: &Value) -> Option<(PathBuf, String)> {
    let args = &runnable["args"];
    let texts = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    };
    let dir = args["cwd"]
        .as_str()
        .or(args["workspaceRoot"].as_str())
        .map(PathBuf::from)?;
    let mut words = match runnable["kind"].as_str()? {
        "cargo" => {
            let cargo = args["overrideCargo"]
                .as_str()
                .unwrap_or("cargo")
                .to_string();
            let mut words = vec![cargo];
            words.extend(texts(&args["cargoArgs"]));
            let after = texts(&args["executableArgs"]);
            if !after.is_empty() {
                words.push("--".into());
                words.extend(after);
            }
            words
        }
        "shell" => {
            let mut words = vec![args["program"].as_str()?.to_string()];
            words.extend(texts(&args["args"]));
            words
        }
        _ => return None,
    };
    let quoted: Vec<String> = words.drain(..).map(|word| shell_quote(&word)).collect();
    Some((dir, quoted.join(" ")))
}

/// `word` as one shell word: bare if plain, else quoted, in single quotes
/// for a POSIX shell, in double quotes on Windows (cmd.exe passes single
/// quotes on to the program).
fn shell_quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@+,%".contains(c));
    match (plain, cfg!(windows)) {
        (true, _) => word.to_string(),
        (false, true) => format!("\"{}\"", word.replace('"', "\\\"")),
        (false, false) => format!("'{}'", word.replace('\'', r"'\''")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runnables_become_shell_lines() {
        let test = json!({"kind": "cargo", "args": {
            "cwd": "/w", "workspaceRoot": "/w", "overrideCargo": null,
            "cargoArgs": ["test", "--package", "p", "--bin", "p"],
            "executableArgs": ["tests::it_works", "--exact", "--show-output"],
        }});
        assert_eq!(
            runnable_command(&test),
            Some((
                PathBuf::from("/w"),
                "cargo test --package p --bin p -- tests::it_works --exact --show-output".into()
            ))
        );
        let run = json!({"kind": "cargo", "args": {
            "workspaceRoot": "/w", "overrideCargo": "my cargo",
            "cargoArgs": ["run", "--bin", "it's"], "executableArgs": [],
        }});
        let quoted = match cfg!(windows) {
            true => r#""my cargo" run --bin "it's""#,
            false => r"'my cargo' run --bin 'it'\''s'",
        };
        assert_eq!(runnable_command(&run).unwrap().1, quoted);
        let shell =
            json!({"kind": "shell", "args": {"cwd": "/w", "program": "make", "args": ["all"]}});
        assert_eq!(runnable_command(&shell).unwrap().1, "make all");
        assert_eq!(
            runnable_command(&json!({"kind": "cargo", "args": {}})),
            None
        );
    }
}
