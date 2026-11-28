// Panel window: a grid of tiles under the bar's Arch icon.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk::prelude::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::tiles;

const HIDE_DELAY_MS: u64 = 3000;
const COLUMNS: u32 = 2;
const POPUP_WIDTH: i32 = 380;
const POWERMENU: &str = "~/.config/rofi/applets/bin/powermenu.sh";
const POPUP_TOP_MARGIN: i32 = 10;
/// The Arch icon is the bar's leftmost module.
const POPUP_LEFT_MARGIN: i32 = 10;

/// Wayland layer-surface namespace; what compositor layer rules match on
const LAYER_NAMESPACE: &str = "quick-panel";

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

fn set_class(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    let ctx = widget.style_context();
    if on {
        ctx.add_class(class);
    } else {
        ctx.remove_class(class);
    }
}

#[derive(Clone)]
struct Tile {
    path: Rc<PathBuf>,
    /// The button with the extra button floating over its right end.
    root: gtk::Overlay,
    button: gtk::Button,
    extra: gtk::Button,
    icon: gtk::Label,
    label: gtk::Label,
    sub: gtk::Label,
    close: Rc<Cell<bool>>,
}

impl Tile {
    fn new(path: PathBuf) -> Self {
        let button = gtk::Button::new();
        button.set_relief(gtk::ReliefStyle::None);
        button.set_hexpand(true);
        button.style_context().add_class("tile");

        // Icon in a round bubble, then label over state, like M3 quick settings.
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let icon = gtk::Label::new(None);
        icon.style_context().add_class("icon");
        icon.set_valign(gtk::Align::Center);
        row.pack_start(&icon, false, false, 0);

        let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
        text.set_valign(gtk::Align::Center);
        let label = gtk::Label::new(None);
        label.style_context().add_class("label");
        label.set_xalign(0.0);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let sub = gtk::Label::new(None);
        sub.style_context().add_class("sub");
        sub.set_xalign(0.0);
        sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
        text.pack_start(&label, false, false, 0);
        text.pack_start(&sub, false, false, 0);
        row.pack_start(&text, true, true, 0);
        button.add(&row);

        let extra = gtk::Button::new();
        extra.set_relief(gtk::ReliefStyle::None);
        extra.set_halign(gtk::Align::End);
        extra.set_valign(gtk::Align::Center);
        extra.style_context().add_class("extra");
        // Visibility follows the status, not show_all().
        extra.set_no_show_all(true);

        let root = gtk::Overlay::new();
        root.add(&button);
        root.add_overlay(&extra);

        let tile = Tile {
            path: Rc::new(path),
            root,
            button,
            extra,
            icon,
            label,
            sub,
            close: Rc::new(Cell::new(false)),
        };
        tile.refresh();

        let t = tile.clone();
        tile.button.connect_clicked(move |_| t.clicked());
        let t = tile.clone();
        tile.extra.connect_clicked(move |_| t.run("extra"));
        tile
    }

    fn refresh(&self) {
        let s = tiles::status(&self.path);
        self.icon.set_text(&s.icon);
        self.label.set_text(&s.label);
        self.sub.set_text(&s.sub);
        self.sub.set_visible(!s.sub.is_empty());
        set_class(&self.button, "active", s.active);
        self.close.set(s.close);

        set_class(&self.button, "has-extra", s.extra.is_some());
        self.extra.set_visible(s.extra.is_some());
        if let Some(extra) = s.extra {
            self.extra.set_label(&extra.icon);
            set_class(&self.extra, "active", extra.active);
        }
    }

    fn clicked(&self) {
        if self.close.get() {
            tiles::toggle_detached(&self.path);
            gtk::main_quit();
            return;
        }
        self.run("toggle");
    }

    fn run(&self, action: &str) {
        // Ignore clicks while the last action is still running.
        if !self.root.is_sensitive() {
            return;
        }
        self.root.set_sensitive(false);
        set_class(&self.button, "busy", true);
        let t = self.clone();
        tiles::run(&self.path, action, move || {
            t.refresh();
            set_class(&t.button, "busy", false);
            t.root.set_sensitive(true);
        });
    }
}

fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// "up 3h 12m" from /proc/uptime.
fn uptime() -> String {
    let secs = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .unwrap_or(0.0) as u64;
    let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    match (d, h) {
        (0, 0) => format!("up {m}m"),
        (0, _) => format!("up {h}h {m}m"),
        _ => format!("up {d}d {h}h"),
    }
}

/// Arch mark, host and uptime, with a power button that opens the rofi powermenu.
fn build_header() -> gtk::Box {
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    header.style_context().add_class("header");

    let logo = gtk::Label::new(Some("\u{f08c7}"));
    logo.style_context().add_class("logo");
    header.pack_start(&logo, false, false, 0);

    let text = gtk::Box::new(gtk::Orientation::Vertical, 0);
    text.set_valign(gtk::Align::Center);
    let host = gtk::Label::new(Some(&hostname()));
    host.style_context().add_class("host");
    host.set_xalign(0.0);
    let up = gtk::Label::new(Some(&uptime()));
    up.style_context().add_class("uptime");
    up.set_xalign(0.0);
    text.pack_start(&host, false, false, 0);
    text.pack_start(&up, false, false, 0);
    header.pack_start(&text, true, true, 0);

    let power = gtk::Button::with_label("\u{f0425}");
    power.set_relief(gtk::ReliefStyle::None);
    power.set_valign(gtk::Align::Center);
    power.style_context().add_class("power");
    power.connect_clicked(|_| {
        tiles::spawn_detached(crate::expand_home(POWERMENU).as_ref(), &[]);
        gtk::main_quit();
    });
    header.pack_end(&power, false, false, 0);

    header
}

pub(crate) fn build_window() -> gtk::Window {
    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.init_layer_shell();
    window.set_namespace(LAYER_NAMESPACE);
    window.set_layer(Layer::Overlay);
    window.set_anchor(Edge::Top, true);
    window.set_anchor(Edge::Left, true);
    window.set_layer_shell_margin(Edge::Top, POPUP_TOP_MARGIN);
    window.set_layer_shell_margin(Edge::Left, POPUP_LEFT_MARGIN);
    // Keyboard only once clicked, so opening it doesn't steal focus.
    window.set_keyboard_mode(KeyboardMode::OnDemand);

    window.set_decorated(false);
    window.set_resizable(false);
    window.style_context().add_class("quick-panel");
    use_rgba_visual(&window);

    window.set_size_request(POPUP_WIDTH, -1);

    let outer = gtk::Box::new(gtk::Orientation::Vertical, 12);
    outer.set_margin_top(14);
    outer.set_margin_bottom(14);
    outer.set_margin_start(14);
    outer.set_margin_end(14);
    window.add(&outer);
    outer.pack_start(&build_header(), false, false, 0);

    let grid = gtk::FlowBox::new();
    grid.set_selection_mode(gtk::SelectionMode::None);
    grid.set_homogeneous(true);
    grid.set_min_children_per_line(COLUMNS);
    grid.set_max_children_per_line(COLUMNS);
    grid.set_row_spacing(8);
    grid.set_column_spacing(8);
    outer.pack_start(&grid, false, false, 0);

    let paths = tiles::list();
    if paths.is_empty() {
        let empty = gtk::Label::new(Some("No tiles"));
        empty.style_context().add_class("empty");
        grid.add(&empty);
    }
    for path in paths {
        let tile = Tile::new(path);
        grid.add(&tile.root);
    }
    // FlowBox children grab focus and draw a highlight; tiles are the targets.
    for child in grid.children() {
        child.set_can_focus(false);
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

    window
}
