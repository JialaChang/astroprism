// Popup window: sink name, percentage and the capsule slider, under the cursor.

use std::cell::Cell;
use std::rc::Rc;

use gtk::prelude::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use serde_json::Value;

use crate::audio;
use crate::capsule::{self, Capsule};

const HIDE_DELAY_MS: u64 = 3000;
const POPUP_WIDTH: i32 = 300;
const POPUP_TOP_MARGIN: i32 = 10;
/// Keeps the popup this far from the screen edges.
const EDGE_GAP: i32 = 8;
/// How long the drag has to settle before wpctl is called.
const SEND_DEBOUNCE_MS: u64 = 30;
/// Ignore change events this long after our own send, so they don't fight the drag.
const ECHO_GUARD_MS: u64 = 250;

/// Wayland layer-surface namespace; what compositor layer rules match on
const LAYER_NAMESPACE: &str = "volume-popup";

/// Transparent RGBA visual, so rounded corners render without a backdrop.
fn use_rgba_visual(window: &gtk::Window) {
    if let Some(visual) = WidgetExt::screen(window).and_then(|s| s.rgba_visual()) {
        window.set_visual(Some(&visual));
    }
}

/// True when the pointer left the popup, not just moved onto a child.
fn is_pointer_exit(ev: &gdk::EventCrossing) -> bool {
    ev.detail() != gdk::NotifyType::Inferior
}

fn hyprctl_json(what: &str) -> Option<Value> {
    let out = std::process::Command::new("hyprctl")
        .args([what, "-j"])
        .output()
        .ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

/// Left margin that centres the popup under the cursor, i.e. under the clicked module.
fn left_margin() -> Option<i32> {
    let cursor = hyprctl_json("cursorpos")?;
    let monitors = hyprctl_json("monitors")?;
    let mon = monitors.as_array()?.iter().find(|m| m["focused"].as_bool() == Some(true))?;
    let scale = mon["scale"].as_f64()?;
    let width = (mon["width"].as_f64()? / scale) as i32;
    let x = cursor["x"].as_f64()? as i32 - mon["x"].as_i64()? as i32;
    let max = (width - POPUP_WIDTH - EDGE_GAP).max(EDGE_GAP);
    Some((x - POPUP_WIDTH / 2).clamp(EDGE_GAP, max))
}

fn set_class(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    let ctx = widget.style_context();
    if on {
        ctx.add_class(class);
    } else {
        ctx.remove_class(class);
    }
}

#[derive(Clone)]
struct Widgets {
    window: gtk::Window,
    capsule: Capsule,
    pct: gtk::Label,
}

#[derive(Clone, Default)]
struct Shared {
    pending_send: Rc<Cell<Option<glib::SourceId>>>,
    /// When we last called wpctl, for the echo guard.
    last_send: Rc<Cell<Option<std::time::Instant>>>,
}

fn show_level(w: &Widgets, volume: f64, muted: bool) {
    w.pct.set_text(&format!("{}%", (volume * 100.0).round()));
    set_class(&w.window, "muted", muted);
}

fn refresh(w: &Widgets) {
    let Some(st) = audio::state() else {
        return;
    };
    w.capsule.set_state(st.volume.min(1.0), st.muted);
    show_level(w, st.volume, st.muted);
}

fn queue_send(w: &Widgets, shared: &Shared) {
    if let Some(id) = shared.pending_send.take() {
        id.remove();
    }
    let (w, s) = (w.clone(), shared.clone());
    let id = glib::source::timeout_add_local_once(
        std::time::Duration::from_millis(SEND_DEBOUNCE_MS),
        move || {
            s.pending_send.set(None);
            s.last_send.set(Some(std::time::Instant::now()));
            audio::set_volume(w.capsule.value());
        },
    );
    shared.pending_send.set(Some(id));
}

/// The window, plus the `pactl subscribe` child for the caller to kill on exit.
pub(crate) fn build_window() -> (gtk::Window, Option<std::process::Child>) {
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.init_layer_shell();
    window.set_namespace(LAYER_NAMESPACE);
    window.set_layer(Layer::Overlay);
    window.set_anchor(Edge::Top, true);
    // Without a cursor position, top-only anchoring centres it.
    if let Some(margin) = left_margin() {
        window.set_anchor(Edge::Left, true);
        window.set_layer_shell_margin(Edge::Left, margin);
    }
    window.set_layer_shell_margin(Edge::Top, POPUP_TOP_MARGIN);
    window.set_keyboard_mode(KeyboardMode::OnDemand);

    window.set_decorated(false);
    window.set_resizable(false);
    window.set_size_request(POPUP_WIDTH, -1);
    window.style_context().add_class("volume-popup");
    use_rgba_visual(&window);

    // The capsule draws its own padding (room for the swell and glow), so the box
    // margins are trimmed by that much and the header is inset to line up with it.
    let inset = 14 - capsule::PAD as i32;
    let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    outer.set_margin_top(14);
    outer.set_margin_bottom(inset.max(0));
    outer.set_margin_start(inset.max(0));
    outer.set_margin_end(inset.max(0));
    window.add(&outer);

    // Header: sink name, percentage
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    header.set_margin_start(capsule::PAD as i32);
    header.set_margin_end(capsule::PAD as i32);
    let sink = gtk::Label::new(Some(&audio::sink_name()));
    sink.style_context().add_class("sink");
    sink.set_xalign(0.0);
    sink.set_ellipsize(gtk::pango::EllipsizeMode::End);
    header.pack_start(&sink, true, true, 0);
    let pct = gtk::Label::new(None);
    pct.style_context().add_class("pct");
    header.pack_end(&pct, false, false, 0);
    outer.pack_start(&header, false, false, 0);

    let capsule = Capsule::new();
    outer.pack_start(&capsule.area, false, false, 0);

    let widgets = Widgets {
        window: window.clone(),
        capsule,
        pct,
    };
    let shared = Shared::default();

    {
        let (w, s) = (widgets.clone(), shared.clone());
        let w2 = widgets.clone();
        widgets.capsule.connect(
            move |v| {
                // Instant feedback; the wpctl call itself is debounced.
                show_level(&w, v, w.window.style_context().has_class("muted"));
                queue_send(&w, &s);
            },
            move || {
                audio::toggle_mute();
                refresh(&w2);
            },
        );
    }

    #[allow(deprecated)]
    let (tx, rx) = glib::MainContext::channel::<()>(glib::Priority::DEFAULT);
    let subscriber = audio::spawn_subscribe(tx);
    {
        let (w, s) = (widgets.clone(), shared.clone());
        rx.attach(None, move |_| {
            let echo = s
                .last_send
                .get()
                .is_some_and(|t| t.elapsed().as_millis() < ECHO_GUARD_MS as u128);
            // Mid-drag: the slider is ahead of the sink, leave it be.
            let pending = s.pending_send.take();
            let busy = pending.is_some() || w.capsule.dragging();
            s.pending_send.set(pending);
            if !echo && !busy {
                refresh(&w);
            }
            glib::ControlFlow::Continue
        });
    }

    window.connect_key_press_event(|_, ev| {
        if ev.keyval() == gdk::keys::constants::Escape {
            gtk::main_quit();
        }
        glib::Propagation::Proceed
    });

    let hide_timer: Rc<Cell<Option<glib::SourceId>>> = Rc::new(Cell::new(None));
    let start_hide_timer = {
        let hide_timer = hide_timer.clone();
        move || {
            if let Some(id) = hide_timer.take() {
                id.remove();
            }
            let id = glib::source::timeout_add_local_once(
                std::time::Duration::from_millis(HIDE_DELAY_MS),
                || gtk::main_quit(),
            );
            hide_timer.set(Some(id));
        }
    };
    {
        let hide_timer = hide_timer.clone();
        window.connect_enter_notify_event(move |_, _| {
            if let Some(id) = hide_timer.take() {
                id.remove();
            }
            glib::Propagation::Proceed
        });
    }
    {
        let start_hide_timer = start_hide_timer.clone();
        window.connect_leave_notify_event(move |_, ev| {
            if is_pointer_exit(ev) {
                start_hide_timer();
            }
            glib::Propagation::Proceed
        });
    }
    start_hide_timer();

    refresh(&widgets);
    (window, subscriber)
}
