//! Island images from disk: cover art, avatars. Each file is decoded once,
//! scaled down to the most an island shows, and kept while it is in use
//! recently; crownplugind already checked that a plugin may show it.

use std::{cell::RefCell, collections::VecDeque, path::Path, time::SystemTime};

use crownplugin_render::ImageHandle;
use crownui::prelude::{Cx, Size};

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

thread_local! {
    static KEPT_IMAGES: RefCell<VecDeque<Kept>> = const { RefCell::new(VecDeque::new()) };
}

fn modified(path: &str) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

pub fn load(cx: &mut Cx, path: &str) -> Option<ImageHandle> {
    let stamp = modified(path);
    let found = KEPT_IMAGES.with_borrow_mut(|kept| {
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
    let decoded = decode(Path::new(path))?;
    let (width, height) = (decoded.width(), decoded.height());
    let id = cx.register_image(width, height, decoded.into_raw());
    let handle = ImageHandle {
        id,
        size: Size::new(width as f32, height as f32),
    };
    let evicted = KEPT_IMAGES.with_borrow_mut(|kept| {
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

fn decode(path: &Path) -> Option<image::RgbaImage> {
    let image = image::open(path)
        .inspect_err(|error| log::debug!("island image {}: {error}", path.display()))
        .ok()?;
    Some(image.thumbnail(MAX_SIDE, MAX_SIDE).into_rgba8())
}
