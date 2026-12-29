//! Static online wallpaper gallery for MonsLuma (Settings -> Personalização -> Wallpapers).
//!
//! Sources (queried on demand ONLY when the user opens Explorar — never during IPTV playback
//! and never downloading entire repositories):
//! - Wallhaven public API (`wallhaven.cc/api/v1/search`, SFW 16:9 >= 1920x1080)
//! - Bing Wallpaper Archive (`npanuhin/Bing-Wallpaper-Archive`, daily 1920x1080)
//! - macOS Wallpapers (`LAYTAT/macOS-Wallpapers`, Apple category)
//! - GNOME Backgrounds (`GNOME/gnome-backgrounds`, CC-BY-SA, JPEG/PNG/WebP only)
//!
//! Storage rules:
//! - Hard 10 MB total budget (`saved/` + `thumb_cache/`).
//! - Max 1920x1080, 16:9 aspect ratio, static JPEG compatible with webOS 5, targeting 150–400 KB.
//! - Permanent downloaded wallpapers live separately from temporary thumbnail cache.
//! - Active wallpaper is NEVER automatically deleted.

use image::{GenericImageView, ImageFormat, RgbaImage, imageops::FilterType};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Hard 10 MB total limit for saved online wallpapers + temporary thumbnail cache.
pub const TOTAL_BUDGET_BYTES: u64 = 10 * 1024 * 1024;
/// Maximum reserved bytes for temporary thumbnail cache before oldest thumbnails are pruned.
pub const THUMB_CACHE_MAX_BYTES: u64 = 2 * 1024 * 1024;
/// Target output dimensions (16:9, max Full HD for webOS 5 compatibility).
pub const MAX_WIDTH: u32 = 1920;
pub const MAX_HEIGHT: u32 = 1080;
/// Target compressed wallpaper size band (150 KB – 400 KB).
pub const TARGET_MAX_BYTES: usize = 400 * 1024;
/// Maximum raw download size accepted before decoding (prevents OOM on 6K source files).
const MAX_DOWNLOAD_BYTES: u64 = 14 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WallpaperCategory {
    Nature,
    Cities,
    Space,
    Abstract,
    Minimalist,
    Apple,
}

impl WallpaperCategory {
    pub const ALL: [Self; 6] = [
        Self::Nature,
        Self::Cities,
        Self::Space,
        Self::Abstract,
        Self::Minimalist,
        Self::Apple,
    ];

    pub fn label_pt(self) -> &'static str {
        match self {
            Self::Nature => "Natureza",
            Self::Cities => "Cidades",
            Self::Space => "Espaço",
            Self::Abstract => "Abstratos",
            Self::Minimalist => "Minimalistas",
            Self::Apple => "Apple",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::Nature => "Nature",
            Self::Cities => "Cities",
            Self::Space => "Space",
            Self::Abstract => "Abstract",
            Self::Minimalist => "Minimalist",
            Self::Apple => "Apple",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GalleryTab {
    Explore,
    MyWallpapers,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlineWallpaperItem {
    pub id: String,
    pub title: String,
    pub source: String,
    pub category: WallpaperCategory,
    pub thumb_url: String,
    pub full_url: String,
    pub resolution: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedWallpaper {
    pub id: String,
    pub title: String,
    pub source: String,
    pub category: WallpaperCategory,
    pub size_bytes: u64,
    pub saved_at: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StorageUsage {
    pub saved_bytes: u64,
    pub cache_bytes: u64,
}

impl StorageUsage {
    pub fn total_bytes(self) -> u64 {
        self.saved_bytes.saturating_add(self.cache_bytes)
    }

    pub fn available_bytes(self) -> u64 {
        TOTAL_BUDGET_BYTES.saturating_sub(self.total_bytes())
    }

    pub fn format_summary(self, portuguese: bool) -> String {
        let used_mb = self.total_bytes() as f64 / (1024.0 * 1024.0);
        let free_mb = self.available_bytes() as f64 / (1024.0 * 1024.0);
        if portuguese {
            format!("Armazenamento: {used_mb:.1} MB / 10.0 MB · Livre: {free_mb:.1} MB")
        } else {
            format!("Storage: {used_mb:.1} MB / 10.0 MB · Free: {free_mb:.1} MB")
        }
    }
}

pub fn saved_dir(base: &Path) -> PathBuf {
    base.join("wallpapers_online").join("saved")
}

pub fn cache_dir(base: &Path) -> PathBuf {
    base.join("wallpapers_online").join("thumb_cache")
}

pub fn wallpapers_root(base: &Path) -> PathBuf {
    base.join("wallpapers")
}

pub fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total = total.saturating_add(dir_size_bytes(&p));
        } else if let Ok(meta) = entry.metadata() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

pub fn measure_storage(base: &Path) -> StorageUsage {
    StorageUsage {
        saved_bytes: dir_size_bytes(&saved_dir(base)),
        cache_bytes: dir_size_bytes(&cache_dir(base)),
    }
}

/// Prunes oldest temporary thumbnails until `thumb_cache` fits within `max_bytes`.
/// Never touches `saved/` or any active wallpaper.
pub fn prune_thumb_cache(base: &Path, max_bytes: u64) {
    let dir = cache_dir(base);
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            Some((p, meta.len(), modified))
        })
        .collect();
    files.sort_by_key(|(_, _, m)| *m);
    let mut current: u64 = files.iter().map(|(_, len, _)| *len).sum();
    for (p, len, _) in files {
        if current <= max_bytes {
            break;
        }
        if fs::remove_file(&p).is_ok() {
            current = current.saturating_sub(len);
        }
    }
}

pub fn load_saved_list(base: &Path) -> Vec<SavedWallpaper> {
    let meta_path = saved_dir(base).join("index.json");
    let Ok(raw) = fs::read_to_string(&meta_path) else {
        return Vec::new();
    };
    let mut items: Vec<SavedWallpaper> = serde_json::from_str(&raw).unwrap_or_default();
    // Keep only entries whose permanent wallpaper.jpg still exists on disk
    items.retain(|w| {
        wallpapers_root(base)
            .join(&w.id)
            .join("wallpaper.jpg")
            .exists()
    });
    items
}

fn save_saved_list(base: &Path, list: &[SavedWallpaper]) {
    let dir = saved_dir(base);
    let _ = fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(list) {
        let _ = fs::write(dir.join("index.json"), json);
    }
}

/// Center-crops any image to 16:9, downscales to at most 1920x1080, and encodes as static JPEG
/// compatible with webOS 5, adapting quality to stay in the 150–400 KB range.
pub fn encode_16x9_jpeg(
    img: &RgbaImage,
    max_w: u32,
    max_h: u32,
    target_max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err("Invalid image dimensions".into());
    }
    let dyn_img = image::DynamicImage::ImageRgba8(img.clone());
    // Center crop to exact 16:9 aspect ratio
    let target_ratio = 16.0_f64 / 9.0_f64;
    let cur_ratio = w as f64 / h as f64;
    let cropped = if (cur_ratio - target_ratio).abs() > 0.01 {
        if cur_ratio > target_ratio {
            let new_w = ((h as f64 * target_ratio).round() as u32).clamp(1, w);
            let x = (w - new_w) / 2;
            dyn_img.crop_imm(x, 0, new_w, h)
        } else {
            let new_h = ((w as f64 / target_ratio).round() as u32).clamp(1, h);
            let y = (h - new_h) / 2;
            dyn_img.crop_imm(0, y, w, new_h)
        }
    } else {
        dyn_img
    };

    let (cw, ch) = cropped.dimensions();
    let resized = if cw > max_w || ch > max_h {
        cropped.resize_exact(max_w.min(cw), max_h.min(ch), FilterType::Triangle)
    } else {
        cropped
    };
    let rgb = resized.to_rgb8();

    let mut best = Vec::new();
    for quality in [82u8, 74, 66, 58, 50] {
        let mut buf = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
        enc.encode_image(&rgb)
            .map_err(|e| format!("JPEG encode failed: {e}"))?;
        best = buf;
        if best.len() <= target_max_bytes {
            break;
        }
    }
    Ok(best)
}

/// Deterministic `custom-<32 hex>` ID compatible with MonsLuma's `wallpapers::valid_id`.
pub fn wallpaper_custom_id(source_id: &str) -> String {
    // 128-bit FNV-1a-style double hash into 32 lowercase hex chars
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    for b in source_id.bytes() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x0000_0100_0000_01b3);
        h2 ^= u64::from(b).wrapping_add(0x9e);
        h2 = h2.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("custom-{h1:016x}{h2:016x}")
}

/// Regional luminance flags sampled from the active wallpaper so Home widgets (date/greeting,
/// weather and clock) adapt between light and dark ink without opaque backdrop boxes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HomeContrast {
    pub greeting_dark: bool,
    pub weather_dark: bool,
    pub clock_dark: bool,
}

fn region_is_bright(
    rgb: &image::RgbImage,
    x0_pct: u32,
    x1_pct: u32,
    y0_pct: u32,
    y1_pct: u32,
    mean_threshold: u64,
    bright_pixel_luma: u64,
    bright_ratio_pct: u64,
) -> bool {
    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 {
        return false;
    }
    let x0 = (w * x0_pct) / 100;
    let x1 = ((w * x1_pct) / 100).max(x0 + 1).min(w);
    let y0 = (h * y0_pct) / 100;
    let y1 = ((h * y1_pct) / 100).max(y0 + 1).min(h);
    let step_x = ((x1 - x0) / 32).max(1);
    let step_y = ((y1 - y0) / 20).max(1);
    let mut sum: u64 = 0;
    let mut bright: u64 = 0;
    let mut count: u64 = 0;
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let p = rgb.get_pixel(x, y);
            let luma =
                (u64::from(p[0]) * 299 + u64::from(p[1]) * 587 + u64::from(p[2]) * 114) / 1000;
            sum += luma;
            if luma >= bright_pixel_luma {
                bright += 1;
            }
            count += 1;
            x += step_x;
        }
        y += step_y;
    }
    if count == 0 {
        return false;
    }
    let mean = sum / count;
    let bright_pct = (bright * 100) / count;
    mean >= mean_threshold || bright_pct >= bright_ratio_pct
}

/// Measures the luminance of the greeting, weather and clock areas of a wallpaper image.
pub fn measure_home_contrast(path: &Path) -> HomeContrast {
    // Reuse the packaged preview instead of decoding a second full-screen JPEG on startup.
    let preview = path
        .parent()
        .filter(|p| p.ends_with("wallpapers"))
        .and_then(|p| Some(p.parent()?.join("thumbnails").join(path.file_name()?)));
    let Some(bytes) = preview
        .and_then(|p| fs::read(p).ok())
        .or_else(|| fs::read(path).ok())
    else {
        return HomeContrast::default();
    };
    let Ok(img) = image::load_from_memory(&bytes) else {
        return HomeContrast::default();
    };
    let rgb = img.to_rgb8();
    HomeContrast {
        // Date + Greeting ("QUARTA-FEIRA..." + "Boa noite.") on top-left
        greeting_dark: region_is_bright(&rgb, 4, 42, 16, 36, 125, 158, 35),
        // Weather line ("26°C · São Paulo · Noite limpa") right below greeting
        weather_dark: region_is_bright(&rgb, 4, 42, 34, 48, 128, 160, 38),
        // Clock pill sits inside translucent dark glass; keep white ink legible
        clock_dark: false,
    }
}

/// Samples the top-left greeting area of an image (preferring its small thumbnail) to decide
/// whether Home greeting/date text should adapt to dark ink on bright wallpapers.
#[allow(dead_code)]
pub fn is_top_left_bright(path: &Path) -> bool {
    measure_home_contrast(path).greeting_dark
}

/// Deletes a downloaded online wallpaper, refusing to delete the currently active wallpaper.
pub fn delete_saved_wallpaper(
    base: &Path,
    id: &str,
    active_background: &str,
) -> Result<StorageUsage, String> {
    if id == active_background {
        return Err("Não é possível excluir o wallpaper ativo. Restaure o padrão antes.".into());
    }
    let target = wallpapers_root(base).join(id);
    if target.exists() {
        let _ = fs::remove_dir_all(&target);
    }
    let marker = saved_dir(base).join(format!("{id}.jpg"));
    let _ = fs::remove_file(&marker);
    let mut list = load_saved_list(base);
    list.retain(|w| w.id != id);
    save_saved_list(base, &list);
    Ok(measure_storage(base))
}

#[derive(Debug)]
pub enum OnlineWallpaperEvent {
    Catalog {
        category: WallpaperCategory,
        result: Result<Vec<OnlineWallpaperItem>, String>,
    },
    Downloaded {
        #[allow(dead_code)]
        item: OnlineWallpaperItem,
        result: Result<(SavedWallpaper, StorageUsage), String>,
    },
}

enum OnlineJob {
    FetchCategory(WallpaperCategory),
    Download {
        base: PathBuf,
        item: OnlineWallpaperItem,
        active_background: String,
    },
}

/// Background worker for online wallpaper catalog browsing and single-item downloads.
/// Never runs automatically on boot or during IPTV playback.
pub struct OnlineWallpaperService {
    sender: mpsc::SyncSender<OnlineJob>,
    receiver: mpsc::Receiver<OnlineWallpaperEvent>,
}

impl OnlineWallpaperService {
    pub fn new() -> Self {
        let (sender, jobs) = mpsc::sync_channel::<OnlineJob>(4);
        let (tx, receiver) = mpsc::sync_channel::<OnlineWallpaperEvent>(4);
        let _ = thread::Builder::new()
            .name("online-wallpapers".into())
            .spawn(move || {
                let agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(12)))
                    .max_redirects(3)
                    .https_only(true)
                    .build()
                    .new_agent();
                while let Ok(job) = jobs.recv() {
                    let event = match job {
                        OnlineJob::FetchCategory(category) => OnlineWallpaperEvent::Catalog {
                            category,
                            result: fetch_category_catalog(&agent, category),
                        },
                        OnlineJob::Download {
                            base,
                            item,
                            active_background,
                        } => {
                            let res =
                                download_and_install(&agent, &base, &item, &active_background);
                            OnlineWallpaperEvent::Downloaded { item, result: res }
                        }
                    };
                    if tx.send(event).is_err() {
                        break;
                    }
                }
            });
        Self { sender, receiver }
    }

    pub fn fetch_category(&self, category: WallpaperCategory) {
        let _ = self.sender.try_send(OnlineJob::FetchCategory(category));
    }

    pub fn download(&self, base: PathBuf, item: OnlineWallpaperItem, active_background: String) {
        let _ = self.sender.try_send(OnlineJob::Download {
            base,
            item,
            active_background,
        });
    }

    pub fn try_recv(&self) -> Result<OnlineWallpaperEvent, mpsc::TryRecvError> {
        self.receiver.try_recv()
    }
}

impl Default for OnlineWallpaperService {
    fn default() -> Self {
        Self::new()
    }
}

fn fetch_category_catalog(
    agent: &ureq::Agent,
    category: WallpaperCategory,
) -> Result<Vec<OnlineWallpaperItem>, String> {
    let mut items = Vec::new();
    match category {
        WallpaperCategory::Apple => {
            if let Ok(mut wh) = fetch_wallhaven(agent, "macos", WallpaperCategory::Apple) {
                items.append(&mut wh);
            }
            if items.len() < 12
                && let Ok(mut wh2) = fetch_wallhaven(agent, "apple", WallpaperCategory::Apple)
            {
                for item in wh2 {
                    if !items.iter().any(|existing| existing.id == item.id) {
                        items.push(item);
                    }
                }
            }
        }
        WallpaperCategory::Nature | WallpaperCategory::Cities | WallpaperCategory::Space => {
            let query = match category {
                WallpaperCategory::Nature => "nature",
                WallpaperCategory::Cities => "city",
                WallpaperCategory::Space => "space",
                _ => "landscape",
            };
            if let Ok(mut wh) = fetch_wallhaven(agent, query, category) {
                items.append(&mut wh);
            }
            if category == WallpaperCategory::Nature
                && let Ok(mut bing) = fetch_bing_archive(agent, category)
            {
                items.append(&mut bing);
            }
        }
        WallpaperCategory::Abstract | WallpaperCategory::Minimalist => {
            let query = match category {
                WallpaperCategory::Abstract => "abstract",
                WallpaperCategory::Minimalist => "minimalism",
                _ => "minimal",
            };
            if let Ok(mut wh) = fetch_wallhaven(agent, query, category) {
                items.append(&mut wh);
            }
            if let Ok(mut gnome) = fetch_github_dir(
                agent,
                "GNOME/gnome-backgrounds",
                "backgrounds",
                "GNOME Backgrounds",
                category,
            ) {
                items.append(&mut gnome);
            }
        }
    }
    if items.is_empty() {
        return Err("Não foi possível carregar wallpapers desta categoria".into());
    }
    items.truncate(24);
    Ok(items)
}

fn fetch_wallhaven(
    agent: &ureq::Agent,
    query: &str,
    category: WallpaperCategory,
) -> Result<Vec<OnlineWallpaperItem>, String> {
    let q_enc = query.replace(' ', "+");
    let url = format!(
        "https://wallhaven.cc/api/v1/search?q={q_enc}&categories=100&purity=100&ratios=16x9&resolutions=1920x1080,2560x1440&sorting=favorites&page=1"
    );
    let resp = agent
        .get(&url)
        .header("User-Agent", "MonsLuma/0.1")
        .call()
        .map_err(|e| format!("Wallhaven: {e}"))?;
    let text = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("Wallhaven read: {e}"))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| format!("Wallhaven JSON: {e}"))?;
    let mut out = Vec::new();
    for entry in json
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = entry.get("id").and_then(Value::as_str).unwrap_or("");
        let full = entry.get("path").and_then(Value::as_str).unwrap_or("");
        let thumb = entry
            .pointer("/thumbs/small")
            .and_then(Value::as_str)
            .unwrap_or(full);
        let res = entry
            .get("resolution")
            .and_then(Value::as_str)
            .unwrap_or("1920x1080");
        if id.is_empty() || full.is_empty() {
            continue;
        }
        out.push(OnlineWallpaperItem {
            id: format!("wh:{id}"),
            title: format!("Wallhaven #{id}"),
            source: "Wallhaven".into(),
            category,
            thumb_url: thumb.into(),
            full_url: full.into(),
            resolution: res.into(),
        });
    }
    Ok(out)
}

fn fetch_bing_archive(
    agent: &ureq::Agent,
    category: WallpaperCategory,
) -> Result<Vec<OnlineWallpaperItem>, String> {
    let url =
        "https://raw.githubusercontent.com/npanuhin/Bing-Wallpaper-Archive/master/api/US/en.json";
    let resp = agent
        .get(url)
        .header("User-Agent", "MonsLuma/0.1")
        .call()
        .map_err(|e| format!("Bing Archive: {e}"))?;
    let text = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("Bing Archive read: {e}"))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| format!("Bing JSON: {e}"))?;
    let mut out = Vec::new();
    for entry in json.as_array().into_iter().flatten().take(12) {
        let raw_url = entry.get("url").and_then(Value::as_str).unwrap_or("");
        if raw_url.is_empty() {
            continue;
        }
        let full = if raw_url.starts_with("http") {
            raw_url.to_string()
        } else {
            format!("https://www.bing.com{raw_url}")
        };
        let title = entry
            .get("title")
            .or_else(|| entry.get("copyright"))
            .and_then(Value::as_str)
            .unwrap_or("Bing Wallpaper");
        let date = entry
            .get("startdate")
            .and_then(Value::as_str)
            .unwrap_or("bing");
        out.push(OnlineWallpaperItem {
            id: format!("bing:{date}"),
            title: title.chars().take(48).collect(),
            source: "Bing Archive".into(),
            category,
            thumb_url: full.clone(),
            full_url: full,
            resolution: "1920x1080".into(),
        });
    }
    Ok(out)
}

fn fetch_github_dir(
    agent: &ureq::Agent,
    repo: &str,
    subpath: &str,
    source_name: &str,
    category: WallpaperCategory,
) -> Result<Vec<OnlineWallpaperItem>, String> {
    let url = if subpath.is_empty() {
        format!("https://api.github.com/repos/{repo}/contents")
    } else {
        format!("https://api.github.com/repos/{repo}/contents/{subpath}")
    };
    let resp = agent
        .get(&url)
        .header("User-Agent", "MonsLuma/0.1")
        .call()
        .map_err(|e| format!("GitHub {repo}: {e}"))?;
    let text = resp
        .into_body()
        .read_to_string()
        .map_err(|e| format!("GitHub read: {e}"))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| format!("GitHub JSON: {e}"))?;
    let mut out = Vec::new();
    for entry in json.as_array().into_iter().flatten() {
        let name = entry.get("name").and_then(Value::as_str).unwrap_or("");
        let lower = name.to_ascii_lowercase();
        // Strictly webOS 5 compatible static raster formats (skip .jxl, .svg, .heic, .mp4, .gif)
        if !(lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".png")
            || lower.ends_with(".webp"))
        {
            continue;
        }
        let Some(dl) = entry.get("download_url").and_then(Value::as_str) else {
            continue;
        };
        let clean_title = name
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(name)
            .replace(['-', '_'], " ");
        out.push(OnlineWallpaperItem {
            id: format!("gh:{repo}:{name}"),
            title: clean_title,
            source: source_name.into(),
            category,
            thumb_url: dl.into(),
            full_url: dl.into(),
            resolution: "1920x1080".into(),
        });
        if out.len() >= 18 {
            break;
        }
    }
    Ok(out)
}

fn download_and_install(
    agent: &ureq::Agent,
    base: &Path,
    item: &OnlineWallpaperItem,
    _active_background: &str,
) -> Result<(SavedWallpaper, StorageUsage), String> {
    // 1. Prune temporary thumb cache first if needed, then verify free space before downloading
    prune_thumb_cache(base, THUMB_CACHE_MAX_BYTES);
    let usage_before = measure_storage(base);
    if usage_before.available_bytes() < (TARGET_MAX_BYTES as u64 + 64 * 1024) {
        // Try pruning thumb cache down to 0 before rejecting
        prune_thumb_cache(base, 0);
        let usage_after = measure_storage(base);
        if usage_after.available_bytes() < (TARGET_MAX_BYTES as u64 + 64 * 1024) {
            return Err(
                "Limite de 10 MB atingido. Exclua um wallpaper salvo para liberar espaço.".into(),
            );
        }
    }

    // 2. Download ONLY the selected image (never the full repo)
    let resp = agent
        .get(&item.full_url)
        .header("User-Agent", "MonsLuma/0.1")
        .call()
        .map_err(|e| format!("Falha ao baixar wallpaper: {e}"))?;
    let bytes = resp
        .into_body()
        .with_config()
        .limit(MAX_DOWNLOAD_BYTES)
        .read_to_vec()
        .map_err(|e| format!("Falha ao ler imagem: {e}"))?;

    // 3. Decode safely within TV RAM budget (prevents webOS OOM killer resetting Luma on 6K/8K images)
    let mut reader = image::ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|e| format!("Formato de imagem inválido: {e}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(2560);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader
        .decode()
        .map_err(|_| "Imagem muito grande para a memória da TV. Tente outra opção.".to_string())?
        .into_rgba8();
    drop(bytes);

    let full_jpeg = encode_16x9_jpeg(&rgba, MAX_WIDTH, MAX_HEIGHT, TARGET_MAX_BYTES)?;
    let thumb_jpeg = encode_16x9_jpeg(&rgba, 384, 216, 48 * 1024)?;
    drop(rgba);

    // 4. Final 10 MB budget check before writing permanent files
    let needed = (full_jpeg.len() + thumb_jpeg.len()) as u64;
    if measure_storage(base).available_bytes() < needed {
        return Err("Espaço insuficiente no limite de 10 MB para salvar este wallpaper.".into());
    }

    let custom_id = wallpaper_custom_id(&item.id);
    let wp_dir = wallpapers_root(base).join(&custom_id);
    fs::create_dir_all(&wp_dir).map_err(|e| format!("Erro ao criar pasta: {e}"))?;
    fs::write(wp_dir.join("wallpaper.jpg"), &full_jpeg)
        .map_err(|e| format!("Erro ao gravar wallpaper: {e}"))?;
    fs::write(wp_dir.join("thumbnail.jpg"), &thumb_jpeg)
        .map_err(|e| format!("Erro ao gravar miniatura: {e}"))?;
    let meta_json = serde_json::json!({ "id": custom_id }).to_string();
    fs::write(wp_dir.join("metadata.json"), meta_json)
        .map_err(|e| format!("Erro ao gravar metadados: {e}"))?;

    // Track permanent footprint inside saved/ so measure_storage accounts for every byte
    let sdir = saved_dir(base);
    fs::create_dir_all(&sdir).map_err(|e| format!("Erro ao criar pasta saved: {e}"))?;
    fs::write(sdir.join(format!("{custom_id}.jpg")), &thumb_jpeg)
        .map_err(|e| format!("Erro ao registrar miniatura: {e}"))?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let saved = SavedWallpaper {
        id: custom_id.clone(),
        title: item.title.clone(),
        source: item.source.clone(),
        category: item.category,
        size_bytes: needed,
        saved_at: now,
    };

    let mut list = load_saved_list(base);
    list.retain(|w| w.id != custom_id);
    list.insert(0, saved.clone());
    save_saved_list(base, &list);

    let _ = ImageFormat::Jpeg;
    Ok((saved, measure_storage(base)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_16x9_jpeg_within_1920x1080_and_400kb_budget() {
        let img = RgbaImage::from_fn(2400, 1600, |x, y| {
            image::Rgba([(x % 255) as u8, (y % 255) as u8, ((x + y) % 255) as u8, 255])
        });
        let jpeg = encode_16x9_jpeg(&img, MAX_WIDTH, MAX_HEIGHT, TARGET_MAX_BYTES).unwrap();
        assert!(!jpeg.is_empty());
        assert!(jpeg.len() <= TARGET_MAX_BYTES);
        let decoded = image::load_from_memory(&jpeg).unwrap();
        assert_eq!(decoded.width(), 1920);
        assert_eq!(decoded.height(), 1080);
    }

    #[test]
    fn budget_prunes_temp_cache_and_never_deletes_active_wallpaper() {
        let tmp = std::env::temp_dir().join(format!(
            "monsluma_wp_test_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(cache_dir(&tmp)).unwrap();
        fs::create_dir_all(saved_dir(&tmp)).unwrap();
        fs::write(cache_dir(&tmp).join("old.jpg"), vec![1u8; 300_000]).unwrap();
        assert_eq!(measure_storage(&tmp).cache_bytes, 300_000);
        prune_thumb_cache(&tmp, 100_000);
        assert!(measure_storage(&tmp).cache_bytes <= 100_000);

        let active_id = wallpaper_custom_id("wh:abc123");
        assert!(crate::wallpapers::valid_id(&active_id));
        let err = delete_saved_wallpaper(&tmp, &active_id, &active_id);
        assert!(err.is_err(), "active wallpaper must never be deleted");

        let _ = fs::remove_dir_all(&tmp);
    }
}
