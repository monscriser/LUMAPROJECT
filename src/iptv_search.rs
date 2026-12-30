//! Whole-library search for an Xtream IPTV account.
//!
//! Xtream has no standard VOD search endpoint. The provider's movie and series
//! catalogs are fetched once per profile on this worker, indexed by title, and
//! filtered here so large catalogs never block the SDL/render thread. Home warms
//! the catalog at launch, so the first search answers from memory.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use url::Url;

const MAX_CATALOG_ITEMS: usize = 120_000;
/// Upper bound for one catalog reply. A full provider list can be tens of megabytes,
/// far above the HTTP client's default body limit.
const MAX_CATALOG_BYTES: u64 = 256 * 1024 * 1024;
const MAX_RESULTS: usize = 40;
const CATALOG_REFRESH: Duration = Duration::from_secs(60 * 60);
const CATALOG_RETRY: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IptvSearchConfig {
    pub server_url: String,
    pub username: String,
    pub password: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IptvKind {
    Movie,
    Series,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IptvSearchItem {
    pub id: String,
    pub title: String,
    pub image: Option<String>,
    pub kind: IptvKind,
    /// The provider's container extension for movies, such as "mkv". The IPTV app plays
    /// mp4 when this is missing.
    pub extension: Option<String>,
}

#[derive(Debug)]
pub struct IptvSearchReply {
    pub request_id: u64,
    pub config: IptvSearchConfig,
    pub query: String,
    pub result: Result<Vec<IptvSearchItem>, String>,
    /// Set only for an episode job: the episode resolved in the account, or why it was not.
    pub episode: Option<Result<ResolvedEpisode, EpisodeMiss>>,
    /// Set only for a streaming novidades cross-match job.
    pub matched_novidades: Option<Vec<crate::streaming_novidades::MatchedNovidade>>,
    /// A cross-match job whose catalog could not be loaded: the caller must ask again.
    pub cross_failed: bool,
}

/// An episode the user picked on a TMDB card, named by its series title and numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeRequest {
    pub series_title: String,
    /// The provider's series id when it is already known, which skips the title lookup.
    pub series_id: Option<String>,
    pub season: u32,
    pub episode: u32,
    /// Resolve the episode after this one instead: the next number, or the first of the next season.
    pub after: bool,
}

/// Most recent first; the blue-button list keeps this many titles.
pub const MAX_RECENTS: usize = 12;

/// A movie or episode Luma opened in LG-IPTV. LG-IPTV keeps its own progress in its storage,
/// which Luma cannot read, so Luma remembers what it opened to resume it from the blue button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IptvRecent {
    /// The movie title, or the series title for an episode.
    pub title: String,
    /// The stream id for a movie, the episode id for an episode.
    pub id: String,
    pub extension: Option<String>,
    pub episode: Option<RecentEpisode>,
    /// The cover LG-IPTV showed for the title, passed back so the player can show it too.
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentEpisode {
    pub series_id: String,
    pub season: u32,
    pub number: u32,
}

impl IptvRecent {
    /// The same movie or the same episode, which replaces the older entry when it is played again.
    pub fn is_same_title(&self, other: &Self) -> bool {
        self.id == other.id && self.episode.is_some() == other.episode.is_some()
    }

    /// The LG-IPTV deep link that plays this title. LG-IPTV saves its progress under these ids.
    pub fn play_params(&self) -> Value {
        let mut params = match &self.episode {
            None => serde_json::json!({
                "action": "play_movie",
                "movie_id": self.id,
                "title": self.title,
            }),
            // LG-IPTV builds the player's name, cover and season line from these fields. Sending
            // only the series title as `title` left episodes opened from Luma with no series name,
            // no cover and no episode number.
            Some(episode) => serde_json::json!({
                "action": "play_episode",
                "episode_id": self.id,
                "series_id": episode.series_id,
                "series_name": self.title,
                "title": format!("Episódio {}", episode.number),
                "season": episode.season,
                "episode_num": episode.number,
            }),
        };
        if let Some(extension) = &self.extension {
            params["ext"] = Value::String(extension.clone());
        }
        if let Some(icon) = &self.icon {
            params["icon"] = Value::String(icon.clone());
        }
        params
    }
}

/// The episodes to try for a request: the named one, or with `after`, the next one and then the
/// first episode of the following season.
pub fn episode_candidates(season: u32, episode: u32, after: bool) -> Vec<(u32, u32)> {
    if after {
        vec![
            (season, episode.saturating_add(1)),
            (season.saturating_add(1), 1),
        ]
    } else {
        vec![(season, episode)]
    }
}

/// The provider's ids for an episode, plus what LG-IPTV needs to save its progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedEpisode {
    pub series_id: String,
    pub series_title: String,
    pub episode_id: String,
    pub extension: Option<String>,
    pub season: u32,
    pub episode: u32,
}

/// Why an episode could not be opened: the account has no such series or episode, or the
/// provider could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EpisodeMiss {
    NotFound,
    Failed(String),
}

struct Job {
    request_id: u64,
    query: String,
    config: IptvSearchConfig,
    /// Load the catalog without a query. A warm-up never sends a reply.
    warm: bool,
    /// Resolve this episode instead of searching.
    episode: Option<EpisodeRequest>,
    /// Cross-match streaming releases against the already-loaded IPTV catalog index.
    cross_releases: Option<Vec<crate::streaming_novidades::StreamingRelease>>,
}

/// A catalog entry with its title normalized once, so each search only compares strings.
struct Indexed {
    key: String,
    item: IptvSearchItem,
    tmdb_id: Option<u32>,
    imdb_id: Option<String>,
}

pub type CatalogTitles = Arc<HashSet<String>>;

struct Catalog {
    entries: Vec<Indexed>,
    releases: crate::streaming_novidades::IptvCatalogIndex,
    titles: CatalogTitles,
}

impl Catalog {
    fn load(agent: &ureq::Agent, config: &IptvSearchConfig) -> Result<Self, String> {
        load_catalog(agent, config).map(Self::index)
    }

    fn index(entries: Vec<Indexed>) -> Self {
        let titles = entries
            .iter()
            .map(|entry| series_match_key(&entry.item.title))
            .filter(|key| key.chars().count() >= 2)
            .collect();
        Self {
            releases: build_cross_index(&entries),
            entries,
            titles: Arc::new(titles),
        }
    }
}

pub struct IptvSearchService {
    sender: mpsc::SyncSender<Job>,
    receiver: mpsc::Receiver<IptvSearchReply>,
    available_titles: Arc<Mutex<Option<(IptvSearchConfig, CatalogTitles)>>>,
}

impl IptvSearchService {
    pub fn new() -> Self {
        let (sender, jobs) = mpsc::sync_channel::<Job>(2);
        let (replies, receiver) = mpsc::sync_channel::<IptvSearchReply>(2);
        let available_titles = Arc::new(Mutex::new(None));
        let title_sink = Arc::clone(&available_titles);
        let _ = thread::Builder::new()
            .name("iptv-search".into())
            .spawn(move || {
                let agent = ureq::Agent::config_builder()
                    .timeout_global(Some(Duration::from_secs(45)))
                    .build()
                    .new_agent();
                let mut cached_config: Option<IptvSearchConfig> = None;
                let mut catalog: Option<Catalog> = None;
                let mut refresh_at = Instant::now() + CATALOG_REFRESH;
                let mut refresh: Option<
                    thread::JoinHandle<(IptvSearchConfig, Result<Catalog, String>)>,
                > = None;
                let publish = |config: &IptvSearchConfig, catalog: &Catalog| {
                    if let Ok(mut result) = title_sink.lock() {
                        *result = Some((config.clone(), Arc::clone(&catalog.titles)));
                    }
                };
                loop {
                    if refresh.as_ref().is_some_and(|job| job.is_finished())
                        && let Some(job) = refresh.take()
                        && let Ok((config, Ok(fresh))) = job.join()
                        && cached_config.as_ref() == Some(&config)
                    {
                        publish(&config, &fresh);
                        catalog = Some(fresh);
                        refresh_at = Instant::now() + CATALOG_REFRESH;
                    }
                    if refresh.is_none()
                        && Instant::now() >= refresh_at
                        && let Some(config) = cached_config.clone()
                    {
                        refresh_at = Instant::now() + CATALOG_RETRY;
                        let agent = agent.clone();
                        refresh = thread::Builder::new()
                            .name("iptv-catalog-refresh".into())
                            .spawn(move || {
                                let fresh = Catalog::load(&agent, &config);
                                (config, fresh)
                            })
                            .ok();
                    }
                    let job = match jobs.recv_timeout(Duration::from_secs(5)) {
                        Ok(job) => job,
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    if cached_config.as_ref() != Some(&job.config) {
                        cached_config = None;
                        catalog = None;
                        if let Ok(mut titles) = title_sink.lock() {
                            *titles = None;
                        }
                        match Catalog::load(&agent, &job.config) {
                            Ok(fresh) => {
                                publish(&job.config, &fresh);
                                catalog = Some(fresh);
                                cached_config = Some(job.config.clone());
                                refresh_at = Instant::now() + CATALOG_REFRESH;
                            }
                            Err(error) => {
                                if !job.warm && replies.send(failed_reply(&job, error)).is_err() {
                                    break;
                                }
                                continue;
                            }
                        }
                    }
                    let Some(catalog) = &catalog else {
                        continue;
                    };
                    if job.warm {
                        continue;
                    }
                    let reply = if let Some(releases) = job.cross_releases.as_ref() {
                        IptvSearchReply {
                            request_id: job.request_id,
                            config: job.config.clone(),
                            query: String::new(),
                            result: Ok(Vec::new()),
                            episode: None,
                            matched_novidades: Some(catalog.releases.cross_match(releases)),
                            cross_failed: false,
                        }
                    } else if let Some(request) = job.episode.as_ref() {
                        IptvSearchReply {
                            request_id: job.request_id,
                            config: job.config.clone(),
                            query: job.query.clone(),
                            result: Ok(Vec::new()),
                            episode: Some(resolve_episode(
                                &agent,
                                &job.config,
                                &catalog.entries,
                                request,
                            )),
                            matched_novidades: None,
                            cross_failed: false,
                        }
                    } else {
                        IptvSearchReply {
                            request_id: job.request_id,
                            config: job.config.clone(),
                            query: job.query.clone(),
                            result: Ok(search(&catalog.entries, &job.query)),
                            episode: None,
                            matched_novidades: None,
                            cross_failed: false,
                        }
                    };
                    if replies.send(reply).is_err() {
                        break;
                    }
                }
            });
        Self {
            sender,
            receiver,
            available_titles,
        }
    }

    /// False means the worker is busy. The UI keeps only the latest query for retry.
    pub fn try_search(
        &self,
        request_id: u64,
        query: String,
        config: IptvSearchConfig,
    ) -> Result<bool, String> {
        match self.sender.try_send(Job {
            request_id,
            query,
            config,
            warm: false,
            episode: None,
            cross_releases: None,
        }) {
            Ok(()) => Ok(true),
            Err(mpsc::TrySendError::Full(_)) => Ok(false),
            Err(e) => Err(send_error(e)),
        }
    }

    /// Resolves a TMDB episode in the account on the worker, so LG-IPTV can open it by its id.
    pub fn request_episode(
        &self,
        request_id: u64,
        request: EpisodeRequest,
        config: IptvSearchConfig,
    ) -> Result<(), String> {
        self.sender
            .try_send(Job {
                request_id,
                query: String::new(),
                config,
                warm: false,
                episode: Some(request),
                cross_releases: None,
            })
            .map_err(send_error)
    }

    /// Cross-matches streaming platform releases against the indexed IPTV catalog on the worker.
    pub fn request_cross_match(
        &self,
        request_id: u64,
        releases: Vec<crate::streaming_novidades::StreamingRelease>,
        config: IptvSearchConfig,
    ) -> Result<(), String> {
        self.sender
            .try_send(Job {
                request_id,
                query: String::new(),
                config,
                warm: false,
                episode: None,
                cross_releases: Some(releases),
            })
            .map_err(send_error)
    }

    /// Loads the catalog ahead of the first search. A full queue just skips the warm-up.
    pub fn warm(&self, config: IptvSearchConfig) {
        let _ = self.sender.try_send(Job {
            request_id: 0,
            query: String::new(),
            config,
            warm: true,
            episode: None,
            cross_releases: None,
        });
    }

    pub fn titles(&self, config: &IptvSearchConfig) -> Option<CatalogTitles> {
        let titles = self.available_titles.lock().ok()?;
        let (owner, matches) = titles.as_ref()?;
        (owner == config).then(|| Arc::clone(matches))
    }

    pub fn try_recv(&self) -> Result<IptvSearchReply, mpsc::TryRecvError> {
        self.receiver.try_recv()
    }
}

impl Default for IptvSearchService {
    fn default() -> Self {
        Self::new()
    }
}

fn normalize_server(server: &str) -> Result<Url, String> {
    let server = server.trim().trim_end_matches('/');
    let server = server
        .strip_suffix("/player_api.php")
        .unwrap_or(server)
        .trim_end_matches('/');
    let url = Url::parse(&format!("{server}/player_api.php"))
        .map_err(|_| "Invalid IPTV server URL".to_owned())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("IPTV server must be an HTTP or HTTPS URL".into());
    }
    Ok(url)
}

/// Only the fields search reads. Everything else in a provider's catalog is skipped while parsing.
#[derive(Deserialize)]
struct RawItem {
    name: Option<Value>,
    title: Option<Value>,
    stream_id: Option<Value>,
    series_id: Option<Value>,
    stream_icon: Option<Value>,
    cover: Option<Value>,
    cover_big: Option<Value>,
    container_extension: Option<Value>,
    tmdb: Option<Value>,
    tmdb_id: Option<Value>,
    imdb_id: Option<Value>,
}

fn fetch_list(
    agent: &ureq::Agent,
    config: &IptvSearchConfig,
    action: &str,
) -> Result<Vec<RawItem>, String> {
    let mut url = normalize_server(&config.server_url)?;
    url.query_pairs_mut()
        .append_pair("username", &config.username)
        .append_pair("password", &config.password)
        .append_pair("action", action);
    let response = agent
        .get(url.as_str())
        .call()
        .map_err(|_| "The IPTV catalog request failed".to_owned())?;
    let body = response
        .into_body()
        .with_config()
        .limit(MAX_CATALOG_BYTES)
        .read_to_vec()
        .map_err(|error| format!("Could not read IPTV catalog: {error}"))?;
    let values: Vec<RawItem> = serde_json::from_slice(&body)
        .map_err(|_| "The IPTV server returned an invalid catalog response".to_owned())?;
    if values.len() > MAX_CATALOG_ITEMS {
        return Err("The IPTV catalog is too large for launcher search".into());
    }
    Ok(values)
}

fn load_catalog(agent: &ureq::Agent, config: &IptvSearchConfig) -> Result<Vec<Indexed>, String> {
    if config.username.trim().is_empty() || config.password.is_empty() {
        return Err("Enter the Xtream username and password in IPTV settings".into());
    }
    let mut entries = Vec::new();
    for (action, kind) in [
        ("get_vod_streams", IptvKind::Movie),
        ("get_series", IptvKind::Series),
    ] {
        let raw = fetch_list(agent, config, action)?;
        entries.reserve(raw.len());
        entries.extend(raw.iter().filter_map(|item| indexed(item, kind)));
    }
    if entries.is_empty() {
        return Err("No movies or series were returned by the IPTV account".into());
    }
    Ok(entries)
}

fn indexed(raw: &RawItem, kind: IptvKind) -> Option<Indexed> {
    let item = item(raw, kind)?;
    let key = normalize(&item.title);
    let tmdb_id = raw
        .tmdb_id
        .as_ref()
        .or(raw.tmdb.as_ref())
        .and_then(scalar_text)
        .and_then(|s| s.trim().parse::<u32>().ok());
    let imdb_id = raw
        .imdb_id
        .as_ref()
        .and_then(scalar_text)
        .map(|s| s.trim().to_string())
        .filter(|s| s.starts_with("tt"));
    Some(Indexed {
        key,
        item,
        tmdb_id,
        imdb_id,
    })
}

fn build_cross_index(entries: &[Indexed]) -> crate::streaming_novidades::IptvCatalogIndex {
    let records = entries
        .iter()
        .map(|e| crate::streaming_novidades::IptvIndexRecord {
            id: e.item.id.clone(),
            title: e.item.title.clone(),
            media_type: match e.item.kind {
                IptvKind::Movie => crate::streaming_novidades::ReleaseMediaType::Movie,
                IptvKind::Series => crate::streaming_novidades::ReleaseMediaType::Series,
            },
            extension: e.item.extension.clone(),
            image: e.item.image.clone(),
            tmdb_id: e.tmdb_id,
            imdb_id: e.imdb_id.clone(),
        })
        .collect();
    crate::streaming_novidades::IptvCatalogIndex::build(records)
}

fn scalar_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_i64().map(|id| id.to_string()))
}

fn item(raw: &RawItem, kind: IptvKind) -> Option<IptvSearchItem> {
    let (id, images) = match kind {
        IptvKind::Movie => (
            raw.stream_id.as_ref(),
            [
                raw.stream_icon.as_ref(),
                raw.cover.as_ref(),
                raw.cover_big.as_ref(),
            ],
        ),
        IptvKind::Series => (
            raw.series_id.as_ref(),
            [
                raw.cover.as_ref(),
                raw.cover_big.as_ref(),
                raw.stream_icon.as_ref(),
            ],
        ),
    };
    let id = id.and_then(scalar_text)?;
    let title = raw
        .name
        .as_ref()
        .or(raw.title.as_ref())
        .and_then(Value::as_str)?
        .trim();
    if id.is_empty() || title.is_empty() || title.len() > 512 || is_subtitled(title) {
        return None;
    }
    let image = images
        .iter()
        .filter_map(|value| value.and_then(Value::as_str))
        .map(str::trim)
        .find(|url| {
            url.starts_with("http://")
                || url.starts_with("https://")
                || (url.starts_with('/') && crate::tmdb_images::key(url).is_some())
        })
        .map(str::to_owned);
    let extension = match kind {
        IptvKind::Movie => container_extension(raw.container_extension.as_ref()),
        IptvKind::Series => None,
    };
    Some(IptvSearchItem {
        id,
        title: title.to_owned(),
        image,
        kind,
        extension,
    })
}

/// Subtitled ("legendado") entries carry an [L] or (L) tag, or the word in their title. The user
/// does not want them in search or on the TMDB banners, so they never enter the catalog index.
fn is_subtitled(title: &str) -> bool {
    let lower = title.to_lowercase();
    ["[l]", "(l)", "[leg]", "(leg)", "legendad"]
        .iter()
        .any(|tag| lower.contains(tag))
}

fn send_error(error: mpsc::TrySendError<Job>) -> String {
    match error {
        mpsc::TrySendError::Full(_) => "IPTV search queue is full".to_owned(),
        mpsc::TrySendError::Disconnected(_) => "IPTV search worker stopped".to_owned(),
    }
}

/// The reply for a job whose catalog could not be loaded.
fn failed_reply(job: &Job, error: String) -> IptvSearchReply {
    let (result, episode) = if job.episode.is_some() {
        (Ok(Vec::new()), Some(Err(EpisodeMiss::Failed(error))))
    } else {
        (Err(error), None)
    };
    IptvSearchReply {
        request_id: job.request_id,
        config: job.config.clone(),
        query: job.query.clone(),
        result,
        episode,
        matched_novidades: None,
        cross_failed: job.cross_releases.is_some(),
    }
}

/// Prefer title prefixes while typing. A single letter matches prefixes only.
fn search(catalog: &[Indexed], query: &str) -> Vec<IptvSearchItem> {
    let needle = normalize(query);
    if needle.is_empty() {
        return Vec::new();
    }
    let single = needle.chars().count() == 1;
    catalog
        .iter()
        .filter(|entry| entry.key.starts_with(&needle))
        .chain(
            catalog
                .iter()
                .filter(|entry| !entry.key.starts_with(&needle) && entry.key.contains(&needle))
                .take(if single { 0 } else { MAX_RESULTS }),
        )
        .take(MAX_RESULTS)
        .map(|entry| entry.item.clone())
        .collect()
}

/// Finds the episode a request names: its series by id or by title, then the episode id from
/// the provider's series info. An exact title wins over a partial one.
fn resolve_episode(
    agent: &ureq::Agent,
    config: &IptvSearchConfig,
    catalog: &[Indexed],
    request: &EpisodeRequest,
) -> Result<ResolvedEpisode, EpisodeMiss> {
    let (series_id, series_title) = match &request.series_id {
        Some(id) => (id.clone(), request.series_title.clone()),
        None => {
            let needle = normalize(&request.series_title);
            if needle.is_empty() {
                return Err(EpisodeMiss::NotFound);
            }
            let series_entries = || {
                catalog
                    .iter()
                    .filter(|entry| entry.item.kind == IptvKind::Series)
            };
            let series = series_entries()
                .find(|entry| entry.key == needle)
                .or_else(|| series_entries().find(|entry| entry.key.contains(&needle)))
                .ok_or(EpisodeMiss::NotFound)?;
            (series.item.id.clone(), series.item.title.clone())
        }
    };
    let info = fetch_series_info(agent, config, &series_id).map_err(EpisodeMiss::Failed)?;
    for (season, number) in episode_candidates(request.season, request.episode, request.after) {
        if let Some((episode_id, extension)) = find_episode(&info, season, number) {
            return Ok(ResolvedEpisode {
                series_id,
                series_title,
                episode_id,
                extension,
                season,
                episode: number,
            });
        }
    }
    Err(EpisodeMiss::NotFound)
}

fn fetch_series_info(
    agent: &ureq::Agent,
    config: &IptvSearchConfig,
    series_id: &str,
) -> Result<Value, String> {
    let mut url = normalize_server(&config.server_url)?;
    url.query_pairs_mut()
        .append_pair("username", &config.username)
        .append_pair("password", &config.password)
        .append_pair("action", "get_series_info")
        .append_pair("series_id", series_id);
    let response = agent
        .get(url.as_str())
        .call()
        .map_err(|_| "The IPTV series request failed".to_owned())?;
    let body = response
        .into_body()
        .with_config()
        .limit(MAX_CATALOG_BYTES)
        .read_to_vec()
        .map_err(|error| format!("Could not read the IPTV series: {error}"))?;
    serde_json::from_slice(&body)
        .map_err(|_| "The IPTV server returned an invalid series response".to_owned())
}

/// The episode id and container extension of one episode in a provider's series info.
fn find_episode(info: &Value, season: u32, episode: u32) -> Option<(String, Option<String>)> {
    let list = info.get("episodes")?.get(season.to_string())?.as_array()?;
    let found = list
        .iter()
        .find(|item| item.get("episode_num").and_then(number) == Some(episode))?;
    let id = found.get("id").and_then(scalar_text)?;
    Some((id, container_extension(found.get("container_extension"))))
}

/// A provider's number, which Xtream sends as either a JSON number or a string.
fn number(value: &Value) -> Option<u32> {
    let number = value
        .as_u64()
        .or_else(|| value.as_str()?.trim().parse::<u64>().ok())?;
    u32::try_from(number).ok()
}

/// A container extension, lowercase and without its leading dot.
fn container_extension(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(|ext| ext.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|ext| {
            !ext.is_empty() && ext.len() <= 8 && ext.chars().all(|c| c.is_ascii_alphanumeric())
        })
}

/// The comparison key for titles: lowercase, with Latin accents removed, so "Pokémon" from TMDB
/// finds "Pokemon" as the provider lists it.
pub(crate) fn normalize(value: &str) -> String {
    value
        .trim()
        .to_lowercase()
        .chars()
        .map(fold_accent)
        .collect()
}

/// The key that matches a series title from LG-IPTV with a TMDB title: accents folded, and any
/// year or bracket tag removed, so "Black Clover (2017)" matches "Black Clover".
pub(crate) fn series_match_key(value: &str) -> String {
    let folded = normalize(value);
    folded
        .split(['(', '['])
        .next()
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn fold_accent(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_index_matches_normalized_movies_and_series() {
        let entries = vec![
            Indexed {
                key: normalize("Pokémon (1997)"),
                item: IptvSearchItem {
                    id: "1".into(),
                    title: "Pokémon (1997)".into(),
                    image: None,
                    kind: IptvKind::Series,
                    extension: None,
                },
                tmdb_id: None,
                imdb_id: None,
            },
            Indexed {
                key: normalize("Dune [4K]"),
                item: IptvSearchItem {
                    id: "2".into(),
                    title: "Dune [4K]".into(),
                    image: None,
                    kind: IptvKind::Movie,
                    extension: None,
                },
                tmdb_id: None,
                imdb_id: None,
            },
        ];
        let catalog = Catalog::index(entries);
        assert!(catalog.titles.contains(&series_match_key("Pokémon")));
        assert!(catalog.titles.contains(&series_match_key("Dune")));
        assert!(!catalog.titles.contains(&series_match_key("Dune: Part Two")));
        assert_eq!(search(&catalog.entries, "Pokemon")[0].id, "1");
        assert_eq!(search(&catalog.entries, "p")[0].id, "1");
        assert!(search(&catalog.entries, "o").is_empty());
    }

    #[test]
    fn titles_match_without_accents_or_case() {
        assert_eq!(normalize("Pokémon"), normalize("POKEMON"));
        assert_eq!(normalize(" Coração "), "coracao");
    }

    #[test]
    fn next_episode_tries_the_following_number_then_the_next_season() {
        assert_eq!(episode_candidates(2, 5, false), vec![(2, 5)]);
        assert_eq!(episode_candidates(2, 5, true), vec![(2, 6), (3, 1)]);
    }

    #[test]
    fn an_episode_resolves_to_its_id_and_container_extension() {
        let info: Value = serde_json::from_str(
            r#"{"episodes":{"2":[{"id":"501","episode_num":1,"container_extension":"mkv"},{"id":502,"episode_num":"2","container_extension":".MP4"}]}}"#,
        )
        .unwrap();
        assert_eq!(
            find_episode(&info, 2, 2),
            Some(("502".into(), Some("mp4".into())))
        );
        assert_eq!(find_episode(&info, 2, 3), None);
        assert_eq!(find_episode(&info, 1, 1), None);
    }

    #[test]
    fn search_uses_alternate_covers_when_the_first_field_is_empty() {
        let raw: RawItem = serde_json::from_str(
            r#"{"series_id":"7","name":"Teste","cover":" ","cover_big":" /demo.jpg "}"#,
        )
        .unwrap();
        let show = item(&raw, IptvKind::Series).unwrap();
        assert_eq!(show.image.as_deref(), Some("/demo.jpg"));
    }

    #[test]
    fn movies_keep_their_container_extension_and_series_do_not() {
        let movies: Vec<RawItem> = serde_json::from_str(
            r#"[{"stream_id": 12, "name": "Filme A", "container_extension": ".MKV", "stream_icon": "https://img.example/a.jpg"}]"#,
        )
        .unwrap();
        let movie = item(&movies[0], IptvKind::Movie).unwrap();
        assert_eq!(movie.id, "12");
        assert_eq!(movie.extension.as_deref(), Some("mkv"));
        assert_eq!(movie.image.as_deref(), Some("https://img.example/a.jpg"));

        let series: Vec<RawItem> = serde_json::from_str(
            r#"[{"series_id": "7", "title": "Série B", "container_extension": "mp4"}]"#,
        )
        .unwrap();
        let show = item(&series[0], IptvKind::Series).unwrap();
        assert_eq!(show.id, "7");
        assert_eq!(show.extension, None);
    }

    #[test]
    fn entries_without_an_id_or_title_are_skipped() {
        let raw: Vec<RawItem> = serde_json::from_str(
            r#"[{"stream_id": 1}, {"stream_id": 2, "name": ""}, {"name": "Sem id"}]"#,
        )
        .unwrap();
        assert!(
            raw.iter()
                .all(|entry| item(entry, IptvKind::Movie).is_none())
        );
    }
}
