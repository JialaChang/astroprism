// Capsule volume slider, drawn with cairo: GTK3 CSS can't animate it smoothly
// (min-height relayouts every frame) or glow without seams and square clipping.
//
// The fill is the level and is never narrower than the speaker circle at its left
// end; clicking that circle toggles mute. Dragging swells the capsule with a spring
// and lights a soft glow, animated on the frame clock. Colours come from the
// matugen palette loaded in volume-popup.css.

use std::cell::Cell;
use std::f64::consts::{FRAC_PI_2, PI};
use std::rc::Rc;

use gdk::cairo::Context;
use gtk::prelude::*;

/// Resting and swollen capsule height.
const HEIGHT: f64 = 22.0;
const SWELL: f64 = 6.0;
/// Room around the capsule for the swell and glow, so neither is clipped.
pub(crate) const PAD: f64 = 14.0;
const GLOW_STEPS: u32 = 12;
const SWELL_MS: f64 = 420.0;
/// Percent per scroll notch.
const SCROLL_STEP: f64 = 0.01;
const ICON_SIZE: f64 = 13.0;
const ICON_MUTED: &str = "\u{f075f}";
const ICON: &str = "\u{f057e}";

/// Ease-out with overshoot, a spring without the physics.
fn ease_out_back(t: f64) -> f64 {
    let c = 1.5;
    1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
}

fn pill(cr: &Context, x: f64, y: f64, w: f64, h: f64) {
    let r = (h / 2.0).min(w / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, FRAC_PI_2);
    cr.arc(x + r, y + r, r, FRAC_PI_2, PI + FRAC_PI_2);
    cr.close_path();
}

#[derive(Clone)]
pub(crate) struct Capsule {
    pub area: gtk::DrawingArea,
    /// 0.0..=1.0
    value: Rc<Cell<f64>>,
    muted: Rc<Cell<bool>>,
    /// 0 at rest, 1 swollen; overshoots briefly either way.
    swell: Rc<Cell<f64>>,
    anim: Rc<Cell<Option<(i64, f64, f64)>>>,
    dragging: Rc<Cell<bool>>,
    hover: Rc<Cell<bool>>,
    hover_icon: Rc<Cell<bool>>,
    /// Press started on the speaker: a click there mutes rather than seeks.
    press_on_icon: Rc<Cell<bool>>,
    scroll_acc: Rc<Cell<f64>>,
}

impl Capsule {
    pub(crate) fn new() -> Self {
        let area = gtk::DrawingArea::new();
        area.set_size_request(-1, (HEIGHT + 2.0 * PAD) as i32);
        area.set_hexpand(true);
        area.style_context().add_class("capsule");
        area.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::POINTER_MOTION_MASK
                | gdk::EventMask::SCROLL_MASK
                | gdk::EventMask::SMOOTH_SCROLL_MASK
                | gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK,
        );
        let c = Capsule {
            area,
            value: Rc::new(Cell::new(0.0)),
            muted: Rc::new(Cell::new(false)),
            swell: Rc::new(Cell::new(0.0)),
            anim: Rc::new(Cell::new(None)),
            dragging: Rc::new(Cell::new(false)),
            hover: Rc::new(Cell::new(false)),
            hover_icon: Rc::new(Cell::new(false)),
            press_on_icon: Rc::new(Cell::new(false)),
            scroll_acc: Rc::new(Cell::new(0.0)),
        };
        let me = c.clone();
        c.area.connect_draw(move |_, cr| {
            me.draw(cr);
            glib::Propagation::Stop
        });
        c
    }

    pub(crate) fn value(&self) -> f64 {
        self.value.get()
    }

    pub(crate) fn dragging(&self) -> bool {
        self.dragging.get()
    }

    pub(crate) fn set_state(&self, value: f64, muted: bool) {
        self.value.set(value.clamp(0.0, 1.0));
        self.muted.set(muted);
        self.area.queue_draw();
    }

    /// Capsule rectangle at the current swell: grows evenly on all sides.
    fn rect(&self) -> (f64, f64, f64, f64) {
        let width = self.area.allocated_width() as f64;
        let height = self.area.allocated_height() as f64;
        let grow = SWELL * self.swell.get() / 2.0;
        let h = HEIGHT + 2.0 * grow;
        (PAD - grow, (height - h) / 2.0, width - 2.0 * PAD + 2.0 * grow, h)
    }

    /// Resting geometry for hit tests, so the target doesn't move under the pointer.
    fn rest_rect(&self) -> (f64, f64, f64) {
        let width = self.area.allocated_width() as f64;
        (PAD, width - 2.0 * PAD, HEIGHT)
    }

    fn on_icon(&self, x: f64, y: f64) -> bool {
        let (cx, _, h) = self.rest_rect();
        let cy = self.area.allocated_height() as f64 / 2.0;
        let (dx, dy) = (x - (cx + h / 2.0), y - cy);
        dx * dx + dy * dy <= (h / 2.0 + 2.0).powi(2)
    }

    /// Pointer x to level: the fill's end cap centre follows the pointer.
    fn value_at(&self, x: f64) -> f64 {
        let (cx, w, h) = self.rest_rect();
        ((x - cx - h / 2.0) / (w - h)).clamp(0.0, 1.0)
    }

    fn color(&self, name: &str) -> gdk::RGBA {
        self.area
            .style_context()
            .lookup_color(name)
            .unwrap_or_else(|| gdk::RGBA::new(0.8, 0.8, 1.0, 1.0))
    }

    fn draw(&self, cr: &Context) {
        let p = self.swell.get();
        let lit = p.clamp(0.0, 1.0);
        let (x, y, w, h) = self.rect();
        let fg = self.color("on_surface");
        let accent = if self.muted.get() {
            self.color("outline")
        } else {
            self.color("primary")
        };
        let fill_w = h + self.value.get() * (w - h);

        // Glow: the fill outline stacked outward with fading alpha.
        if lit > 0.0 {
            for i in (1..=GLOW_STEPS).rev() {
                let k = i as f64;
                let a = 0.06 * lit * (1.0 - k / (GLOW_STEPS as f64 + 1.0));
                cr.set_source_rgba(accent.red(), accent.green(), accent.blue(), a);
                pill(cr, x - k, y - k, fill_w + 2.0 * k, h + 2.0 * k);
                let _ = cr.fill();
            }
        }

        // Track: flat, with a light wash on hover or while held.
        let track = self.color("surface_container_highest");
        cr.set_source_rgba(track.red(), track.green(), track.blue(), 1.0);
        pill(cr, x, y, w, h);
        let _ = cr.fill();
        let wash = 0.05 * lit.max(if self.hover.get() { 1.0 } else { 0.0 });
        if wash > 0.0 {
            cr.set_source_rgba(fg.red(), fg.green(), fg.blue(), wash);
            pill(cr, x, y, w, h);
            let _ = cr.fill();
        }

        // Fill: flat accent
        cr.set_source_rgba(accent.red(), accent.green(), accent.blue(), 1.0);
        pill(cr, x, y, fill_w, h);
        let _ = cr.fill();

        // Speaker, centred in the fill's left circle
        let ink = if self.muted.get() {
            self.color("surface_container")
        } else {
            self.color("on_primary")
        };
        let ink_a = if self.hover_icon.get() { 0.65 } else { 1.0 };
        let layout = self.area.create_pango_layout(Some(if self.muted.get() {
            ICON_MUTED
        } else {
            ICON
        }));
        let mut font = gtk::pango::FontDescription::from_string("JetBrains Nerd Font");
        font.set_absolute_size((ICON_SIZE + 2.0 * lit) * gtk::pango::SCALE as f64);
        layout.set_font_description(Some(&font));
        let (_, logical) = layout.pixel_extents();
        cr.set_source_rgba(ink.red(), ink.green(), ink.blue(), ink_a);
        cr.move_to(
            x + h / 2.0 - logical.width() as f64 / 2.0,
            y + h / 2.0 - logical.height() as f64 / 2.0,
        );
        pangocairo::functions::show_layout(cr, &layout);
    }

    /// Spring the swell toward `target` on the frame clock.
    fn animate_to(&self, target: f64) {
        let Some(clock) = self.area.frame_clock() else {
            self.swell.set(target);
            self.area.queue_draw();
            return;
        };
        let start_running = self.anim.get().is_none();
        self.anim
            .set(Some((clock.frame_time(), self.swell.get(), target)));
        if !start_running {
            return;
        }
        let me = self.clone();
        self.area.add_tick_callback(move |area, clock| {
            let Some((t0, from, to)) = me.anim.get() else {
                return glib::ControlFlow::Break;
            };
            let t = ((clock.frame_time() - t0) as f64 / 1000.0 / SWELL_MS).min(1.0);
            me.swell.set(from + (to - from) * ease_out_back(t));
            area.queue_draw();
            if t >= 1.0 {
                me.anim.set(None);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    /// Wire input; `on_seek` gets each new level, `on_mute` a click on the speaker.
    pub(crate) fn connect(&self, on_seek: impl Fn(f64) + 'static, on_mute: impl Fn() + 'static) {
        let on_seek = Rc::new(on_seek);

        let me = self.clone();
        let seek = on_seek.clone();
        self.area.connect_button_press_event(move |_, ev| {
            if ev.button() != 1 || ev.event_type() != gdk::EventType::ButtonPress {
                return glib::Propagation::Proceed;
            }
            let (x, y) = ev.position();
            if me.on_icon(x, y) {
                me.press_on_icon.set(true);
                return glib::Propagation::Stop;
            }
            me.dragging.set(true);
            me.animate_to(1.0);
            let v = me.value_at(x);
            me.value.set(v);
            me.area.queue_draw();
            seek(v);
            glib::Propagation::Stop
        });

        let me = self.clone();
        self.area.connect_button_release_event(move |_, ev| {
            if ev.button() != 1 {
                return glib::Propagation::Proceed;
            }
            let (x, y) = ev.position();
            if me.press_on_icon.replace(false) && me.on_icon(x, y) {
                on_mute();
            }
            if me.dragging.replace(false) {
                me.animate_to(0.0);
            }
            glib::Propagation::Stop
        });

        let me = self.clone();
        let seek = on_seek.clone();
        self.area.connect_motion_notify_event(move |_, ev| {
            let (x, y) = ev.position();
            if me.dragging.get() {
                let v = me.value_at(x);
                if (v - me.value.get()).abs() > f64::EPSILON {
                    me.value.set(v);
                    seek(v);
                }
            }
            me.hover_icon.set(!me.dragging.get() && me.on_icon(x, y));
            me.area.queue_draw();
            glib::Propagation::Proceed
        });

        let me = self.clone();
        self.area.connect_enter_notify_event(move |_, _| {
            me.hover.set(true);
            me.area.queue_draw();
            glib::Propagation::Proceed
        });
        let me = self.clone();
        self.area.connect_leave_notify_event(move |_, _| {
            me.hover.set(false);
            me.hover_icon.set(false);
            me.area.queue_draw();
            glib::Propagation::Proceed
        });

        // 1% per notch; touchpads send smooth deltas, summed into notches.
        let me = self.clone();
        self.area.connect_scroll_event(move |_, ev| {
            let steps = match ev.direction() {
                gdk::ScrollDirection::Up | gdk::ScrollDirection::Right => 1.0,
                gdk::ScrollDirection::Down | gdk::ScrollDirection::Left => -1.0,
                gdk::ScrollDirection::Smooth => {
                    let (dx, dy) = ev.delta();
                    let acc = me.scroll_acc.get() - dy + dx;
                    let whole = acc.trunc();
                    me.scroll_acc.set(acc - whole);
                    whole
                }
                _ => 0.0,
            };
            if steps != 0.0 {
                let v = (me.value.get() + steps * SCROLL_STEP).clamp(0.0, 1.0);
                // Snap to whole percents so wpctl and the label agree.
                let v = (v * 100.0).round() / 100.0;
                me.value.set(v);
                me.area.queue_draw();
                on_seek(v);
            }
            glib::Propagation::Stop
        });
    }
}
