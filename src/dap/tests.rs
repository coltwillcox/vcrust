use serde_json::Map;

use super::*;

#[test]
fn the_setting_turns_off_changes_and_adds_adapters() {
    let names = |configs: &[AdapterConfig]| -> Vec<String> {
        configs.iter().map(|c| c.name.clone()).collect()
    };
    let builtin = names(&configs(&Map::new()));
    assert!(builtin.contains(&"lldb-dap".to_string()));
    assert_eq!(
        builtin.contains(&"gdb".to_string()),
        !cfg!(target_os = "macos")
    );
    let settings = json!({
        "lldb-dap": false,
        "CodeLLDB": {"command": "/opt/codelldb", os_key(): {"args": ["--port", "{port}", "-v"]}},
        "mine": {"command": "my-dap", "args": ["--dap"], "env": {"A": "1"}},
        "empty": {"args": []},
    });
    let configs = configs(settings.as_object().unwrap());
    assert!(!names(&configs).contains(&"lldb-dap".to_string()));
    let codelldb = configs.iter().find(|c| c.name == "CodeLLDB").unwrap();
    assert_eq!(codelldb.command, "/opt/codelldb");
    assert_eq!(codelldb.args, ["--port", "{port}", "-v"], "this platform's");
    assert!(codelldb.over_tcp());
    let mine = configs.last().unwrap();
    assert_eq!(
        (
            mine.name.as_str(),
            mine.args.as_slice(),
            mine.env.as_slice()
        ),
        (
            "mine",
            &["--dap".to_string()][..],
            &[("A".into(), "1".into())][..]
        )
    );
    assert!(!mine.over_tcp());
    assert!(
        !names(&configs).contains(&"empty".to_string()),
        "no command"
    );
}

#[test]
fn adapters_are_found_on_the_path_then_where_they_install() {
    let dir = std::env::temp_dir().join(format!("vcrust-dap-locate-{}", std::process::id()));
    let (on_path, installed) = (dir.join("bin"), dir.join("llvm-18").join("bin"));
    std::fs::create_dir_all(&on_path).unwrap();
    std::fs::create_dir_all(&installed).unwrap();
    let name = if cfg!(windows) {
        "fake-dap.exe"
    } else {
        "fake-dap"
    };
    std::fs::write(installed.join(name), "").unwrap();
    let search = std::env::join_paths([&on_path]).unwrap();
    let extra = newest_first(&dir, "llvm-", "bin");
    assert_eq!(
        locate("fake-dap", Some(&search), &extra),
        Some(installed.join(name))
    );
    std::fs::write(on_path.join(name), "").unwrap();
    assert_eq!(
        locate("fake-dap", Some(&search), &extra),
        Some(on_path.join(name)),
        "the PATH first"
    );
    assert_eq!(locate("missing-dap", Some(&search), &extra), None);
    let full = on_path.join(name);
    assert_eq!(
        locate(&full.to_string_lossy(), None, &[]),
        Some(full.clone()),
        "a path as it is"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn install_folders_sort_newest_first() {
    let dir = std::env::temp_dir().join(format!("vcrust-dap-newest-{}", std::process::id()));
    for version in ["llvm-9", "llvm-18", "llvm-17", "other"] {
        std::fs::create_dir_all(dir.join(version)).unwrap();
    }
    let found: Vec<String> = newest_first(&dir, "llvm-", "bin")
        .iter()
        .map(|p| {
            p.parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(found, ["llvm-18", "llvm-17", "llvm-9"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The first adapter installed here answers: `cargo test -- --ignored
/// installed_adapter`, on each platform.
#[test]
#[ignore = "needs a debug adapter installed"]
fn installed_adapter_answers() {
    let all = found(&configs(&Map::new()));
    assert!(!all.is_empty(), "an adapter installed");
    for adapter in all {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut config = configs(&Map::new());
        config.retain(|c| c.name == adapter.config.name);
        let mut dap = Dap::new(std::env::temp_dir(), tx, config);
        let name = dap.check().expect("an adapter installed");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let event = rx.recv_timeout(left).expect("an answer in time");
            let AppEvent::Dap(generation, incoming) = event else {
                continue;
            };
            if let Some(update) = dap.on_message(generation, incoming).pop() {
                eprintln!("{name}: {update:?}");
                assert!(matches!(update, Update::Checked { .. }), "{update:?}");
                break;
            }
        }
    }
}

/// Each installed adapter debugs a Rust program: stops at a breakpoint,
/// shows its locals (a String and a Vec as Rust has them: the
/// formatters loaded), passes on its output, and runs it to its end.
/// `cargo test -- --ignored installed_adapter --nocapture`, on each
/// platform.
#[test]
#[ignore = "needs a debug adapter and rustc installed"]
fn installed_adapter_debugs_a_rust_program() {
    let dir = std::env::temp_dir().join(format!("vcrust-dap-debug-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    std::fs::write(
        &source,
        "fn main() {\n    let x = 41;\n    let name = String::from(\"vcrust\");\n    \
         let list = vec![1, 2, 3];\n    println!(\"hello {} {} {:?}\", x + 1, name, list);\n}\n",
    )
    .unwrap();
    let program = dir.join(if cfg!(windows) { "hello.exe" } else { "hello" });
    let built = std::process::Command::new("rustc")
        .args(["-g", "-o"])
        .arg(&program)
        .arg(&source)
        .status()
        .unwrap();
    assert!(built.success());
    let source = std::fs::canonicalize(&source).unwrap();
    let adapters: Vec<String> = found(&configs(&Map::new()))
        .into_iter()
        .map(|f| f.config.name)
        .collect();
    assert!(!adapters.is_empty(), "an adapter installed");
    for adapter in adapters {
        debug_rust_program(&dir, &program, &source, &adapter);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn debug_rust_program(dir: &Path, program: &Path, source: &Path, adapter: &str) {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut dap = Dap::new(dir.to_path_buf(), tx, configs(&Map::new()));
    let mut fields = Map::new();
    fields.insert("program".into(), Value::from(adapter_path(program)));
    fields.insert("cwd".into(), Value::from(adapter_path(dir)));
    // Its output here, to be read.
    fields.insert("console".into(), Value::from("internalConsole"));
    let plan = LaunchPlan {
        label: "hello".into(),
        adapter: Some(adapter.into()),
        request: "launch".into(),
        fields,
        rust: true,
        device: None,
    };
    let breakpoints = BTreeMap::from([(source.to_path_buf(), vec![Breakpoint::at(4)])]);
    let name = dap.start(plan, &breakpoints).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let mut output = String::new();
    let mut stopped = None;
    let mut locals: Option<Vec<(String, String)>> = None;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let event = rx.recv_timeout(left).expect("the end in time");
        let AppEvent::Dap(generation, incoming) = event else {
            continue;
        };
        for update in dap.on_message(generation, incoming) {
            if std::env::var_os("DAP_TRACE").is_some() {
                eprintln!("{name}: {update:?}");
            }
            match update {
                Update::Output { text, .. } => output.push_str(&text),
                // `println!` may be more than one place on its line.
                Update::Stopped { .. } if locals.is_some() => {
                    assert!(dap.resume());
                }
                Update::Stopped { frame, .. } => stopped = frame.map(|f| (f.path, f.line)),
                Update::Failed { why, .. } => panic!("{name}: {why}"),
                Update::Ended { exit_code, .. } => {
                    eprintln!("{name}: stopped at {stopped:?}, exited with {exit_code:?}");
                    eprintln!("{name}: locals {locals:?}");
                    assert_eq!(stopped, Some((Some(source.to_path_buf()), 4)), "{name}");
                    assert!(
                        output.contains("hello 42 vcrust [1, 2, 3]"),
                        "{name}: {output}"
                    );
                    let locals = locals.expect("the locals");
                    let value =
                        |n: &str| locals.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
                    assert_eq!(value("x").as_deref(), Some("41"), "{name}");
                    assert!(
                        value("name").is_some_and(|v| v.contains("vcrust")),
                        "{name}: a String as Rust has it: {locals:?}"
                    );
                    return;
                }
                _ => {}
            }
        }
        // Stopped: the first scope's variables, then on.
        if locals.is_none()
            && let Some(scope) = dap.scopes().and_then(|s| s.iter().find(|s| !s.expensive))
        {
            let reference = scope.reference;
            match dap.variables(reference) {
                Some(vars) => {
                    locals = Some(
                        vars.iter()
                            .map(|v| (v.name.clone(), v.value.clone()))
                            .collect(),
                    );
                    assert!(dap.resume());
                }
                None => dap.want_variables(reference),
            }
        }
    }
}

/// Each installed adapter stops a Rust program on its panic, at the
/// line that panicked: by its own panic filter, or `rust_panic`.
/// `cargo test -- --ignored installed_adapter --nocapture`.
#[test]
#[ignore = "needs a debug adapter and rustc installed"]
fn installed_adapter_stops_on_a_panic() {
    let dir = std::env::temp_dir().join(format!("vcrust-dap-panic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    std::fs::write(
        &source,
        "fn main() {\n    let x = 41;\n    if x > 40 {\n        panic!(\"boom {x}\");\n    }\n}\n",
    )
    .unwrap();
    let program = dir.join(if cfg!(windows) { "boom.exe" } else { "boom" });
    let built = std::process::Command::new("rustc")
        .args(["-g", "-o"])
        .arg(&program)
        .arg(&source)
        .status()
        .unwrap();
    assert!(built.success());
    let source = std::fs::canonicalize(&source).unwrap();
    for adapter in found(&configs(&Map::new())) {
        let adapter = adapter.config.name;
        let (tx, rx) = std::sync::mpsc::channel();
        let mut dap = Dap::new(dir.clone(), tx, configs(&Map::new()));
        let mut fields = Map::new();
        fields.insert("program".into(), Value::from(adapter_path(&program)));
        fields.insert("cwd".into(), Value::from(adapter_path(&dir)));
        fields.insert("console".into(), Value::from("internalConsole"));
        let plan = LaunchPlan {
            label: "boom".into(),
            adapter: Some(adapter.clone()),
            request: "launch".into(),
            fields,
            rust: true,
            device: None,
        };
        let name = dap.start(plan, &BTreeMap::new()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut stop = None;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let event = rx.recv_timeout(left).expect("the end in time");
            let AppEvent::Dap(generation, incoming) = event else {
                continue;
            };
            let mut done = false;
            for update in dap.on_message(generation, incoming) {
                if std::env::var_os("DAP_TRACE").is_some() {
                    eprintln!("{name}: {update:?}");
                }
                match update {
                    Update::Stopped {
                        reason,
                        description,
                        frame,
                    } => {
                        eprintln!(
                            "{name}: {reason} {description:?} {:?} entries {:?}",
                            frame.as_ref().map(|f| (&f.name, f.line)),
                            dap.exception_entries()
                        );
                        if stop.is_none() {
                            stop = Some((reason, frame.and_then(|f| f.path.zip(Some(f.line)))));
                        }
                        dap.stop();
                    }
                    Update::Failed { why, .. } => panic!("{name}: {why}"),
                    Update::Ended { .. } => done = true,
                    _ => {}
                }
            }
            if done {
                break;
            }
        }
        let (reason, place) = stop.unwrap_or_else(|| panic!("{name}: no stop"));
        assert!(
            matches!(reason.as_str(), "panic" | "exception"),
            "{name}: {reason}"
        );
        assert_eq!(place, Some((source.clone(), 3)), "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Each installed adapter lists another thread's frames, opened, and
/// chosen, that thread's are the ones shown.
/// `cargo test -- --ignored installed_adapter --nocapture`.
#[test]
#[ignore = "needs a debug adapter and rustc installed"]
fn installed_adapter_lists_another_threads_frames() {
    let dir = std::env::temp_dir().join(format!("vcrust-dap-threads-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    std::fs::write(
        &source,
        "fn main() {\n    let worker = std::thread::Builder::new().name(\"worker\".into())\n        \
         .spawn(|| std::thread::sleep(std::time::Duration::from_secs(30))).unwrap();\n    \
         std::thread::sleep(std::time::Duration::from_millis(300));\n    let x = 1;\n    \
         drop(worker);\n    println!(\"{x}\");\n}\n",
    )
    .unwrap();
    let program = dir.join(if cfg!(windows) {
        "threads.exe"
    } else {
        "threads"
    });
    let built = std::process::Command::new("rustc")
        .args(["-g", "-o"])
        .arg(&program)
        .arg(&source)
        .status()
        .unwrap();
    assert!(built.success());
    let source = std::fs::canonicalize(&source).unwrap();
    for adapter in found(&configs(&Map::new())) {
        let adapter = adapter.config.name;
        let (tx, rx) = std::sync::mpsc::channel();
        let mut dap = Dap::new(dir.clone(), tx, configs(&Map::new()));
        let mut fields = Map::new();
        fields.insert("program".into(), Value::from(adapter_path(&program)));
        fields.insert("cwd".into(), Value::from(adapter_path(&dir)));
        fields.insert("console".into(), Value::from("internalConsole"));
        let plan = LaunchPlan {
            label: "threads".into(),
            adapter: Some(adapter.clone()),
            request: "launch".into(),
            fields,
            rust: true,
            device: None,
        };
        let breakpoints = BTreeMap::from([(source.clone(), vec![Breakpoint::at(5)])]);
        let name = dap.start(plan, &breakpoints).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut other = None;
        let mut chosen = false;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let event = rx.recv_timeout(left).expect("an answer in time");
            let AppEvent::Dap(generation, incoming) = event else {
                continue;
            };
            for update in dap.on_message(generation, incoming) {
                if std::env::var_os("DAP_TRACE").is_some() {
                    eprintln!("{name}: {update:?} {:?}", dap.threads());
                }
                if let Update::Failed { why, .. } = update {
                    panic!("{name}: {why}");
                }
            }
            let (threads, focused, _) = dap.threads();
            if other.is_none()
                && dap.state() == Some(State::Stopped)
                && let Some(t) = threads.iter().find(|t| Some(t.id) != focused)
            {
                other = Some(t.id);
                dap.toggle_thread(t.id, true);
            }
            let Some(id) = other else { continue };
            match dap.thread_frames(id) {
                Some(Ok(frames)) if !chosen => {
                    let names: Vec<&str> = frames.iter().map(|f| f.name.as_str()).collect();
                    eprintln!("{name}: thread {id}: {names:?}");
                    assert!(!frames.is_empty(), "{name}");
                    assert!(dap.choose_thread_frame(id, 0), "{name}");
                    chosen = true;
                }
                Some(Err(why)) => panic!("{name}: {why}"),
                _ => {}
            }
            if chosen {
                match dap.scopes() {
                    Some(scopes) => {
                        let (_, focused, _) = dap.threads();
                        eprintln!("{name}: chosen {focused:?}, {} scopes", scopes.len());
                        assert_eq!(focused, Some(id), "{name}");
                        dap.stop();
                        break;
                    }
                    None => continue,
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Each installed adapter pages a long Vec: elements 100 to 199 asked
/// for, those come; one that does not count them sends them all.
/// `cargo test -- --ignored installed_adapter --nocapture`.
#[test]
#[ignore = "needs a debug adapter and rustc installed"]
fn installed_adapter_pages_a_long_vec() {
    let dir = std::env::temp_dir().join(format!("vcrust-dap-pages-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    std::fs::write(
        &source,
        "fn main() {\n    let list: Vec<u32> = (0..2500).map(|i| i * 2).collect();\n    \
         println!(\"{}\", list.len());\n}\n",
    )
    .unwrap();
    let program = dir.join(if cfg!(windows) { "pages.exe" } else { "pages" });
    let built = std::process::Command::new("rustc")
        .args(["-g", "-o"])
        .arg(&program)
        .arg(&source)
        .status()
        .unwrap();
    assert!(built.success());
    let source = std::fs::canonicalize(&source).unwrap();
    for adapter in found(&configs(&Map::new())) {
        let adapter = adapter.config.name;
        let (tx, rx) = std::sync::mpsc::channel();
        let mut dap = Dap::new(dir.clone(), tx, configs(&Map::new()));
        let mut fields = Map::new();
        fields.insert("program".into(), Value::from(adapter_path(&program)));
        fields.insert("cwd".into(), Value::from(adapter_path(&dir)));
        fields.insert("console".into(), Value::from("internalConsole"));
        let plan = LaunchPlan {
            label: "pages".into(),
            adapter: Some(adapter.clone()),
            request: "launch".into(),
            fields,
            rust: true,
            device: None,
        };
        let breakpoints = BTreeMap::from([(source.clone(), vec![Breakpoint::at(2)])]);
        let name = dap.start(plan, &breakpoints).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let AppEvent::Dap(generation, incoming) =
                rx.recv_timeout(left).expect("an answer in time")
            else {
                continue;
            };
            for update in dap.on_message(generation, incoming) {
                if let Update::Failed { why, .. } = update {
                    panic!("{name}: {why}");
                }
            }
            let Some(scope) = dap.scopes().and_then(|s| s.iter().find(|s| !s.expensive)) else {
                continue;
            };
            let reference = scope.reference;
            let Some(vars) = dap.variables(reference) else {
                dap.want_variables(reference);
                continue;
            };
            let list = vars
                .iter()
                .find(|v| v.name == "list")
                .expect("list")
                .clone();
            let which = match list.indexed {
                0 => Children::All,
                _ => Children::Indexed(100, 100),
            };
            let Some(children) = dap.children(list.reference, which) else {
                dap.want_children(list.reference, which);
                continue;
            };
            let names: Vec<(&str, &str)> = children
                .iter()
                .map(|v| (v.name.as_str(), v.value.as_str()))
                .collect();
            eprintln!(
                "{name}: indexed {} -> {} children, from {:?} to {:?}",
                list.indexed,
                names.len(),
                names.first(),
                names.last()
            );
            match which {
                Children::Indexed(..) => {
                    assert_eq!(names.len(), 100, "{name}");
                    assert_eq!(names[0], ("[100]", "200"), "{name}");
                    assert_eq!(names[99], ("[199]", "398"), "{name}");
                }
                _ => assert!(names.len() >= 2500, "{name}"),
            }
            dap.stop();
            break;
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Each installed adapter sets a local's value, read back after; gdb
/// a watch expression's too.
/// `cargo test -- --ignored installed_adapter --nocapture`.
#[test]
#[ignore = "needs a debug adapter and rustc installed"]
fn installed_adapter_sets_a_value() {
    let dir = std::env::temp_dir().join(format!("vcrust-dap-set-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.rs");
    std::fs::write(
        &source,
        "fn main() {\n    let mut x = 41;\n    x += 0;\n    println!(\"x is {x}\");\n}\n",
    )
    .unwrap();
    let program = dir.join(if cfg!(windows) { "set.exe" } else { "set" });
    let built = std::process::Command::new("rustc")
        .args(["-g", "--edition", "2021", "-o"])
        .arg(&program)
        .arg(&source)
        .status()
        .unwrap();
    assert!(built.success());
    let source = std::fs::canonicalize(&source).unwrap();
    for adapter in found(&configs(&Map::new())) {
        let adapter = adapter.config.name;
        let (tx, rx) = std::sync::mpsc::channel();
        let mut dap = Dap::new(dir.clone(), tx, configs(&Map::new()));
        let mut fields = Map::new();
        fields.insert("program".into(), Value::from(adapter_path(&program)));
        fields.insert("cwd".into(), Value::from(adapter_path(&dir)));
        fields.insert("console".into(), Value::from("internalConsole"));
        let plan = LaunchPlan {
            label: "set".into(),
            adapter: Some(adapter.clone()),
            request: "launch".into(),
            fields,
            rust: true,
            device: None,
        };
        let breakpoints = BTreeMap::from([(source.clone(), vec![Breakpoint::at(2)])]);
        let name = dap.start(plan, &breakpoints).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let (mut sent, mut output, mut set) = (false, String::new(), None);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let AppEvent::Dap(generation, incoming) =
                rx.recv_timeout(left).expect("an answer in time")
            else {
                continue;
            };
            let mut ended = false;
            for update in dap.on_message(generation, incoming) {
                match update {
                    Update::Failed { why, .. } => panic!("{name}: {why}"),
                    Update::ValueSet { result, .. } => {
                        set = Some(result.clone());
                        result.unwrap_or_else(|why| panic!("{name}: {why}"));
                    }
                    Update::Output { text, .. } => output.push_str(&text),
                    Update::Ended { .. } => ended = true,
                    _ => {}
                }
            }
            if ended {
                break;
            }
            let Some(scope) = dap.scopes().and_then(|s| s.iter().find(|s| !s.expensive)) else {
                continue;
            };
            let reference = scope.reference;
            let Some(vars) = dap.variables(reference) else {
                dap.want_variables(reference);
                continue;
            };
            let x = vars.iter().find(|v| v.name == "x").map(|v| v.value.clone());
            if !sent {
                let target = SetTarget::Variable {
                    parent: reference,
                    name: "x".into(),
                };
                dap.set_value(target, "99").unwrap();
                sent = true;
            } else if set.is_some() && x.is_some() {
                eprintln!("{name}: x read back as {x:?}");
                assert_eq!(x.as_deref(), Some("99"), "{name}");
                let watch = SetTarget::Watch("x".into());
                match dap.can_set(&watch) {
                    Ok(()) if set != Some(Ok("7".into())) => {
                        dap.set_value(watch, "7").unwrap();
                        set = None;
                        continue;
                    }
                    Ok(()) => {}
                    Err(why) => eprintln!("{name}: {why}"),
                }
                assert!(dap.resume());
            }
        }
        eprintln!("{name}: {}", output.trim());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn capabilities_name_the_breakpoints_taken() {
    let all = Capabilities::of(&json!({
        "supportsConditionalBreakpoints": true,
        "supportsHitConditionalBreakpoints": true,
        "supportsLogPoints": true,
    }));
    assert_eq!(all.breakpoints(), "conditions, hit counts, logpoints");
    assert_eq!(
        Capabilities::of(&json!({})).breakpoints(),
        "plain breakpoints only"
    );
}
