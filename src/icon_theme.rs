//! Finds icon files by name in freedesktop icon themes, for tray items and
//! notifications. Each theme is indexed once, on first use, off the UI thread.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

use crate::event::IconData;

/// The size icons are wanted at; the nearest match wins, SVG beats bitmaps.
const WANTED: u32 = 64;

/// Name to every `(size, path)` found in one theme. Size 0 means scalable.
type Index = HashMap<String, Vec<(u32, PathBuf)>>;

fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join(".icons"));
        let data_home = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        dirs.push(data_home.join("icons"));
    }
    let data = env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    dirs.extend(
        data.split(':')
            .filter(|d| !d.is_empty())
            .map(|d| Path::new(d).join("icons")),
    );
    dirs
}

/// The user's icon theme: GTK settings, then gsettings.
fn user_theme() -> Option<String> {
    let config = crate::util::config_dir();
    for file in ["gtk-4.0/settings.ini", "gtk-3.0/settings.ini"] {
        if let Ok(text) = fs::read_to_string(config.join(file)) {
            let theme = text.lines().find_map(|l| {
                let (key, value) = l.split_once('=')?;
                (key.trim() == "gtk-icon-theme-name").then(|| value.trim().to_owned())
            });
            if let Some(theme) = theme.filter(|t| !t.is_empty()) {
                return Some(theme);
            }
        }
    }
    let out = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
        .ok()?;
    let theme = String::from_utf8(out.stdout).ok()?;
    let theme = theme.trim().trim_matches('\'').to_owned();
    (!theme.is_empty()).then_some(theme)
}

/// The theme and everything it inherits from, ending with hicolor.
fn theme_chain() -> &'static [String] {
    static CHAIN: OnceLock<Vec<String>> = OnceLock::new();
    CHAIN.get_or_init(|| {
        let mut chain: Vec<String> = Vec::new();
        let mut queue: Vec<String> = user_theme().into_iter().collect();
        while let Some(theme) = queue.pop() {
            if chain.contains(&theme) {
                continue;
            }
            let inherits = data_dirs()
                .iter()
                .find_map(|d| fs::read_to_string(d.join(&theme).join("index.theme")).ok())
                .and_then(|text| {
                    text.lines()
                        .find_map(|l| l.strip_prefix("Inherits=").map(str::to_owned))
                })
                .unwrap_or_default();
            chain.push(theme);
            // Queue in reverse so the first parent is searched first.
            for parent in inherits
                .split(',')
                .rev()
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                queue.push(parent.to_owned());
            }
        }
        for fallback in ["hicolor", "Adwaita", "breeze"] {
            if !chain.iter().any(|t| t == fallback) {
                chain.push(fallback.to_owned());
            }
        }
        chain
    })
}

/// The pixel size a theme directory holds: `48x48` gives 48, `scalable` 0.
fn dir_size(path: &Path) -> Option<u32> {
    path.components().rev().find_map(|c| {
        let part = c.as_os_str().to_str()?;
        if part == "scalable" {
            return Some(0);
        }
        let base = part.split('@').next()?;
        let (w, h) = base.split_once('x')?;
        (w == h).then(|| w.parse().ok()).flatten()
    })
}

fn index_dir(dir: &Path, size: Option<u32>, index: &mut Index, depth: u32) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth < 4 {
                let size = dir_size(&path).or(size);
                index_dir(&path, size, index, depth + 1);
            }
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !matches!(ext, "png" | "svg") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let size = if ext == "svg" {
            0
        } else {
            size.unwrap_or(WANTED)
        };
        index
            .entry(stem.to_owned())
            .or_default()
            .push((size, path.clone()));
    }
}

fn theme_index(theme: &str) -> Index {
    let mut index = Index::new();
    for dir in data_dirs() {
        let root = dir.join(theme);
        if root.is_dir() {
            index_dir(&root, None, &mut index, 0);
        }
    }
    index
}

/// SVG first, then the bitmap closest to `WANTED`, preferring larger.
fn best(candidates: &[(u32, PathBuf)]) -> Option<PathBuf> {
    candidates
        .iter()
        .min_by_key(|(size, _)| match *size {
            0 => (0, 0),
            s if s >= WANTED => (1, s - WANTED),
            s => (2, WANTED - s),
        })
        .map(|(_, path)| path.clone())
}

/// Looks `name` up: a path or `file://` URI as is, then `extra_dirs` (a tray
/// item's own theme path), then the user's theme chain, then pixmaps.
pub fn lookup(name: &str, extra_dirs: &[PathBuf]) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if let Some(path) = crate::util::file_uri_to_path(name) {
        return path.is_file().then_some(path);
    }
    if name.starts_with('/') {
        let path = PathBuf::from(name);
        return path.is_file().then_some(path);
    }
    for dir in extra_dirs {
        let mut index = Index::new();
        index_dir(dir, None, &mut index, 0);
        if let Some(path) = index.get(name).and_then(|c| best(c)) {
            return Some(path);
        }
    }
    static INDEXES: OnceLock<Mutex<HashMap<String, Index>>> = OnceLock::new();
    let indexes = INDEXES.get_or_init(Mutex::default);
    for theme in theme_chain() {
        let mut cache = indexes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let index = cache
            .entry(theme.clone())
            .or_insert_with(|| theme_index(theme));
        if let Some(path) = index.get(name).and_then(|c| best(c)) {
            return Some(path);
        }
    }
    ["png", "svg", "xpm"]
        .iter()
        .map(|ext| Path::new("/usr/share/pixmaps").join(format!("{name}.{ext}")))
        .find(|p| p.is_file() && p.extension().is_some_and(|e| e != "xpm"))
}

/// `icon` at most `WANTED` pixels on its longer side. Apps send pictures
/// and point at files far bigger than an icon is drawn; the island would
/// keep each one, once per output, at full size. SVGs stay files: they are
/// drawn at the size they are shown.
pub fn shrink(icon: IconData) -> IconData {
    let image = match &icon {
        IconData::Rgba {
            width,
            height,
            rgba,
        } if (*width).max(*height) > WANTED => {
            match image::RgbaImage::from_raw(*width, *height, rgba.to_vec()) {
                Some(image) => image,
                None => return icon,
            }
        }
        IconData::File(path)
            if !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("svg")) =>
        {
            match image::ImageReader::open(path)
                .ok()
                .and_then(|r| r.with_guessed_format().ok())
                .and_then(|r| r.into_dimensions().ok())
            {
                Some((w, h)) if w.max(h) > WANTED => {}
                _ => return icon,
            }
            match image::open(path) {
                Ok(image) => image.into_rgba8(),
                Err(_) => return icon,
            }
        }
        _ => return icon,
    };
    let (w, h) = fit(image.width(), image.height());
    let small = image::imageops::thumbnail(&image, w, h);
    IconData::Rgba {
        width: small.width(),
        height: small.height(),
        rgba: small.into_raw().into(),
    }
}

/// `width` × `height` scaled to fit `WANTED`, keeping the aspect ratio.
fn fit(width: u32, height: u32) -> (u32, u32) {
    let long = width.max(height).max(1);
    let scale =
        |n: u32| ((u64::from(n) * u64::from(WANTED)).div_ceil(u64::from(long)) as u32).max(1);
    (scale(width), scale(height))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{IconData, best, dir_size, shrink};

    #[test]
    fn reads_directory_sizes() {
        assert_eq!(
            dir_size(Path::new("/i/hicolor/48x48/apps")),
            Some(48),
            "apps dir"
        );
        assert_eq!(
            dir_size(Path::new("/i/hicolor/scalable/apps")),
            Some(0),
            "scalable"
        );
        assert_eq!(dir_size(Path::new("/i/breeze/apps/22@2x")), None, "no size");
        assert_eq!(
            dir_size(Path::new("/i/x/24x24@2x/apps")),
            Some(24),
            "scaled dir"
        );
    }

    #[test]
    fn prefers_svg_then_nearest_larger() {
        let p = |s: &str| PathBuf::from(s);
        let sizes = [(16, p("16")), (128, p("128")), (48, p("48"))];
        assert_eq!(best(&sizes), Some(p("128")), "nearest larger than 64");
        let with_svg = [(16, p("16")), (0, p("svg"))];
        assert_eq!(best(&with_svg), Some(p("svg")), "svg wins");
    }

    #[test]
    fn shrinks_big_pixel_icons_only() {
        let icon = |w: u32, h: u32| IconData::Rgba {
            width: w,
            height: h,
            rgba: vec![255; (w * h * 4) as usize].into(),
        };
        let size = |icon: IconData| match icon {
            IconData::Rgba { width, height, .. } => (width, height),
            IconData::File(_) => (0, 0),
        };
        assert_eq!(
            size(shrink(icon(256, 128))),
            (64, 32),
            "fits the longer side"
        );
        assert_eq!(size(shrink(icon(48, 48))), (48, 48), "small icons stay");
    }
}
