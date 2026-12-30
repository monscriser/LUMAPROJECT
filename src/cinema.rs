//! Only the title, optional year and locale are sent to TMDB. No IPTV IDs or stream URLs.
use crate::{iptv_search::series_match_key, tmdb_images};
use serde_json::Value;
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Artwork {
    season: Option<u32>,
    source: Option<(&'static str, Option<u32>)>,
    title: String,
    poster: String,
    language: String,
    pub key: Option<String>,
    /// Err: TMDB could not be reached. Ok(None): it answered and has no artwork for the title.
    pending: Option<mpsc::Receiver<Result<Option<String>, ()>>>,
    retry: Option<Instant>,
    active: bool,
    refresh: Option<Instant>,
}

impl Artwork {
    pub fn wants_history(&mut self, active: bool) -> bool {
        let request = active && (!self.active || self.refresh.is_none_or(|t| Instant::now() >= t));
        self.active = active;
        if request {
            self.refresh = Some(Instant::now() + Duration::from_secs(90));
        }
        request
    }

    pub fn update(
        &mut self,
        title: &str,
        poster: &str,
        language: &str,
        token: &str,
        season: Option<u32>,
    ) -> bool {
        if self.season != season {
            self.season = season;
            self.title.clear();
            self.pending = None;
            self.key = None;
            self.retry = None;
        }
        self.resolve(title, poster, language, token, None)
    }
    pub fn resolve(
        &mut self,
        title: &str,
        poster: &str,
        language: &str,
        token: &str,
        source: Option<(&'static str, Option<u32>)>,
    ) -> bool {
        let changed = self.source != source
            || self.title != title
            || self.poster != poster
            || self.language != language;
        if changed {
            self.source = source;
            self.title = title.to_owned();
            self.poster = poster.into();
            self.language = language.to_owned();
            self.key = None;
            self.retry = None;
            self.pending = None;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return changed,
                result => {
                    // Right after power-on the network may not be up yet: ask again soon.
                    let answered = matches!(result, Ok(Ok(_)));
                    self.key = result.ok().and_then(Result::ok).flatten();
                    self.pending = None;
                    let wait = if answered { 300 } else { 15 };
                    self.retry = Some(Instant::now() + Duration::from_secs(wait));
                    return true;
                }
            }
        }
        if self.key.is_some()
            || title.trim().is_empty()
            || token.trim().is_empty()
            || self.retry.is_some_and(|t| Instant::now() < t)
        {
            return changed;
        }
        let season = self.season;
        let (tx, rx) = mpsc::channel();
        let poster = poster.to_owned();
        let (name, lang, api) = (
            title.to_owned(),
            language.to_owned(),
            token.trim().to_owned(),
        );
        self.pending = Some(rx);
        let _ = std::thread::Builder::new()
            .name("horizonte".into())
            .spawn(move || {
                // Remember successful resolutions across rotations without retaining credentials.
                static MEMO: std::sync::Mutex<Vec<(String, Instant, String)>> =
                    std::sync::Mutex::new(Vec::new());
                let id = format!("{source:?}|{season:?}|{lang:?}|{name:?}|{poster:?}");
                if let Ok(cache) = MEMO.lock()
                    && let Some((_, _, key)) = cache
                        .iter()
                        .rev()
                        .find(|(k, t, _)| k == &id && t.elapsed() < Duration::from_secs(1800))
                {
                    let _ = tx.send(Ok(Some(key.clone())));
                    return;
                }
                let result = search(&name, &poster, &lang, &api, source, season);
                if let Ok(Some(key)) = &result
                    && let Ok(mut cache) = MEMO.lock()
                {
                    cache.retain(|(k, t, _)| k != &id && t.elapsed() < Duration::from_secs(1800));
                    if cache.len() >= 32 {
                        cache.remove(0);
                    }
                    cache.push((id, Instant::now(), key.clone()));
                }
                let _ = tx.send(result);
            });
        changed
    }
}

fn title_year(title: &str) -> Option<&str> {
    title
        .split(['(', '['])
        .skip(1)
        .filter_map(|s| s.get(..4))
        .find(|s| s.bytes().all(|b| b.is_ascii_digit()))
}
fn match_show<'a>(title: &str, poster: &str, results: &'a [Value]) -> Option<&'a Value> {
    let clean = series_match_key(title);
    if clean.is_empty() {
        return None;
    }
    let poster_key = tmdb_images::key(poster);
    if let Some(key) = poster_key
        && let Some(show) = results.iter().find(|v| {
            v["poster_path"]
                .as_str()
                .and_then(tmdb_images::key)
                .as_ref()
                == Some(&key)
        })
    {
        return Some(show);
    }
    let mut exact = results.iter().filter(|v| {
        ["name", "original_name"].iter().any(|field| {
            v[*field]
                .as_str()
                .is_some_and(|n| series_match_key(n) == clean)
        }) && title_year(title).is_none_or(|y| {
            v["first_air_date"]
                .as_str()
                .is_some_and(|d| d.starts_with(y))
        })
    });
    let first = exact.next()?;
    // One Piece also has a live-action adaptation with the same name.
    if exact.next().is_some() {
        return None;
    }
    Some(first)
}
/// For a shelf thumbnail: the highest-ranked exact title, whose year may differ by one (providers
/// use the local release), or the only result when TMDB lists the title under another name.
fn match_card<'a>(title: &str, results: &'a [Value]) -> Option<&'a Value> {
    let key = series_match_key(title);
    let year = title_year(title).and_then(|y| y.parse::<i32>().ok());
    let near = |v: &Value, slack: i32| {
        year.is_none_or(|y| {
            v["first_air_date"]
                .as_str()
                .and_then(|d| d.get(..4)?.parse::<i32>().ok())
                .is_some_and(|d| (d - y).abs() <= slack)
        })
    };
    let exact = |v: &Value| {
        ["name", "original_name"]
            .iter()
            .any(|k| v[*k].as_str().is_some_and(|n| series_match_key(n) == key))
    };
    [0, 1]
        .into_iter()
        .find_map(|slack| results.iter().find(|v| exact(v) && near(v, slack)))
        .or_else(|| match results {
            [only] if near(only, 1) => Some(only),
            _ => None,
        })
}
fn by_season(
    title: &str,
    season: u32,
    results: &[Value],
    mut details: impl FnMut(u64) -> Option<Value>,
) -> Option<Value> {
    if season == 0 {
        return None;
    }
    let candidates: Vec<_> = results
        .iter()
        .filter(|v| match_show(title, "", std::slice::from_ref(*v)).is_some())
        .collect();
    if !(2..=4).contains(&candidates.len()) {
        return None;
    }
    let mut found = None;
    for item in candidates {
        let show = details(item["id"].as_u64()?)?;
        if show["number_of_seasons"].as_u64()? >= u64::from(season) {
            if found.is_some() {
                return None;
            }
            found = Some(show);
        }
    }
    found
}
fn search(
    title: &str,
    poster: &str,
    language: &str,
    token: &str,
    source: Option<(&str, Option<u32>)>,
    season: Option<u32>,
) -> Result<Option<String>, ()> {
    let unreachable = std::cell::Cell::new(false);
    let found = search_with(title, poster, language, token, source, season, &unreachable);
    if found.is_none() && unreachable.get() {
        return Err(());
    }
    Ok(found)
}

fn search_with(
    title: &str,
    poster: &str,
    language: &str,
    token: &str,
    source: Option<(&str, Option<u32>)>,
    season: Option<u32>,
    unreachable: &std::cell::Cell<bool>,
) -> Option<String> {
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(7)))
        .build()
        .new_agent();
    let query = title.split(['(', '[']).next()?.trim();
    if query.is_empty() {
        return None;
    }
    let get = |route: &str, params: &[(&str, &str)]| -> Option<Value> {
        let mut url = url::Url::parse(&format!("{}{}", crate::tmdb::TMDB_BASE_URL, route)).ok()?;
        url.query_pairs_mut()
            .append_pair("api_key", token)
            .extend_pairs(params);
        let bytes = agent
            .get(url.as_str())
            .call()
            // An HTTP status is an answer; anything else means TMDB was not reached.
            .map_err(|error| {
                if !matches!(error, ureq::Error::StatusCode(_)) {
                    unreachable.set(true);
                }
            })
            .ok()?
            .into_body()
            .with_config()
            .limit(2 * 1024 * 1024)
            .read_to_vec()
            .ok()?;
        serde_json::from_slice(&bytes).ok()
    };
    let (kind, tmdb) = source.unwrap_or(("tv", None));
    let card = kind.ends_with("-card");
    let kind = match kind {
        "episode-card" => "tv",
        "movie-card" => "movie",
        _ => kind,
    };
    let show = if let Some(id) = tmdb {
        get(&format!("/{kind}/{id}"), &[("language", language)])?
    } else {
        let data = get(
            &format!("/search/{kind}"),
            &[("query", query), ("language", language)],
        )?;
        let mut results = data["results"].as_array()?.clone();
        if kind == "movie" {
            for v in &mut results {
                v["name"] = v["title"].clone();
                v["original_name"] = v["original_title"].clone();
                v["first_air_date"] = v["release_date"].clone();
            }
        }
        match_show(title, poster, &results)
            .cloned()
            .or_else(|| {
                by_season(title, season?, &results, |id| {
                    get(&format!("/tv/{id}"), &[("language", language)])
                })
            })
            .or_else(|| {
                // For a shelf thumbnail only, use the highest-ranked exact title
                // when multiple editions have the same display name.
                if !card {
                    return None;
                }
                match_card(title, &results).cloned()
            })?
    };
    if card {
        return show["backdrop_path"]
            .as_str()
            .and_then(tmdb_images::backdrop_key)
            .or_else(|| show["poster_path"].as_str().and_then(tmdb_images::key));
    }
    let id = show["id"].as_u64()?;
    if let Some(images) = get(
        &format!("/{kind}/{id}/images"),
        &[("include_image_language", "null")],
    ) && let Some(frames) = images["backdrops"].as_array()
        && let Some(key) = frames
            .iter()
            .filter(|f| f["width"] == 1920 && f["height"] == 1080)
            .find_map(|f| tmdb_images::hero_key(f["file_path"].as_str()?, true))
    {
        return Some(key);
    }
    tmdb_images::hero_key(show["backdrop_path"].as_str()?, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cinema_names_and_remakes() {
        let shows = serde_json::json!([{"name":"Nosso Destino","first_air_date":"2023-08-23"},{"name":"One Piece","poster_path":"/anime.jpg","first_air_date":"1999-10-20"},{"name":"ONE PIECE","first_air_date":"2023-08-31"}]);
        let data = shows.as_array().unwrap();
        assert!(match_show("Nosso Destino [DUB]", "", data).is_some());
        assert!(match_show("Destino", "", data).is_none());
        assert!(match_show("One Piece", "", data).is_none());
        assert_eq!(
            match_show(
                "One Piece",
                "https://image.tmdb.org/t/p/w500/anime.jpg",
                data
            )
            .unwrap()["first_air_date"],
            "1999-10-20"
        );
        assert_eq!(
            match_show("One Piece (1999)", "", data).unwrap()["first_air_date"],
            "1999-10-20"
        );
    }
    #[test]
    fn shelf_cards_accept_a_near_year_or_the_only_result() {
        let data = serde_json::json!([{"name":"Jade","first_air_date":"2024-01-01"},{"name":"Jade","first_air_date":"2025-11-02"},{"name":"Outro","first_air_date":"2026-01-01"}]);
        let data = data.as_array().unwrap();
        let year = |title: &str| match_card(title, data).map(|v| v["first_air_date"].clone());
        assert_eq!(year("Jade (2024)").unwrap(), "2024-01-01");
        assert_eq!(year("Jade (2026)").unwrap(), "2025-11-02");
        assert!(year("Jade (2020)").is_none() && year("Big Mouth: Vingador").is_none());
        // Alone, a translated name is the title that TMDB itself found.
        assert!(match_card("Big Mouth: Vingador", &data[..1]).is_some());
        assert!(match_card("Big Mouth: Vingador (2010)", &data[..1]).is_none());
    }
    #[test]
    fn artwork_asks_again_soon_only_when_tmdb_was_not_reached() {
        for (reply, wait) in [(Err(()), 15), (Ok(None), 300)] {
            let mut art = Artwork::default();
            art.update("A", "", "pt-BR", "", None);
            let (tx, rx) = mpsc::channel();
            art.pending = Some(rx);
            tx.send(reply).unwrap();
            assert!(art.update("A", "", "pt-BR", "", None));
            let left = art.retry.unwrap() - Instant::now();
            assert!(left <= Duration::from_secs(wait) && left > Duration::from_secs(wait - 5));
        }
    }
    #[test]
    fn cinema_season_disambiguates_only_unique_editions() {
        let shows = serde_json::json!([{"name":"Example","id":1},{"name":"Example","id":2}]);
        let pick = |season| {
            by_season("Example", season, shows.as_array().unwrap(), |id| {
                Some(serde_json::json!({"id":id,"number_of_seasons":if id==1{2}else{12}}))
            })
        };
        assert_eq!(pick(9).unwrap()["id"], 2);
        assert!(pick(1).is_none() && pick(13).is_none());
    }
    #[test]
    fn cinema_old_art_cannot_replace_a_new_series() {
        let mut a = Artwork::default();
        a.update("A", "", "pt-BR", "", None);
        a.key = Some("old".into());
        let (tx, rx) = mpsc::channel();
        a.pending = Some(rx);
        tx.send(Ok(Some("late".into()))).unwrap();
        assert!(a.update("B", "", "pt-BR", "", None));
        assert!(a.key.is_none() && a.pending.is_none());
        assert!(a.wants_history(true));
        assert!(!a.wants_history(true));
        assert!(!a.wants_history(false));
        assert!(a.wants_history(true));
    }
}
use crate::streaming_novidades::{MatchedNovidade, ReleaseMediaType};
#[derive(Default)]
pub struct Rotation {
    items: Vec<MatchedNovidade>,
    pub index: usize,
    since: Option<Instant>,
    pub art: Artwork,
    queued: Option<PendingBanner>,
}
struct PendingBanner {
    index: usize,
    art: Artwork,
    manual: bool,
    started: Instant,
}
impl Rotation {
    pub fn current(&self) -> Option<&MatchedNovidade> {
        self.items.get(self.index)
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn reset(&mut self, matched: &[MatchedNovidade]) {
        let mut seen = std::collections::HashSet::new();
        let mut items: Vec<_> = matched
            .iter()
            .filter(|item| {
                !item.iptv_id.trim().is_empty()
                    && !item.release.title.trim().is_empty()
                    && i64::from(item.release.days_ago)
                        <= crate::streaming_novidades::ROLLING_WINDOW_DAYS
            })
            .collect();
        items.sort_by_key(|m| m.release.days_ago);
        let items = items
            .into_iter()
            .filter(|m| seen.insert((m.release.media_type, m.iptv_id.clone())))
            .cloned()
            .collect::<Vec<_>>();
        if self.items == items {
            return;
        }
        *self = Self {
            items,
            ..Default::default()
        };
    }
    pub fn queue_banner(&mut self, right: bool, manual: bool) {
        if self.len() < 2 {
            return;
        }
        let base = self
            .queued
            .as_ref()
            .filter(|q| q.manual)
            .map_or(self.index, |q| q.index);
        let index = (base + if right { 1 } else { self.len() - 1 }) % self.len();
        if index == self.index {
            self.queued = None;
            return;
        }
        if let Some(q) = &mut self.queued
            && q.index == index
        {
            q.manual |= manual;
            return;
        }
        self.queued = Some(PendingBanner {
            index,
            art: Default::default(),
            manual,
            started: Instant::now(),
        });
    }
    pub fn queued_image(&self) -> Option<&String> {
        self.queued.as_ref()?.art.key.as_ref()
    }
    // Commit after upload so title, deep link and artwork switch on the same frame.
    pub fn commit_banner(&mut self, ready: impl Fn(&str) -> bool) -> bool {
        let Some(q) = self.queued.as_ref() else {
            return false;
        };
        if !q.manual
            && !self
                .since
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(10))
        {
            return false;
        }
        if q.art.key.as_deref().is_some_and(ready) {
            let q = self.queued.take().unwrap();
            self.index = q.index;
            self.art = q.art;
            self.since = Some(Instant::now());
            return true;
        }
        if q.started.elapsed() > Duration::from_secs(15)
            || (q.art.key.is_none() && q.art.retry.is_some())
        {
            let next = (q.index + 1) % self.len();
            self.queued = if next == self.index {
                self.since = Some(Instant::now());
                None
            } else {
                Some(PendingBanner {
                    index: next,
                    art: Default::default(),
                    manual: q.manual,
                    started: Instant::now(),
                })
            };
        }
        false
    }
    pub fn advance(&mut self, right: bool) {
        if self.items.is_empty() {
            return;
        }
        self.index = (self.index + if right { 1 } else { self.len() - 1 }) % self.len();
        self.since = Some(Instant::now());
        self.art = Default::default();
    }
    pub fn tick(
        &mut self,
        active: bool,
        focused: bool,
        language: &str,
        token: &str,
        preload: bool,
    ) -> bool {
        if !active || self.items.is_empty() {
            self.since = None;
            return false;
        }
        let due = !focused
            && self.len() > 1
            && self.since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(10);
        if focused {
            self.since = None;
        }
        if preload {
            if self.queued.is_none()
                && self
                    .since
                    .is_some_and(|t| t.elapsed() >= Duration::from_secs(7))
            {
                self.queue_banner(true, false);
            }
            if let Some(q) = &mut self.queued {
                let r = &self.items[q.index].release;
                let kind = if r.media_type == ReleaseMediaType::Movie {
                    "movie"
                } else {
                    "tv"
                };
                q.art
                    .resolve(&r.title, &r.id, language, token, Some((kind, r.tmdb_id)));
            }
        } else {
            self.queued = None;
            if due {
                self.advance(true);
            }
        }
        let item = &self.items[self.index];
        let r = &item.release;
        let kind = if r.media_type == ReleaseMediaType::Movie {
            "movie"
        } else {
            "tv"
        };
        let changed = self
            .art
            .resolve(&r.title, &r.id, language, token, Some((kind, r.tmdb_id)));
        changed || (due && !preload)
    }
}

#[cfg(test)]
mod cinema_integration {
    use super::*;
    use crate::{
        model::Preferences,
        state::{Direction, Effect, State, Target},
    };
    fn example(title: &str, id: &str, kind: ReleaseMediaType, age: u32) -> MatchedNovidade {
        MatchedNovidade {
            release: crate::streaming_novidades::StreamingRelease {
                id: title.into(),
                media_type: kind,
                title: title.into(),
                original_title: title.into(),
                year: None,
                tmdb_id: None,
                imdb_id: None,
                season_number: None,
                is_new_episode: false,
                is_anime: false,
                platforms: vec![],
                added_date: String::new(),
                days_ago: age,
                poster_key: None,
                overview: String::new(),
            },
            iptv_id: id.into(),
            iptv_title: title.into(),
            iptv_extension: Some("mp4".into()),
            iptv_image: None,
        }
    }
    /// Power-on without network: the first catalog request fails, and the releases must still
    /// appear once the provider answers, without restarting Luma.
    #[test]
    fn novidades_come_back_after_the_catalog_failed_once() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        std::thread::spawn(move || {
            for (attempt, client) in server.incoming().enumerate() {
                let mut client = client.unwrap();
                let mut request = [0; 2048];
                let size = client.read(&mut request).unwrap();
                let series = String::from_utf8_lossy(&request[..size]).contains("get_series");
                let (status, body) = match (attempt < 2, series) {
                    (true, _) => ("503 Unavailable", "{}"),
                    (_, true) => ("200 OK", r#"[{"series_id":44,"name":"Serie Nova"}]"#),
                    _ => ("200 OK", r#"[{"stream_id":7,"name":"Filme Novo"}]"#),
                };
                let _ = write!(
                    client,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        let mut state = State::new(Preferences {
            iptv_server_url: format!("http://{address}"),
            iptv_username: "u".into(),
            iptv_password: "p".into(),
            ..Default::default()
        });
        state.novidades_loading = true; // no real release request from the test
        state.novidades_visible = true;
        state.novidades_releases =
            vec![example("Serie Nova", "s", ReleaseMediaType::Series, 0).release];
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut waited = false;
        while state.novidades_matched.is_empty() {
            assert!(std::time::Instant::now() < limit, "never retried");
            state.iptv_search_tick();
            waited |= state.novidades_crossing();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(waited && !state.novidades_crossing());
        assert_eq!(state.novidades_matched[0].iptv_id, "44");
    }
    fn launch(state: &mut State) -> Value {
        state.focus = Target::CinemaHero;
        state
            .activate()
            .into_iter()
            .find_map(|effect| match effect {
                Effect::LaunchWithParams { id, params } if id == "com.sharktie.iptv" => {
                    Some(params)
                }
                _ => None,
            })
            .unwrap()
    }
    #[test]
    fn brasa_queues_series_poster_and_iptv_fallback() {
        let mut state = State::new(Preferences {
            home_theme: "brasa".into(),
            ..Default::default()
        });
        let mut show = example("TV", "44", ReleaseMediaType::Series, 0);
        show.release.poster_key = Some("weekly".into());
        state.novidades_matched = vec![show];
        state.preferences.iptv_recents = vec![crate::iptv_search::IptvRecent {
            id: "999".into(),
            title: "TV".into(),
            extension: None,
            icon: Some("/cover.jpg".into()),
            episode: Some(crate::iptv_search::RecentEpisode {
                series_id: "44".into(),
                season: 1,
                number: 2,
            }),
        }];
        let keys = state.tmdb_poster_keys(true);
        assert!(keys.contains(&"weekly".to_string()));
        assert!(keys.contains(&tmdb_images::key("/cover.jpg").unwrap()));
    }
    #[test]
    fn movie_themes_filter_series_and_open_live() {
        for theme in ["florada", "brasa", "coral"] {
            let mut state = State::new(Preferences {
                home_theme: theme.into(),
                ..Default::default()
            });
            state.novidades_matched = vec![
                example("series", "2", ReleaseMediaType::Series, 0),
                example("movie", "1", ReleaseMediaType::Movie, 2),
            ];
            state.focus = Target::Theme(
                crate::model::THEMES
                    .iter()
                    .position(|v| v.0 == theme)
                    .unwrap(),
            );
            state.activate();
            assert_eq!(state.weekly.len(), 1);
            assert_eq!(launch(&mut state)["movie_id"], "1");
            let mut recent = state.preferences.iptv_recents[0].clone();
            recent.title = "movie (2020)".into();
            assert_eq!(state.matched_movie(&recent).unwrap().title, "movie");
            recent.id = "2".into();
            assert!(state.matched_movie(&recent).is_none());
            assert_eq!(
                state
                    .movie_rows()
                    .iter()
                    .flatten()
                    .any(|t| *t == Target::CinemaLive),
                theme == "coral"
            );
            state.focus = Target::CinemaLive;
            assert!(state.activate().iter().any(|e|matches!(e,Effect::LaunchWithParams{id,params} if id=="com.sharktie.iptv" && params["action"]=="open_live")));
        }
    }
    #[test]
    fn adaptive_docks_resize_scroll_and_launch() {
        use crate::view;
        let assets = view::Assets {
            root: Default::default(),
            version: "test".into(),
            metrics: Default::default(),
            artwork: crate::app_artwork::Service::new(false),
        };
        for theme in ["geada", "mare", "estacao"] {
            let mut state = State::new(Preferences {
                home_theme: theme.into(),
                ..Default::default()
            });
            state.set_inventory(crate::model::demo_inventory(), None);
            let ids: Vec<_> = state
                .inventory
                .apps
                .iter()
                .take(8)
                .map(|a| a.id.clone())
                .collect();
            state.preferences.favorites = Some(ids.clone());
            for n in [1, 2, 3, 4, 5, 6, 7, 8, 4, 2] {
                state.preferences.hidden = state
                    .inventory
                    .apps
                    .iter()
                    .skip(n)
                    .map(|a| a.id.clone())
                    .collect();
                state.reconcile_focus();
                state.home_scroll = 0.;
                state.focus = Target::App(ids[0].clone());
                let render = |st: &State| {
                    view::scene(st, &assets, time::OffsetDateTime::UNIX_EPOCH).controls
                };
                assert_eq!(state.dock_apps().len(), n);
                for id in &ids[..n] {
                    let controls = render(&state);
                    let grid = controls
                        .iter()
                        .find(|c| c.target == Target::HomeApps)
                        .unwrap()
                        .rect;
                    let app = controls
                        .iter()
                        .find(|c| c.target == state.focus)
                        .unwrap()
                        .rect;
                    assert_eq!(state.focus, Target::App(id.clone()));
                    assert!(
                        app.x >= 90. && app.x + app.w < grid.x && grid.x + grid.w <= 1824.,
                        "{theme} {n} {id} {app:?} {grid:?}"
                    );
                    if n <= 6 {
                        assert_eq!(state.home_scroll, 0.);
                    }
                    assert!(
                        state
                            .activate()
                            .iter()
                            .any(|e| matches!(e,Effect::ResumeApp(a)|Effect::Launch(a) if a==id))
                    );
                    state.direction(Direction::Right, &controls);
                }
                assert_eq!(state.focus, Target::HomeApps);
                state.direction(Direction::Left, &render(&state));
                assert_eq!(state.focus, Target::App(ids[n - 1].clone()));
            }
        }
    }
    #[test]
    fn coral_holds_banner_and_link_until_upload() {
        let mut state = State::new(Preferences {
            home_theme: "coral".into(),
            ..Default::default()
        });
        state.weekly.reset(&[
            example("A", "1", ReleaseMediaType::Movie, 0),
            example("B", "2", ReleaseMediaType::Movie, 1),
        ]);
        state.cinema_tick(true, false);
        state.weekly.art.key = Some("wide-a".into());
        state.weekly.since = Some(Instant::now() - Duration::from_secs(11));
        state.focus = Target::Nav(0);
        state.cinema_tick(true, false);
        state.weekly.queued.as_mut().unwrap().art.key = Some("wide-b".into());
        assert!(!state.weekly.commit_banner(|_| false));
        assert_eq!(state.weekly.art.key.as_deref(), Some("wide-a"));
        assert_eq!(launch(&mut state)["movie_id"], "1");
        state.cinema_tick(true, false);
        assert!(!state.weekly.commit_banner(|_| true));
        state.weekly.queue_banner(true, true);
        assert!(state.weekly.commit_banner(|k| k == "wide-b"));
        assert_eq!(state.weekly.art.key.as_deref(), Some("wide-b"));
        assert_eq!(launch(&mut state)["movie_id"], "2");
    }
    #[test]
    fn coral_skips_missing_image_without_switching_title() {
        let mut rot = Rotation::default();
        rot.reset(&[
            example("A", "1", ReleaseMediaType::Movie, 0),
            example("B", "2", ReleaseMediaType::Movie, 1),
            example("C", "3", ReleaseMediaType::Movie, 2),
        ]);
        rot.since = Some(Instant::now() - Duration::from_secs(11));
        rot.tick(true, false, "pt-BR", "", true);
        rot.queued.as_mut().unwrap().art.retry = Some(Instant::now());
        assert!(!rot.commit_banner(|_| false));
        assert_eq!(rot.index, 0);
        rot.queued.as_mut().unwrap().art.key = Some("wide-c".into());
        assert!(rot.commit_banner(|k| k == "wide-c"));
        assert_eq!(rot.index, 2);
    }
    #[test]
    fn weekly_banners_filter_repeat_pause_and_deep_link() {
        use ReleaseMediaType::*;
        let mut state = State::new(Preferences {
            home_theme: "pulso".into(),
            ..Default::default()
        });
        state.weekly.reset(&[
            example("older", "3", Movie, 10),
            example("series", "2", Series, 2),
            example("movie", "1", Movie, 0),
            example("repeat", "1", Movie, 1),
            example("missing", "", Series, 3),
        ]);
        assert_eq!(state.weekly.len(), 2);
        let a = launch(&mut state);
        assert_eq!(a["action"], "play_movie");
        assert_eq!(a["movie_id"], "1");
        assert_eq!(a["ext"], "mp4");
        state.weekly.since = Some(Instant::now() - Duration::from_secs(12));
        state.cinema_tick(true, false);
        assert_eq!(state.weekly.index, 0);
        state.focus = Target::Nav(0);
        state.weekly.since = Some(Instant::now() - Duration::from_secs(12));
        state.cinema_tick(true, false);
        assert_eq!(state.weekly.index, 1);
        let b = launch(&mut state);
        assert_eq!(b["action"], "play_series");
        assert_eq!(b["series_id"], "2");
        state.direction(Direction::Right, &[]);
        assert_eq!(state.weekly.index, 0);
        state.weekly.reset(&[]);
        assert!(state.weekly.current().is_none());
    }
    #[test]
    fn latest_episode_ignores_more_recent_film() {
        use crate::iptv_store::{SeriesEpisode, Watched};
        let mut state = State::new(Preferences {
            home_theme: "horizonte".into(),
            ..Default::default()
        });
        assert!(state.last_series().is_none());
        let entry = |title: &str, ts: u64, episode: bool| Watched {
            title: title.into(),
            id: ts.to_string(),
            extension: None,
            episode: episode.then_some(SeriesEpisode {
                series_id: "99".into(),
                season: 2,
                number: 7,
            }),
            position: 20.,
            duration: 60.,
            watched_at: ts,
            icon: None,
        };
        state.iptv_search.store.watched = vec![
            entry("Series", 45, true),
            entry("Movie", 93, false),
            entry("Old", 12, true),
        ];
        let a = launch(&mut state);
        assert_eq!(a["action"], "play_episode");
        assert_eq!(a["episode_id"], "45");
        assert_eq!(a["season"], 2);
        assert_eq!(a["episode_num"], 7);
        state
            .iptv_search
            .store
            .watched
            .push(entry("New", 103, true));
        assert_eq!(state.last_series().unwrap().title, "New");
    }
    #[test]
    fn theme_picker_second_row_navigation() {
        let mut state = State::new(Preferences {
            home_theme: "geada".into(),
            ..Default::default()
        });
        state.open(2);
        state.focus = Target::Theme(0);
        state.direction(Direction::Down, &[]);
        assert_eq!(state.focus, Target::Theme(4));
        state.activate();
        assert_eq!(state.preferences.home_theme, "pulso");
        state.direction(Direction::Right, &[]);
        state.activate();
        assert_eq!(state.preferences.home_theme, "florada");
        state.direction(Direction::Right, &[]);
        state.direction(Direction::Right, &[]);
        state.activate();
        assert_eq!(state.preferences.home_theme, "coral");
        state.direction(Direction::Up, &[]);
        assert_eq!(state.focus, Target::Theme(3));
    }
}
