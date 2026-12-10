//! TMDB poster images for the Home rails.
//!
//! Posters are downloaded and decoded on a worker, so the SDL/render thread only uploads
//! finished pixels. The rails request what they show now, each poster is in flight at most
//! once, and a failed download is not retried during the session.

use image::RgbaImage;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Cursor,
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
/// A w342 poster is about 30 KB. The bounds only stop a hostile or broken reply.
const MAX_BYTES: u64 = 2 * 1024 * 1024;
const MAX_DIMENSION: u32 = 1024;
const MAX_ALLOC: u64 = 16 * 1024 * 1024;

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

fn url(key: &str) -> Option<String> {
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

/// Downloads and decodes posters on parallel worker threads (LIFO priority so currently visible
/// banners & favorites always load first and never stall behind older tabs).
pub struct PosterFetcher {
    queue: Arc<(Mutex<VecDeque<String>>, Condvar)>,
    replies: mpsc::Receiver<(String, Option<RgbaImage>)>,
}

impl PosterFetcher {
    pub fn new() -> Self {
        let queue = Arc::new((Mutex::new(VecDeque::<String>::new()), Condvar::new()));
        let (sender, replies) = mpsc::sync_channel(24);
        for worker_idx in 0..WORKER_COUNT {
            let queue = Arc::clone(&queue);
            let sender = sender.clone();
            let _ = thread::Builder::new()
                .name(format!("tmdb-posters-{worker_idx}"))
                .spawn(move || {
                    let agent = ureq::Agent::config_builder()
                        .timeout_global(Some(Duration::from_secs(6)))
                        .max_redirects(3)
                        .https_only(true)
                        .proxy(None)
                        .build()
                        .new_agent();
                    loop {
                        let key = {
                            let (lock, cvar) = &*queue;
                            let mut q = match lock.lock() {
                                Ok(g) => g,
                                Err(_) => break,
                            };
                            while q.is_empty() {
                                q = match cvar.wait(q) {
                                    Ok(g) => g,
                                    Err(_) => return,
                                };
                            }
                            // Pop from back (LIFO): most recently requested visible cards load first
                            q.pop_back()
                        };
                        let Some(key) = key else { continue };
                        let image = url(&key).and_then(|url| fetch(&agent, &url));
                        if sender.send((key, image)).is_err() {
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
            q.retain(|existing| existing != &key);
            if q.len() >= MAX_QUEUE_LEN {
                q.pop_front();
            }
            q.push_back(key);
            cvar.notify_one();
        }
    }

    pub fn try_recv(&self) -> Option<(String, Option<RgbaImage>)> {
        self.replies.try_recv().ok()
    }
}

impl Default for PosterFetcher {
    fn default() -> Self {
        Self::new()
    }
}

fn fetch(agent: &ureq::Agent, url: &str) -> Option<RgbaImage> {
    let response = agent.get(url).call().ok()?;
    let bytes = response
        .into_body()
        .with_config()
        .limit(MAX_BYTES)
        .read_to_vec()
        .ok()?;
    decode(&bytes)
}

fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    Some(reader.decode().ok()?.into_rgba8())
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
        let image = decode(&png).unwrap();
        assert_eq!((image.width(), image.height()), (2, 3));
        assert!(decode(b"<html>not a poster</html>").is_none());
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
