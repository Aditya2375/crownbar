//! Island images from disk: cover art, avatars, app icons. Each file is
//! decoded once, scaled down to the most an island shows, and kept while it
//! is in use recently; crownplugind already checked that a plugin may show it.
//!
//! An image is registered with one window, so each bar window keeps its own.

use std::{collections::VecDeque, path::Path, time::SystemTime};

use crownplugin_render::ImageHandle;
use crownui::prelude::{Cx, Size, Store};
use resvg::{tiny_skia, usvg};

/// The longest side an island image is kept at, in pixels: twice the largest
/// artwork, for a 2× screen.
const MAX_SIDE: u32 = 128;
/// How many decoded images stay registered.
const KEPT: usize = 16;

struct Kept {
    path: String,
    modified: Option<SystemTime>,
    handle: ImageHandle,
}

/// The images one window has registered, the most recently used first.
#[derive(Default)]
pub struct KeptImages(VecDeque<Kept>);

pub(super) fn modified(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

pub fn load(cx: &mut Cx, kept: Store<KeptImages>, path: &str) -> Option<ImageHandle> {
    let stamp = modified(path);
    let found = kept.update(cx, |KeptImages(kept)| {
        let index = kept
            .iter()
            .position(|held| held.path == path && held.modified == stamp)?;
        let held = kept.remove(index)?;
        let handle = held.handle;
        kept.push_front(held);
        Some(handle)
    });
    if found.is_some() {
        return found;
    }
    let decoded = decode(Path::new(path), MAX_SIDE)?;
    let (width, height) = (decoded.width(), decoded.height());
    let id = cx.register_image(width, height, decoded.into_raw());
    let handle = ImageHandle {
        id,
        size: Size::new(width as f32, height as f32),
    };
    let evicted = kept.update(cx, |KeptImages(kept)| {
        kept.push_front(Kept {
            path: path.to_owned(),
            modified: stamp,
            handle,
        });
        (kept.len() > KEPT).then(|| kept.pop_back()).flatten()
    });
    if let Some(evicted) = evicted {
        cx.release_image(evicted.handle.id);
    }
    Some(handle)
}

/// The image at `path`, no larger than `side` on its longest edge: a
/// picture scaled down, or an SVG drawn at that size.
pub fn decode(path: &Path, side: u32) -> Option<image::RgbaImage> {
    let is_svg = path
        .extension()
        .is_some_and(|extension| extension == "svg" || extension == "svgz");
    if is_svg {
        return rasterize(path, side);
    }
    let image = image::open(path)
        .inspect_err(|error| log::debug!("island image {}: {error}", path.display()))
        .ok()?;
    Some(image.thumbnail(side, side).into_rgba8())
}

/// An SVG drawn into a `side` × `side` square, centred, its aspect kept.
fn rasterize(path: &Path, side: u32) -> Option<image::RgbaImage> {
    let bytes = std::fs::read(path).ok()?;
    let tree = usvg::Tree::from_data(&bytes, &usvg::Options::default())
        .inspect_err(|error| log::debug!("island image {}: {error}", path.display()))
        .ok()?;
    let size = tree.size();
    let scale = side as f32 / size.width().max(size.height()).max(1.0);
    let offset_x = (side as f32 - size.width() * scale) / 2.0;
    let offset_y = (side as f32 - size.height() * scale) / 2.0;
    let mut pixmap = tiny_skia::Pixmap::new(side, side)?;
    let transform =
        tiny_skia::Transform::from_scale(scale, scale).post_translate(offset_x, offset_y);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let rgba = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let straight = pixel.demultiply();
            [
                straight.red(),
                straight.green(),
                straight.blue(),
                straight.alpha(),
            ]
        })
        .collect();
    image::RgbaImage::from_raw(side, side, rgba)
}
