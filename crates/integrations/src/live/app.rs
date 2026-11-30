//! The app an activity belongs to: the icon its island leads with and the
//! color its capsule is painted in.

use std::sync::Arc;

use crate::util::app_icon;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct App {
    /// The app's icon as a file on disk.
    pub icon: Option<Arc<str>>,
    /// The app's own color as `0xRRGGBB`. Without one, the bar takes the
    /// color from the icon.
    pub color: Option<u32>,
}

impl App {
    /// The app with the desktop entry `desktop_id`, such as `spotify` or
    /// `org.gnome.Lollypop`, with the icon that entry names.
    pub fn from_desktop_entry(desktop_id: &str) -> Self {
        Self {
            icon: app_icon::find(desktop_id),
            color: None,
        }
    }
}
