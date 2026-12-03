//! The color of an activity's app: the one the app gave, or else the hue
//! most of its icon is drawn in.

use std::{cell::RefCell, collections::HashMap, path::Path, sync::Arc, time::SystemTime};

use crownui::prelude::Color;
use image::RgbaImage;

use super::images;
use crownbar_integrations::live::Activity;

/// The size an icon is drawn at to find its color.
const SAMPLE_SIDE: u32 = 32;
/// Hues are counted in this many equal slices of the color wheel.
const HUE_SLICES: usize = 24;
/// A pixel this transparent, or this close to grey, has no say in the color.
const MIN_ALPHA: f32 = 0.5;
const MIN_CHROMA: f32 = 0.15;
/// The strongest hue must cover this share of the icon, or the icon is grey
/// and gives no color.
const MIN_HUE_SHARE: f32 = 0.04;

/// An icon's color, with the change time of the file it was found in.
#[derive(Clone, Copy)]
struct KnownColor {
    modified: Option<SystemTime>,
    color: Option<Color>,
}

thread_local! {
    static ICON_COLORS: RefCell<HashMap<Arc<str>, KnownColor>> = RefCell::default();
}

/// The color `activity`'s capsule is painted in, if its app has one.
pub fn of(activity: &Activity) -> Option<Color> {
    let app = &activity.app;
    match app.color {
        Some(rgb) => Some(from_rgb(rgb)),
        None => app.icon.as_ref().and_then(icon_color),
    }
}

fn from_rgb(rgb: u32) -> Color {
    let [_, red, green, blue] = rgb.to_be_bytes();
    Color::from_rgba8(red, green, blue, u8::MAX)
}

/// The color of the icon at `path`, found again when the file changes or
/// appears.
fn icon_color(path: &Arc<str>) -> Option<Color> {
    let modified = images::modified(path);
    let known = ICON_COLORS.with_borrow(|colors| colors.get(path).copied());
    if let Some(known) = known.filter(|known| known.modified == modified) {
        return known.color;
    }
    let color =
        images::decode(Path::new(path.as_ref()), SAMPLE_SIDE).and_then(|icon| main_hue(&icon));
    ICON_COLORS
        .with_borrow_mut(|colors| colors.insert(path.clone(), KnownColor { modified, color }));
    color
}

/// Ink a slice of the color wheel has gathered: its weight, and the sum of
/// its pixels' channels by that weight.
#[derive(Clone, Copy, Default)]
struct Slice {
    weight: f32,
    channels: [f32; 3],
}

/// The mean color of the pixels in the hue that has the most vivid ink. A
/// mean over every hue would turn a many-colored icon brown.
fn main_hue(icon: &RgbaImage) -> Option<Color> {
    let mut slices = [Slice::default(); HUE_SLICES];
    for pixel in icon.pixels() {
        let [red, green, blue, alpha] = pixel.0.map(|channel| f32::from(channel) / 255.0);
        let brightest = red.max(green).max(blue);
        let chroma = brightest - red.min(green).min(blue);
        if alpha < MIN_ALPHA || chroma < MIN_CHROMA {
            continue;
        }
        let slice = &mut slices[hue_slice(red, green, blue, brightest, chroma)];
        let weight = chroma * alpha;
        slice.weight += weight;
        for (sum, channel) in slice.channels.iter_mut().zip([red, green, blue]) {
            *sum += channel * weight;
        }
    }
    let strongest = slices
        .iter()
        .max_by(|first, second| first.weight.total_cmp(&second.weight))?;
    let pixels = (icon.width() * icon.height()).max(1) as f32;
    if strongest.weight < MIN_HUE_SHARE * pixels {
        return None;
    }
    let [red, green, blue] = strongest.channels.map(|sum| sum / strongest.weight);
    Some(Color::new(red, green, blue, 1.0))
}

fn hue_slice(red: f32, green: f32, blue: f32, brightest: f32, chroma: f32) -> usize {
    let sextant = if brightest == red {
        ((green - blue) / chroma).rem_euclid(6.0)
    } else if brightest == green {
        (blue - red) / chroma + 2.0
    } else {
        (red - green) / chroma + 4.0
    };
    ((sextant / 6.0 * HUE_SLICES as f32) as usize).min(HUE_SLICES - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icon(pixels: &[([u8; 4], u32)]) -> RgbaImage {
        let mut icon = RgbaImage::new(10, 10);
        let mut colors = pixels
            .iter()
            .flat_map(|&(color, count)| std::iter::repeat_n(color, count as usize));
        for pixel in icon.pixels_mut() {
            *pixel = image::Rgba(colors.next().unwrap_or([0, 0, 0, 0]));
        }
        icon
    }

    #[test]
    fn the_icon_s_main_hue_wins_over_its_accents() {
        let green = [0x1D, 0xB9, 0x54, 0xFF];
        let red = [0xE0, 0x20, 0x20, 0xFF];
        let found = main_hue(&icon(&[(green, 50), (red, 10)])).map(Color::to_rgba8);
        assert_eq!(found, Some(green));
    }

    #[test]
    fn a_grey_icon_gives_no_color() {
        let grey = [0x80, 0x80, 0x80, 0xFF];
        assert_eq!(main_hue(&icon(&[(grey, 100)])), None);
    }

    #[test]
    fn a_changed_icon_gives_its_new_color() -> Result<(), Box<dyn std::error::Error>> {
        let directory = std::env::temp_dir().join(format!("crownbar-icon-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        let file = directory.join("app.png");
        let path: Arc<str> = Arc::from(file.to_str().ok_or("not UTF-8")?);
        assert_eq!(icon_color(&path), None);

        let green = [0x1D, 0xB9, 0x54, 0xFF];
        icon(&[(green, 100)]).save(&file)?;
        assert_eq!(icon_color(&path).map(Color::to_rgba8), Some(green));

        let red = [0xE0, 0x20, 0x20, 0xFF];
        icon(&[(red, 100)]).save(&file)?;
        let later = SystemTime::now() + std::time::Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&file)?
            .set_modified(later)?;
        assert_eq!(icon_color(&path).map(Color::to_rgba8), Some(red));
        std::fs::remove_dir_all(&directory)?;
        Ok(())
    }

    #[test]
    fn an_app_s_own_color_is_used_as_it_is() {
        assert_eq!(from_rgb(0xD9_77_57).to_rgba8(), [0xD9, 0x77, 0x57, 0xFF]);
    }
}
