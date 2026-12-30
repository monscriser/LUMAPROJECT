//! TMDB poster images for the Home rails.
//!
//! Posters are downloaded and decoded on a worker, so the SDL/render thread only uploads
//! finished pixels. The rails request what they show now, each poster is in flight at most
//! once. The poster workers also reuse compressed TMDB artwork across launches.

use image::RgbaImage;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

/// Failed poster downloads are retried after this cooldown instead of staying blank forever.
const FAILED_RETRY_AFTER: Duration = Duration::from_secs(15);
/// In-flight downloads older than this are eligible to be re-queued so no poster stays stuck forever.
const INFLIGHT_TIMEOUT: Duration = Duration::from_secs(20);
/// Number of parallel worker threads so slow wallpaper/JustWatch hosts never starve TMDB banners.
const WORKER_COUNT: usize = 3;
/// Cap queued work so switching tabs rapidly drops obsolete requests instead of building a backlog.
const MAX_QUEUE_LEN: usize = 64;

/// Poster width TMDB serves. Posters are 2:3, which fits a Home card without cropping.
const SIZE: &str = "w342";
const PREFIX: &str = "tmdb-poster:";
const JW_PREFIX: &str = "jw-poster:";
const JW_IMAGE_BASE: &str = "https://images.justwatch.com";
const WP_THUMB_PREFIX: &str = "wp-thumb:";
const COVER_PREFIX: &str = "iptv-cover:";
/// Provider covers come in any size; the largest Home use is a 325px card.
const COVER_SOURCE_DIMENSION: u32 = 2048;
const COVER_DIMENSION: u32 = 512;
/// A w342 poster is about 30 KB. The bounds only stop a hostile or broken reply.
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_DIMENSION: u32 = 1024;
const MAX_ALLOC: u64 = 16 * 1024 * 1024;
/// Keep disk usage below 24 MiB. TMDB posters are generally much smaller than this per-file cap.
const DISK_SLOTS: u64 = 128;
const DISK_POSTER_BYTES: u64 = 192 * 1024;

/// Backdrop width for the movie detail banner. A w780 frame stays well inside MAX_BYTES.
const BACKDROP_SIZE: &str = "w780";

/// The texture key for a TMDB poster path such as `/abc.jpg`. Only plain file names are
/// accepted, so a reply cannot steer the download away from the TMDB image host.
pub fn key(poster_path: &str) -> Option<String> {
    sized_key(SIZE, poster_path)
}

/// The texture key for a TMDB backdrop path, drawn only by the movie detail banner.
pub fn backdrop_key(backdrop_path: &str) -> Option<String> {
    sized_key(BACKDROP_SIZE, backdrop_path)
}

pub fn hero_key(path: &str, full_hd: bool) -> Option<String> {
    sized_key(if full_hd { "original" } else { "w1280" }, path)
}
pub fn is_remote_texture(key: &str) -> bool {
    [PREFIX, JW_PREFIX, WP_THUMB_PREFIX, COVER_PREFIX]
        .iter()
        .any(|p| key.starts_with(p))
}
pub fn is_hero(key: &str) -> bool {
    key.starts_with("tmdb-poster:original/") || key.starts_with("tmdb-poster:w1280/")
}
fn disk_limit(key: &str) -> u64 {
    if is_hero(key) {
        MAX_BYTES
    } else {
        DISK_POSTER_BYTES
    }
}
fn sized_key(size: &str, path: &str) -> Option<String> {
    let trimmed = path.trim();
    // Accept both relative TMDB paths ("/abc.jpg") and full TMDB image URLs synced from MonsFlix.
    let rel = if let Some(rest) = trimmed.strip_prefix("https://image.tmdb.org/t/p/") {
        rest.find('/').map(|idx| &rest[idx..])?
    } else if let Some(rest) = trimmed.strip_prefix("http://image.tmdb.org/t/p/") {
        rest.find('/').map(|idx| &rest[idx..])?
    } else {
        trimmed
    };
    let rel = if trimmed.starts_with('/') {
        rel
    } else {
        rel.split(['?', '#']).next()?
    };
    let name = rel.strip_prefix('/')?;
    let plain = !name.is_empty()
        && name.len() <= 128
        && !name.contains("..")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'));
    plain.then(|| format!("{PREFIX}{size}/{name}"))
}

/// The texture key for a JustWatch poster template such as `/poster/123/{profile}/slug.{format}`.
pub fn justwatch_key(poster_url: &str) -> Option<String> {
    let trimmed = poster_url.trim();
    if !trimmed.starts_with("/poster/") || trimmed.contains("..") || trimmed.len() > 200 {
        return None;
    }
    let resolved = trimmed
        .replace("{profile}", "s332")
        .replace("{format}", "jpg");
    let ok = resolved
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'-' | b'_'));
    ok.then(|| format!("{JW_PREFIX}{resolved}"))
}

/// Safe allowlisted thumbnail key for online static wallpaper sources.
pub fn wallpaper_thumb_key(thumb_url: &str) -> Option<String> {
    let trimmed = thumb_url.trim();
    let allowed = trimmed.starts_with("https://th.wallhaven.cc/")
        || trimmed.starts_with("https://w.wallhaven.cc/")
        || trimmed.starts_with("https://raw.githubusercontent.com/")
        || trimmed.starts_with("https://www.bing.com/");
    if !allowed || trimmed.len() > 512 || trimmed.contains("..") {
        return None;
    }
    Some(format!("{WP_THUMB_PREFIX}{trimmed}"))
}

/// The texture key for a cover the IPTV provider supplies, the last resort for a recent title that
/// TMDB does not know. It is the address LGIPTV itself loads; one carrying an account is refused.
pub fn cover_key(cover: &str) -> Option<String> {
    let cover = cover.trim();
    if cover.len() > 1024 {
        return None;
    }
    let url = url::Url::parse(cover).ok()?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && !url.query_pairs().any(|(name, _)| {
            matches!(
                name.to_ascii_lowercase().as_str(),
                "username" | "password" | "token"
            )
        });
    plain.then(|| format!("{COVER_PREFIX}{url}"))
}

fn url(key: &str) -> Option<String> {
    if let Some(cover) = key.strip_prefix(COVER_PREFIX) {
        return Some(cover.to_owned());
    }
    if let Some(path) = key.strip_prefix(PREFIX) {
        return Some(format!("{}/{path}", crate::tmdb::TMDB_IMAGE_BASE));
    }
    if let Some(path) = key.strip_prefix(JW_PREFIX) {
        return Some(format!("{JW_IMAGE_BASE}{path}"));
    }
    if let Some(raw) = key.strip_prefix(WP_THUMB_PREFIX) {
        return Some(raw.to_string());
    }
    None
}

#[derive(Default)]
struct PosterJobs {
    visible: VecDeque<String>,
    upcoming: Option<String>,
}

/// Visible images always take priority. Only one worker can prepare an upcoming banner.
pub struct PosterFetcher {
    queue: Arc<(Mutex<PosterJobs>, Condvar)>,
    replies: mpsc::Receiver<(String, Option<RgbaImage>)>,
}

impl PosterFetcher {
    pub fn new(disk_cache: Option<PathBuf>) -> Self {
        let queue = Arc::new((Mutex::new(PosterJobs::default()), Condvar::new()));
        let (sender, replies) = mpsc::sync_channel(24);
        for worker_idx in 0..WORKER_COUNT {
            let queue = Arc::clone(&queue);
            let sender = sender.clone();
            let disk_cache = disk_cache.clone();
            let _ = thread::Builder::new()
                .name(format!("tmdb-posters-{worker_idx}"))
                .spawn(move || {
                    let agent = |https| {
                        ureq::Agent::config_builder()
                            .timeout_global(Some(Duration::from_secs(6)))
                            .max_redirects(3)
                            .https_only(https)
                            .proxy(None)
                            .build()
                            .new_agent()
                    };
                    // Many IPTV providers serve their covers over plain HTTP only.
                    let (agent, covers) = (agent(true), agent(false));
                    loop {
                        let (key, display) = {
                            let (lock, cvar) = &*queue;
                            let mut q = match lock.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            while q.visible.is_empty() && (worker_idx != 0 || q.upcoming.is_none())
                            {
                                q = match cvar.wait(q) {
                                    Ok(g) => g,
                                    Err(_) => return,
                                };
                            }
                            match q.visible.pop_back() {
                                Some(key) => (key, true),
                                None => (q.upcoming.take().expect("upcoming job"), false),
                            }
                        };
                        let agent = if key.starts_with(COVER_PREFIX) {
                            &covers
                        } else {
                            &agent
                        };
                        let image = fetch(agent, &key, disk_cache.as_deref());
                        if display && sender.send((key, image)).is_err() {
                            break;
                        }
                    }
                });
        }
        Self { queue, replies }
    }

    pub fn request(&self, key: String) {
        let (lock, cvar) = &*self.queue;
        if let Ok(mut q) = lock.lock() {
            if q.upcoming.as_ref() == Some(&key) {
                q.upcoming = None;
            }
            q.visible.retain(|existing| existing != &key);
            if q.visible.len() >= MAX_QUEUE_LEN {
                q.visible.pop_front();
            }
            q.visible.push_back(key);
            cvar.notify_one();
        }
    }

    pub fn prefetch(&self, key: String) -> bool {
        let (lock, cvar) = &*self.queue;
        if let Ok(mut q) = lock.lock()
            && q.visible.is_empty()
            && q.upcoming.is_none()
        {
            q.upcoming = Some(key);
            // Other workers are only eligible for visible posters.
            cvar.notify_all();
            return true;
        }
        false
    }

    pub fn try_recv(&self) -> Option<(String, Option<RgbaImage>)> {
        self.replies.try_recv().ok()
    }
}

fn cache_path(directory: &Path, key: &str) -> Option<PathBuf> {
    if is_hero(key) {
        let (size, name) = key.strip_prefix(PREFIX)?.split_once('/')?;
        if sized_key(size, &format!("/{name}")).as_deref() != Some(key) {
            return None;
        }
        let mut hash = DefaultHasher::new();
        key.hash(&mut hash);
        // Probe all eight bounded slots. Colliding banners must not evict each other on every turn.
        let start = hash.finish() % 8;
        let mut vacant = None;
        let mut oldest = None;
        for n in 0..8 {
            let path = directory.join(format!("hero-{}.poster", (start + n) % 8));
            let Ok(mut file) = std::fs::File::open(&path) else {
                vacant.get_or_insert(path);
                continue;
            };
            let mut header = vec![0; key.len() + 1];
            if file.read_exact(&mut header).is_ok()
                && header.last() == Some(&b'\n')
                && &header[..key.len()] == key.as_bytes()
            {
                return Some(path);
            }
            let stamp = file.metadata().and_then(|m| m.modified()).ok();
            if oldest.as_ref().is_none_or(|(time, _)| stamp < *time) {
                oldest = Some((stamp, path));
            }
        }
        return vacant.or_else(|| oldest.map(|(_, p)| p));
    }
    let path = key.strip_prefix(PREFIX)?.strip_prefix(SIZE)?;
    let name = path.strip_prefix('/')?;
    if sized_key(SIZE, &format!("/{name}")).as_deref() != Some(key) {
        return None;
    }
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    Some(directory.join(format!("{:03}.poster", hash.finish() % DISK_SLOTS)))
}

fn read_cached(path: &Path, key: &str) -> Option<RgbaImage> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > disk_limit(key) {
        return None;
    }
    let mut contents = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(disk_limit(key) + 1)
        .read_to_end(&mut contents)
        .ok()?;
    if contents.len() as u64 > disk_limit(key) {
        return None;
    }
    let bytes = contents.strip_prefix(key.as_bytes())?.strip_prefix(b"\n")?;
    decode_for(key, bytes)
}

fn store_cached(path: &Path, key: &str, bytes: &[u8]) {
    if (key.len() + 1 + bytes.len()) as u64 > disk_limit(key) {
        return;
    }
    let mut contents = Vec::with_capacity(key.len() + 1 + bytes.len());
    contents.extend_from_slice(key.as_bytes());
    contents.push(b'\n');
    contents.extend_from_slice(bytes);
    let _ = crate::storage::write_atomic(path, &contents);
}

fn fetch(agent: &ureq::Agent, key: &str, disk_cache: Option<&Path>) -> Option<RgbaImage> {
    let path = disk_cache.and_then(|directory| cache_path(directory, key));
    if let Some(image) = path.as_deref().and_then(|path| read_cached(path, key)) {
        return Some(image);
    }
    let url = url(key)?;
    let response = agent.get(&url).call().ok()?;
    let bytes = response
        .into_body()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_vec()
        .ok()?;
    let image = decode_for(key, &bytes)?;
    if let Some(path) = path {
        store_cached(&path, key, &bytes);
    }
    Some(image)
}

fn decode_for(key: &str, bytes: &[u8]) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    let cover = key.starts_with(COVER_PREFIX);
    let (width, height) = if is_hero(key) {
        (1920, 1080)
    } else if cover {
        (COVER_SOURCE_DIMENSION, COVER_SOURCE_DIMENSION)
    } else {
        (MAX_DIMENSION, MAX_DIMENSION)
    };
    limits.max_image_width = Some(width);
    limits.max_image_height = Some(height);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    if cover && image.width().max(image.height()) > COVER_DIMENSION {
        return Some(
            image
                .thumbnail(COVER_DIMENSION, COVER_DIMENSION)
                .into_rgba8(),
        );
    }
    Some(image.into_rgba8())
}

/// Poster bookkeeping on the SDL thread: what needs a download, what is in flight, what
/// failed, and what is on the GPU. It holds no thread and performs no I/O.
#[derive(Default)]
pub struct PosterCache {
    pending: Vec<String>,
    inflight: HashMap<String, Instant>,
    failed: HashMap<String, Instant>,
    ready: HashSet<String>,
}

impl PosterCache {
    /// Whether the poster's texture is on the GPU, so a card may draw it.
    pub fn is_ready(&self, key: &str) -> bool {
        self.ready.contains(key)
    }

    /// Posters that need a download now. The caller sends each one to a [`PosterFetcher`].
    pub fn take_requests(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending)
    }

    /// Records a finished download. A decoded poster is returned for its texture upload.
    pub fn finish(&mut self, key: String, image: Option<RgbaImage>) -> Option<(String, RgbaImage)> {
        self.inflight.remove(&key);
        match image {
            Some(image) => {
                self.failed.remove(&key);
                Some((key, image))
            }
            None => {
                self.failed.insert(key, Instant::now());
                None
            }
        }
    }

    /// Updates readiness for the posters on screen and queues the missing ones. `present`
    /// tells whether a poster's texture is on the GPU. Returns true when readiness changed.
    pub fn sync(&mut self, keys: &[String], present: impl Fn(&str) -> bool) -> bool {
        let mut changed = false;
        let now = Instant::now();
        for key in keys {
            if present(key) {
                self.failed.remove(key);
                changed |= self.ready.insert(key.clone());
                continue;
            }
            changed |= self.ready.remove(key);
            if let Some(&started) = self.inflight.get(key)
                && now.duration_since(started) < INFLIGHT_TIMEOUT
            {
                continue;
            }
            if let Some(&failed_at) = self.failed.get(key)
                && now.duration_since(failed_at) < FAILED_RETRY_AFTER
            {
                continue;
            }
            self.inflight.insert(key.clone(), now);
            self.pending.push(key.clone());
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn provider_covers_are_bounded_and_never_carry_an_account() {
        let key = cover_key(" http://img.example/a b.jpg ").unwrap();
        assert!(is_remote_texture(&key) && !is_hero(&key));
        assert_eq!(url(&key).as_deref(), Some("http://img.example/a%20b.jpg"));
        assert!(cache_path(Path::new("/x"), &key).is_none());
        for bad in [
            "",
            "/a.jpg",
            "file:///etc/passwd",
            "http://u:p@img.example/a.jpg",
            "http://img.example/a.jpg?username=u&password=p",
        ] {
            assert!(cover_key(bad).is_none(), "{bad}");
        }
        let mut data = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1000, 1500)
            .write_to(&mut data, image::ImageFormat::Jpeg)
            .unwrap();
        let cover = decode_for(&key, data.get_ref()).unwrap();
        assert_eq!(cover.height(), COVER_DIMENSION);
        assert!(decode_for("poster", data.get_ref()).is_none());
    }
    #[test]
    fn cinema_hd_decode_is_bounded_and_does_not_expand_poster_limits() {
        let key = hero_key("/a.jpg", true).unwrap();
        let mut data = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1920, 1080)
            .write_to(&mut data, image::ImageFormat::Jpeg)
            .unwrap();
        assert_eq!(
            decode_for(&key, data.get_ref()).unwrap().dimensions(),
            (1920, 1080)
        );
        assert!(decode_for("poster", data.get_ref()).is_none());
        assert!(hero_key("/../invalid.jpg", false).is_none());
    }
    #[test]
    fn hero_cache_keeps_eight_distinct_banners_and_bounds_storage() {
        let dir = std::env::temp_dir().join(format!("luma-hero-{}", std::process::id()));
        let mut keys = Vec::new();
        for n in 0..9 {
            let key = hero_key(&format!("/banner-{n}.jpg"), false).unwrap();
            let path = cache_path(&dir, &key).unwrap();
            store_cached(&path, &key, b"fixture");
            keys.push((key, path));
            if n == 7 {
                for (k, p) in &keys {
                    assert_eq!(cache_path(&dir, k).as_ref(), Some(p));
                }
            }
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 8);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn disk_cache_requires_the_same_poster_key() {
        let directory =
            std::env::temp_dir().join(format!("luma-poster-disk-{}", std::process::id()));
        let first = key("/first.jpg").unwrap();
        let second = key("/second.jpg").unwrap();
        let path = cache_path(&directory, &first).unwrap();
        let pixels = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(pixels.clone())
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        store_cached(&path, &first, png.get_ref());
        assert_eq!(read_cached(&path, &first), Some(pixels));
        assert!(read_cached(&path, &second).is_none());
        assert!(cache_path(&directory, &backdrop_key("/first.jpg").unwrap()).is_none());
        std::fs::remove_dir_all(directory).unwrap();
    }

    use super::*;

    #[test]
    fn backdrops_use_the_wider_size_and_the_same_name_checks() {
        assert_eq!(
            backdrop_key("/a_1.jpg").as_deref(),
            Some("tmdb-poster:w780/a_1.jpg")
        );
        assert_eq!(backdrop_key("/../x.jpg"), None);
        assert_eq!(key("/a_1.jpg").as_deref(), Some("tmdb-poster:w342/a_1.jpg"));
    }

    #[test]
    fn only_plain_poster_file_names_become_keys_and_urls() {
        assert_eq!(
            key("/abc_1-2.jpg").as_deref(),
            Some("tmdb-poster:w342/abc_1-2.jpg")
        );
        assert_eq!(
            url("tmdb-poster:w342/abc_1-2.jpg").as_deref(),
            Some("https://image.tmdb.org/t/p/w342/abc_1-2.jpg")
        );
        for path in [
            "",
            "/",
            "abc.jpg",
            "/../x.jpg",
            "/a b.jpg",
            "/a?x=1",
            "//host/x.jpg",
        ] {
            assert_eq!(key(path), None, "{path:?} must not become a poster key");
        }
        assert_eq!(url("https://example.test/x.jpg"), None);
    }

    #[test]
    fn decodes_a_png_poster_and_rejects_bytes_that_are_not_an_image() {
        let mut png = Vec::new();
        RgbaImage::from_pixel(2, 3, image::Rgba([9, 8, 7, 255]))
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let image = decode_for("poster", &png).unwrap();
        assert_eq!((image.width(), image.height()), (2, 3));
        assert!(decode_for("poster", b"<html>not a poster</html>").is_none());
    }

    #[test]
    fn each_poster_is_requested_once_until_it_is_on_the_gpu_or_fails() {
        let mut cache = PosterCache::default();
        let keys = vec!["tmdb-poster:w342/a.jpg".to_owned()];
        // Requested once; still downloading, so asking again queues nothing.
        assert!(!cache.sync(&keys, |_| false));
        assert_eq!(cache.take_requests(), keys);
        assert!(!cache.sync(&keys, |_| false));
        assert!(cache.take_requests().is_empty());
        assert!(!cache.is_ready(&keys[0]));
        // Downloaded and uploaded: ready.
        let image = RgbaImage::new(1, 1);
        assert!(cache.finish(keys[0].clone(), Some(image)).is_some());
        assert!(cache.sync(&keys, |_| true));
        assert!(cache.is_ready(&keys[0]));
        // Evicted from the GPU: not ready, and requested once more.
        assert!(cache.sync(&keys, |_| false));
        assert!(!cache.is_ready(&keys[0]));
        assert_eq!(cache.take_requests(), keys);
    }

    #[test]
    fn a_failed_download_is_not_retried_during_the_session() {
        let mut cache = PosterCache::default();
        let keys = vec!["tmdb-poster:w342/missing.jpg".to_owned()];
        cache.sync(&keys, |_| false);
        cache.take_requests();
        assert!(cache.finish(keys[0].clone(), None).is_none());
        cache.sync(&keys, |_| false);
        assert!(cache.take_requests().is_empty());
        assert!(!cache.is_ready(&keys[0]));
    }
}
