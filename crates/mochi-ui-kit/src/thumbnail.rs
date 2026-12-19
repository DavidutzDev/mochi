//! Pictures drawn at the size they show, as QML's `Image` with
//! `sourceSize` and `asynchronous: true` did.
//!
//! `img(path)` decodes a picture at full size and uploads all of it to the
//! GPU: a 1920x1080 screenshot is 8 MB of texture for a 64 pixel row.
//! [`thumbnail`] reads and decodes the file on the background executor,
//! shrinks it there to the pixels its box needs on this window, and keeps
//! the result in one small app-wide cache. The cache outlives the views, so
//! a list that opens again draws its pictures at once, and it drops the
//! least recently drawn pictures past [`BUDGET`] bytes, from the GPU too.
//!
//! ```ignore
//! img(thumbnail(path, 64., 60.)).size_full().object_fit(ObjectFit::Cover)
//! ```
//!
//! The element keeps its own `object_fit`: a cover thumbnail keeps the
//! picture's proportions and covers the box, a contain one fits inside it.
//! Neither is ever larger than the picture.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, EntityId, Global, ImageCacheError, ImageSource, RenderImage, Window};
use image::{Frame, ImageDecoder as _, RgbaImage};

/// How the picture meets its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fit {
    /// Fills the box; the element crops it (`ObjectFit::Cover`).
    Cover,
    /// Fits inside the box (`ObjectFit::Contain`).
    Contain,
}

/// The most decoded pixels the cache keeps, in bytes.
pub const BUDGET: usize = 24 << 20;
/// The most pictures the cache keeps, failed ones included.
const MOST: usize = 1024;
/// How long a picture that failed waits before it is read again.
const RETRY: Duration = Duration::from_secs(2);

/// A picture file to draw in a box of `width` by `height` logical pixels.
#[derive(Clone, Debug)]
pub struct Thumbnail {
    path: Arc<Path>,
    width: f32,
    height: f32,
    fit: Fit,
    version: u64,
}

/// [`Thumbnail`] of `path` for a `width` by `height` box, covering it.
pub fn thumbnail(path: impl Into<PathBuf>, width: f32, height: f32) -> Thumbnail {
    Thumbnail {
        path: Arc::from(path.into()),
        width,
        height,
        fit: Fit::Cover,
        version: 0,
    }
}

impl Thumbnail {
    /// Fits inside the box instead of covering it.
    pub fn contain(mut self) -> Self {
        self.fit = Fit::Contain;
        self
    }

    /// Something that changes when the file's content does, such as its
    /// modification time, for a path that can be written again.
    pub fn version(mut self, version: u64) -> Self {
        self.version = version;
        self
    }
}

impl From<Thumbnail> for ImageSource {
    fn from(thumbnail: Thumbnail) -> Self {
        ImageSource::Custom(Arc::new(move |window, cx| {
            let scale = window.scale_factor();
            let key = Key {
                path: thumbnail.path.clone(),
                width: pixels(thumbnail.width, scale),
                height: pixels(thumbnail.height, scale),
                fit: thumbnail.fit,
                version: thumbnail.version,
            };
            load(key, window, cx)
        }))
    }
}

fn pixels(logical: f32, scale: f32) -> u32 {
    (logical * scale).ceil().clamp(1., 8192.) as u32
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    path: Arc<Path>,
    width: u32,
    height: u32,
    fit: Fit,
    version: u64,
}

type Loaded = Result<Arc<RenderImage>, ImageCacheError>;

enum State {
    /// Decoding; these views draw again when it's done.
    Loading(Vec<EntityId>),
    Ready(Loaded),
}

struct Entry {
    state: State,
    /// When decoding failed: a file still being written gets another try.
    failed_at: Option<Instant>,
    /// The cache's clock when a view last asked for it.
    used: u64,
    bytes: usize,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<Key, Entry>,
    bytes: usize,
    clock: u64,
}

impl Global for Cache {}

impl Cache {
    /// Takes out the least recently used ready pictures until the cache is
    /// within its budget, and returns them so their sprites can go too.
    fn evict(&mut self, budget: usize, most: usize) -> Vec<Arc<RenderImage>> {
        let mut gone = Vec::new();
        while self.bytes > budget || self.entries.len() > most {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| matches!(entry.state, State::Ready(_)))
                .min_by_key(|(_, entry)| entry.used)
                .map(|(key, _)| key.clone());
            let Some(key) = oldest else {
                break;
            };
            if let Some(entry) = self.entries.remove(&key) {
                self.bytes -= entry.bytes;
                if let State::Ready(Ok(image)) = entry.state {
                    gone.push(image);
                }
            }
        }
        gone
    }
}

fn load(key: Key, window: &mut Window, cx: &mut App) -> Option<Loaded> {
    let view = window.current_view();
    let cache = cx.default_global::<Cache>();
    cache.clock += 1;
    let clock = cache.clock;
    if let Some(entry) = cache.entries.get_mut(&key) {
        entry.used = clock;
        let retry = entry.failed_at.is_some_and(|at| at.elapsed() > RETRY);
        return match &mut entry.state {
            State::Ready(_) if retry => {
                entry.failed_at = None;
                entry.state = State::Loading(vec![view]);
                spawn(key, cx);
                None
            }
            State::Ready(loaded) => Some(loaded.clone()),
            State::Loading(views) => {
                if !views.contains(&view) {
                    views.push(view);
                }
                None
            }
        };
    }
    cache.entries.insert(
        key.clone(),
        Entry {
            state: State::Loading(vec![view]),
            failed_at: None,
            used: clock,
            bytes: 0,
        },
    );
    spawn(key, cx);
    None
}

/// Decodes `key` on the background executor.
fn spawn(key: Key, cx: &mut App) {
    let svg = cx.svg_renderer();
    let decoding = cx.background_executor().spawn({
        let key = key.clone();
        async move {
            decode(&key, |bytes| {
                svg.render_single_frame(bytes, 1.0)
                    .map_err(|error| error.to_string())
            })
        }
    });
    cx.spawn(async move |cx| {
        let loaded = decoding.await;
        cx.update(|cx| done(key, loaded, cx));
    })
    .detach();
}

/// Keeps a decoded picture and redraws the views that waited for it.
fn done(key: Key, loaded: Loaded, cx: &mut App) {
    if let Err(error) = &loaded {
        log::debug!("no thumbnail of {}: {error}", key.path.display());
    }
    let failed = loaded.is_err();
    let bytes = match &loaded {
        Ok(image) => image.as_bytes(0).map_or(0, <[u8]>::len),
        Err(_) => 0,
    };
    let cache = cx.default_global::<Cache>();
    let Some(entry) = cache.entries.get_mut(&key) else {
        return;
    };
    let views = match std::mem::replace(&mut entry.state, State::Ready(loaded)) {
        State::Loading(views) => views,
        State::Ready(_) => Vec::new(),
    };
    entry.failed_at = failed.then(Instant::now);
    entry.bytes = bytes;
    cache.bytes += bytes;
    // The picture just made counts as used now, so it isn't the one to go.
    cache.clock += 1;
    entry.used = cache.clock;
    let gone = cache.evict(BUDGET, MOST);
    for image in gone {
        cx.drop_image(image, None);
    }
    for view in views {
        cx.notify(view);
    }
}

/// Reads, decodes and shrinks the picture at `key`. `svg` renders an SVG
/// file's bytes as GPUI's own image loader does.
fn decode(key: &Key, svg: impl FnOnce(&[u8]) -> Result<Arc<RenderImage>, String>) -> Loaded {
    let other = |error: String| ImageCacheError::Other(Arc::new(anyhow::anyhow!(error)));
    let path = &key.path;
    let bytes = std::fs::read(path)
        .map_err(|error| other(format!("can't read {}: {error}", path.display())))?;
    let Ok(format) = image::guess_format(&bytes) else {
        return svg(&bytes).map_err(|error| other(format!("{}: {error}", path.display())));
    };
    let bad = |error: image::ImageError| other(format!("{}: {error}", path.display()));
    // As GPUI's own loader: turned the way its EXIF orientation says.
    let mut decoder = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format)
        .into_decoder()
        .map_err(bad)?;
    let orientation = decoder.orientation().map_err(bad)?;
    let mut picture = image::DynamicImage::from_decoder(decoder).map_err(bad)?;
    picture.apply_orientation(orientation);
    drop(bytes);
    let rgba = shrink(picture.into_rgba8(), key.width, key.height, key.fit);
    Ok(Arc::new(RenderImage::new([Frame::new(bgra(rgba))])))
}

/// The size `width` by `height` takes to cover or fit in the box, never
/// larger than it is.
pub fn fitted(width: u32, height: u32, box_width: u32, box_height: u32, fit: Fit) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (width, height);
    }
    let across = box_width as f64 / width as f64;
    let down = box_height as f64 / height as f64;
    let scale = match fit {
        Fit::Cover => across.max(down),
        Fit::Contain => across.min(down),
    }
    .min(1.);
    let size = |side: u32| ((side as f64 * scale).round() as u32).max(1);
    (size(width), size(height))
}

fn shrink(picture: RgbaImage, box_width: u32, box_height: u32, fit: Fit) -> RgbaImage {
    let (width, height) = picture.dimensions();
    let (to_width, to_height) = fitted(width, height, box_width, box_height, fit);
    if (to_width, to_height) == (width, height) {
        picture
    } else {
        image::imageops::thumbnail(&picture, to_width, to_height)
    }
}

/// GPUI draws BGRA.
fn bgra(mut picture: RgbaImage) -> RgbaImage {
    for pixel in picture.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screenshot_covers_a_row_picture() {
        assert_eq!(fitted(1920, 1080, 64, 60, Fit::Cover), (107, 60));
        assert_eq!(fitted(1920, 1080, 64, 60, Fit::Contain), (64, 36));
        assert_eq!(fitted(1080, 1920, 128, 120, Fit::Cover), (128, 228));
    }

    #[test]
    fn small_pictures_stay_their_size() {
        assert_eq!(fitted(32, 32, 64, 64, Fit::Cover), (32, 32));
        assert_eq!(fitted(0, 10, 64, 64, Fit::Cover), (0, 10));
        assert_eq!(fitted(4000, 1, 64, 64, Fit::Contain), (64, 1));
    }

    fn key(path: &str, width: u32) -> Key {
        Key {
            path: Arc::from(Path::new(path)),
            width,
            height: width,
            fit: Fit::Cover,
            version: 0,
        }
    }

    #[test]
    fn a_png_decodes_small_and_in_bgra() {
        let dir = std::env::temp_dir().join(format!("mochi-thumbnail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("red.png");
        RgbaImage::from_pixel(400, 200, image::Rgba([255, 0, 0, 255]))
            .save(&file)
            .unwrap();
        let image = decode(&key(file.to_str().unwrap(), 50), |_| Err("not svg".into())).unwrap();
        assert_eq!(image.size(0).width.0, 100);
        assert_eq!(image.size(0).height.0, 50);
        assert_eq!(&image.as_bytes(0).unwrap()[..4], &[0, 0, 255, 255]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_file_names_its_path() {
        let error = decode(
            &key("/nonexistent/mochi.png", 50),
            |_| Err("not svg".into()),
        )
        .err()
        .unwrap();
        assert!(error.to_string().contains("/nonexistent/mochi.png"));
    }

    #[test]
    fn the_least_recently_used_go_first() {
        let mut cache = Cache::default();
        for (index, name) in ["a", "b", "c"].into_iter().enumerate() {
            let image = Arc::new(RenderImage::new([Frame::new(RgbaImage::new(10, 10))]));
            cache.entries.insert(
                key(name, 10),
                Entry {
                    state: State::Ready(Ok(image)),
                    failed_at: None,
                    used: [3, 1, 2][index],
                    bytes: 400,
                },
            );
            cache.bytes += 400;
        }
        cache.entries.insert(
            key("loading", 10),
            Entry {
                state: State::Loading(Vec::new()),
                failed_at: None,
                used: 0,
                bytes: 0,
            },
        );
        let gone = cache.evict(800, MOST);
        assert_eq!(gone.len(), 1);
        assert!(!cache.entries.contains_key(&key("b", 10)));
        assert!(cache.entries.contains_key(&key("loading", 10)));
        assert_eq!(cache.bytes, 800);
        assert_eq!(cache.evict(0, MOST).len(), 2);
        assert_eq!(cache.entries.len(), 1);
    }
}
