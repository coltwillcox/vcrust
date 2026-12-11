//! Opens a URL with the system's handler: `xdg-open`, `open` on macOS,
//! Windows' URL handler. No shell in between, so nothing in the URL runs.

use std::io;

/// Starts the handler for `url` and leaves it running.
#[cfg(not(test))]
pub fn open(url: &str) -> io::Result<()> {
    use std::process::{Command, Stdio};

    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(url);
        command
    };
    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", url]);
        command
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Reaped when it is done.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Tests open nothing: what would open is noted instead.
#[cfg(test)]
pub fn open(url: &str) -> io::Result<()> {
    OPENED.with(|opened| opened.borrow_mut().push(url.to_owned()));
    Ok(())
}

#[cfg(test)]
thread_local! {
    pub static OPENED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}
