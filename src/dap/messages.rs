//! Messages from the adapter: events, its requests and answers.

use super::*;

impl Dap {
    /// A message from session `generation`'s adapter; stale ones are dropped.
    pub fn on_message(&mut self, generation: u64, incoming: Incoming) -> Vec<Update> {
        let Some(session) = self.session.as_mut().filter(|s| s.generation == generation) else {
            return Vec::new();
        };
        let message = match incoming {
            Incoming::Message(message) => message,
            Incoming::Exited => {
                let answered = session.answered;
                let name = session.found.config.name.clone();
                let ended = session.end();
                self.session = None;
                if answered {
                    return ended.into_iter().collect();
                }
                let needs = match name.as_str() {
                    "gdb" => " (debugging needs gdb 14 or newer)",
                    _ => "",
                };
                return vec![Update::Failed {
                    why: format!("{name} exited before it answered{needs}"),
                    name,
                }];
            }
        };
        let mut updates = Vec::new();
        let drop_session = match message["type"].as_str() {
            Some("event") => {
                on_event(session, &mut self.known_filters, &message, &mut updates);
                false
            }
            Some("request") => {
                on_request(session, &message, &mut updates);
                false
            }
            Some("response") => on_response(
                session,
                &mut self.known_filters,
                &self.root,
                &message,
                &mut updates,
            ),
            _ => false,
        };
        if drop_session {
            self.session = None;
        }
        updates
    }
}

/// An event from the adapter.
fn on_event(
    session: &mut Session,
    known_filters: &mut Vec<ExceptionFilter>,
    message: &Value,
    updates: &mut Vec<Update>,
) {
    let body = &message["body"];
    match message["event"].as_str().unwrap_or_default() {
        "output" => {
            let text = body["output"].as_str().unwrap_or_default();
            let category = body["category"].as_str().unwrap_or("console");
            if session.banner.is_none() && category != "stderr" {
                session.banner = text
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map(String::from);
            }
            if matches!(session.purpose, Purpose::Debug(..)) && category != "telemetry" {
                updates.push(Update::Output {
                    category: category.to_string(),
                    text: text.to_string(),
                });
            }
        }
        // New filters (CodeLLDB's, once it knows the language).
        "capabilities" => {
            let changed = &body["capabilities"];
            if changed.get("exceptionBreakpointFilters").is_some() {
                session.capabilities.exception_filters =
                    Capabilities::of(changed).exception_filters;
                *known_filters = session.capabilities.exception_filters.clone();
                if session.configured {
                    session.send_exceptions();
                }
                updates.push(Update::Breakpoints);
            }
        }
        "initialized" if matches!(session.purpose, Purpose::Debug(..)) => {
            session.configured = true;
            let paths: Vec<PathBuf> = session.sent.keys().cloned().collect();
            for path in paths {
                session.send_breakpoints(&path);
            }
            session.send_exceptions();
            if session.capabilities.configuration_done {
                session.request("configurationDone", json!({}), Pending::ConfigurationDone);
            }
            if session.state == State::Starting {
                session.state = State::Running;
            }
        }
        "breakpoint" => {
            let changed = &body["breakpoint"];
            let id = changed["id"].as_i64();
            for placed in session.placed.values_mut().flatten() {
                if id.is_some() && placed.id == id {
                    placed.verified = changed["verified"] == true;
                    updates.push(Update::Breakpoints);
                }
            }
        }
        "thread" => {
            if body["reason"] == "started" && session.thread.is_none() {
                session.thread = body["threadId"].as_i64();
            }
            // Started or ended while stopped: asked again.
            if session.state == State::Stopped {
                session.request("threads", Value::Null, Pending::Threads);
            }
        }
        "stopped" => {
            session.state = State::Stopped;
            if let Some(thread) = body["threadId"].as_i64() {
                session.thread = Some(thread);
            }
            let mut reason = body["reason"].as_str().unwrap_or("pause").to_string();
            let hit = body["hitBreakpointIds"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if hit.iter().any(|id| {
                id.as_i64()
                    .is_some_and(|id| session.panic_ids.contains(&id))
            }) {
                reason = "panic".into();
            }
            session.description = ["description", "text"]
                .iter()
                .find_map(|k| body[k].as_str())
                .filter(|d| !d.is_empty() && !d.eq_ignore_ascii_case(&reason))
                .map(String::from);
            let thread = session.thread();
            session.frames.clear();
            session.stacks.clear();
            session.forget_values();
            session.request(
                "stackTrace",
                json!({"threadId": thread, "startFrame": 0, "levels": 20}),
                Pending::StackTrace,
            );
            session.request("threads", Value::Null, Pending::Threads);
            session.hit = Some(thread);
            let opened: Vec<i64> = session.opened.iter().copied().collect();
            for other in opened.into_iter().filter(|&t| t != thread) {
                session.ask_stack(other);
            }
            if reason == "exception" && session.capabilities.exception_info {
                let stop = session.stops;
                session.request(
                    "exceptionInfo",
                    json!({"threadId": thread}),
                    Pending::ExceptionInfo(stop),
                );
            }
            // Said with the frames, when they come.
            session.paused_on = Some(reason.clone());
            session.reason = Some(reason);
        }
        "continued" => {
            session.state = State::Running;
            session.frames.clear();
            session.stacks.clear();
            session.paused_on = None;
            session.description = None;
            session.forget_values();
            updates.push(Update::Continued);
        }
        "exited" => session.exit_code = body["exitCode"].as_i64(),
        "terminated" => {
            updates.extend(session.end());
            if session.state != State::Ending {
                session.state = State::Ending;
                session.request(
                    "disconnect",
                    json!({"terminateDebuggee": true}),
                    Pending::Disconnect,
                );
            }
        }
        _ => {}
    }
}

/// A request from the adapter: declined, but for running the program in a
/// terminal, once launching, which is the app's to do.
fn on_request(session: &mut Session, message: &Value, updates: &mut Vec<Update>) {
    if message["command"] == "runInTerminal"
        && session.launched
        && matches!(session.purpose, Purpose::Debug(..))
    {
        let arguments = &message["arguments"];
        let env = arguments["env"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, v)| (k.clone(), v.as_str().map(String::from)))
            .collect();
        updates.push(Update::RunInTerminal {
            seq: message["seq"].as_i64().unwrap_or(0),
            args: arguments["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(String::from))
                .collect(),
            cwd: arguments["cwd"].as_str().map(PathBuf::from),
            env,
            title: arguments["title"].as_str().map(String::from),
        });
    } else {
        session.decline(message);
    }
}

/// An answer to one of our requests; returns whether the session is over.
fn on_response(
    session: &mut Session,
    known_filters: &mut Vec<ExceptionFilter>,
    root: &Path,
    message: &Value,
    updates: &mut Vec<Update>,
) -> bool {
    let mut drop_session = false;
    let pending = message["request_seq"]
        .as_i64()
        .and_then(|seq| session.pending.remove(&seq));
    let ok = message["success"] == true;
    let why = message["message"]
        .as_str()
        .unwrap_or("no reason given")
        .to_string();
    match pending {
        Some(Pending::Initialize) => {
            session.answered = true;
            let name = session.found.config.name.clone();
            session.capabilities = Capabilities::of(&message["body"]);
            *known_filters = session.capabilities.exception_filters.clone();
            match (&session.purpose, ok) {
                (_, false) => {
                    updates.push(Update::Failed {
                        why: format!("{name} refused to start: {why}"),
                        name,
                    });
                    drop_session = true;
                }
                (Purpose::Check, true) => {
                    updates.push(Update::Checked {
                        name,
                        path: session.found.path.clone(),
                        banner: session.banner.clone(),
                        capabilities: session.capabilities.clone(),
                    });
                    // A check: let it go.
                    session.state = State::Ending;
                    session.request(
                        "disconnect",
                        json!({"terminateDebuggee": true}),
                        Pending::Disconnect,
                    );
                }
                (Purpose::Debug(plan, arguments), true) => {
                    let (request, arguments) = (plan.request.clone(), arguments.clone());
                    let (device, rust) = (plan.device.clone(), plan.rust);
                    updates.push(Update::Started {
                        label: plan.label.clone(),
                        adapter: name.clone(),
                    });
                    // gdb, before the program loads: Rust's pretty
                    // printers, as rust-gdb has them, and the
                    // program's terminal.
                    let mut commands = Vec::new();
                    if name == "gdb" && rust {
                        commands.extend(launch::rust_gdb_commands().unwrap_or_default());
                    }
                    if let Some(device) = device {
                        commands.push(format!("set inferior-tty {}", device.display()));
                    }
                    for command in commands {
                        session.request(
                            "evaluate",
                            json!({"expression": command, "context": "repl"}),
                            Pending::Control,
                        );
                    }
                    session.request(&request, arguments, Pending::Launch);
                    session.launched = true;
                }
            }
        }
        Some(Pending::Launch) if !ok => {
            updates.push(Update::Failed {
                name: session.found.config.name.clone(),
                why: format!("Cannot debug {}: {why}", session.label()),
            });
            session.ended = true;
            drop_session = true;
        }
        Some(Pending::SetBreakpoints(path)) => {
            let sent = session.sent.get(&path).cloned().unwrap_or_default();
            let answers = message["body"]["breakpoints"].as_array().cloned();
            let answers = answers.unwrap_or_default();
            let placed = sent
                .iter()
                .enumerate()
                .map(|(i, b)| Placed {
                    line: b.line,
                    id: answers.get(i).and_then(|a| a["id"].as_i64()),
                    verified: ok && answers.get(i).is_some_and(|a| a["verified"] == true),
                })
                .collect();
            session.placed.insert(path, placed);
            updates.push(Update::Breakpoints);
        }
        Some(Pending::StackTrace) => {
            session.frames = parse_frames(&message["body"]);
            // Asked again: lldb-dap's first list after a stop
            // lacks the threads started since the last.
            session.request("threads", Value::Null, Pending::Threads);
            let mut reason = session.reason.take().unwrap_or_else(|| "pause".into());
            // A panic hook's stop, where the adapter did not say
            // which breakpoint.
            if reason.contains("breakpoint")
                && session
                    .frames
                    .first()
                    .is_some_and(|f| f.name.contains(PANIC))
            {
                reason = "panic".into();
            }
            // What the adapter said names its breakpoint; the
            // panic's message is in the output.
            let names_breakpoint = |d: &str| d.to_lowercase().contains("breakpoint");
            if reason == "panic" && session.description.as_deref().is_some_and(names_breakpoint) {
                session.description = None;
            }
            session.paused_on = Some(reason.clone());
            let top = top_frame(&session.frames, root);
            session.selected = top.unwrap_or(0);
            session.ask_scopes();
            if session.state == State::Stopped {
                updates.push(Update::Stopped {
                    reason,
                    description: session.description.clone(),
                    frame: top.map(|i| session.frames[i].clone()),
                });
            }
        }
        Some(Pending::Scopes(frame, stop)) if stop == session.stops => {
            let chosen = session.frames.get(session.selected).map(|f| f.id);
            if chosen == Some(frame) {
                let scopes = message["body"]["scopes"].as_array().cloned();
                session.scopes = Some(
                    scopes
                        .unwrap_or_default()
                        .iter()
                        .map(|s| Scope {
                            name: s["name"].as_str().unwrap_or_default().to_string(),
                            reference: s["variablesReference"].as_i64().unwrap_or(0),
                            expensive: s["expensive"] == true,
                        })
                        .collect(),
                );
                updates.push(Update::Values);
            }
        }
        Some(Pending::Variables(reference, which, stop)) if stop == session.stops => {
            let list = message["body"]["variables"].as_array().cloned();
            let list = list
                .unwrap_or_default()
                .iter()
                .map(|v| Variable::of(v, "name", "value"))
                .collect();
            // gdb counts an array's elements but sends them all
            // for a page: kept whole, its pages taken from it.
            let list: Vec<Variable> = list;
            match which {
                Children::Indexed(_, count) if list.len() > count => {
                    session.variables.insert((reference, Children::All), list);
                }
                _ => {
                    session.variables.insert((reference, which), list);
                }
            }
            updates.push(Update::Values);
        }
        Some(Pending::Evaluate(expression, _, stop)) if stop == session.stops => {
            let value = match ok {
                true => {
                    let mut v = Variable::of(&message["body"], "", "result");
                    v.name = expression.clone();
                    Ok(v)
                }
                false => Err(why.clone()),
            };
            session.evaluated.insert(expression, value);
            updates.push(Update::Values);
        }
        Some(Pending::Hover(expression, stop)) if stop == session.stops => {
            let value = match ok {
                true => {
                    let mut v = Variable::of(&message["body"], "", "result");
                    v.name = expression.clone();
                    Ok(v)
                }
                false => Err(why.clone()),
            };
            updates.push(Update::Hovered { expression, value });
        }
        Some(Pending::Repl(expression)) => {
            let value = match ok {
                true => {
                    let mut v = Variable::of(&message["body"], "", "result");
                    v.name = expression.clone();
                    Ok(v)
                }
                false => Err(why.clone()),
            };
            updates.push(Update::Evaluated { expression, value });
        }
        Some(Pending::Completions(text)) if ok => {
            let targets = message["body"]["targets"].as_array().cloned();
            let items = targets
                .unwrap_or_default()
                .iter()
                .map(|t| {
                    let (start, length) =
                        completion_span(&text, t["start"].as_u64(), t["length"].as_u64());
                    Completion {
                        label: t["label"].as_str().unwrap_or_default().to_string(),
                        text: t["text"].as_str().map(String::from),
                        start,
                        length,
                    }
                })
                .collect();
            updates.push(Update::Completions { text, items });
        }
        Some(Pending::FunctionBreakpoints) => {
            session.panic_ids = message["body"]["breakpoints"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|b| b["id"].as_i64())
                .collect();
        }
        Some(Pending::ExceptionInfo(stop)) if ok && stop == session.stops => {
            let body = &message["body"];
            let description = ["description", "exceptionId"]
                .iter()
                .find_map(|k| body[k].as_str())
                .filter(|d| !d.is_empty())
                .map(String::from);
            if description.is_some() {
                session.description = description.clone();
                updates.push(Update::Exception { description });
            }
        }
        Some(Pending::ThreadStack(thread, stop)) if stop == session.stops => {
            let frames = match ok {
                true => Ok(parse_frames(&message["body"])),
                false => Err(message["message"]
                    .as_str()
                    .unwrap_or("Its frames could not be read")
                    .to_string()),
            };
            session.stacks.insert(thread, frames);
            updates.push(Update::Threads);
        }
        // Set: every value fetched again, as others may follow.
        Some(Pending::SetValue(name)) => {
            let result = match ok {
                true => Ok(message["body"]["value"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()),
                false => Err(why.clone()),
            };
            if ok && session.state == State::Stopped {
                session.forget_values();
                session.ask_scopes();
                updates.push(Update::Values);
            }
            updates.push(Update::ValueSet { name, result });
        }
        Some(Pending::Threads) if ok => {
            let threads = message["body"]["threads"].as_array().cloned();
            session.threads = threads
                .unwrap_or_default()
                .iter()
                .filter_map(|t| {
                    Some(Thread {
                        id: t["id"].as_i64()?,
                        name: t["name"].as_str().unwrap_or_default().to_string(),
                    })
                })
                .collect();
            updates.push(Update::Threads);
        }
        Some(Pending::Disconnect) => {
            updates.extend(session.end());
            drop_session = true;
        }
        _ => {}
    }
    drop_session
}

/// A completion target's `start` (1-based, as the columns we ask in) and
/// `length` in `text`, both counted in UTF-16 units, as chars. Without a
/// start, the length is taken as chars.
fn completion_span(
    text: &str,
    start: Option<u64>,
    length: Option<u64>,
) -> (Option<usize>, Option<usize>) {
    let chars_in = |units: usize| {
        let mut seen = 0;
        text.chars()
            .take_while(|c| {
                seen += c.len_utf16();
                seen <= units
            })
            .count()
    };
    let units = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
    let Some(start) = start.map(|s| units(s).saturating_sub(1)) else {
        return (None, length.map(units));
    };
    let from = chars_in(start);
    let length = length.map(|l| chars_in(start.saturating_add(units(l))) - from);
    (Some(from), length)
}

#[cfg(test)]
mod tests {
    use super::completion_span;

    #[test]
    fn completion_spans_count_utf16_units_as_chars() {
        // `😀` is two units, one char: `x.` starts at unit 4, char 3.
        let text = "😀 x.";
        assert_eq!(completion_span(text, Some(4), Some(2)), (Some(2), Some(2)));
        // Over the emoji: two units, one char.
        assert_eq!(completion_span(text, Some(1), Some(3)), (Some(0), Some(2)));
        assert_eq!(completion_span("ab", Some(1), Some(2)), (Some(0), Some(2)));
        assert_eq!(completion_span("ab", None, Some(2)), (None, Some(2)));
        assert_eq!(
            completion_span("ab", Some(9), Some(9)),
            (Some(2), Some(0)),
            "past the end"
        );
    }
}
