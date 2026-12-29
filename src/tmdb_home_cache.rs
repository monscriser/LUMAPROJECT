//! The last banner windows shown on Home. Artwork uses the poster workers' separate disk cache.

use crate::{
    model::Preferences,
    state::{TMDB_CARDS, TmdbCard},
    tmdb::TmdbSection,
};
use serde::{Deserialize, Serialize};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io::Read,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

const FILENAME: &str = "tmdb-home-banners.json";
const MAX_BYTES: u64 = 192 * 1024;
const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
type Rails = [Vec<TmdbCard>; TmdbSection::ALL.len()];

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Snapshot {
    context: u64,
    rails: Rails,
}

pub fn context(preferences: &Preferences) -> u64 {
    let mut hash = DefaultHasher::new();
    (
        "tmdb-home-banners-v1",
        preferences.tmdb_api_key.trim().is_empty(),
        &preferences.tmdb_language,
        &preferences.tmdb_region,
        preferences.iptv_server_url.trim(),
        preferences.iptv_username.trim(),
    )
        .hash(&mut hash);
    for section in TmdbSection::ALL {
        let widget = section.widget();
        (
            preferences.has_widget(widget),
            preferences.tmdb_page(widget),
        )
            .hash(&mut hash);
    }
    hash.finish()
}

pub struct HomeBannerCache {
    context: u64,
    warm: Rails,
    last_queued: Option<Snapshot>,
    next_sample: Instant,
    writer: mpsc::SyncSender<Snapshot>,
}

impl HomeBannerCache {
    pub fn new(directory: &Path, context: u64) -> Self {
        let path = directory.join(FILENAME);
        let last_queued = load(&path, context);
        let warm = last_queued
            .as_ref()
            .map_or_else(Rails::default, |saved| saved.rails.clone());
        let restored = warm.iter().map(Vec::len).sum::<usize>();
        if restored > 0 {
            eprintln!("Luma TMDB Home cache: restored {restored} banners");
        }
        let (writer, pending) = mpsc::sync_channel::<Snapshot>(1);
        let _ = std::thread::Builder::new()
            .name("tmdb-home-cache".into())
            .spawn(move || {
                while let Ok(snapshot) = pending.recv() {
                    if let Ok(bytes) = serde_json::to_vec(&snapshot)
                        && bytes.len() as u64 <= MAX_BYTES
                        && let Err(error) = crate::storage::write_atomic(&path, &bytes)
                    {
                        eprintln!("Luma TMDB Home cache: {error}");
                    }
                }
            });
        Self {
            context,
            warm,
            last_queued,
            next_sample: Instant::now(),
            writer,
        }
    }

    pub fn cards(&self, section: TmdbSection) -> &[TmdbCard] {
        &self.warm[section.index()]
    }

    pub fn set_context(&mut self, context: u64) -> bool {
        if self.context == context {
            return false;
        }
        self.context = context;
        self.warm = Rails::default();
        self.last_queued = None;
        true
    }

    pub fn sample_due(&mut self, now: Instant) -> bool {
        if now < self.next_sample {
            return false;
        }
        self.next_sample = now + Duration::from_secs(2);
        true
    }

    /// Keep the previous titles while live results are incomplete or while a selection is active.
    pub fn update(&mut self, mut live: Rails, may_replace: bool) -> bool {
        let mut changed = false;
        for (cached, current) in self.warm.iter_mut().zip(&mut live) {
            if cached.is_empty() {
                continue;
            }
            if may_replace && current.len() >= cached.len() {
                changed = true;
                cached.clear();
            } else {
                *current = cached.clone();
            }
        }
        let snapshot = Snapshot {
            context: self.context,
            rails: live,
        };
        if snapshot.rails.iter().any(|rail| !rail.is_empty())
            && self.last_queued.as_ref() != Some(&snapshot)
            && self.writer.try_send(snapshot.clone()).is_ok()
        {
            self.last_queued = Some(snapshot);
        }
        changed
    }
}

fn load(path: &Path, context: u64) -> Option<Snapshot> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file()
        || metadata.len() > MAX_BYTES
        || metadata.modified().ok()?.elapsed().ok()? > MAX_AGE
    {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let mut saved: Snapshot = serde_json::from_slice(&bytes).ok()?;
    if saved.context != context || saved.rails.iter().any(|cards| cards.len() > TMDB_CARDS) {
        return None;
    }
    for card in saved.rails.iter_mut().flatten() {
        card.poster = card
            .poster_path
            .as_deref()
            .and_then(crate::tmdb_images::key);
    }
    Some(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::TmdbCardMediaType;

    #[test]
    fn restores_the_same_titles_and_rebuilds_the_validated_poster_keys() {
        let directory =
            std::env::temp_dir().join(format!("luma-tmdb-banners-{}", std::process::id()));
        let file = directory.join(FILENAME);
        let mut saved = Snapshot {
            context: 23,
            rails: Rails::default(),
        };
        let section = TmdbSection::TrendingMovies;
        saved.rails[section.index()].push(TmdbCard {
            title: "Last banner".into(),
            year: "2026".into(),
            rating: 8.0,
            poster: Some("untrusted texture key".into()),
            tmdb_id: 9,
            media_type: TmdbCardMediaType::Movie,
            poster_path: Some("/banner.jpg".into()),
            backdrop_path: None,
            overview: String::new(),
        });
        crate::storage::write_atomic(&file, &serde_json::to_vec(&saved).unwrap()).unwrap();
        let mut cache = HomeBannerCache::new(&directory, 23);
        let cards = cache.cards(section);
        assert_eq!(cards[0].title, "Last banner");
        assert_eq!(
            cards[0].poster.as_deref(),
            Some("tmdb-poster:w342/banner.jpg")
        );
        assert!(load(&file, 24).is_none());
        assert!(!cache.update(Rails::default(), true));
        assert!(!cache.update(saved.rails.clone(), false));
        assert!(!cache.cards(section).is_empty());
        assert!(cache.set_context(24));
        assert!(cache.cards(section).is_empty());
        drop(cache);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
