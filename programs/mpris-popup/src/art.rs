// Cover art: fetching, decoding, scaling and rounding.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;

use gdk_pixbuf::Pixbuf;
use gtk::prelude::*;

const ART_SIZE: i32 = 84;
/// Corner rounding of the cover art, in pixels: rounder while playing
const ART_RADIUS_PAUSED: f64 = 12.0;
const ART_RADIUS_PLAYING: f64 = 28.0;
/// Radius morph, frame by frame; GTK3 CSS can't animate an image's clip.
const MORPH_MS: f64 = 400.0;
const MORPH_FRAME_MS: u64 = 16;

/// Ease-out with a slight overshoot, like the CSS cubic-bezier(0.34, 1.3, 0.64, 1).
fn ease_out_back(t: f64) -> f64 {
    let c = 1.2;
    1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
}

/// "No cover" sentinel; matches no URL, so the next refresh retries.
const ART_URL_NONE: &str = "\u{0}";

/// Scale+crop to fill a size x size square without distorting aspect ratio.
fn scale_cover(pixbuf: &Pixbuf, size: i32) -> Option<Pixbuf> {
    let (w, h) = (pixbuf.width(), pixbuf.height());
    if w == 0 || h == 0 {
        return None;
    }
    let scale = (size as f64 / w as f64).max(size as f64 / h as f64);
    let new_w = ((w as f64 * scale).round() as i32).max(size);
    let new_h = ((h as f64 * scale).round() as i32).max(size);
    let scaled = pixbuf.scale_simple(new_w, new_h, gdk_pixbuf::InterpType::Bilinear)?;
    let x = (new_w - size) / 2;
    let y = (new_h - size) / 2;
    Some(scaled.new_subpixbuf(x, y, size, size))
}

/// Round the corners in the pixbuf itself; GTK3 CSS can't clip a GtkImage.
fn round_pixbuf(pixbuf: &Pixbuf, radius: f64) -> Option<Pixbuf> {
    use gdk::cairo::{Context, Format, ImageSurface};
    use gdk::prelude::GdkContextExt;
    use std::f64::consts::{FRAC_PI_2, PI};

    let (w, h) = (pixbuf.width(), pixbuf.height());
    let surface = ImageSurface::create(Format::ARgb32, w, h).ok()?;
    let cr = Context::new(&surface).ok()?;
    let (w, h) = (w as f64, h as f64);
    let r = radius.min(w / 2.0).min(h / 2.0);

    cr.new_sub_path();
    cr.arc(w - r, r, r, -FRAC_PI_2, 0.0);
    cr.arc(w - r, h - r, r, 0.0, FRAC_PI_2);
    cr.arc(r, h - r, r, FRAC_PI_2, PI);
    cr.arc(r, r, r, PI, PI + FRAC_PI_2);
    cr.close_path();
    cr.clip();

    cr.set_source_pixbuf(pixbuf, 0.0, 0.0);
    cr.paint().ok()?;
    drop(cr);

    gdk::pixbuf_get_from_surface(&surface, 0, 0, w as i32, h as i32)
}

/// Compiled once; this runs on every refresh that finds no cover art.
static YOUTUBE_ID_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?:v=|youtu\.be/|embed/|shorts/)([A-Za-z0-9_-]{11})").unwrap()
});

pub(crate) fn youtube_thumbnail_url(page_url: &str) -> String {
    if page_url.is_empty() {
        return String::new();
    }
    match YOUTUBE_ID_RE.captures(page_url) {
        Some(caps) => format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", &caps[1]),
        None => String::new(),
    }
}

/// Cover URLs are untrusted: bound fetch time and size.
const ART_FETCH_TIMEOUT: Duration = Duration::from_secs(10);
const ART_MAX_BYTES: u64 = 5 * 1024 * 1024;

fn fetch_url(url: &str) -> Option<Vec<u8>> {
    // Built once: the timeout belongs to the agent, which also pools connections.
    static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(ART_FETCH_TIMEOUT))
            .build()
            .into()
    });

    AGENT
        .get(url)
        .header("User-Agent", "Mozilla/5.0")
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(ART_MAX_BYTES)
        .read_to_vec()
        .ok()
}

fn path_from_file_url(url: &str) -> String {
    let raw = url.strip_prefix("file://").unwrap_or(url);
    // Minimal percent-decoding; local mpris art paths rarely need more.
    let mut out = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&raw[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The cover image and its loading state.
#[derive(Clone)]
pub(crate) struct Art {
    image: gtk::Image,
    /// Cover being shown or fetched; skips re-fetches and stale downloads.
    url: Rc<RefCell<String>>,
    /// Downloaded cover bytes on their way back to the main thread.
    tx: glib::Sender<(String, Vec<u8>)>,
    /// Square, unrounded cover; rounded on every paint.
    cover: Rc<RefCell<Option<Pixbuf>>>,
    radius: Rc<Cell<f64>>,
    /// NaN until the first play state arrives, which then applies without animating.
    target: Rc<Cell<f64>>,
    morph: Rc<Cell<Option<glib::SourceId>>>,
}

impl Art {
    pub(crate) fn new() -> Self {
        let image = gtk::Image::new();
        image.set_size_request(ART_SIZE, ART_SIZE);
        image.set_valign(gtk::Align::Center);

        // Deprecated, but async channels need extra crates; revisit at glib 0.19+.
        #[allow(deprecated)]
        let (tx, rx) = glib::MainContext::channel::<(String, Vec<u8>)>(glib::Priority::DEFAULT);
        let art = Self {
            image,
            url: Rc::new(RefCell::new(ART_URL_NONE.to_string())),
            tx,
            cover: Rc::new(RefCell::new(None)),
            radius: Rc::new(Cell::new(ART_RADIUS_PAUSED)),
            target: Rc::new(Cell::new(f64::NAN)),
            morph: Rc::new(Cell::new(None)),
        };
        {
            let art = art.clone();
            rx.attach(None, move |(url, data)| {
                // Several downloads can be in flight; paint only the one still wanted.
                if *art.url.borrow() == url {
                    art.apply(&url, decode_art(&data));
                }
                glib::ControlFlow::Continue
            });
        }
        art
    }

    pub(crate) fn widget(&self) -> &gtk::Image {
        &self.image
    }

    pub(crate) fn set(&self, url: &str) {
        if *self.url.borrow() == url {
            return;
        }
        self.url.replace(url.to_string());

        if url.starts_with("http://") || url.starts_with("https://") {
            // Fetch on a thread; the old cover stays up meanwhile.
            let tx = self.tx.clone();
            let url = url.to_string();
            std::thread::spawn(move || {
                let data = fetch_url(&url).unwrap_or_default();
                let _ = tx.send((url, data));
            });
            return;
        }

        // Local files decode fast enough to stay on the main thread.
        let pixbuf = if url.starts_with("file://") {
            Pixbuf::from_file(path_from_file_url(url))
                .ok()
                .and_then(|raw| scale_cover(&raw, ART_SIZE))
        } else {
            None
        };
        self.apply(url, pixbuf);
    }

    /// Paint a cover that has finished loading, or fall back to the placeholder.
    fn apply(&self, url: &str, pixbuf: Option<Pixbuf>) {
        self.cover.replace(pixbuf);
        if self.paint() {
            return;
        }
        self.image
            .set_from_icon_name(Some("audio-x-generic-symbolic"), gtk::IconSize::Dialog);
        // Don't cache a failed download, so it retries next refresh.
        if !url.is_empty() {
            self.url.replace(ART_URL_NONE.to_string());
        }
    }

    /// Draw the cover at the current radius; false when there is none.
    fn paint(&self) -> bool {
        let cover = self.cover.borrow();
        let Some(p) = cover.as_ref() else {
            return false;
        };
        let rounded = round_pixbuf(p, self.radius.get());
        self.image.set_from_pixbuf(Some(rounded.as_ref().unwrap_or(p)));
        true
    }

    /// Morph the corner radius to match the play state.
    pub(crate) fn set_playing(&self, playing: bool) {
        let target = if playing { ART_RADIUS_PLAYING } else { ART_RADIUS_PAUSED };
        let first = self.target.get().is_nan();
        if self.target.get() == target {
            return;
        }
        self.target.set(target);
        if let Some(id) = self.morph.take() {
            id.remove();
        }
        if first {
            self.radius.set(target);
            self.paint();
            return;
        }

        let from = self.radius.get();
        let start = std::time::Instant::now();
        let art = self.clone();
        let id = glib::source::timeout_add_local(
            Duration::from_millis(MORPH_FRAME_MS),
            move || {
                let t = (start.elapsed().as_secs_f64() * 1000.0 / MORPH_MS).min(1.0);
                art.radius.set(from + (target - from) * ease_out_back(t));
                art.paint();
                if t >= 1.0 {
                    art.morph.set(None);
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            },
        );
        self.morph.set(Some(id));
    }
}

fn decode_art(data: &[u8]) -> Option<Pixbuf> {
    let loader = gdk_pixbuf::PixbufLoader::new();
    loader.write(data).ok()?;
    loader.close().ok()?;
    loader.pixbuf().and_then(|raw| scale_cover(&raw, ART_SIZE))
}
