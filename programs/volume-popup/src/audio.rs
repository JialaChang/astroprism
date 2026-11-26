// Default sink: volume and mute via wpctl, change events via `pactl subscribe`.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

const SINK: &str = "@DEFAULT_AUDIO_SINK@";

pub(crate) struct State {
    /// 1.0 = 100%
    pub volume: f64,
    pub muted: bool,
}

fn wpctl(args: &[&str]) -> Option<String> {
    Command::new("wpctl")
        .args(args)
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Parses "Volume: 0.45 [MUTED]".
pub(crate) fn state() -> Option<State> {
    let out = wpctl(&["get-volume", SINK])?;
    let volume = out.split_whitespace().nth(1)?.parse().ok()?;
    Some(State {
        volume,
        muted: out.contains("[MUTED]"),
    })
}

/// "Built-in Audio Analog Stereo", from the sink's node.description.
pub(crate) fn sink_name() -> String {
    wpctl(&["inspect", SINK])
        .and_then(|out| {
            out.lines()
                .find(|l| l.contains("node.description"))
                .and_then(|l| l.split('"').nth(1))
                .map(str::to_string)
        })
        .unwrap_or_else(|| "Output".into())
}

/// Capped at 100%, same as the bar's scroll.
pub(crate) fn set_volume(volume: f64) {
    let v = format!("{:.2}", volume.clamp(0.0, 1.0));
    wpctl(&["set-volume", "-l", "1.0", SINK, &v]);
}

pub(crate) fn toggle_mute() {
    wpctl(&["set-mute", SINK, "toggle"]);
}

/// Watch `pactl subscribe` and ping `tx` on sink or server events; caller kills the child.
pub(crate) fn spawn_subscribe(tx: glib::Sender<()>) -> Option<Child> {
    let mut child = Command::new("pactl")
        .arg("subscribe")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            // "on sink #N" (not sink-input), or "on server" when the default sink changes.
            let relevant = line.contains("on sink #") || line.contains("on server");
            if relevant && tx.send(()).is_err() {
                break;
            }
        }
    });
    Some(child)
}
