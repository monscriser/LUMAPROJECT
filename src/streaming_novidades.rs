//! Smart streaming releases hub ("Novidades") crossed with the user's Xtream IPTV catalog.
//!
//! Primary data source (free, keyless, real Brazilian catalog entry dates):
//!   JustWatch GraphQL (`https://apis.justwatch.com/graphql`, `country: BR`, `language: pt`).
//! Fallback source when JustWatch is unreachable:
//!   TMDB weekly trending / BR watch-provider discovery (reusing the user's TMDB key if configured).
//!
//! Releases are cached on disk (`streaming_novidades_cache.json`, zero credentials) so unmatched
//! releases remain pending and automatically appear as soon as the IPTV provider adds them.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const JUSTWATCH_GRAPHQL: &str = "https://apis.justwatch.com/graphql";
const CACHE_FILE: &str = "streaming_novidades_cache.json";
/// Automatic refresh interval: every 24 hours (or on next launch if >24h elapsed while TV was off).
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
/// Minimum cooldown between manual refreshes to respect external API rate limits (5 minutes).
pub const MANUAL_REFRESH_COOLDOWN_SECS: u64 = 5 * 60;
/// Rolling 7-day window for "Novidades da Semana".
pub const ROLLING_WINDOW_DAYS: i64 = 7;
/// Strict 5 MB storage cap for compact persistent release cache (TV has ~400 MB free).
pub const MAX_CACHE_BYTES: usize = 5 * 1024 * 1024;

/// JustWatch package short codes monitored for Brazil (`country: BR`).
const BR_PACKAGES: &[&str] = &[
    "nfx", "nfa", "amp", "prv", "mxx", "hbm", "hmc", "dnp", "pmp", "atp", "gbp", "cru", "clv",
    "mbi", "plp", "old",
];

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Platform {
    Netflix,
    PrimeVideo,
    HboMax,
    DisneyPlus,
    ParamountPlus,
    AppleTvPlus,
    Globoplay,
    Crunchyroll,
    Other(String),
}

impl Platform {
    pub fn from_justwatch(short_name: &str, clear_name: &str) -> Self {
        match short_name.to_ascii_lowercase().as_str() {
            "nfx" | "nfa" => Self::Netflix,
            "amp" | "prv" => Self::PrimeVideo,
            "mxx" | "hbm" | "hmc" => Self::HboMax,
            "dnp" => Self::DisneyPlus,
            "pmp" => Self::ParamountPlus,
            "atp" => Self::AppleTvPlus,
            "gbp" => Self::Globoplay,
            "cru" => Self::Crunchyroll,
            _ => {
                let lower = clear_name.to_ascii_lowercase();
                if lower.contains("netflix") {
                    Self::Netflix
                } else if lower.contains("prime") {
                    Self::PrimeVideo
                } else if lower.contains("max") || lower.contains("hbo") {
                    Self::HboMax
                } else if lower.contains("disney") {
                    Self::DisneyPlus
                } else if lower.contains("paramount") {
                    Self::ParamountPlus
                } else if lower.contains("apple") {
                    Self::AppleTvPlus
                } else if lower.contains("globo") {
                    Self::Globoplay
                } else if lower.contains("crunchyroll") {
                    Self::Crunchyroll
                } else {
                    Self::Other(clear_name.trim().to_string())
                }
            }
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Netflix => "Netflix",
            Self::PrimeVideo => "Prime Video",
            Self::HboMax => "HBO Max",
            Self::DisneyPlus => "Disney+",
            Self::ParamountPlus => "Paramount+",
            Self::AppleTvPlus => "Apple TV+",
            Self::Globoplay => "Globoplay",
            Self::Crunchyroll => "Crunchyroll",
            Self::Other(name) if !name.is_empty() => name.as_str(),
            Self::Other(_) => "Streaming",
        }
    }

    /// Brand accent RGBA for platform badge pills.
    #[allow(dead_code)]
    pub fn badge_color(&self) -> (u8, u8, u8) {
        match self {
            Self::Netflix => (229, 9, 20),
            Self::PrimeVideo => (0, 168, 225),
            Self::HboMax => (114, 46, 209),
            Self::DisneyPlus => (17, 60, 207),
            Self::ParamountPlus => (0, 100, 255),
            Self::AppleTvPlus => (44, 44, 46),
            Self::Globoplay => (251, 51, 51),
            Self::Crunchyroll => (244, 117, 33),
            Self::Other(_) => (72, 84, 104),
        }
    }

    pub fn is_other_platform(&self) -> bool {
        !matches!(
            self,
            Self::Netflix | Self::PrimeVideo | Self::HboMax | Self::DisneyPlus
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NovidadeCategory {
    AddedToday,
    Movies,
    Series,
    Animes,
    Netflix,
    PrimeVideo,
    HboMax,
    DisneyPlus,
    OtherPlatforms,
    NewSeasons,
    NewEpisodes,
}

impl NovidadeCategory {
    pub const ALL: [Self; 11] = [
        Self::AddedToday,
        Self::Movies,
        Self::Series,
        Self::Animes,
        Self::Netflix,
        Self::PrimeVideo,
        Self::HboMax,
        Self::DisneyPlus,
        Self::OtherPlatforms,
        Self::NewSeasons,
        Self::NewEpisodes,
    ];

    pub fn label_pt(self) -> &'static str {
        match self {
            Self::AddedToday => "Adicionados hoje",
            Self::Movies => "Filmes",
            Self::Series => "Séries",
            Self::Animes => "Animes",
            Self::Netflix => "Netflix",
            Self::PrimeVideo => "Prime Video",
            Self::HboMax => "HBO Max",
            Self::DisneyPlus => "Disney+",
            Self::OtherPlatforms => "Demais plataformas",
            Self::NewSeasons => "Novas temporadas",
            Self::NewEpisodes => "Novos episódios",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            Self::AddedToday => "Added today",
            Self::Movies => "Movies",
            Self::Series => "Series",
            Self::Animes => "Anime",
            Self::Netflix => "Netflix",
            Self::PrimeVideo => "Prime Video",
            Self::HboMax => "HBO Max",
            Self::DisneyPlus => "Disney+",
            Self::OtherPlatforms => "Other platforms",
            Self::NewSeasons => "New seasons",
            Self::NewEpisodes => "New episodes",
        }
    }

    pub fn matches(self, item: &StreamingRelease, today_epoch_days: i64) -> bool {
        let age = parse_ymd_days(&item.added_date)
            .map(|d| (today_epoch_days - d).max(0) as u32)
            .unwrap_or(item.days_ago);
        if i64::from(age) > ROLLING_WINDOW_DAYS {
            return false;
        }
        match self {
            Self::AddedToday => age == 0,
            Self::Movies => item.media_type == ReleaseMediaType::Movie,
            Self::Series => item.media_type == ReleaseMediaType::Series && !item.is_anime,
            Self::Animes => item.is_anime,
            Self::Netflix => item.platforms.contains(&Platform::Netflix),
            Self::PrimeVideo => item.platforms.contains(&Platform::PrimeVideo),
            Self::HboMax => item.platforms.contains(&Platform::HboMax),
            Self::DisneyPlus => item.platforms.contains(&Platform::DisneyPlus),
            Self::OtherPlatforms => item.platforms.iter().any(Platform::is_other_platform),
            Self::NewSeasons => {
                item.media_type == ReleaseMediaType::Series && item.season_number.unwrap_or(0) > 1
            }
            Self::NewEpisodes => item.media_type == ReleaseMediaType::Series && item.is_new_episode,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ReleaseMediaType {
    Movie,
    Series,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamingRelease {
    pub id: String,
    pub media_type: ReleaseMediaType,
    pub title: String,
    pub original_title: String,
    pub year: Option<u16>,
    pub tmdb_id: Option<u32>,
    pub imdb_id: Option<String>,
    pub season_number: Option<u32>,
    pub is_new_episode: bool,
    #[serde(default)]
    pub is_anime: bool,
    pub platforms: Vec<Platform>,
    /// Real catalog entry date (`YYYY-MM-DD`) on the Brazilian streaming platform.
    pub added_date: String,
    pub days_ago: u32,
    pub poster_key: Option<String>,
    pub overview: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchedNovidade {
    pub release: StreamingRelease,
    pub iptv_id: String,
    pub iptv_title: String,
    pub iptv_extension: Option<String>,
    pub iptv_image: Option<String>,
}

/// Lightweight normalized view of an Xtream IPTV catalog item used to build the cross-index once.
#[derive(Clone, Debug)]
pub struct IptvIndexRecord {
    pub id: String,
    pub title: String,
    pub media_type: ReleaseMediaType,
    pub extension: Option<String>,
    pub image: Option<String>,
    pub tmdb_id: Option<u32>,
    pub imdb_id: Option<String>,
}

/// O(N) hash index over the user's Xtream IPTV catalog so matching hundreds of streaming releases
/// takes < 2 ms without repeated full scans.
#[derive(Default, Debug)]
pub struct IptvCatalogIndex {
    records: Vec<IptvIndexRecord>,
    by_tmdb_movie: HashMap<u32, Vec<usize>>,
    by_tmdb_series: HashMap<u32, Vec<usize>>,
    by_imdb: HashMap<String, Vec<usize>>,
    by_title_movie: HashMap<String, Vec<usize>>,
    by_title_series: HashMap<String, Vec<usize>>,
    record_years: Vec<Option<u16>>,
}

impl IptvCatalogIndex {
    pub fn build(records: Vec<IptvIndexRecord>) -> Self {
        let mut idx = Self {
            record_years: Vec::with_capacity(records.len()),
            ..Self::default()
        };
        for (i, rec) in records.iter().enumerate() {
            let (norm, year) = normalize_iptv_title(&rec.title);
            idx.record_years.push(year);
            if let Some(tid) = rec.tmdb_id {
                match rec.media_type {
                    ReleaseMediaType::Movie => idx.by_tmdb_movie.entry(tid).or_default().push(i),
                    ReleaseMediaType::Series => idx.by_tmdb_series.entry(tid).or_default().push(i),
                }
            }
            if let Some(ref imdb) = rec.imdb_id {
                let clean = imdb.trim().to_ascii_lowercase();
                if clean.starts_with("tt") {
                    idx.by_imdb.entry(clean).or_default().push(i);
                }
            }
            if !norm.is_empty() {
                match rec.media_type {
                    ReleaseMediaType::Movie => idx.by_title_movie.entry(norm).or_default().push(i),
                    ReleaseMediaType::Series => {
                        idx.by_title_series.entry(norm).or_default().push(i)
                    }
                }
            }
        }
        idx.records = records;
        idx
    }

    /// Finds the best matching IPTV item for a streaming release, prioritizing TMDB ID, IMDb ID,
    /// then normalized Portuguese/original title with year verification.
    pub fn find_match(&self, release: &StreamingRelease) -> Option<&IptvIndexRecord> {
        // 1. Exact TMDB ID match (same media type)
        if let Some(tid) = release.tmdb_id {
            let bucket = match release.media_type {
                ReleaseMediaType::Movie => self.by_tmdb_movie.get(&tid),
                ReleaseMediaType::Series => self.by_tmdb_series.get(&tid),
            };
            if let Some(indices) = bucket
                && let Some(&i) = pick_best_candidate(indices, &self.records)
            {
                return Some(&self.records[i]);
            }
        }

        // 2. Exact IMDb ID match (same media type)
        if let Some(ref imdb) = release.imdb_id {
            let key = imdb.trim().to_ascii_lowercase();
            if let Some(indices) = self.by_imdb.get(&key) {
                let typed: Vec<usize> = indices
                    .iter()
                    .copied()
                    .filter(|&i| self.records[i].media_type == release.media_type)
                    .collect();
                if let Some(&i) = pick_best_candidate(&typed, &self.records) {
                    return Some(&self.records[i]);
                }
            }
        }

        // 3. Normalized Portuguese title or original title match (with year check when available)
        let title_map = match release.media_type {
            ReleaseMediaType::Movie => &self.by_title_movie,
            ReleaseMediaType::Series => &self.by_title_series,
        };
        for raw_title in [&release.title, &release.original_title] {
            let (norm, title_year) = normalize_iptv_title(raw_title);
            if norm.len() < 2 {
                continue;
            }
            let target_year = release.year.or(title_year);
            if let Some(indices) = title_map.get(&norm) {
                let year_ok: Vec<usize> = indices
                    .iter()
                    .copied()
                    .filter(|&i| match (target_year, self.record_years[i]) {
                        (Some(a), Some(b)) => a.abs_diff(b) <= 1,
                        _ => true,
                    })
                    .collect();
                if let Some(&i) = pick_best_candidate(&year_ok, &self.records) {
                    return Some(&self.records[i]);
                }
            }
        }

        None
    }

    /// Crosses a list of streaming releases against this IPTV index, returning deduplicated,
    /// exclusively IPTV-available items sorted by real catalog entry date descending.
    pub fn cross_match(&self, releases: &[StreamingRelease]) -> Vec<MatchedNovidade> {
        let deduped = deduplicate_releases(releases);
        let mut matched = Vec::new();
        let mut seen_iptv: HashSet<(ReleaseMediaType, String, Option<u32>)> = HashSet::new();
        for release in deduped {
            if let Some(rec) = self.find_match(&release) {
                let key = (rec.media_type, rec.id.clone(), release.season_number);
                if !seen_iptv.insert(key) {
                    continue;
                }
                matched.push(MatchedNovidade {
                    release,
                    iptv_id: rec.id.clone(),
                    iptv_title: rec.title.clone(),
                    iptv_extension: rec.extension.clone(),
                    iptv_image: rec.image.clone(),
                });
            }
        }
        matched.sort_by(|a, b| {
            b.release
                .added_date
                .cmp(&a.release.added_date)
                .then_with(|| a.release.title.cmp(&b.release.title))
        });
        matched
    }
}

/// Prefer non-subtitled (dubbed/default) IPTV stream when multiple variants exist (e.g. 4K vs [L]).
fn pick_best_candidate<'a>(indices: &'a [usize], records: &[IptvIndexRecord]) -> Option<&'a usize> {
    if indices.is_empty() {
        return None;
    }
    indices
        .iter()
        .find(|&&i| {
            let lower = records[i].title.to_ascii_lowercase();
            !lower.contains("[l]") && !lower.contains("(l)") && !lower.contains("legendad")
        })
        .or_else(|| indices.first())
}

/// Normalizes an IPTV or streaming title by folding accents, removing quality/audio/subtitle tags
/// (`4K`, `FHD`, `HD`, `DUBLADO`, `LEGENDADO`, `[L]`, etc.), and extracting any release year.
pub fn normalize_iptv_title(raw: &str) -> (String, Option<u16>) {
    let mut year: Option<u16> = None;
    let folded = fold_ascii_lower(raw);

    // Extract 4-digit year in parentheses/brackets or standalone at end
    let bytes = folded.as_bytes();
    for i in 0..bytes.len().saturating_sub(3) {
        if bytes[i..i + 4].iter().all(|b| b.is_ascii_digit()) {
            let before_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            let after_ok = i + 4 == bytes.len() || !bytes[i + 4].is_ascii_alphanumeric();
            if before_ok
                && after_ok
                && let Ok(y) = folded[i..i + 4].parse::<u16>()
                && (1920..=2035).contains(&y)
            {
                year = Some(y);
            }
        }
    }

    // Strip bracketed/parenthesized segments like [4K], (2026), [L], (Dublado), (FHD)
    let mut cleaned = String::with_capacity(folded.len());
    let mut depth_sq = 0usize;
    let mut depth_pa = 0usize;
    for ch in folded.chars() {
        match ch {
            '[' => depth_sq += 1,
            ']' => depth_sq = depth_sq.saturating_sub(1),
            '(' => depth_pa += 1,
            ')' => depth_pa = depth_pa.saturating_sub(1),
            _ if depth_sq == 0 && depth_pa == 0 => {
                if ch.is_ascii_alphanumeric() {
                    cleaned.push(ch);
                } else {
                    cleaned.push(' ');
                }
            }
            _ => cleaned.push(' '),
        }
    }

    let mut words: Vec<&str> = Vec::new();
    for token in cleaned.split_whitespace() {
        if is_noise_tag(token) {
            continue;
        }
        // Drop standalone year token if it matches extracted year
        if let Some(y) = year
            && token.len() == 4
            && token.parse::<u16>().ok() == Some(y)
        {
            continue;
        }
        words.push(token);
    }

    (words.join(" "), year)
}

fn is_noise_tag(token: &str) -> bool {
    matches!(
        token,
        "4k" | "uhd"
            | "fhd"
            | "hd"
            | "sd"
            | "cam"
            | "hdr"
            | "hdr10"
            | "hevc"
            | "h265"
            | "h264"
            | "1080p"
            | "720p"
            | "2160p"
            | "dublado"
            | "dub"
            | "legendado"
            | "leg"
            | "dual"
            | "nacional"
            | "ptbr"
            | "br"
            | "l"
            | "d"
            | "audio"
            | "completo"
            | "remux"
            | "webrip"
            | "webdl"
            | "bluray"
    )
}

fn fold_ascii_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let mapped = match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' | 'Á' | 'À' | 'Â' | 'Ã' | 'Ä' | 'Å' => {
                'a'
            }
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            _ => ch.to_ascii_lowercase(),
        };
        out.push(mapped);
    }
    out
}

/// Deduplicates releases by `(media_type, tmdb_id or normalized title, season_number)`, merging
/// platforms and keeping the most recent `added_date`.
pub fn deduplicate_releases(releases: &[StreamingRelease]) -> Vec<StreamingRelease> {
    let mut by_key: HashMap<String, StreamingRelease> = HashMap::new();
    for rel in releases {
        let id_part = rel
            .tmdb_id
            .map(|id| format!("t:{id}"))
            .unwrap_or_else(|| format!("n:{}", normalize_iptv_title(&rel.title).0));
        let key = format!(
            "{:?}:{}:{}",
            rel.media_type,
            id_part,
            rel.season_number.unwrap_or(0)
        );
        match by_key.get_mut(&key) {
            Some(existing) => {
                for p in &rel.platforms {
                    if !existing.platforms.contains(p) {
                        existing.platforms.push(p.clone());
                    }
                }
                if rel.added_date > existing.added_date {
                    existing.added_date = rel.added_date.clone();
                    existing.days_ago = rel.days_ago;
                }
                existing.is_new_episode |= rel.is_new_episode;
                if existing.poster_key.is_none() {
                    existing.poster_key = rel.poster_key.clone();
                }
                if existing.imdb_id.is_none() {
                    existing.imdb_id = rel.imdb_id.clone();
                }
            }
            None => {
                by_key.insert(key, rel.clone());
            }
        }
    }
    let mut list: Vec<StreamingRelease> = by_key.into_values().collect();
    list.sort_by(|a, b| {
        b.added_date
            .cmp(&a.added_date)
            .then_with(|| a.title.cmp(&b.title))
    });
    list
}

/// Returns only the categories that have at least one matched IPTV item.
pub fn active_categories(items: &[MatchedNovidade]) -> Vec<NovidadeCategory> {
    let today = today_epoch_days();
    NovidadeCategory::ALL
        .into_iter()
        .filter(|&cat| items.iter().any(|m| cat.matches(&m.release, today)))
        .collect()
}

/// Filters matched items for a given category, already ordered by real `added_date` descending.
pub fn items_for_category<'a>(
    items: &'a [MatchedNovidade],
    category: NovidadeCategory,
) -> Vec<&'a MatchedNovidade> {
    let today = today_epoch_days();
    items
        .iter()
        .filter(|m| category.matches(&m.release, today))
        .collect()
}

/// Formats a `YYYY-MM-DD` real catalog entry date as `Hoje`, `Ontem`, or `DD/MM`.
pub fn format_added_badge(added_date: &str, portuguese: bool) -> String {
    let today = today_epoch_days();
    if let Some(days) = parse_ymd_days(added_date) {
        let diff = today - days;
        if diff <= 0 {
            return if portuguese {
                "Hoje".to_string()
            } else {
                "Today".to_string()
            };
        }
        if diff == 1 {
            return if portuguese {
                "Ontem".to_string()
            } else {
                "Yesterday".to_string()
            };
        }
    }
    if added_date.len() >= 10 {
        format!("{}/{}", &added_date[8..10], &added_date[5..7])
    } else {
        added_date.to_string()
    }
}

pub fn today_epoch_days() -> i64 {
    (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86_400) as i64
}

fn ymd_days_ago(days_ago: u32) -> String {
    let z = today_epoch_days() - i64::from(days_ago) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn parse_ymd_days(ymd: &str) -> Option<i64> {
    if ymd.len() < 10 {
        return None;
    }
    let y: i64 = ymd.get(0..4)?.parse().ok()?;
    let m: i64 = ymd.get(5..7)?.parse().ok()?;
    let d: i64 = ymd.get(8..10)?.parse().ok()?;
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe as i64 - 719_468)
}

#[derive(Serialize, Deserialize, Default)]
struct DiskCache {
    fetched_at_secs: u64,
    releases: Vec<StreamingRelease>,
}

fn load_disk_cache(dir: &Path) -> Option<DiskCache> {
    let raw = std::fs::read_to_string(dir.join(CACHE_FILE)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_disk_cache(dir: &Path, releases: &[StreamingRelease]) -> u64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut trimmed = releases.to_vec();
    loop {
        let payload = DiskCache {
            fetched_at_secs: now,
            releases: trimmed.clone(),
        };
        if let Ok(json) = serde_json::to_string(&payload) {
            if json.len() <= MAX_CACHE_BYTES || trimmed.len() <= 20 {
                let _ = std::fs::write(dir.join(CACHE_FILE), json);
                break;
            }
        }
        let next_len = trimmed.len() * 3 / 4;
        trimmed.truncate(next_len);
    }
    now
}

/// Formats a Unix timestamp (seconds) as `DD/MM HH:MM` in the TV's local offset (UTC-3 default or passed).
pub fn format_last_updated(fetched_at_secs: u64, offset_secs: i64, portuguese: bool) -> String {
    let local = (fetched_at_secs as i64 + offset_secs).max(0) as u64;
    let days = (local / 86_400) as i64 + 719_468;
    let doe = days.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let hh = (local % 86_400) / 3_600;
    let mm = (local % 3_600) / 60;
    if portuguese {
        format!("Atualizado em {d:02}/{m:02} às {hh:02}:{mm:02}")
    } else {
        format!("Updated {d:02}/{m:02} at {hh:02}:{mm:02}")
    }
}

/// Payload returned by `StreamingNovidadesService` including the persisted last-update timestamp.
#[derive(Debug)]
pub struct NovidadesFetchResult {
    pub fetched_at_secs: u64,
    pub releases: Vec<StreamingRelease>,
    /// Nothing new could be fetched (no network, or the clock is not set yet): ask again soon.
    pub retry: bool,
}

/// Async background worker that fetches Brazilian streaming releases from JustWatch GraphQL
/// (strict 7-day rolling window, 24h persistent disk cache <= 5 MB, automatic TMDB fallback).
pub struct StreamingNovidadesService {
    requests: mpsc::SyncSender<FetchJob>,
    replies: mpsc::Receiver<Result<NovidadesFetchResult, String>>,
}

struct FetchJob {
    cache_dir: Option<PathBuf>,
    tmdb_api_key: Option<String>,
    force_refresh: bool,
}

impl StreamingNovidadesService {
    pub fn new() -> Self {
        let (requests, jobs) = mpsc::sync_channel::<FetchJob>(2);
        let (sender, replies) = mpsc::sync_channel(2);
        let _ = thread::Builder::new()
            .name("streaming-novidades".into())
            .spawn(move || {
                let agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(12)))
                    .max_redirects(3)
                    .https_only(true)
                    .build()
                    .new_agent();
                while let Ok(job) = jobs.recv() {
                    let result = run_fetch(&agent, &job);
                    if sender.send(result).is_err() {
                        break;
                    }
                }
            });
        Self { requests, replies }
    }

    pub fn request(
        &self,
        cache_dir: Option<PathBuf>,
        tmdb_api_key: Option<String>,
        force_refresh: bool,
    ) {
        let _ = self.requests.try_send(FetchJob {
            cache_dir,
            tmdb_api_key,
            force_refresh,
        });
    }

    pub fn try_recv(&self) -> Result<Result<NovidadesFetchResult, String>, mpsc::TryRecvError> {
        self.replies.try_recv()
    }
}

impl Default for StreamingNovidadesService {
    fn default() -> Self {
        Self::new()
    }
}

fn run_fetch(agent: &ureq::Agent, job: &FetchJob) -> Result<NovidadesFetchResult, String> {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    run_fetch_at(agent, job, now_secs)
}

/// Any earlier clock is wrong: TVs start with one until the network sets it.
const CLOCK_SET_AFTER: u64 = 1_750_000_000;

fn run_fetch_at(
    agent: &ureq::Agent,
    job: &FetchJob,
    now_secs: u64,
) -> Result<NovidadesFetchResult, String> {
    let today = (now_secs / 86_400) as i64;

    // Serve fresh 24h disk cache immediately (and prune any item older than 7 days)
    let cached_prev = job.cache_dir.as_deref().and_then(load_disk_cache);
    if now_secs < CLOCK_SET_AFTER {
        // Without the date neither the 24h limit nor the 7-day window means anything.
        return match cached_prev {
            Some(cached) if !cached.releases.is_empty() => Ok(NovidadesFetchResult {
                fetched_at_secs: cached.fetched_at_secs,
                releases: cached.releases,
                retry: true,
            }),
            _ => Err("Aguardando a data da TV".to_string()),
        };
    }
    if !job.force_refresh
        && let Some(ref cached) = cached_prev
        && !cached.releases.is_empty()
        && now_secs.saturating_sub(cached.fetched_at_secs) < REFRESH_INTERVAL.as_secs()
    {
        let fresh_window: Vec<StreamingRelease> = cached
            .releases
            .iter()
            .filter(|r| {
                parse_ymd_days(&r.added_date).is_some_and(|d| (today - d) <= ROLLING_WINDOW_DAYS)
            })
            .cloned()
            .collect();
        if !fresh_window.is_empty() {
            return Ok(NovidadesFetchResult {
                fetched_at_secs: cached.fetched_at_secs,
                releases: fresh_window,
                retry: false,
            });
        }
    }

    // Fetch real Brazilian catalog additions from JustWatch GraphQL for the exact 7-day rolling window
    let days_to_query: &[u32] = &[0, 1, 2, 3, 4, 5, 6];
    let mut all = Vec::new();
    let mut any_jw_ok = false;

    for &days_ago in days_to_query {
        let date = ymd_days_ago(days_ago);
        if let Ok(mut day_items) = fetch_justwatch_day(agent, &date, days_ago) {
            any_jw_ok = true;
            all.append(&mut day_items);
        }
        thread::sleep(Duration::from_millis(120));
    }

    // Fallback to TMDB if JustWatch failed completely and a TMDB key is available
    if (!any_jw_ok || all.is_empty())
        && let Some(ref key) = job.tmdb_api_key
        && !key.trim().is_empty()
        && let Ok(mut fallback) = fetch_tmdb_fallback(agent, key.trim())
    {
        all.append(&mut fallback);
    }

    // Incremental merge: keep previously cached releases still inside the 7-day rolling window
    let fetched_any = !all.is_empty();
    let prev_stamp = cached_prev.as_ref().map(|prev| prev.fetched_at_secs);
    if let Some(prev) = cached_prev {
        for item in prev.releases {
            if let Some(d) = parse_ymd_days(&item.added_date)
                && (today - d) <= ROLLING_WINDOW_DAYS
            {
                all.push(item);
            }
        }
    }

    let deduped = deduplicate_releases(&all);
    if deduped.is_empty() {
        return Err("Nenhuma novidade encontrada nos últimos 7 dias".to_string());
    }
    if !fetched_any {
        // Only old releases: keep their date, so the next attempt is not held back for 24h.
        return Ok(NovidadesFetchResult {
            fetched_at_secs: prev_stamp.unwrap_or(now_secs),
            releases: deduped,
            retry: true,
        });
    }
    let saved_at = match job.cache_dir.as_deref() {
        Some(dir) => save_disk_cache(dir, &deduped),
        None => now_secs,
    };
    Ok(NovidadesFetchResult {
        fetched_at_secs: saved_at,
        releases: deduped,
        retry: false,
    })
}

fn fetch_justwatch_day(
    agent: &ureq::Agent,
    date: &str,
    days_ago: u32,
) -> Result<Vec<StreamingRelease>, String> {
    let query = r#"query GetNew($country: Country!, $language: Language!, $date: Date!, $first: Int!, $packages: [String!]) {
      newTitles(country: $country, date: $date, first: $first, filter: { packages: $packages }) {
        edges {
          node {
            id
            objectId
            objectType
            ... on Movie {
              content(country: $country, language: $language) {
                title
                originalTitle
                originalReleaseYear
                shortDescription
                posterUrl
                externalIds { imdbId tmdbId }
              }
              offers(country: $country, platform: WEB) {
                monetizationType
                package { shortName clearName }
              }
            }
            ... on Season {
              content(country: $country, language: $language) {
                seasonNumber
                originalReleaseYear
                posterUrl
                externalIds { imdbId tmdbId }
              }
              show {
                objectId
                content(country: $country, language: $language) {
                  title
                  originalTitle
                  originalReleaseYear
                  shortDescription
                  posterUrl
                  externalIds { imdbId tmdbId }
                }
              }
              offers(country: $country, platform: WEB) {
                monetizationType
                package { shortName clearName }
              }
            }
          }
        }
      }
    }"#;

    let body = serde_json::json!({
        "query": query,
        "variables": {
            "country": "BR",
            "language": "pt",
            "date": date,
            "first": 40,
            "packages": BR_PACKAGES,
        }
    });

    let body_str = serde_json::to_string(&body).map_err(|e| format!("JustWatch serialize: {e}"))?;
    let response = agent
        .post(JUSTWATCH_GRAPHQL)
        .header("User-Agent", "Mozilla/5.0")
        .header("Content-Type", "application/json")
        .send(body_str.as_str())
        .map_err(|e| format!("JustWatch error: {e}"))?;

    let text = response
        .into_body()
        .read_to_string()
        .map_err(|e| format!("JustWatch read error: {e}"))?;
    let json: Value = serde_json::from_str(&text).map_err(|e| format!("JustWatch JSON: {e}"))?;

    let edges = json
        .pointer("/data/newTitles/edges")
        .and_then(Value::as_array)
        .ok_or_else(|| "JustWatch missing edges".to_string())?;

    let mut out = Vec::new();
    for edge in edges {
        let Some(node) = edge.get("node") else {
            continue;
        };
        let obj_type = node.get("objectType").and_then(Value::as_str).unwrap_or("");
        let offers = node.get("offers").and_then(Value::as_array);
        let platforms = extract_flatrate_platforms(offers);
        if platforms.is_empty() {
            continue;
        }

        match obj_type {
            "MOVIE" => {
                let Some(content) = node.get("content") else {
                    continue;
                };
                let title = content
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if title.is_empty() {
                    continue;
                }
                let orig = content
                    .get("originalTitle")
                    .and_then(Value::as_str)
                    .unwrap_or(title)
                    .trim();
                let year = content
                    .get("originalReleaseYear")
                    .and_then(Value::as_u64)
                    .and_then(|y| u16::try_from(y).ok());
                let tmdb_id = parse_tmdb_id(content.pointer("/externalIds/tmdbId"));
                let imdb_id = content
                    .pointer("/externalIds/imdbId")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let poster_key = content
                    .get("posterUrl")
                    .and_then(Value::as_str)
                    .and_then(crate::tmdb_images::justwatch_key);
                let overview = content
                    .get("shortDescription")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let id = format!(
                    "m:{}",
                    node.get("objectId").and_then(Value::as_u64).unwrap_or(0)
                );
                out.push(StreamingRelease {
                    id,
                    media_type: ReleaseMediaType::Movie,
                    title: title.to_string(),
                    original_title: orig.to_string(),
                    year,
                    tmdb_id,
                    imdb_id,
                    season_number: None,
                    is_new_episode: false,
                    is_anime: platforms.contains(&Platform::Crunchyroll),
                    platforms,
                    added_date: date.to_string(),
                    days_ago,
                    poster_key,
                    overview,
                });
            }
            "SHOW_SEASON" => {
                let Some(show_content) = node.pointer("/show/content") else {
                    continue;
                };
                let title = show_content
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if title.is_empty() {
                    continue;
                }
                let orig = show_content
                    .get("originalTitle")
                    .and_then(Value::as_str)
                    .unwrap_or(title)
                    .trim();
                let season_number = node
                    .pointer("/content/seasonNumber")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok());
                let year = show_content
                    .get("originalReleaseYear")
                    .and_then(Value::as_u64)
                    .and_then(|y| u16::try_from(y).ok());
                let tmdb_id = parse_tmdb_id(show_content.pointer("/externalIds/tmdbId"))
                    .or_else(|| parse_tmdb_id(node.pointer("/content/externalIds/tmdbId")));
                let imdb_id = show_content
                    .pointer("/externalIds/imdbId")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let poster_key = node
                    .pointer("/content/posterUrl")
                    .or_else(|| show_content.get("posterUrl"))
                    .and_then(Value::as_str)
                    .and_then(crate::tmdb_images::justwatch_key);
                let overview = show_content
                    .get("shortDescription")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let id = format!(
                    "s:{}:{}",
                    node.pointer("/show/objectId")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    season_number.unwrap_or(1)
                );
                out.push(StreamingRelease {
                    id,
                    media_type: ReleaseMediaType::Series,
                    title: title.to_string(),
                    original_title: orig.to_string(),
                    year,
                    tmdb_id,
                    imdb_id,
                    season_number,
                    is_new_episode: true,
                    is_anime: platforms.contains(&Platform::Crunchyroll),
                    platforms,
                    added_date: date.to_string(),
                    days_ago,
                    poster_key,
                    overview,
                });
            }
            _ => {}
        }
    }
    Ok(out)
}

fn extract_flatrate_platforms(offers: Option<&Vec<Value>>) -> Vec<Platform> {
    let mut out = Vec::new();
    let Some(offers) = offers else {
        return out;
    };
    for offer in offers {
        let mtype = offer
            .get("monetizationType")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !matches!(mtype, "FLATRATE" | "FREE" | "ADS") {
            continue;
        }
        let short = offer
            .pointer("/package/shortName")
            .and_then(Value::as_str)
            .unwrap_or("");
        let clear = offer
            .pointer("/package/clearName")
            .and_then(Value::as_str)
            .unwrap_or("");
        if short.is_empty() && clear.is_empty() {
            continue;
        }
        let p = Platform::from_justwatch(short, clear);
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

fn parse_tmdb_id(val: Option<&Value>) -> Option<u32> {
    match val? {
        Value::Number(n) => n.as_u64().and_then(|u| u32::try_from(u).ok()),
        Value::String(s) => s.split(':').next()?.trim().parse::<u32>().ok(),
        _ => None,
    }
}

/// Fallback when JustWatch is unreachable: uses TMDB BR watch providers (`discover/tv` & `discover/movie`).
fn fetch_tmdb_fallback(
    agent: &ureq::Agent,
    api_key: &str,
) -> Result<Vec<StreamingRelease>, String> {
    let today = ymd_days_ago(0);
    let providers = [
        (8u32, Platform::Netflix),
        (119u32, Platform::PrimeVideo),
        (1899u32, Platform::HboMax),
        (337u32, Platform::DisneyPlus),
    ];
    let mut out = Vec::new();
    for (prov_id, platform) in providers {
        let url = format!(
            "{}/discover/tv?api_key={}&language=pt-BR&watch_region=BR&with_watch_providers={}&sort_by=popularity.desc&page=1",
            crate::tmdb::TMDB_BASE_URL,
            api_key,
            prov_id
        );
        if let Ok(resp) = agent.get(&url).call()
            && let Ok(text) = resp.into_body().read_to_string()
            && let Ok(json) = serde_json::from_str::<Value>(&text)
            && let Some(results) = json.get("results").and_then(Value::as_array)
        {
            for item in results.iter().take(15) {
                let title = item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if title.is_empty() {
                    continue;
                }
                let orig = item
                    .get("original_name")
                    .and_then(Value::as_str)
                    .unwrap_or(title);
                let tid = item
                    .get("id")
                    .and_then(Value::as_u64)
                    .and_then(|u| u32::try_from(u).ok());
                let year = item
                    .get("first_air_date")
                    .and_then(Value::as_str)
                    .and_then(|d| d.get(0..4))
                    .and_then(|y| y.parse::<u16>().ok());
                let poster_key = item
                    .get("poster_path")
                    .and_then(Value::as_str)
                    .and_then(crate::tmdb_images::key);
                out.push(StreamingRelease {
                    id: format!("tmdb-s:{}", tid.unwrap_or(0)),
                    media_type: ReleaseMediaType::Series,
                    title: title.to_string(),
                    original_title: orig.to_string(),
                    year,
                    tmdb_id: tid,
                    imdb_id: None,
                    season_number: Some(1),
                    is_new_episode: true,
                    is_anime: false,
                    platforms: vec![platform.clone()],
                    added_date: today.clone(),
                    days_ago: 0,
                    poster_key,
                    overview: item
                        .get("overview")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_release(
        id: &str,
        media: ReleaseMediaType,
        title: &str,
        orig: &str,
        year: Option<u16>,
        tmdb: Option<u32>,
        imdb: Option<&str>,
        season: Option<u32>,
        platforms: Vec<Platform>,
        days_ago: u32,
    ) -> StreamingRelease {
        StreamingRelease {
            id: id.into(),
            media_type: media,
            title: title.into(),
            original_title: orig.into(),
            year,
            tmdb_id: tmdb,
            imdb_id: imdb.map(str::to_string),
            season_number: season,
            is_new_episode: media == ReleaseMediaType::Series,
            is_anime: platforms.contains(&Platform::Crunchyroll),
            platforms,
            added_date: ymd_days_ago(days_ago),
            days_ago,
            poster_key: None,
            overview: String::new(),
        }
    }

    #[test]
    fn a_failed_refresh_keeps_the_old_date_and_asks_again() {
        let dir = std::env::temp_dir().join(format!("luma-novidades-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let release = StreamingRelease {
            id: "m:1".into(),
            media_type: ReleaseMediaType::Movie,
            title: "Filme".into(),
            original_title: "Filme".into(),
            year: None,
            tmdb_id: None,
            imdb_id: None,
            season_number: None,
            is_new_episode: false,
            is_anime: false,
            platforms: vec![],
            added_date: ymd_days_ago(1),
            days_ago: 1,
            poster_key: None,
            overview: String::new(),
        };
        let old = now - 2 * 86_400;
        let raw = serde_json::to_string(&DiskCache {
            fetched_at_secs: old,
            releases: vec![release],
        })
        .unwrap();
        std::fs::write(dir.join(CACHE_FILE), &raw).unwrap();
        // Every request goes to a closed port of this computer.
        let agent = ureq::Agent::config_builder()
            .proxy(Some(ureq::Proxy::new("http://127.0.0.1:1").unwrap()))
            .build()
            .new_agent();
        let job = FetchJob {
            cache_dir: Some(dir.clone()),
            tmdb_api_key: None,
            force_refresh: false,
        };
        // No network, then the clock a TV has right after power-on (end of 2019).
        for clock in [now, 1_577_836_818] {
            let result = run_fetch_at(&agent, &job, clock).unwrap();
            assert!(result.retry);
            assert_eq!((result.fetched_at_secs, result.releases.len()), (old, 1));
            assert_eq!(std::fs::read_to_string(dir.join(CACHE_FILE)).unwrap(), raw);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn normalizes_iptv_tags_accents_and_extracts_year() {
        let (norm, year) =
            normalize_iptv_title("Breaking Bad: A Química do Mal [4K] (2008) FHD DUBLADO");
        assert_eq!(norm, "breaking bad a quimica do mal");
        assert_eq!(year, Some(2008));

        let (norm2, year2) = normalize_iptv_title("Oppenheimer (2023) [L] 1080p LEGENDADO");
        assert_eq!(norm2, "oppenheimer");
        assert_eq!(year2, Some(2023));
    }

    #[test]
    fn cross_matches_only_iptv_available_and_deduplicates_platforms() {
        let iptv = IptvCatalogIndex::build(vec![
            IptvIndexRecord {
                id: "101".into(),
                title: "Percy Jackson (2023) [4K] DUBLADO".into(),
                media_type: ReleaseMediaType::Series,
                extension: None,
                image: None,
                tmdb_id: Some(103540),
                imdb_id: Some("tt12324366".into()),
            },
            IptvIndexRecord {
                id: "202".into(),
                title: "Oppenheimer (2023) FHD".into(),
                media_type: ReleaseMediaType::Movie,
                extension: Some("mp4".into()),
                image: None,
                tmdb_id: None,
                imdb_id: None,
            },
        ]);

        let releases = vec![
            // Duplicate on two platforms: should merge platforms and keep newer date
            sample_release(
                "s1",
                ReleaseMediaType::Series,
                "Percy Jackson",
                "Percy Jackson and the Olympians",
                Some(2023),
                Some(103540),
                Some("tt12324366"),
                Some(3),
                vec![Platform::DisneyPlus],
                0,
            ),
            sample_release(
                "s1b",
                ReleaseMediaType::Series,
                "Percy Jackson",
                "Percy Jackson and the Olympians",
                Some(2023),
                Some(103540),
                None,
                Some(3),
                vec![Platform::PrimeVideo],
                2,
            ),
            // Matched by normalized title without TMDB/IMDb IDs
            sample_release(
                "m1",
                ReleaseMediaType::Movie,
                "Oppenheimer",
                "Oppenheimer",
                Some(2023),
                Some(872585),
                None,
                None,
                vec![Platform::Netflix],
                4,
            ),
            // Unavailable in IPTV: must NOT appear!
            sample_release(
                "m2",
                ReleaseMediaType::Movie,
                "Filme Inexistente no IPTV",
                "Missing Movie",
                Some(2026),
                Some(999999),
                None,
                None,
                vec![Platform::HboMax],
                0,
            ),
        ];

        let matched = iptv.cross_match(&releases);
        assert_eq!(matched.len(), 2);
        // Sorted by real added_date descending: Percy Jackson (today) before Oppenheimer (4d ago)
        assert_eq!(matched[0].iptv_id, "101");
        assert_eq!(matched[0].release.platforms.len(), 2);
        assert_eq!(matched[1].iptv_id, "202");

        // Only non-empty categories are returned (HboMax must be hidden!)
        let cats = active_categories(&matched);
        assert!(cats.contains(&NovidadeCategory::AddedToday));
        assert!(cats.contains(&NovidadeCategory::Movies));
        assert!(cats.contains(&NovidadeCategory::Netflix));
        assert!(cats.contains(&NovidadeCategory::DisneyPlus));
        assert!(cats.contains(&NovidadeCategory::NewSeasons));
        assert!(!cats.contains(&NovidadeCategory::HboMax));
    }
}
