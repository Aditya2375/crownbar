//! An app's icon file, from its desktop entry and the icon theme.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

/// The size the icon theme is asked for: twice the largest island mark, for
/// a 2× screen.
const ICON_SIZE: u16 = 128;

static GTK_THEME: LazyLock<Option<String>> = LazyLock::new(freedesktop_icons::default_theme_gtk);
/// Every desktop id looked up so far, found or not, so a source that
/// republishes never reads the disk again.
static FOUND: LazyLock<Mutex<HashMap<String, Option<Arc<str>>>>> = LazyLock::new(Mutex::default);

/// The icon file of the app with the desktop entry `desktop_id`. An id with
/// no entry is tried as an icon name.
pub fn find(desktop_id: &str) -> Option<Arc<str>> {
    let desktop_id = desktop_id.trim_end_matches(".desktop");
    if desktop_id.is_empty() {
        return None;
    }
    if let Ok(found) = FOUND.lock()
        && let Some(icon) = found.get(desktop_id)
    {
        return icon.clone();
    }
    let icon_name = desktop_entry(desktop_id)
        .and_then(|entry| icon_key(&entry))
        .unwrap_or_else(|| desktop_id.to_owned());
    let icon = lookup(&icon_name).and_then(|path| path.to_str().map(Arc::from));
    if let Ok(mut found) = FOUND.lock() {
        found.insert(desktop_id.to_owned(), icon.clone());
    }
    icon
}

/// The text of `<desktop_id>.desktop`, from the first data directory that has
/// it.
fn desktop_entry(desktop_id: &str) -> Option<String> {
    let file = format!("{desktop_id}.desktop");
    data_dirs()
        .into_iter()
        .find_map(|dir| std::fs::read_to_string(dir.join("applications").join(&file)).ok())
}

/// `$XDG_DATA_HOME`, then each of `$XDG_DATA_DIRS`, with the defaults the
/// specification gives.
fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share")));
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".to_owned());
    home.into_iter()
        .chain(system.split(':').map(PathBuf::from))
        .collect()
}

/// The `Icon` value of an entry's `[Desktop Entry]` group. Space around `=`
/// does not count.
fn icon_key(entry: &str) -> Option<String> {
    entry
        .lines()
        .map(str::trim)
        .skip_while(|line| *line != "[Desktop Entry]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find_map(|(key, value)| (key.trim() == "Icon").then_some(value))
        .map(|icon| icon.trim().to_owned())
        .filter(|icon| !icon.is_empty())
}

/// An absolute path as it is, a name through the GTK icon theme, falling back
/// to hicolor.
fn lookup(icon: &str) -> Option<PathBuf> {
    let path = Path::new(icon);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_owned());
    }
    let lookup = freedesktop_icons::lookup(icon)
        .with_size(ICON_SIZE)
        .with_cache();
    match GTK_THEME.as_deref() {
        Some(theme) => lookup.with_theme(theme).find(),
        None => lookup.find(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_comes_from_the_desktop_entry_group() {
        let entry = "[Desktop Entry]\nName=Spotify\nIcon=spotify-client\n\n[Desktop Action new]\nIcon=other\n";
        assert_eq!(icon_key(entry).as_deref(), Some("spotify-client"));
        let action_only = "[Desktop Action new]\nIcon=other\n[Desktop Entry]\nName=App\n";
        assert_eq!(icon_key(action_only), None);
        let spaced = "[Desktop Entry]\nName=App\nIcon = /opt/example/logo.svg\n";
        assert_eq!(icon_key(spaced).as_deref(), Some("/opt/example/logo.svg"));
        let other_key = "[Desktop Entry]\nIconTheme=other\n";
        assert_eq!(icon_key(other_key), None);
    }

    #[test]
    fn an_absolute_icon_must_exist() {
        assert_eq!(lookup("/nonexistent/icon.png"), None);
    }
}
