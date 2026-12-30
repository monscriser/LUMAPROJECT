//! TMDB API integration for movies, series and anime recommendations
//! Uses blocking ureq with background thread for async operations
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::Agent;

/// Formats a UTC calendar date (`YYYY-MM-DD`) `days_ago` days before today.
/// Uses Howard Hinnant's civil-from-days algorithm with zero external dependencies.
fn utc_date_days_ago(days_ago: u64) -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .saturating_sub(days_ago.saturating_mul(86_400));
    let z = (secs / 86_400) as i64 + 719_468;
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

pub const TMDB_BASE_URL: &str = "https://api.themoviedb.org/3";
pub const TMDB_IMAGE_BASE: &str = "https://image.tmdb.org/t/p";
/// Fresh cache lifetime - after this, data is "stale" but still served while fresh fetch runs.
pub const CACHE_DURATION: Duration = Duration::from_secs(60 * 60); // 1 hour fresh
/// Stale cache lifetime - after this, data is expired and error shown if fresh fetch failed.
pub const CACHE_STALE_DURATION: Duration = Duration::from_secs(24 * 60 * 60); // 24 hours stale

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TmdbConfig {
    pub api_key: Option<String>,
    pub language: String,
    pub region: String,
}

impl Default for TmdbConfig {
    fn default() -> Self {
        Self {
            api_key: None,
            language: "pt-BR".to_string(),
            region: "BR".to_string(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TmdbMovie {
    pub id: u32,
    pub title: String,
    pub original_title: String,
    pub overview: String,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub release_date: String,
    pub vote_average: f32,
    pub genre_ids: Vec<u32>,
    pub adult: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TmdbTvShow {
    pub id: u32,
    pub name: String,
    pub original_name: String,
    pub overview: String,
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    pub first_air_date: String,
    pub vote_average: f32,
    pub genre_ids: Vec<u32>,
    pub origin_country: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TmdbSeason {
    #[serde(default, deserialize_with = "detail_or_default")]
    pub id: u32,
    pub season_number: u32,
    #[serde(default, deserialize_with = "detail_or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "detail_or_default")]
    pub overview: String,
    pub poster_path: Option<String>,
    #[serde(default, deserialize_with = "detail_or_default")]
    pub air_date: String,
    #[serde(default, deserialize_with = "detail_or_default")]
    pub episode_count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TmdbEpisode {
    #[serde(default, deserialize_with = "detail_or_default")]
    pub id: u32,
    pub episode_number: u32,
    pub season_number: u32,
    #[serde(default, deserialize_with = "detail_or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "detail_or_default")]
    pub overview: String,
    pub still_path: Option<String>,
    #[serde(default, deserialize_with = "detail_or_default")]
    pub air_date: String,
    #[serde(default, deserialize_with = "detail_or_default")]
    pub vote_average: f32,
    pub runtime: Option<u32>,
}

// A missing air date or synopsis must not discard the entire episode.
fn detail_or_default<'de, T: Deserialize<'de> + Default, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TmdbResponse<T> {
    pub page: u32,
    pub results: Vec<T>,
    pub total_pages: u32,
    pub total_results: u32,
}

#[derive(Clone, Debug)]
struct CacheEntry<T> {
    data: T,
    timestamp: Instant,
}

#[derive(Debug)]
pub enum TmdbRequest {
    GetTrendingMovies {
        page: u32,
        respond: mpsc::Sender<Result<TmdbResponse<TmdbMovie>, String>>,
    },
    GetTrendingTv {
        page: u32,
        respond: mpsc::Sender<Result<TmdbResponse<TmdbTvShow>, String>>,
    },
    GetTopRatedMovies {
        page: u32,
        respond: mpsc::Sender<Result<TmdbResponse<TmdbMovie>, String>>,
    },
    GetTopRatedTv {
        page: u32,
        respond: mpsc::Sender<Result<TmdbResponse<TmdbTvShow>, String>>,
    },
    GetUpcomingMovies {
        page: u32,
        respond: mpsc::Sender<Result<TmdbResponse<TmdbMovie>, String>>,
    },
    GetAnime {
        page: u32,
        respond: mpsc::Sender<Result<TmdbResponse<TmdbTvShow>, String>>,
    },
    GetDoramas {
        page: u32,
        respond: mpsc::Sender<Result<TmdbResponse<TmdbTvShow>, String>>,
    },
    GetSeasons {
        tv_id: u32,
        respond: mpsc::Sender<Result<Vec<TmdbSeason>, String>>,
    },
    GetEpisodes {
        tv_id: u32,
        season: u32,
        respond: mpsc::Sender<Result<Vec<TmdbEpisode>, String>>,
    },
    ClassifyTv {
        tv_id: u32,
        respond: mpsc::Sender<Result<TvKind, String>>,
    },
    Shutdown,
}

type MovieCache = Arc<Mutex<HashMap<String, CacheEntry<TmdbResponse<TmdbMovie>>>>>;
type TvCache = Arc<Mutex<HashMap<String, CacheEntry<TmdbResponse<TmdbTvShow>>>>>;
type SeasonCache = Arc<Mutex<HashMap<String, CacheEntry<Vec<TmdbSeason>>>>>;
type EpisodeCache = Arc<Mutex<HashMap<String, CacheEntry<Vec<TmdbEpisode>>>>>;

pub struct TmdbClient {
    sender: mpsc::Sender<TmdbRequest>,
    config: Arc<Mutex<TmdbConfig>>,
    movie_cache: MovieCache,
    tv_cache: TvCache,
    season_cache: SeasonCache,
    episode_cache: EpisodeCache,
}

impl TmdbClient {
    pub fn new(config: TmdbConfig) -> Self {
        let (sender, receiver) = mpsc::channel();
        let config = Arc::new(Mutex::new(config));
        let movie_cache = Arc::new(Mutex::new(HashMap::new()));
        let tv_cache = Arc::new(Mutex::new(HashMap::new()));
        let season_cache = Arc::new(Mutex::new(HashMap::new()));
        let episode_cache = Arc::new(Mutex::new(HashMap::new()));

        let client = Self {
            sender,
            config: config.clone(),
            movie_cache: movie_cache.clone(),
            tv_cache: tv_cache.clone(),
            season_cache: season_cache.clone(),
            episode_cache: episode_cache.clone(),
        };

        // Spawn background worker
        let config = config.clone();
        let movie_cache = movie_cache.clone();
        let tv_cache = tv_cache.clone();
        let season_cache = season_cache.clone();
        let episode_cache = episode_cache.clone();

        thread::spawn(move || {
            Self::worker_loop(
                receiver,
                config,
                movie_cache,
                tv_cache,
                season_cache,
                episode_cache,
            );
        });

        client
    }

    fn worker_loop(
        receiver: mpsc::Receiver<TmdbRequest>,
        config: Arc<Mutex<TmdbConfig>>,
        movie_cache: MovieCache,
        tv_cache: TvCache,
        season_cache: SeasonCache,
        episode_cache: EpisodeCache,
    ) {
        let agent = Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .max_redirects(3)
            .https_only(true)
            .build()
            .new_agent();

        while let Ok(request) = receiver.recv() {
            match request {
                TmdbRequest::Shutdown => break,
                TmdbRequest::GetTrendingMovies { page, respond } => {
                    let result = Self::do_get_trending_movies(&agent, &config, &movie_cache, page);
                    let _ = respond.send(result);
                }
                TmdbRequest::GetTrendingTv { page, respond } => {
                    let result = Self::do_get_trending_tv(&agent, &config, &tv_cache, page);
                    let _ = respond.send(result);
                }
                TmdbRequest::GetTopRatedMovies { page, respond } => {
                    let result = Self::do_get_top_rated_movies(&agent, &config, &movie_cache, page);
                    let _ = respond.send(result);
                }
                TmdbRequest::GetTopRatedTv { page, respond } => {
                    let result = Self::do_get_top_rated_tv(&agent, &config, &tv_cache, page);
                    let _ = respond.send(result);
                }
                TmdbRequest::GetUpcomingMovies { page, respond } => {
                    let result = Self::do_get_upcoming_movies(&agent, &config, &movie_cache, page);
                    let _ = respond.send(result);
                }
                TmdbRequest::GetAnime { page, respond } => {
                    let result = Self::do_get_anime(&agent, &config, &tv_cache, page);
                    let _ = respond.send(result);
                }
                TmdbRequest::GetDoramas { page, respond } => {
                    let result = Self::do_get_doramas(&agent, &config, &tv_cache, page);
                    let _ = respond.send(result);
                }
                TmdbRequest::GetSeasons { tv_id, respond } => {
                    let result = Self::do_get_seasons(&agent, &config, &season_cache, tv_id);
                    let _ = respond.send(result);
                }
                TmdbRequest::GetEpisodes {
                    tv_id,
                    season,
                    respond,
                } => {
                    let result =
                        Self::do_get_episodes(&agent, &config, &episode_cache, tv_id, season);
                    let _ = respond.send(result);
                }
                TmdbRequest::ClassifyTv { tv_id, respond } => {
                    let result = Self::do_classify_tv(&agent, &config, tv_id);
                    let _ = respond.send(result);
                }
            }
        }
    }

    fn do_request<T: for<'de> Deserialize<'de>>(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        url: &str,
    ) -> Result<T, String> {
        let config = config.lock().map_err(|_| "Config lock poisoned")?;
        let api_key = config
            .api_key
            .as_ref()
            .ok_or("TMDB API key not configured")?;
        let language = &config.language;
        let region = &config.region;

        let mut full_url = url::Url::parse(url).map_err(|e| format!("Invalid TMDB URL: {e}"))?;
        full_url
            .query_pairs_mut()
            .append_pair("api_key", api_key)
            .append_pair("language", language)
            .append_pair("region", region);

        let response = agent
            .get(full_url.as_str())
            .call()
            .map_err(|e| format!("TMDB request failed: {}", e))?;

        let status = response.status();
        if !status.is_success() {
            return Err(format!("TMDB API error: {}", status));
        }

        let body = response
            .into_body()
            .read_to_string()
            .map_err(|e| format!("Failed to read response: {}", e))?;

        serde_json::from_str(&body).map_err(|e| format!("Failed to parse JSON: {}", e))
    }

    fn cache_key(endpoint: &str, params: &[(&str, String)]) -> String {
        let mut key = endpoint.to_string();
        for (k, v) in params {
            key.push_str(&format!("&{}={}", k, v));
        }
        key
    }

    /// Returns (data, is_stale) where is_stale=true means background refresh should be triggered.
    fn get_cached<T: Clone>(
        cache: &Arc<Mutex<HashMap<String, CacheEntry<T>>>>,
        key: &str,
    ) -> Option<(T, bool)> {
        let cache = cache.lock().ok()?;
        cache.get(key).and_then(|entry| {
            let elapsed = entry.timestamp.elapsed();
            if elapsed < CACHE_DURATION {
                Some((entry.data.clone(), false))
            } else if elapsed < CACHE_STALE_DURATION {
                Some((entry.data.clone(), true)) // Stale but usable, trigger refresh
            } else {
                None // Expired
            }
        })
    }

    fn set_cache<T: Clone>(
        cache: &Arc<Mutex<HashMap<String, CacheEntry<T>>>>,
        key: String,
        data: T,
    ) {
        if let Ok(mut cache) = cache.lock() {
            cache.insert(
                key,
                CacheEntry {
                    data,
                    timestamp: Instant::now(),
                },
            );
        }
    }

    fn do_get_trending_movies(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        movie_cache: &MovieCache,
        page: u32,
    ) -> Result<TmdbResponse<TmdbMovie>, String> {
        let key = Self::cache_key("/trending/movie/week", &[("page", page.to_string())]);

        if let Some((cached, is_stale)) = Self::get_cached(movie_cache, &key) {
            if is_stale {
                // Trigger background refresh by spawning a task
                let agent_clone = agent.clone();
                let config_clone = config.clone();
                let cache_clone = movie_cache.clone();
                let key_clone = key.clone();
                let page_clone = page;
                std::thread::spawn(move || {
                    let url = format!("{}/trending/movie/week?page={}", TMDB_BASE_URL, page_clone);
                    if let Ok(result) = Self::do_request(&agent_clone, &config_clone, &url) {
                        Self::set_cache(&cache_clone, key_clone, result);
                    }
                });
            }
            return Ok(cached);
        }

        let url = format!("{}/trending/movie/week?page={}", TMDB_BASE_URL, page);
        let result: TmdbResponse<TmdbMovie> = Self::do_request(agent, config, &url)?;

        Self::set_cache(movie_cache, key, result.clone());
        Ok(result)
    }

    fn do_get_trending_tv(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        tv_cache: &TvCache,
        page: u32,
    ) -> Result<TmdbResponse<TmdbTvShow>, String> {
        let key = Self::cache_key("/trending/tv/week", &[("page", page.to_string())]);

        if let Some((cached, is_stale)) = Self::get_cached(tv_cache, &key) {
            if is_stale {
                let agent_clone = agent.clone();
                let config_clone = config.clone();
                let cache_clone = tv_cache.clone();
                let key_clone = key.clone();
                let page_clone = page;
                std::thread::spawn(move || {
                    let url = format!("{}/trending/tv/week?page={}", TMDB_BASE_URL, page_clone);
                    if let Ok(result) = Self::do_request(&agent_clone, &config_clone, &url) {
                        Self::set_cache(&cache_clone, key_clone, result);
                    }
                });
            }
            return Ok(cached);
        }

        let url = format!("{}/trending/tv/week?page={}", TMDB_BASE_URL, page);
        let result: TmdbResponse<TmdbTvShow> = Self::do_request(agent, config, &url)?;

        Self::set_cache(tv_cache, key, result.clone());
        Ok(result)
    }

    fn do_get_top_rated_movies(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        movie_cache: &MovieCache,
        page: u32,
    ) -> Result<TmdbResponse<TmdbMovie>, String> {
        let key = Self::cache_key("/movie/top_rated", &[("page", page.to_string())]);

        if let Some((cached, is_stale)) = Self::get_cached(movie_cache, &key) {
            if is_stale {
                let agent_clone = agent.clone();
                let config_clone = config.clone();
                let cache_clone = movie_cache.clone();
                let key_clone = key.clone();
                let page_clone = page;
                std::thread::spawn(move || {
                    let url = format!("{}/movie/top_rated?page={}", TMDB_BASE_URL, page_clone);
                    if let Ok(result) = Self::do_request(&agent_clone, &config_clone, &url) {
                        Self::set_cache(&cache_clone, key_clone, result);
                    }
                });
            }
            return Ok(cached);
        }

        let url = format!("{}/movie/top_rated?page={}", TMDB_BASE_URL, page);
        let result: TmdbResponse<TmdbMovie> = Self::do_request(agent, config, &url)?;

        Self::set_cache(movie_cache, key, result.clone());
        Ok(result)
    }

    fn do_get_top_rated_tv(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        tv_cache: &TvCache,
        page: u32,
    ) -> Result<TmdbResponse<TmdbTvShow>, String> {
        let key = Self::cache_key("/tv/top_rated", &[("page", page.to_string())]);

        if let Some((cached, is_stale)) = Self::get_cached(tv_cache, &key) {
            if is_stale {
                let agent_clone = agent.clone();
                let config_clone = config.clone();
                let cache_clone = tv_cache.clone();
                let key_clone = key.clone();
                let page_clone = page;
                std::thread::spawn(move || {
                    let url = format!("{}/tv/top_rated?page={}", TMDB_BASE_URL, page_clone);
                    if let Ok(result) = Self::do_request(&agent_clone, &config_clone, &url) {
                        Self::set_cache(&cache_clone, key_clone, result);
                    }
                });
            }
            return Ok(cached);
        }

        let url = format!("{}/tv/top_rated?page={}", TMDB_BASE_URL, page);
        let result: TmdbResponse<TmdbTvShow> = Self::do_request(agent, config, &url)?;

        Self::set_cache(tv_cache, key, result.clone());
        Ok(result)
    }

    fn do_get_upcoming_movies(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        movie_cache: &MovieCache,
        page: u32,
    ) -> Result<TmdbResponse<TmdbMovie>, String> {
        let key = Self::cache_key("/movie/upcoming", &[("page", page.to_string())]);

        if let Some((cached, is_stale)) = Self::get_cached(movie_cache, &key) {
            if is_stale {
                let agent_clone = agent.clone();
                let config_clone = config.clone();
                let cache_clone = movie_cache.clone();
                let key_clone = key.clone();
                let page_clone = page;
                std::thread::spawn(move || {
                    let url = format!("{}/movie/upcoming?page={}", TMDB_BASE_URL, page_clone);
                    if let Ok(result) = Self::do_request(&agent_clone, &config_clone, &url) {
                        Self::set_cache(&cache_clone, key_clone, result);
                    }
                });
            }
            return Ok(cached);
        }

        let url = format!("{}/movie/upcoming?page={}", TMDB_BASE_URL, page);
        let result: TmdbResponse<TmdbMovie> = Self::do_request(agent, config, &url)?;

        Self::set_cache(movie_cache, key, result.clone());
        Ok(result)
    }

    fn do_get_anime(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        tv_cache: &TvCache,
        page: u32,
    ) -> Result<TmdbResponse<TmdbTvShow>, String> {
        let weekly = page == 1;
        let gte = utc_date_days_ago(30);
        let lte = utc_date_days_ago(0);
        let key = Self::cache_key(
            "/discover/tv",
            &[
                ("with_genres", "16".to_string()),
                ("with_origin_country", "JP".to_string()),
                ("page", page.to_string()),
                ("weekly", if weekly { gte.clone() } else { String::new() }),
                ("sort_by", "popularity.desc".to_string()),
            ],
        );

        let build_url = |use_weekly: bool| {
            if use_weekly {
                format!(
                    "{}/discover/tv?with_genres=16&with_origin_country=JP&air_date.gte={}&air_date.lte={}&sort_by=popularity.desc&page={}",
                    TMDB_BASE_URL, gte, lte, page
                )
            } else {
                format!(
                    "{}/discover/tv?with_genres=16&with_origin_country=JP&sort_by=popularity.desc&page={}",
                    TMDB_BASE_URL, page
                )
            }
        };

        if let Some((cached, is_stale)) = Self::get_cached(tv_cache, &key) {
            if is_stale {
                let agent_clone = agent.clone();
                let config_clone = config.clone();
                let cache_clone = tv_cache.clone();
                let key_clone = key.clone();
                let url = build_url(weekly);
                let fallback_url = build_url(false);
                std::thread::spawn(move || {
                    let res = Self::do_request::<TmdbResponse<TmdbTvShow>>(
                        &agent_clone,
                        &config_clone,
                        &url,
                    )
                    .ok()
                    .filter(|r| !weekly || r.results.len() >= 4)
                    .or_else(|| Self::do_request(&agent_clone, &config_clone, &fallback_url).ok());
                    if let Some(result) = res {
                        Self::set_cache(&cache_clone, key_clone, result);
                    }
                });
            }
            return Ok(cached);
        }

        let primary_url = build_url(weekly);
        let result: TmdbResponse<TmdbTvShow> =
            match Self::do_request::<TmdbResponse<TmdbTvShow>>(agent, config, &primary_url) {
                Ok(r) if !weekly || r.results.len() >= 4 => r,
                _ => Self::do_request(agent, config, &build_url(false))?,
            };

        Self::set_cache(tv_cache, key, result.clone());
        Ok(result)
    }

    fn do_get_doramas(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        tv_cache: &TvCache,
        page: u32,
    ) -> Result<TmdbResponse<TmdbTvShow>, String> {
        let watch_region = config
            .lock()
            .map(|c| c.region.clone())
            .unwrap_or_else(|_| "BR".to_string());
        let weekly = page == 1;
        let gte = utc_date_days_ago(45);
        let lte = utc_date_days_ago(0);
        let key = Self::cache_key(
            "/discover/tv/doramas",
            &[
                ("provider", "8".to_string()),
                ("watch_region", watch_region.clone()),
                ("page", page.to_string()),
                ("weekly", if weekly { gte.clone() } else { String::new() }),
            ],
        );

        let build_url = |use_weekly: bool| {
            if use_weekly {
                format!(
                    "{}/discover/tv?with_watch_providers=8&watch_region={}&with_original_language=ko&without_genres=16&air_date.gte={}&air_date.lte={}&sort_by=popularity.desc&page={}",
                    TMDB_BASE_URL, watch_region, gte, lte, page
                )
            } else {
                format!(
                    "{}/discover/tv?with_watch_providers=8&watch_region={}&with_original_language=ko&without_genres=16&sort_by=popularity.desc&page={}",
                    TMDB_BASE_URL, watch_region, page
                )
            }
        };

        if let Some((cached, is_stale)) = Self::get_cached(tv_cache, &key) {
            if is_stale {
                let agent_clone = agent.clone();
                let config_clone = config.clone();
                let cache_clone = tv_cache.clone();
                let key_clone = key.clone();
                let url = build_url(weekly);
                let fallback_url = build_url(false);
                std::thread::spawn(move || {
                    let res = Self::do_request::<TmdbResponse<TmdbTvShow>>(
                        &agent_clone,
                        &config_clone,
                        &url,
                    )
                    .ok()
                    .filter(|r| !weekly || r.results.len() >= 4)
                    .or_else(|| Self::do_request(&agent_clone, &config_clone, &fallback_url).ok());
                    if let Some(result) = res {
                        Self::set_cache(&cache_clone, key_clone, result);
                    }
                });
            }
            return Ok(cached);
        }

        let primary_url = build_url(weekly);
        let result: TmdbResponse<TmdbTvShow> =
            match Self::do_request::<TmdbResponse<TmdbTvShow>>(agent, config, &primary_url) {
                Ok(r) if !weekly || r.results.len() >= 4 => r,
                _ => Self::do_request(agent, config, &build_url(false))?,
            };

        Self::set_cache(tv_cache, key, result.clone());
        Ok(result)
    }

    fn do_get_seasons(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        season_cache: &SeasonCache,
        tv_id: u32,
    ) -> Result<Vec<TmdbSeason>, String> {
        let key = format!("seasons_{}", tv_id);

        if let Some((cached, is_stale)) = Self::get_cached(season_cache, &key) {
            if is_stale {
                let agent_clone = agent.clone();
                let config_clone = config.clone();
                let cache_clone = season_cache.clone();
                let key_clone = key.clone();
                let tv_id_clone = tv_id;
                std::thread::spawn(move || {
                    let url = format!("{}/tv/{}", TMDB_BASE_URL, tv_id_clone);
                    if let Ok(response) =
                        Self::do_request::<serde_json::Value>(&agent_clone, &config_clone, &url)
                    {
                        let seasons: Vec<TmdbSeason> = response["seasons"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|s: &serde_json::Value| {
                                        serde_json::from_value(s.clone()).ok()
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        Self::set_cache(&cache_clone, key_clone, seasons);
                    }
                });
            }
            return Ok(cached);
        }

        let url = format!("{}/tv/{}", TMDB_BASE_URL, tv_id);
        let response: serde_json::Value = Self::do_request(agent, config, &url)?;

        let seasons: Vec<TmdbSeason> = response["seasons"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|s: &serde_json::Value| serde_json::from_value(s.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();

        Self::set_cache(season_cache, key, seasons.clone());
        Ok(seasons)
    }

    fn do_classify_tv(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        tv_id: u32,
    ) -> Result<TvKind, String> {
        let url = format!("{}/tv/{}", TMDB_BASE_URL, tv_id);
        let response: serde_json::Value = Self::do_request(agent, config, &url)?;
        Ok(classify_tv_json(&response))
    }

    fn do_get_episodes(
        agent: &Agent,
        config: &Arc<Mutex<TmdbConfig>>,
        episode_cache: &EpisodeCache,
        tv_id: u32,
        season_number: u32,
    ) -> Result<Vec<TmdbEpisode>, String> {
        let key = format!("episodes_{}_{}", tv_id, season_number);

        if let Some((cached, is_stale)) = Self::get_cached(episode_cache, &key) {
            if is_stale {
                let agent_clone = agent.clone();
                let config_clone = config.clone();
                let cache_clone = episode_cache.clone();
                let key_clone = key.clone();
                let tv_id_clone = tv_id;
                let season_clone = season_number;
                std::thread::spawn(move || {
                    let url = format!(
                        "{}/tv/{}/season/{}",
                        TMDB_BASE_URL, tv_id_clone, season_clone
                    );
                    if let Ok(response) =
                        Self::do_request::<serde_json::Value>(&agent_clone, &config_clone, &url)
                    {
                        let episodes: Vec<TmdbEpisode> = response["episodes"]
                            .as_array()
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|e: &serde_json::Value| {
                                        serde_json::from_value(e.clone()).ok()
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        Self::set_cache(&cache_clone, key_clone, episodes);
                    }
                });
            }
            return Ok(cached);
        }

        let url = format!("{}/tv/{}/season/{}", TMDB_BASE_URL, tv_id, season_number);
        let response: serde_json::Value = Self::do_request(agent, config, &url)?;

        let episodes: Vec<TmdbEpisode> = response["episodes"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|e: &serde_json::Value| serde_json::from_value(e.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();

        Self::set_cache(episode_cache, key, episodes.clone());
        Ok(episodes)
    }

    pub fn get_trending_movies(&self, page: u32) -> Result<TmdbResponse<TmdbMovie>, String> {
        let (tx, rx) = mpsc::channel();
        self.sender
            .send(TmdbRequest::GetTrendingMovies { page, respond: tx })
            .map_err(|_| "Worker thread dead")?;
        rx.recv().map_err(|_| "Worker thread dead")?
    }

    pub fn get_trending_tv(&self, page: u32) -> Result<TmdbResponse<TmdbTvShow>, String> {
        let (tx, rx) = mpsc::channel();
        self.sender
            .send(TmdbRequest::GetTrendingTv { page, respond: tx })
            .map_err(|_| "Worker thread dead")?;
        rx.recv().map_err(|_| "Worker thread dead")?
    }

    pub fn get_top_rated_movies(&self, page: u32) -> Result<TmdbResponse<TmdbMovie>, String> {
        let (tx, rx) = mpsc::channel();
        self.sender
            .send(TmdbRequest::GetTopRatedMovies { page, respond: tx })
            .map_err(|_| "Worker thread dead")?;
        rx.recv().map_err(|_| "Worker thread dead")?
    }

    pub fn get_top_rated_tv(&self, page: u32) -> Result<TmdbResponse<TmdbTvShow>, String> {
        let (tx, rx) = mpsc::channel();
        self.sender
            .send(TmdbRequest::GetTopRatedTv { page, respond: tx })
            .map_err(|_| "Worker thread dead")?;
        rx.recv().map_err(|_| "Worker thread dead")?
    }

    pub fn get_upcoming_movies(&self, page: u32) -> Result<TmdbResponse<TmdbMovie>, String> {
        let (tx, rx) = mpsc::channel();
        self.sender
            .send(TmdbRequest::GetUpcomingMovies { page, respond: tx })
            .map_err(|_| "Worker thread dead")?;
        rx.recv().map_err(|_| "Worker thread dead")?
    }

    pub fn get_anime(&self, page: u32) -> Result<TmdbResponse<TmdbTvShow>, String> {
        let (tx, rx) = mpsc::channel();
        self.sender
            .send(TmdbRequest::GetAnime { page, respond: tx })
            .map_err(|_| "Worker thread dead")?;
        rx.recv().map_err(|_| "Worker thread dead")?
    }

    pub fn get_doramas(&self, page: u32) -> Result<TmdbResponse<TmdbTvShow>, String> {
        let (tx, rx) = mpsc::channel();
        self.sender
            .send(TmdbRequest::GetDoramas { page, respond: tx })
            .map_err(|_| "Worker thread dead")?;
        rx.recv().map_err(|_| "Worker thread dead")?
    }

    pub fn get_seasons(&self, tv_id: u32) -> Result<Vec<TmdbSeason>, String> {
        let (tx, rx) = mpsc::channel();
        self.sender
            .send(TmdbRequest::GetSeasons { tv_id, respond: tx })
            .map_err(|_| "Worker thread dead")?;
        rx.recv().map_err(|_| "Worker thread dead")?
    }

    pub fn classify_tv(&self, tv_id: u32) -> Result<TvKind, String> {
        let (tx, rx) = mpsc::channel();
        self.sender
            .send(TmdbRequest::ClassifyTv { tv_id, respond: tx })
            .map_err(|_| "Worker thread dead")?;
        rx.recv().map_err(|_| "Worker thread dead")?
    }

    pub fn get_episodes(&self, tv_id: u32, season: u32) -> Result<Vec<TmdbEpisode>, String> {
        let (tx, rx) = mpsc::channel();
        self.sender
            .send(TmdbRequest::GetEpisodes {
                tv_id,
                season,
                respond: tx,
            })
            .map_err(|_| "Worker thread dead")?;
        rx.recv().map_err(|_| "Worker thread dead")?
    }

    pub fn set_config(&self, new_config: TmdbConfig) {
        if let Ok(mut config) = self.config.lock() {
            if *config != new_config {
                if let Ok(mut cache) = self.movie_cache.lock() {
                    cache.clear();
                }
                if let Ok(mut cache) = self.tv_cache.lock() {
                    cache.clear();
                }
                if let Ok(mut cache) = self.season_cache.lock() {
                    cache.clear();
                }
                if let Ok(mut cache) = self.episode_cache.lock() {
                    cache.clear();
                }
            }
            *config = new_config;
        }
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(TmdbRequest::Shutdown);
    }
}

impl Drop for TmdbClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum TmdbSection {
    TrendingMovies,
    TrendingSeries,
    TopRatedMovies,
    TopRatedSeries,
    UpcomingMovies,
    TrendingAnime,
    TrendingDoramas,
}

impl TmdbSection {
    pub const ALL: [Self; 7] = [
        Self::TrendingMovies,
        Self::TrendingSeries,
        Self::TopRatedMovies,
        Self::TopRatedSeries,
        Self::UpcomingMovies,
        Self::TrendingAnime,
        Self::TrendingDoramas,
    ];

    pub const fn index(self) -> usize {
        match self {
            Self::TrendingMovies => 0,
            Self::TrendingSeries => 1,
            Self::TopRatedMovies => 2,
            Self::TopRatedSeries => 3,
            Self::UpcomingMovies => 4,
            Self::TrendingAnime => 5,
            Self::TrendingDoramas => 6,
        }
    }

    pub fn widget(self) -> crate::model::HomeWidget {
        match self {
            Self::TrendingMovies => crate::model::HomeWidget::TrendingMovies,
            Self::TrendingSeries => crate::model::HomeWidget::TrendingSeries,
            Self::TopRatedMovies => crate::model::HomeWidget::TopRatedMovies,
            Self::TopRatedSeries => crate::model::HomeWidget::TopRatedSeries,
            Self::UpcomingMovies => crate::model::HomeWidget::UpcomingMovies,
            Self::TrendingAnime => crate::model::HomeWidget::TrendingAnime,
            Self::TrendingDoramas => crate::model::HomeWidget::TrendingDoramas,
        }
    }
}

#[cfg(test)]
mod anime_tests {
    use super::*;

    fn show(id: u32, genres: Vec<u32>, origin: &str) -> TmdbTvShow {
        TmdbTvShow {
            id,
            name: format!("Show {id}"),
            original_name: String::new(),
            overview: String::new(),
            poster_path: None,
            backdrop_path: None,
            first_air_date: String::new(),
            vote_average: 0.,
            genre_ids: genres,
            origin_country: vec![origin.to_owned()],
        }
    }

    #[test]
    fn series_rails_leave_out_japanese_animation_only() {
        let response = TmdbResponse {
            page: 1,
            results: vec![
                show(1, vec![16], "JP"),
                show(2, vec![16], "US"),
                show(3, vec![18], "JP"),
                show(4, Vec::new(), ""),
            ],
            total_pages: 1,
            total_results: 4,
        };
        let kept: Vec<u32> = without_anime(response)
            .results
            .iter()
            .map(|show| show.id)
            .collect();
        assert_eq!(kept, vec![2, 3, 4]);
    }

    #[test]
    fn classify_tv_json_detects_anime_dorama_and_series() {
        let one_piece = serde_json::json!({
            "id": 37854,
            "genres": [{"id": 10759, "name": "Action"}, {"id": 35, "name": "Comedy"}, {"id": 16, "name": "Animation"}],
            "origin_country": ["JP"],
            "original_language": "ja"
        });
        assert_eq!(classify_tv_json(&one_piece), TvKind::Anime);

        let kdrama = serde_json::json!({
            "id": 99999,
            "genres": [{"id": 18, "name": "Drama"}],
            "origin_country": ["KR"],
            "original_language": "ko"
        });
        assert_eq!(classify_tv_json(&kdrama), TvKind::Dorama);

        let us_animation = serde_json::json!({
            "id": 12345,
            "genres": [{"id": 16, "name": "Animation"}],
            "origin_country": ["US"],
            "original_language": "en"
        });
        assert_eq!(classify_tv_json(&us_animation), TvKind::Series);
    }
}

/// Classification of a TMDB TV show into Anime, Dorama, or regular Series.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TvKind {
    Series,
    Anime,
    Dorama,
}

/// Classifies a TMDB `/tv/{id}` JSON payload as Anime (Japanese animation), Dorama (Korean live-action drama), or Series.
pub fn classify_tv_json(response: &serde_json::Value) -> TvKind {
    let is_animation = response["genres"]
        .as_array()
        .is_some_and(|arr| arr.iter().any(|g| g["id"].as_u64() == Some(16)))
        || response["genre_ids"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|id| id.as_u64() == Some(16)));
    let countries = response["origin_country"].as_array();
    let orig_lang = response["original_language"].as_str().unwrap_or("");
    let is_jp = orig_lang.eq_ignore_ascii_case("ja")
        || countries.is_some_and(|arr| arr.iter().any(|c| c.as_str() == Some("JP")));
    if is_animation && is_jp {
        return TvKind::Anime;
    }
    let is_kr = orig_lang.eq_ignore_ascii_case("ko")
        || countries.is_some_and(|arr| arr.iter().any(|c| c.as_str() == Some("KR")));
    if is_kr && !is_animation {
        return TvKind::Dorama;
    }
    TvKind::Series
}

/// Anime is Japanese animation. The Series rails leave it out so the Anime tab is the only place it
/// appears; the Anime rail itself reads it straight from `discover/tv` (genre 16, origin JP).
fn is_anime(show: &TmdbTvShow) -> bool {
    show.genre_ids.contains(&16) && show.origin_country.iter().any(|country| country == "JP")
}

fn without_anime(mut response: TmdbResponse<TmdbTvShow>) -> TmdbResponse<TmdbTvShow> {
    response.results.retain(|show| !is_anime(show));
    response
}

#[derive(Clone, Debug)]
pub enum TmdbItems {
    Movies(TmdbResponse<TmdbMovie>),
    Series(TmdbResponse<TmdbTvShow>),
    Seasons(Vec<TmdbSeason>),
    Episodes(Vec<TmdbEpisode>),
    TvKind(u32, TvKind),
}

#[derive(Debug)]
pub struct TmdbReply {
    pub request_id: u64,
    pub section: TmdbSection,
    pub page: u32,
    pub config: TmdbConfig,
    pub result: Result<TmdbItems, String>,
}

#[derive(Debug)]
enum TmdbJob {
    Section {
        request_id: u64,
        section: TmdbSection,
        page: u32,
        config: TmdbConfig,
    },
    Seasons {
        config: TmdbConfig,
        request_id: u64,
        tv_id: u32,
    },
    Episodes {
        config: TmdbConfig,
        request_id: u64,
        tv_id: u32,
        season: u32,
    },
    ClassifyTv {
        request_id: u64,
        tv_id: u32,
        config: TmdbConfig,
    },
}

/// Runs blocking TMDB client calls away from the SDL/render thread.
pub struct TmdbService {
    sender: mpsc::SyncSender<TmdbJob>,
    receiver: mpsc::Receiver<TmdbReply>,
}

impl TmdbService {
    pub fn new() -> Self {
        let (sender, jobs) = mpsc::sync_channel::<TmdbJob>(12);
        let (replies, receiver) = mpsc::sync_channel::<TmdbReply>(12);
        let _ = thread::Builder::new()
            .name("tmdb-service".into())
            .spawn(move || {
                let client = TmdbClient::new(TmdbConfig::default());
                while let Ok(job) = jobs.recv() {
                    let (request_id, section, page, config, result) = match job {
                        TmdbJob::Section {
                            request_id,
                            section,
                            page,
                            config,
                        } => {
                            client.set_config(config.clone());
                            let result = match section {
                                TmdbSection::TrendingMovies => {
                                    client.get_trending_movies(page).map(TmdbItems::Movies)
                                }
                                TmdbSection::TrendingSeries => client
                                    .get_trending_tv(page)
                                    .map(|response| TmdbItems::Series(without_anime(response))),
                                TmdbSection::TopRatedMovies => {
                                    client.get_top_rated_movies(page).map(TmdbItems::Movies)
                                }
                                TmdbSection::TopRatedSeries => client
                                    .get_top_rated_tv(page)
                                    .map(|response| TmdbItems::Series(without_anime(response))),
                                TmdbSection::UpcomingMovies => {
                                    client.get_upcoming_movies(page).map(TmdbItems::Movies)
                                }
                                TmdbSection::TrendingAnime => {
                                    client.get_anime(page).map(TmdbItems::Series)
                                }
                                TmdbSection::TrendingDoramas => {
                                    client.get_doramas(page).map(TmdbItems::Series)
                                }
                            };
                            (request_id, section, page, config, result)
                        }
                        TmdbJob::Seasons {
                            request_id,
                            tv_id,
                            config,
                        } => {
                            client.set_config(config.clone());
                            let result = client.get_seasons(tv_id).map(TmdbItems::Seasons);
                            (request_id, TmdbSection::TrendingMovies, 0, config, result)
                        }
                        TmdbJob::Episodes {
                            config,
                            request_id,
                            tv_id,
                            season,
                        } => {
                            client.set_config(config.clone());
                            let result =
                                client.get_episodes(tv_id, season).map(TmdbItems::Episodes);
                            (request_id, TmdbSection::TrendingMovies, 0, config, result)
                        }
                        TmdbJob::ClassifyTv {
                            request_id,
                            tv_id,
                            config,
                        } => {
                            client.set_config(config.clone());
                            let result = client
                                .classify_tv(tv_id)
                                .map(|kind| TmdbItems::TvKind(tv_id, kind));
                            (request_id, TmdbSection::TrendingMovies, 0, config, result)
                        }
                    };
                    if replies
                        .send(TmdbReply {
                            request_id,
                            section,
                            page,
                            config,
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            });
        Self { sender, receiver }
    }

    pub fn request(
        &self,
        request_id: u64,
        section: TmdbSection,
        page: u32,
        config: TmdbConfig,
    ) -> Result<(), String> {
        self.sender
            .try_send(TmdbJob::Section {
                request_id,
                section,
                page,
                config,
            })
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => "TMDB request queue is full".to_string(),
                mpsc::TrySendError::Disconnected(_) => "TMDB worker stopped".to_string(),
            })
    }

    pub fn request_seasons(
        &self,
        request_id: u64,
        tv_id: u32,
        config: TmdbConfig,
    ) -> Result<(), String> {
        self.sender
            .try_send(TmdbJob::Seasons {
                request_id,
                tv_id,
                config,
            })
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => "TMDB request queue is full".to_string(),
                mpsc::TrySendError::Disconnected(_) => "TMDB worker stopped".to_string(),
            })
    }

    pub fn request_episodes(
        &self,
        request_id: u64,
        tv_id: u32,
        season: u32,
        config: TmdbConfig,
    ) -> Result<(), String> {
        self.sender
            .try_send(TmdbJob::Episodes {
                config,
                request_id,
                tv_id,
                season,
            })
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => "TMDB request queue is full".to_string(),
                mpsc::TrySendError::Disconnected(_) => "TMDB worker stopped".to_string(),
            })
    }

    pub fn request_classify_tv(
        &self,
        request_id: u64,
        tv_id: u32,
        config: TmdbConfig,
    ) -> Result<(), String> {
        self.sender
            .try_send(TmdbJob::ClassifyTv {
                request_id,
                tv_id,
                config,
            })
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => "TMDB request queue is full".to_string(),
                mpsc::TrySendError::Disconnected(_) => "TMDB worker stopped".to_string(),
            })
    }

    pub fn try_recv(&self) -> Result<TmdbReply, mpsc::TryRecvError> {
        self.receiver.try_recv()
    }
}

impl Default for TmdbService {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
impl TmdbService {
    pub(crate) fn test_queue() -> (
        Self,
        mpsc::SyncSender<TmdbReply>,
        impl Fn() -> (u64, u32, Option<u32>, TmdbConfig),
    ) {
        let (sender, jobs) = mpsc::sync_channel(8);
        let (replies, receiver) = mpsc::sync_channel(8);
        (Self { sender, receiver }, replies, move || {
            match jobs.try_recv().expect("detail request") {
                TmdbJob::Seasons {
                    request_id,
                    tv_id,
                    config,
                } => (request_id, tv_id, None, config),
                TmdbJob::Episodes {
                    request_id,
                    tv_id,
                    season,
                    config,
                } => (request_id, tv_id, Some(season), config),
                _ => panic!("expected detail request"),
            }
        })
    }
}
