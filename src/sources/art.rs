//! Album art: fetched and decoded off the main thread.

use std::fs;
use std::time::Duration;

use async_channel::Sender;
use image::imageops::FilterType;

use crate::event::{ArtImage, Event};

/// Art is shown at most 64 logical pixels wide; 192 keeps it sharp at 3x scale.
const ART_SIZE: u32 = 192;
const MAX_BYTES: u64 = 16 * 1024 * 1024;
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);

/// Loads `url` in a background thread and sends `Event::Art` when done.
pub fn request(url: String, tx: Sender<Event>) {
    crate::util::spawn("risland-art", move || {
        let image = load(&url).and_then(|bytes| decode(&bytes));
        // The download and the full-size decode are gone; give their
        // memory back rather than keep it for the next track.
        crate::memory::release();
        // The receiver only goes away on shutdown.
        let _ = tx.send_blocking(Event::Art { url, image });
    });
}

fn load(url: &str) -> Option<Vec<u8>> {
    if url.starts_with("file://") {
        let path = crate::util::file_uri_to_path(url)?;
        let meta = fs::metadata(&path).ok()?;
        if meta.len() > MAX_BYTES {
            return None;
        }
        fs::read(path).ok()
    } else if url.starts_with("https://") || url.starts_with("http://") {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(HTTP_TIMEOUT))
            .build()
            .new_agent();
        let mut resp = agent
            .get(url)
            .call()
            .map_err(|e| eprintln!("risland: art download failed: {e}"))
            .ok()?;
        resp.body_mut()
            .with_config()
            .limit(MAX_BYTES)
            .read_to_vec()
            .ok()
    } else {
        None
    }
}

fn decode(bytes: &[u8]) -> Option<ArtImage> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| eprintln!("risland: cannot decode album art: {e}"))
        .ok()?;
    // Square crop, centred, the way music apps show covers.
    let rgba = img
        .resize_to_fill(ART_SIZE, ART_SIZE, FilterType::Triangle)
        .to_rgba8();
    let accent = accent_color(rgba.as_raw());
    Some(ArtImage {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
        accent,
    })
}

/// The average colour, weighted towards saturated pixels, then brightened so it
/// stays visible on the black island.
pub fn accent_color(rgba: &[u8]) -> [f32; 3] {
    let mut sum = [0.0_f64; 3];
    let mut weight_sum = 0.0;
    for px in rgba.as_chunks::<4>().0 {
        let [r, g, b, a] = px.map(|c| f64::from(c) / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let saturation = if max > 0.0 { (max - min) / max } else { 0.0 };
        // Near-black and near-white pixels say little about the cover's colour.
        let w = a * (0.05 + saturation * saturation) * (max - 0.08).clamp(0.0, 1.0);
        sum[0] += r * w;
        sum[1] += g * w;
        sum[2] += b * w;
        weight_sum += w;
    }
    if weight_sum <= f64::EPSILON {
        return [0.85, 0.85, 0.85];
    }
    let mut c = sum.map(|s| s / weight_sum);
    let max = c[0].max(c[1]).max(c[2]);
    if max < 0.8 {
        let scale = 0.8 / max.max(0.01);
        c = c.map(|v| (v * scale).min(1.0));
    }
    // Pull very dark or grey results towards white so they read on black.
    let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    if luma < 0.45 {
        let t = (0.45 - luma) / 0.45;
        c = c.map(|v| v + (1.0 - v) * t * 0.6);
    }
    c.map(|v| v as f32)
}

#[cfg(test)]
mod tests {
    use super::accent_color;

    #[test]
    fn empty_or_black_art_gives_light_grey() {
        assert_eq!(accent_color(&[]), [0.85, 0.85, 0.85], "no pixels");
        assert_eq!(
            accent_color(&[0, 0, 0, 255]),
            [0.85, 0.85, 0.85],
            "black pixel"
        );
    }

    #[test]
    fn red_art_gives_red_accent() {
        let px = [200, 20, 20, 255].repeat(16);
        let [r, g, b] = accent_color(&px);
        assert!(r > g && r > b, "red should dominate, got {r} {g} {b}");
        assert!(r >= 0.79, "accent should be bright, got {r}");
    }
}
