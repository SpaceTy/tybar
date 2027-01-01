use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use zbus::zvariant::OwnedValue;

pub(super) fn decode_icon_pixmap(val: OwnedValue) -> Option<Arc<RenderImage>> {
    let pixmaps: Vec<(i32, i32, Vec<u8>)> = val.try_into().ok()?;
    let (width, height, argb) = pixmaps
        .into_iter()
        .filter(|(w, h, data)| *w > 0 && *h > 0 && data.len() == (*w as usize) * (*h as usize) * 4)
        .max_by_key(|(w, h, _)| (*w).min(64) * (*h).min(64))?;

    let mut bgra = Vec::with_capacity(argb.len());
    for px in argb.chunks_exact(4) {
        // StatusNotifierItem IconPixmap is ARGB32 (network byte order); GPUI RenderImage expects BGRA.
        bgra.extend_from_slice(&[px[3], px[2], px[1], px[0]]);
    }

    let img_buf = RgbaImage::from_raw(width as u32, height as u32, bgra)?;
    let centered = trim_and_center(img_buf);
    Some(Arc::new(RenderImage::new([Frame::new(centered)])))
}

/// Crops transparent margins around the visible artwork and re-centers it in a square canvas.
fn trim_and_center(img: RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0u32, 0u32);
    let mut found = false;

    for y in 0..h {
        for x in 0..w {
            if img.get_pixel(x, y)[3] > 8 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                found = true;
            }
        }
    }

    if !found {
        return img;
    }

    let crop_w = max_x - min_x + 1;
    let crop_h = max_y - min_y + 1;
    let side = crop_w.max(crop_h);
    let mut out = RgbaImage::new(side, side);
    let dst_x = (side - crop_w) / 2;
    let dst_y = (side - crop_h) / 2;

    for y in 0..crop_h {
        for x in 0..crop_w {
            out.put_pixel(dst_x + x, dst_y + y, *img.get_pixel(min_x + x, min_y + y));
        }
    }
    out
}

pub(crate) fn resolve_icon_path(icon_name: &str, theme_path: &str) -> Option<PathBuf> {
    if icon_name.is_empty() {
        return None;
    }

    static ICON_CACHE: OnceLock<Mutex<HashMap<(String, String), Option<PathBuf>>>> =
        OnceLock::new();
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let cache_key = (icon_name.to_string(), theme_path.to_string());
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&cache_key) {
            return hit.clone();
        }
    }

    let resolved = resolve_icon_path_uncached(icon_name, theme_path);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(cache_key, resolved.clone());
    }
    resolved
}

fn resolve_icon_path_uncached(icon_name: &str, theme_path: &str) -> Option<PathBuf> {
    let direct = Path::new(icon_name);
    if direct.is_absolute() && direct.is_file() {
        return Some(direct.to_path_buf());
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if !theme_path.is_empty() {
        search_dirs.push(PathBuf::from(theme_path));
    }
    if let Ok(home) = std::env::var("HOME") {
        let local_icons = PathBuf::from(&home).join(".local/share/icons");
        search_dirs.push(local_icons.join("hicolor"));
        search_dirs.push(local_icons.clone());
        if let Ok(entries) = std::fs::read_dir(&local_icons) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() && p.file_name().and_then(|n| n.to_str()) != Some("hicolor") {
                    search_dirs.push(p);
                }
            }
        }
        search_dirs.push(
            PathBuf::from(&home).join(".local/share/flatpak/exports/share/icons/hicolor"),
        );
        search_dirs.push(PathBuf::from(&home).join(".icons"));
    }
    search_dirs.push(PathBuf::from("/usr/share/icons/hicolor"));
    if let Ok(entries) = std::fs::read_dir("/usr/share/icons") {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name != "hicolor" && name != "default" {
                    search_dirs.push(p);
                }
            }
        }
    }
    search_dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/icons/hicolor"));
    search_dirs.push(PathBuf::from("/usr/share/icons"));
    search_dirs.push(PathBuf::from("/usr/share/pixmaps"));

    let exts = ["svg", "png", "xpm"];
    let sizes = [
        "scalable", "48x48", "32x32", "64x64", "24x24", "22x22", "128x128", "256x256", "512x512",
        "96x96", "16x16", "",
    ];
    let cats = [
        "apps",
        "status",
        "actions",
        "devices",
        "categories",
        "places",
        "mimetypes",
        "",
    ];

    for dir in &search_dirs {
        let exact_candidate = dir.join(icon_name);
        if exact_candidate.is_file() {
            return Some(exact_candidate);
        }
        for ext in &exts {
            let direct_candidate = dir.join(format!("{icon_name}.{ext}"));
            if direct_candidate.is_file() {
                return Some(direct_candidate);
            }
        }
        for size in &sizes {
            for cat in &cats {
                let sub = match (*size, *cat) {
                    ("", "") => dir.clone(),
                    (s, "") => dir.join(s),
                    ("", c) => dir.join(c),
                    (s, c) => dir.join(s).join(c),
                };
                for ext in &exts {
                    let candidate = sub.join(format!("{icon_name}.{ext}"));
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    None
}
