//! MonsServer bidirectional incremental sync client for MonsLuma (webOS 5 & webOS 25).
//!
//! Talks to the free Cloudflare Worker + D1 backend (`monsserver` / `monsdb`) over HTTPS.
//! - 100% offline-safe: never blocks the UI, persists pending changes locally, backs off on errors.
//! - Zero IPTV credentials or Cloudflare admin tokens stored or transmitted.
//! - Minimal storage footprint (< 64 KB) for webOS 5 TVs (~400 MB free).

use crate::iptv_store::{IptvStore, SeriesEpisode, Watched};
use crate::model::TmdbFavorite;
use crate::state::TmdbCardMediaType;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SYNC_FILE: &str = "monsserver_sync.json";
const MAX_PENDING_QUEUE: usize = 200;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct LinkedDevice {
    pub id: String,
    pub name: String,
    pub platform: String,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub last_seen_at: u64,
    #[serde(default)]
    pub current: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProgressEvent {
    pub event_id: String,
    pub session_id: String,
    pub content_key: String,
    pub media_type: String,
    #[serde(default)]
    pub xtream_id: String,
    #[serde(default)]
    pub series_id: String,
    #[serde(default)]
    pub episode_id: String,
    #[serde(default)]
    pub extension: String,
    #[serde(default)]
    pub tmdb_id: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub year: String,
    #[serde(default)]
    pub season: u32,
    #[serde(default)]
    pub episode: u32,
    #[serde(default)]
    pub next_episode_id: String,
    #[serde(default)]
    pub next_season: u32,
    #[serde(default)]
    pub next_episode: u32,
    #[serde(default)]
    pub position_sec: f64,
    #[serde(default)]
    pub duration_sec: f64,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub manual_override: String,
    pub updated_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ListChange {
    pub list_type: String,
    pub item_key: String,
    #[serde(default)]
    pub media_type: String,
    #[serde(default)]
    pub xtream_id: String,
    #[serde(default)]
    pub tmdb_id: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub year: String,
    #[serde(default)]
    pub poster: String,
    #[serde(default)]
    pub deleted: bool,
    pub updated_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncPersisted {
    pub enabled: bool,
    pub server_url: String,
    pub device_token: String,
    pub device_id: String,
    pub device_name: String,
    pub household_id: String,
    pub last_revision: u64,
    pub last_sync_ms: u64,
    pub last_error: String,
    pub pending_events: Vec<ProgressEvent>,
    pub pending_lists: Vec<ListChange>,
    #[serde(default)]
    pub remote_progress: Vec<RemoteProgressRow>,
}

impl Default for SyncPersisted {
    fn default() -> Self {
        Self {
            enabled: true,
            server_url: String::new(),
            device_token: String::new(),
            device_id: String::new(),
            device_name: default_tv_name(),
            household_id: String::new(),
            last_revision: 0,
            last_sync_ms: 0,
            last_error: String::new(),
            pending_events: Vec::new(),
            pending_lists: Vec::new(),
            remote_progress: Vec::new(),
        }
    }
}

fn default_tv_name() -> String {
    #[cfg(all(feature = "webos", target_os = "linux"))]
    {
        if Path::new("/usr/palm/applications/com.webos.app.home/appinfo.json").exists() {
            return "MonsLuma webOS TV".to_string();
        }
    }
    "MonsLuma TV".to_string()
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn normalize_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RemoteProgressRow {
    pub media_type: String,
    pub xtream_id: String,
    pub series_id: String,
    pub episode_id: String,
    pub extension: String,
    pub title: String,
    pub season: u32,
    pub episode: u32,
    pub next_episode_id: String,
    pub next_season: u32,
    pub next_episode: u32,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub completed: bool,
    pub manual_override: String,
    pub updated_at: u64,
}

#[derive(Clone, Debug)]
pub struct RemoteListRow {
    pub media_type: String,
    pub tmdb_id: u32,
    pub title: String,
    pub year: String,
    pub poster: String,
    pub deleted: bool,
}

#[derive(Debug)]
pub enum SyncReply {
    Synced {
        pushed: usize,
        progress: Vec<RemoteProgressRow>,
        lists: Vec<RemoteListRow>,
        server_revision: u64,
    },
    PairingCode(String),
    Paired {
        household_id: String,
        device_id: String,
        device_token: String,
        pairing_code: Option<String>,
    },
    Devices(Vec<LinkedDevice>),
    Revoked(String),
    Diagnostics(String),
    Error(String),
}

pub struct MonsServerClient {
    dir: Option<PathBuf>,
    pub persisted: SyncPersisted,
    pub linked_devices: Vec<LinkedDevice>,
    pub last_pairing_code: Option<String>,
    pub last_diagnostics: Option<String>,
    pub busy: bool,
    manual_sync_requested: bool,
    consecutive_failures: u32,
    next_retry_ms: u64,
    session_id: String,
    rx: Option<Receiver<SyncReply>>,
    tx: Option<Sender<SyncReply>>,
}

impl Default for MonsServerClient {
    fn default() -> Self {
        Self::new()
    }
}

fn is_live_channel_entry(title: &str, media_type: &str, duration: f64, is_episode: bool) -> bool {
    let mt = media_type.trim().to_ascii_lowercase();
    if mt == "live" || mt == "channel" || mt == "tv_live" {
        return true;
    }
    let tl = title.trim().to_ascii_lowercase();
    if tl == "canal ao vivo" || tl.starts_with("canal ao vivo") {
        return true;
    }
    if !is_episode && duration <= 0.0 {
        return true;
    }
    false
}

impl MonsServerClient {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            dir: None,
            persisted: SyncPersisted::default(),
            linked_devices: Vec::new(),
            last_pairing_code: None,
            last_diagnostics: None,
            busy: false,
            manual_sync_requested: false,
            consecutive_failures: 0,
            next_retry_ms: 0,
            session_id: format!("ml_{}", now_ms()),
            rx: Some(rx),
            tx: Some(tx),
        }
    }

    pub fn set_storage_dir(&mut self, dir: PathBuf) {
        let path = dir.join(SYNC_FILE);
        if let Ok(raw) = fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<SyncPersisted>(&raw)
        {
            self.persisted = parsed;
        }
        self.dir = Some(dir);
    }

    pub fn save(&self) {
        let Some(dir) = &self.dir else { return };
        let path = dir.join(SYNC_FILE);
        if let Ok(body) = serde_json::to_string_pretty(&self.persisted) {
            let tmp = dir.join(format!("{SYNC_FILE}.tmp"));
            if fs::write(&tmp, body).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    pub fn is_paired(&self) -> bool {
        !self.persisted.server_url.trim().is_empty()
            && !self.persisted.device_token.trim().is_empty()
    }

    pub fn pending_count(&self) -> usize {
        self.persisted.pending_events.len() + self.persisted.pending_lists.len()
    }

    pub fn merge_cached_into(&self, store: &mut IptvStore) {
        if !self.persisted.remote_progress.is_empty() {
            merge_remote_progress(store, &self.persisted.remote_progress);
        }
    }

    pub fn status_label(&self) -> String {
        if !self.is_paired() {
            return "Não pareado".to_string();
        }
        if !self.persisted.enabled {
            return "Desativado".to_string();
        }
        if self.busy {
            return "Sincronizando...".to_string();
        }
        if !self.persisted.last_error.is_empty() {
            return format!("Offline ({})", self.persisted.last_error);
        }
        if self.persisted.last_sync_ms == 0 {
            return "Pareado · aguardando sync".to_string();
        }
        format!("Conectado · rev #{}", self.persisted.last_revision)
    }

    pub fn toggle_enabled(&mut self) {
        self.persisted.enabled = !self.persisted.enabled;
        if self.persisted.enabled {
            self.consecutive_failures = 0;
            self.next_retry_ms = 0;
        }
        self.save();
    }

    pub fn enqueue_favorite(&mut self, fav: &TmdbFavorite, added: bool) {
        if !self.is_paired() || !self.persisted.enabled {
            return;
        }
        let media = match fav.media {
            TmdbCardMediaType::Movie => "movie",
            TmdbCardMediaType::Series | TmdbCardMediaType::Anime | TmdbCardMediaType::Dorama => {
                "series"
            }
        };
        let key = format!("tmdb:{media}:{}", fav.tmdb_id);
        self.persisted
            .pending_lists
            .retain(|item| item.item_key != key);
        self.persisted.pending_lists.push(ListChange {
            list_type: "favorite".to_string(),
            item_key: key,
            media_type: media.to_string(),
            xtream_id: String::new(),
            tmdb_id: fav.tmdb_id,
            title: fav.title.clone(),
            year: fav.year.clone(),
            poster: fav.poster_path.clone().unwrap_or_default(),
            deleted: !added,
            updated_at: now_ms(),
        });
        self.trim_queues();
        self.save();
        self.trigger_sync(false);
    }

    pub fn enqueue_watched_snapshot(&mut self, store: &IptvStore) {
        if !self.is_paired() || !self.persisted.enabled {
            return;
        }
        let mut added = false;
        for w in store.watched.iter().take(40) {
            if w.position < 5.0 || w.watched_at == 0 {
                continue;
            }
            if is_live_channel_entry(&w.title, "", w.duration, w.episode.is_some()) {
                continue;
            }
            let (media_type, content_key, xtream_id, series_id, episode_id, season, episode) =
                if let Some(ep) = &w.episode {
                    (
                        "episode".to_string(),
                        format!("episode:{}:{}", ep.series_id, w.id),
                        String::new(),
                        ep.series_id.clone(),
                        w.id.clone(),
                        ep.season,
                        ep.number,
                    )
                } else {
                    (
                        "movie".to_string(),
                        format!("movie:{}", w.id),
                        w.id.clone(),
                        String::new(),
                        String::new(),
                        0,
                        0,
                    )
                };
            let event_id = format!("ml_{content_key}_{}", w.watched_at);
            let duplicate = self
                .persisted
                .pending_events
                .iter()
                .any(|e| e.event_id == event_id);
            if duplicate {
                continue;
            }
            self.persisted
                .pending_events
                .retain(|e| e.content_key != content_key);
            self.persisted.pending_events.push(ProgressEvent {
                event_id,
                session_id: self.session_id.clone(),
                content_key,
                media_type,
                xtream_id,
                series_id,
                episode_id,
                extension: w.extension.clone().unwrap_or_default(),
                tmdb_id: 0,
                title: w.title.clone(),
                year: String::new(),
                season,
                episode,
                next_episode_id: String::new(),
                next_season: 0,
                next_episode: 0,
                position_sec: w.position,
                duration_sec: w.duration,
                completed: w.duration >= 60.0 && w.position / w.duration >= 0.90,
                manual_override: "none".to_string(),
                updated_at: w.watched_at,
            });
            added = true;
        }
        if added {
            self.trim_queues();
            self.save();
            self.trigger_sync(false);
        }
    }

    fn trim_queues(&mut self) {
        if self.persisted.pending_events.len() > MAX_PENDING_QUEUE {
            let excess = self.persisted.pending_events.len() - MAX_PENDING_QUEUE;
            self.persisted.pending_events.drain(0..excess);
        }
        if self.persisted.pending_lists.len() > MAX_PENDING_QUEUE {
            let excess = self.persisted.pending_lists.len() - MAX_PENDING_QUEUE;
            self.persisted.pending_lists.drain(0..excess);
        }
    }

    pub fn trigger_sync(&mut self, force: bool) {
        if self.busy || !self.is_paired() || !self.persisted.enabled {
            return;
        }
        let now = now_ms();
        if !force && now < self.next_retry_ms {
            return;
        }
        let Some(tx) = self.tx.clone() else { return };
        self.busy = true;
        self.manual_sync_requested = force;

        let url = normalize_url(&self.persisted.server_url);
        let token = self.persisted.device_token.clone();
        let since = self.persisted.last_revision;
        let events = self.persisted.pending_events.clone();
        let lists = self.persisted.pending_lists.clone();

        thread::spawn(move || {
            let reply = run_sync_http(&url, &token, since, &events, &lists);
            let _ = tx.send(reply);
        });
    }

    pub fn request_pairing_code(&mut self) {
        if self.busy || !self.is_paired() {
            return;
        }
        let Some(tx) = self.tx.clone() else { return };
        self.busy = true;
        let url = normalize_url(&self.persisted.server_url);
        let token = self.persisted.device_token.clone();
        thread::spawn(move || {
            let res = http_json(
                "POST",
                &format!("{url}/v1/auth/pair/create"),
                Some(&token),
                Some(json!({})),
            );
            let msg = match res {
                Ok(v) => v
                    .get("code")
                    .and_then(Value::as_str)
                    .map(|c| SyncReply::PairingCode(c.to_string()))
                    .unwrap_or_else(|| SyncReply::Error("Código não retornado".to_string())),
                Err(e) => SyncReply::Error(e),
            };
            let _ = tx.send(msg);
        });
    }

    pub fn request_devices(&mut self) {
        if self.busy || !self.is_paired() {
            return;
        }
        let Some(tx) = self.tx.clone() else { return };
        self.busy = true;
        let url = normalize_url(&self.persisted.server_url);
        let token = self.persisted.device_token.clone();
        thread::spawn(move || {
            let res = http_json("GET", &format!("{url}/v1/devices"), Some(&token), None);
            let msg = match res {
                Ok(v) => {
                    let devices = v
                        .get("devices")
                        .and_then(|d| serde_json::from_value::<Vec<LinkedDevice>>(d.clone()).ok())
                        .unwrap_or_default();
                    SyncReply::Devices(devices)
                }
                Err(e) => SyncReply::Error(e),
            };
            let _ = tx.send(msg);
        });
    }

    pub fn request_diagnostics(&mut self) {
        if self.busy || self.persisted.server_url.trim().is_empty() {
            return;
        }
        let Some(tx) = self.tx.clone() else { return };
        self.busy = true;
        let url = normalize_url(&self.persisted.server_url);
        let token = if self.persisted.device_token.is_empty() {
            None
        } else {
            Some(self.persisted.device_token.clone())
        };
        let pending = self.pending_count();
        thread::spawn(move || {
            let t0 = now_ms();
            let health = http_json("GET", &format!("{url}/health"), None, None);
            let report = match health {
                Ok(_) => {
                    let ms = now_ms().saturating_sub(t0);
                    if let Some(tok) = token {
                        match http_json("GET", &format!("{url}/v1/diagnostics"), Some(&tok), None) {
                            Ok(d) => format!(
                                "MonsServer OK ({ms} ms) · {} dispositivos · {} progressos · {} listas · rev #{} · {} pendentes",
                                d.get("linked_devices").and_then(Value::as_u64).unwrap_or(0),
                                d.get("progress_records")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0),
                                d.get("list_records").and_then(Value::as_u64).unwrap_or(0),
                                d.get("server_revision")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0),
                                pending
                            ),
                            Err(e) => format!("Health OK ({ms} ms), auth falhou: {e}"),
                        }
                    } else {
                        format!("Servidor OK ({ms} ms) · não pareado · {pending} pendentes")
                    }
                }
                Err(e) => format!("Offline: {e} · {pending} pendentes"),
            };
            let _ = tx.send(SyncReply::Diagnostics(report));
        });
    }

    pub fn unlink(&mut self) {
        if self.is_paired() && !self.persisted.device_id.is_empty() {
            let url = normalize_url(&self.persisted.server_url);
            let token = self.persisted.device_token.clone();
            let dev_id = self.persisted.device_id.clone();
            thread::spawn(move || {
                let _ = http_json(
                    "DELETE",
                    &format!("{url}/v1/devices/{dev_id}"),
                    Some(&token),
                    None,
                );
            });
        }
        self.persisted.device_token.clear();
        self.persisted.device_id.clear();
        self.persisted.household_id.clear();
        self.persisted.last_revision = 0;
        self.persisted.last_sync_ms = 0;
        self.persisted.last_error.clear();
        self.linked_devices.clear();
        self.last_pairing_code = None;
        self.save();
    }

    /// Drains any completed background reply and merges remote progress/lists into Luma state.
    /// Returns `true` if visible state changed.
    pub fn poll(
        &mut self,
        store: &mut IptvStore,
        favorites: &mut Vec<TmdbFavorite>,
    ) -> (bool, Option<String>) {
        let mut changed = false;
        let mut toast = None;
        let mut replies = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(r) = rx.try_recv() {
                replies.push(r);
            }
        }
        for reply in replies {
            self.busy = false;
            changed = true;
            match reply {
                SyncReply::Synced {
                    pushed,
                    progress,
                    lists,
                    server_revision,
                } => {
                    self.consecutive_failures = 0;
                    self.next_retry_ms = 0;
                    self.persisted.last_error.clear();
                    self.persisted.last_sync_ms = now_ms();
                    self.persisted.last_revision =
                        self.persisted.last_revision.max(server_revision);
                    self.persisted.pending_events.clear();
                    self.persisted.pending_lists.clear();
                    for row in &progress {
                        let key = if row.media_type == "episode" {
                            format!("e:{}", row.episode_id)
                        } else {
                            format!("m:{}", row.xtream_id)
                        };
                        self.persisted.remote_progress.retain(|existing| {
                            let ek = if existing.media_type == "episode" {
                                format!("e:{}", existing.episode_id)
                            } else {
                                format!("m:{}", existing.xtream_id)
                            };
                            ek != key
                        });
                        self.persisted.remote_progress.push(row.clone());
                    }
                    if self.persisted.remote_progress.len() > 150 {
                        self.persisted
                            .remote_progress
                            .sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
                        self.persisted.remote_progress.truncate(150);
                    }
                    let merged_p = merge_remote_progress(store, &self.persisted.remote_progress);
                    let merged_l = merge_remote_favorites(favorites, &lists);
                    self.save();
                    if self.manual_sync_requested {
                        self.manual_sync_requested = false;
                        toast = Some(format!(
                            "MonsServer sincronizado ({pushed} enviados, {} atualizados)",
                            merged_p + merged_l
                        ));
                    }
                }
                SyncReply::PairingCode(code) => {
                    self.last_pairing_code = Some(code.clone());
                    toast = Some(format!("Código de pareamento: {code} (válido 10 min)"));
                }
                SyncReply::Paired {
                    household_id,
                    device_id,
                    device_token,
                    pairing_code,
                } => {
                    self.persisted.household_id = household_id;
                    self.persisted.device_id = device_id;
                    self.persisted.device_token = device_token;
                    self.persisted.last_error.clear();
                    self.last_pairing_code = pairing_code;
                    self.save();
                    toast = Some("Dispositivo pareado ao MonsServer!".to_string());
                    self.trigger_sync(true);
                }
                SyncReply::Devices(devs) => {
                    self.linked_devices = devs;
                }
                SyncReply::Revoked(id) => {
                    self.linked_devices.retain(|d| d.id != id);
                    toast = Some("Dispositivo revogado.".to_string());
                }
                SyncReply::Diagnostics(report) => {
                    self.last_diagnostics = Some(report.clone());
                    toast = Some(report);
                }
                SyncReply::Error(err) => {
                    self.consecutive_failures = (self.consecutive_failures + 1).min(6);
                    let backoff_ms = (15_000u64 << (self.consecutive_failures - 1)).min(300_000);
                    self.next_retry_ms = now_ms().saturating_add(backoff_ms);
                    self.persisted.last_error = err.clone();
                    self.save();
                }
            }
        }
        (changed, toast)
    }
}

pub fn merge_remote_progress(store: &mut IptvStore, rows: &[RemoteProgressRow]) -> usize {
    let mut changes = 0;
    let before_len = store.watched.len();
    store
        .watched
        .retain(|w| !is_live_channel_entry(&w.title, "", w.duration, w.episode.is_some()));
    if store.watched.len() != before_len {
        changes += before_len - store.watched.len();
    }
    for r in rows {
        let is_ep = r.media_type == "episode";
        if is_live_channel_entry(&r.title, &r.media_type, r.duration_sec, is_ep) {
            continue;
        }
        let target_id = if is_ep { &r.episode_id } else { &r.xtream_id };
        if target_id.is_empty() {
            continue;
        }
        let existing_idx = store
            .watched
            .iter()
            .position(|w| w.id == *target_id && w.episode.is_some() == is_ep);
        if let Some(idx) = existing_idx
            && store.watched[idx].watched_at > r.updated_at
            && r.updated_at > 0
        {
            continue;
        }

        if r.completed || r.manual_override == "restart" || r.manual_override == "unwatched" {
            if let Some(idx) = existing_idx {
                store.watched.remove(idx);
                changes += 1;
            }
            // If an episode finished and the server knows the next episode, stage it for Continue Watching
            if r.completed && is_ep && !r.next_episode_id.is_empty() {
                let already_next = store
                    .watched
                    .iter()
                    .position(|w| w.id == r.next_episode_id && w.episode.is_some());
                let next_entry = Watched {
                    title: r.title.clone(),
                    id: r.next_episode_id.clone(),
                    extension: (!r.extension.is_empty()).then(|| r.extension.clone()),
                    episode: Some(SeriesEpisode {
                        series_id: r.series_id.clone(),
                        season: if r.next_season > 0 {
                            r.next_season
                        } else {
                            r.season
                        },
                        number: if r.next_episode > 0 {
                            r.next_episode
                        } else {
                            r.episode + 1
                        },
                    }),
                    position: 1.0,
                    duration: r.duration_sec,
                    watched_at: r.updated_at,
                    icon: None,
                };
                if let Some(nidx) = already_next {
                    if store.watched[nidx].watched_at <= r.updated_at {
                        store.watched[nidx] = next_entry;
                        changes += 1;
                    }
                } else {
                    store.watched.push(next_entry);
                    changes += 1;
                }
            }
        } else if r.position_sec > 5.0 {
            let entry = Watched {
                title: r.title.clone(),
                id: target_id.clone(),
                extension: (!r.extension.is_empty()).then(|| r.extension.clone()),
                episode: is_ep.then(|| SeriesEpisode {
                    series_id: r.series_id.clone(),
                    season: r.season,
                    number: r.episode,
                }),
                position: r.position_sec,
                duration: r.duration_sec,
                watched_at: r.updated_at,
                icon: existing_idx.and_then(|i| store.watched[i].icon.clone()),
            };
            if let Some(idx) = existing_idx {
                store.watched[idx] = entry;
            } else {
                store.watched.push(entry);
            }
            changes += 1;
        }
    }
    if changes > 0 {
        store
            .watched
            .sort_by(|a, b| b.watched_at.cmp(&a.watched_at));
    }
    changes
}

pub fn merge_remote_favorites(favorites: &mut Vec<TmdbFavorite>, rows: &[RemoteListRow]) -> usize {
    let mut changes = 0;
    for r in rows {
        if r.tmdb_id == 0 {
            continue;
        }
        let is_tv = matches!(r.media_type.as_str(), "series" | "tv" | "anime" | "dorama");
        let media = match r.media_type.as_str() {
            "anime" => TmdbCardMediaType::Anime,
            "dorama" => TmdbCardMediaType::Dorama,
            "series" | "tv" => TmdbCardMediaType::Series,
            _ => TmdbCardMediaType::Movie,
        };
        let pos = favorites.iter().position(|f| {
            f.tmdb_id == r.tmdb_id
                && if is_tv {
                    f.media != TmdbCardMediaType::Movie
                } else {
                    f.media == TmdbCardMediaType::Movie
                }
        });
        if r.deleted {
            if let Some(idx) = pos {
                favorites.remove(idx);
                changes += 1;
            }
        } else if let Some(idx) = pos {
            // Upgrade generic Series to Anime/Dorama if remote carries a more specific type,
            // and fill missing poster if needed; never downgrade Anime/Dorama back to Series.
            if favorites[idx].media == TmdbCardMediaType::Series
                && matches!(media, TmdbCardMediaType::Anime | TmdbCardMediaType::Dorama)
            {
                favorites[idx].media = media;
                changes += 1;
            }
            if favorites[idx].poster_path.is_none() && !r.poster.is_empty() {
                favorites[idx].poster_path = Some(r.poster.clone());
                changes += 1;
            }
        } else if !r.title.is_empty() {
            favorites.push(TmdbFavorite {
                media,
                tmdb_id: r.tmdb_id,
                title: r.title.clone(),
                year: r.year.clone(),
                rating: 0.0,
                poster_path: (!r.poster.is_empty()).then(|| r.poster.clone()),
                backdrop_path: None,
                overview: String::new(),
            });
            changes += 1;
        }
    }
    changes
}

fn run_sync_http(
    url: &str,
    token: &str,
    since: u64,
    events: &[ProgressEvent],
    lists: &[ListChange],
) -> SyncReply {
    let mut pushed = 0usize;
    if !events.is_empty() || !lists.is_empty() {
        let body = json!({ "events": events, "list_changes": lists });
        match http_json(
            "POST",
            &format!("{url}/v1/sync/push"),
            Some(token),
            Some(body),
        ) {
            Ok(v) => pushed = v.get("accepted").and_then(Value::as_u64).unwrap_or(0) as usize,
            Err(e) => return SyncReply::Error(e),
        }
    }

    let pull = match http_json(
        "GET",
        &format!("{url}/v1/sync/pull?since={since}&limit=200"),
        Some(token),
        None,
    ) {
        Ok(v) => v,
        Err(e) => return SyncReply::Error(e),
    };

    let server_revision = pull
        .get("server_revision")
        .and_then(Value::as_u64)
        .unwrap_or(since);

    let progress = pull
        .get("progress")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|r| RemoteProgressRow {
                    media_type: str_field(r, "media_type"),
                    xtream_id: str_field(r, "xtream_id"),
                    series_id: str_field(r, "series_id"),
                    episode_id: str_field(r, "episode_id"),
                    extension: str_field(r, "extension"),
                    title: str_field(r, "title"),
                    season: r.get("season").and_then(Value::as_u64).unwrap_or(0) as u32,
                    episode: r.get("episode").and_then(Value::as_u64).unwrap_or(0) as u32,
                    next_episode_id: str_field(r, "next_episode_id"),
                    next_season: r.get("next_season").and_then(Value::as_u64).unwrap_or(0) as u32,
                    next_episode: r.get("next_episode").and_then(Value::as_u64).unwrap_or(0) as u32,
                    position_sec: r.get("position_sec").and_then(Value::as_f64).unwrap_or(0.0),
                    duration_sec: r.get("duration_sec").and_then(Value::as_f64).unwrap_or(0.0),
                    completed: r.get("completed").and_then(Value::as_u64).unwrap_or(0) == 1,
                    manual_override: str_field(r, "manual_override"),
                    updated_at: r.get("updated_at").and_then(Value::as_u64).unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();

    let lists_out = pull
        .get("lists")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|r| RemoteListRow {
                    media_type: str_field(r, "media_type"),
                    tmdb_id: r.get("tmdb_id").and_then(Value::as_u64).unwrap_or(0) as u32,
                    title: str_field(r, "title"),
                    year: str_field(r, "year"),
                    poster: str_field(r, "poster"),
                    deleted: r.get("deleted").and_then(Value::as_u64).unwrap_or(0) == 1,
                })
                .collect()
        })
        .unwrap_or_default();

    SyncReply::Synced {
        pushed,
        progress,
        lists: lists_out,
        server_revision,
    }
}

fn str_field(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn http_json(
    method: &str,
    url: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> Result<Value, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(CONNECT_TIMEOUT + Duration::from_secs(4)))
        .build()
        .new_agent();

    let resp = match (method, body) {
        ("POST", Some(json_body)) => {
            let body_str =
                serde_json::to_string(&json_body).map_err(|e| format!("serialize: {e}"))?;
            let mut req = agent
                .post(url)
                .header("Accept", "application/json")
                .header("Content-Type", "application/json");
            if let Some(tok) = token {
                req = req.header("Authorization", &format!("Bearer {tok}"));
            }
            req.send(body_str.as_str())
        }
        ("DELETE", _) => {
            let mut req = agent.delete(url).header("Accept", "application/json");
            if let Some(tok) = token {
                req = req.header("Authorization", &format!("Bearer {tok}"));
            }
            req.call()
        }
        _ => {
            let mut req = agent.get(url).header("Accept", "application/json");
            if let Some(tok) = token {
                req = req.header("Authorization", &format!("Bearer {tok}"));
            }
            req.call()
        }
    };

    match resp {
        Ok(mut ok) => {
            let text = ok
                .body_mut()
                .read_to_string()
                .map_err(|e| format!("leitura HTTP: {e}"))?;
            serde_json::from_str::<Value>(&text).map_err(|e| format!("JSON inválido: {e}"))
        }
        Err(ureq::Error::StatusCode(code)) => Err(format!("HTTP {code}")),
        Err(e) => Err(format!("rede: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_monsflix_episode_and_advances_completed_to_next() {
        let mut store = IptvStore::default();
        // MonsFlix paused Anime ep 10 at 14m (840s)
        let n1 = merge_remote_progress(
            &mut store,
            &[RemoteProgressRow {
                media_type: "episode".into(),
                xtream_id: String::new(),
                series_id: "777".into(),
                episode_id: "77710".into(),
                extension: "mp4".into(),
                title: "Jujutsu Kaisen".into(),
                season: 1,
                episode: 10,
                next_episode_id: "77711".into(),
                next_season: 1,
                next_episode: 11,
                position_sec: 840.0,
                duration_sec: 1440.0,
                completed: false,
                manual_override: "none".into(),
                updated_at: 10_000,
            }],
        );
        assert_eq!(n1, 1);
        assert_eq!(store.watched.len(), 1);
        assert_eq!(store.watched[0].position, 840.0);

        // Stale update (updated_at = 5000) must NOT overwrite 840s
        let n_stale = merge_remote_progress(
            &mut store,
            &[RemoteProgressRow {
                media_type: "episode".into(),
                xtream_id: String::new(),
                series_id: "777".into(),
                episode_id: "77710".into(),
                extension: "mp4".into(),
                title: "Jujutsu Kaisen".into(),
                season: 1,
                episode: 10,
                next_episode_id: "77711".into(),
                next_season: 1,
                next_episode: 11,
                position_sec: 120.0,
                duration_sec: 1440.0,
                completed: false,
                manual_override: "none".into(),
                updated_at: 5_000,
            }],
        );
        assert_eq!(n_stale, 0);
        assert_eq!(store.watched[0].position, 840.0);

        // Episode 10 finished -> removes ep 10 and queues ep 11!
        let n2 = merge_remote_progress(
            &mut store,
            &[RemoteProgressRow {
                media_type: "episode".into(),
                xtream_id: String::new(),
                series_id: "777".into(),
                episode_id: "77710".into(),
                extension: "mp4".into(),
                title: "Jujutsu Kaisen".into(),
                season: 1,
                episode: 10,
                next_episode_id: "77711".into(),
                next_season: 1,
                next_episode: 11,
                position_sec: 1420.0,
                duration_sec: 1440.0,
                completed: true,
                manual_override: "none".into(),
                updated_at: 20_000,
            }],
        );
        assert!(n2 >= 2);
        assert_eq!(store.watched.len(), 1);
        assert_eq!(store.watched[0].id, "77711");
        assert_eq!(store.watched[0].episode.as_ref().unwrap().number, 11);
    }

    #[test]
    fn merges_remote_favorites_and_deletions() {
        let mut favs = Vec::new();
        let added = merge_remote_favorites(
            &mut favs,
            &[RemoteListRow {
                media_type: "series".into(),
                tmdb_id: 95479,
                title: "Jujutsu Kaisen".into(),
                year: "2020".into(),
                poster: "/p.jpg".into(),
                deleted: false,
            }],
        );
        assert_eq!(added, 1);
        assert_eq!(favs.len(), 1);

        let removed = merge_remote_favorites(
            &mut favs,
            &[RemoteListRow {
                media_type: "series".into(),
                tmdb_id: 95479,
                title: "Jujutsu Kaisen".into(),
                year: "2020".into(),
                poster: "/p.jpg".into(),
                deleted: true,
            }],
        );
        assert_eq!(removed, 1);
        assert!(favs.is_empty());
    }

    #[test]
    fn merge_remote_favorites_preserves_anime_and_does_not_duplicate_as_series() {
        let mut favs = vec![TmdbFavorite {
            media: TmdbCardMediaType::Anime,
            tmdb_id: 37854,
            title: "One Piece".into(),
            year: "1999".into(),
            rating: 8.7,
            poster_path: Some("/onepiece.jpg".into()),
            backdrop_path: None,
            overview: String::new(),
        }];
        let changed = merge_remote_favorites(
            &mut favs,
            &[RemoteListRow {
                media_type: "series".into(),
                tmdb_id: 37854,
                title: "One Piece".into(),
                year: "1999".into(),
                poster: "/onepiece.jpg".into(),
                deleted: false,
            }],
        );
        assert_eq!(changed, 0);
        assert_eq!(favs.len(), 1);
        assert_eq!(favs[0].media, TmdbCardMediaType::Anime);
    }
}
