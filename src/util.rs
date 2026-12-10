use base64::Engine;
use ratatui::layout::Rect;
use std::time::Duration;

/// Copy text to the system clipboard, returning the backend that took it.
///
/// A native helper is tried first. OSC 52 is the portable path and the only one
/// that survives SSH, but the terminal never replies, so a sequence that is
/// dropped or truncated fails silently — that makes it the fallback rather than
/// the default.
pub fn copy_to_clipboard(text: &str) -> &'static str {
    const HELPERS: &[(&str, &[&str])] = &[
        ("wl-copy", &["--type", "text/plain"]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
        ("pbcopy", &[]),
    ];
    for (bin, args) in HELPERS {
        if run_helper(bin, args, text) {
            return bin;
        }
    }
    osc52_copy(text);
    "OSC 52"
}

fn run_helper(bin: &str, args: &[&str], text: &str) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let Ok(mut child) = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(text.as_bytes()).is_err() {
            let _ = child.wait();
            return false;
        }
    }
    // wl-copy forks a server to own the selection and the foreground process
    // exits immediately, so this does not block for the life of the clipboard.
    matches!(child.wait(), Ok(st) if st.success())
}

/// Copy via OSC 52 only. Kept separate so the terminal path can be forced.
pub fn osc52_copy(text: &str) {
    use std::io::Write;
    let b64 = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    let mut out = std::io::stdout();
    let _ = write!(out, "\x1b]52;c;{b64}\x07");
    let _ = out.flush();
}

/// Quote a PostgreSQL identifier only when necessary.
pub fn quote_ident(name: &str) -> String {
    let simple = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !name.chars().next().unwrap().is_ascii_digit();
    if simple {
        name.to_string()
    } else {
        format!("\"{}\"", name.replace('"', "\"\""))
    }
}

pub fn human_duration(d: Duration) -> String {
    let ms = d.as_millis();
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.2} s", d.as_secs_f64())
    } else {
        format!("{}m {}s", ms / 60_000, (ms % 60_000) / 1000)
    }
}

/// A centered rectangle of at most (w, h) inside `area`.
pub fn centered_rect(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    }
}

pub const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
