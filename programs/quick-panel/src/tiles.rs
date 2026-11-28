// Tiles: every executable in TILES_DIR, sorted by file name.
// `<tile> status` prints {"icon","label","sub","active","close","extra"}; `<tile> toggle` acts.
// Optional "extra": {"icon","active"} adds a small button that runs `<tile> extra`.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const TILES_DIR: &str = "~/.config/waybar/quick-panel/tiles";

pub(crate) struct Status {
    pub icon: String,
    pub label: String,
    /// State line under the label, e.g. "On" or "Dark".
    pub sub: String,
    pub active: bool,
    /// Close the panel on click, e.g. for actions that restart waybar.
    pub close: bool,
    pub extra: Option<Extra>,
}

pub(crate) struct Extra {
    pub icon: String,
    pub active: bool,
}

impl Status {
    fn broken(path: &std::path::Path) -> Self {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        Status {
            icon: "?".into(),
            label: name.unwrap_or_default(),
            sub: "broken".into(),
            active: false,
            close: false,
            extra: None,
        }
    }
}

pub(crate) fn list() -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(crate::expand_home(TILES_DIR)) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            std::fs::metadata(p)
                .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        })
        .collect();
    paths.sort();
    paths
}

/// A broken script shows as a "?" tile rather than taking the panel down.
pub(crate) fn status(path: &std::path::Path) -> Status {
    let Ok(out) = Command::new(path).arg("status").stderr(Stdio::null()).output() else {
        return Status::broken(path);
    };
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else {
        return Status::broken(path);
    };
    let text = |key: &str| json.get(key).and_then(|v| v.as_str()).map(str::to_string);
    let flag = |key: &str| json.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
    Status {
        icon: text("icon").unwrap_or_else(|| "?".into()),
        label: text("label").unwrap_or_default(),
        sub: text("sub").unwrap_or_default(),
        active: flag("active"),
        close: flag("close"),
        extra: json.get("extra").and_then(|e| {
            Some(Extra {
                icon: e.get("icon")?.as_str()?.to_string(),
                active: e.get("active").and_then(|v| v.as_bool()).unwrap_or(false),
            })
        }),
    }
}

/// Runs `<tile> <action>` without blocking; `done` fires once it exits.
pub(crate) fn run(path: &std::path::Path, action: &str, done: impl FnOnce() + 'static) {
    let child = Command::new(path)
        .arg(action)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(child) = child else {
        done();
        return;
    };
    let mut done = Some(done);
    glib::child_watch_add_local(glib::Pid(child.id() as i32), move |_, _| {
        if let Some(done) = done.take() {
            done();
        }
    });
}

/// Own session, so it outlives the panel and waybar restarts.
pub(crate) fn toggle_detached(path: &std::path::Path) {
    spawn_detached(path.as_os_str(), &["toggle"]);
}

pub(crate) fn spawn_detached(program: &std::ffi::OsStr, args: &[&str]) {
    let _ = Command::new("setsid")
        .arg("-f")
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}
