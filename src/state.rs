use crate::i18n::Language;
use crate::model::{
    App, BACKGROUNDS, CUSTOM_TILE_PREFIX, CustomTile, HOME_GRID_CELLS, HOME_GRID_COLUMNS,
    HomeWidget, INPUT_NAME_LIMIT, InputMode, Inventory, MediaTab, Preferences, WidgetPosition,
    clean_input_name,
};
use crate::text_rendering::TextRendering;
use crate::weather::{self, Unit};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

pub const WIDGETS_SECTION: usize = 2;
pub const SYSTEM_SECTION: usize = 3;
pub const APPS_SECTION: usize = 4;
pub const INPUTS_SECTION: usize = 5;
pub const THEMES_SECTION: usize = 6;
pub const SECTION_COUNT: usize = 7;
pub const SETTINGS_ORDER: [usize; SECTION_COUNT] = [
    0,
    THEMES_SECTION,
    APPS_SECTION,
    INPUTS_SECTION,
    1,
    WIDGETS_SECTION,
    SYSTEM_SECTION,
];
pub const SETTINGS_BOTTOM_PADDING: f32 = 64.;
pub const SETTINGS_LIST_BOTTOM_PADDING: f32 = 48.;
/// System row registering Luma as a TV input (luma-helper tv-input). Rows up to 16 are taken
/// (14 drawer app names, 15 drawer style, 16 attributions); 17 is reserved for web access.
pub const TV_INPUT_ROW: usize = 18;
/// App drawer row: the grid turns opaque before the motion ends (smooth_drawer_fade).
pub const SMOOTH_DRAWER_FADE_SETTING: usize = 19;
/// System row that temporarily sets the TV's picture Energy Saving mode to Maximum.
pub const ENERGY_SAVING_SETTING: usize = 20;
/// System row that cycles the TV's Soneca (sleep timer, `time` > `sleepTimer`), which turns the TV off.
pub const SCREEN_OFF_SETTING: usize = 22;
/// Dedicated action that immediately turns off an active Soneca timer.
pub const SCREEN_OFF_CANCEL_SETTING: usize = 24;
/// Minutes the Soneca row cycles through: Off, then each of these, then Off again. The TVs accept
/// these values; 7 and 15 are rejected with "No matched extended item".
pub const SCREEN_OFF_CHOICES: [u32; 8] = [10, 20, 30, 60, 90, 120, 180, 240];

/// A Soneca delay Luma set on the TV. Its countdown starts when the TV confirms it.
#[derive(Clone, Debug)]
pub struct ScreenOffTimer {
    pub minutes: u32,
    pub started: Instant,
}
pub const APPS_COLUMNS: usize = 6;
pub const DRAWER_PADDING: f32 = 24.;
pub const DRAWER_NAME_TOP: f32 = 12.;
pub const DRAWER_NAME_HEIGHT: f32 = 28.;
/// Automatic inventory retries before the error shows: with the 6.5 s Luna timeout about 50 s.
pub const INVENTORY_RETRIES: u32 = 5;
pub const INVENTORY_RETRY_DELAY: Duration = Duration::from_secs(2);
pub const HOME_STRIP_LEFT: f32 = 96.;
pub const HOME_TILE_WIDTH: f32 = 218.;
pub const HOME_TILE_PITCH: f32 = 242.;
pub const HOME_DOCK_SLOTS: usize = 6;
pub const HOME_DOCK_PADDING: f32 = 24.;
pub const BACKGROUND_FADE: f32 = 0.4;
pub const CYCLE_FADE: f32 = 1.6;

/// Home navigation between the header, the TMDB rails and the app dock. Returns the control that
/// `accept` allows and that is nearest to `x`. Controls in different rows compare by row first:
/// `prefer_lower` picks the lowest row (going up), otherwise the highest (going down).
fn home_nearest(
    controls: &[Control],
    x: f32,
    prefer_lower: bool,
    accept: impl Fn(&Control) -> bool,
) -> Option<Target> {
    let mut best: Option<&Control> = None;
    for candidate in controls.iter().filter(|control| accept(control)) {
        let Some(current) = best else {
            best = Some(candidate);
            continue;
        };
        let (candidate_y, current_y) = (candidate.rect.y, current.rect.y);
        let candidate_wins = if (candidate_y - current_y).abs() >= 1. {
            if prefer_lower {
                candidate_y > current_y
            } else {
                candidate_y < current_y
            }
        } else {
            (candidate.rect.center().0 - x).abs() < (current.rect.center().0 - x).abs()
        };
        if candidate_wins {
            best = Some(candidate);
        }
    }
    best.map(|control| control.target.clone())
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Whether LG lists Luma as a TV input. Read once when the System section first shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TvInput {
    #[default]
    Unknown,
    /// A status read or a change is running on the platform worker.
    Busy,
    Known(bool),
    /// The status read failed (e.g. no Homebrew root); selecting the row still tries to add it.
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum Page {
    Home,
    Apps,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Target {
    MarketSymbol(HomeWidget),
    MarketCurrency,
    Nav(usize),
    CinemaHome,
    CinemaHero,
    CinemaLive,
    CinemaRecent(usize),
    Theme(usize),
    HomeApps,
    /// The list of inputs, in place of the apps on Horizonte.
    HomeInputs,
    HomeRecents,
    HomeFavorites,
    SettingsMenu,
    LumaSettings,
    TvSettings,
    InstallUpdate,
    ConfirmUpdate,
    CheckUpdates,
    Recent(String),
    RecentEmpty,
    RecentRetry,
    /// Closes every app listed in the recents overlay, freeing their memory.
    RecentClear,
    App(String),
    DockApp(String),
    Input(String),
    UniversalSearch,
    IptvSearchClose,
    IptvProfile,
    IptvResult(usize),
    /// The next-episode icon beside a blue-button row.
    IptvNext(usize),
    /// A TMDB rail card: the rail's section index, then the card's slot in its window.
    TmdbCard(usize, usize),
    /// A category filter pill in the Streaming Novidades tab (index into active categories).
    NovidadeCategory(usize),
    /// A card in the Streaming Novidades tab (slot index in the current 4-card window).
    NovidadeCard(usize),
    /// Manual refresh button in the Novidades da Semana header (respects API rate limits).
    RefreshNovidades,
    /// TMDB detail view for a specific movie/series/anime.
    TmdbDetail {
        section: usize,
        slot: usize,
    },
    /// Season selection in TMDB detail view.
    TmdbSeason(usize),
    /// Episode selection in TMDB detail view.
    TmdbEpisode(usize),
    /// A favourite in the favourites overlay: its kind's index (0 Anime, 1 Movies, 2 Series), then its slot.
    FavoriteCard(usize, usize),
    LibraryFilter(usize),
    LibraryDetails,
    LibraryRemove,
    LibraryClose,
    HistoryPlay,
    /// The play button on the movie detail banner.
    TmdbMoviePlay,
    DetailClose,
    Sidebar(usize),
    Setting(usize),
    Widget(usize),
    WidgetCell(usize),
    WidgetAdd,
    WidgetReset,
    AddWidget(HomeWidget),
    ConfigureWidget(HomeWidget),
    RemoveWidget(HomeWidget),
    MoveWidget(HomeWidget),
    DateToggle,
    GreetingName,
    GreetingNameReset,
    DateFormat,
    ClockFormat,
    ClockTimeFormat,
    Background(usize),
    UploadWallpaper,
    WallpaperCycle,
    WallpaperGradient,
    UseBackground,
    DeleteBackground,
    InputMode(String),
    InputRename,
    InputIcon,
    InputNameReset,
    Choice(usize),
    CloseDialog,
    Retry,
    DismissNotice,
    Option(usize),
    OpenApp,
    MoveApp,
    ConfirmDelete,
    CancelDelete,
    Key(usize),
    WeatherConfigure,
    WeatherLocation,
    WeatherTemperature,
    WeatherStyle,
    WeatherSize,
    WeatherShowLocation,
    WeatherShowIcon,
    WeatherIcons,
    Attributions,
    AttributionText,
    WeatherQuery,
    WeatherSearch,
    WeatherClear,
    WeatherResult(usize),
    TmdbApiKey(HomeWidget),
    IptvServer,
    IptvUsername,
    IptvPassword,
    Tile(String),
    TileTest(String),
    TileRemove(String),
    TileEditor,
    OpenOnlineWallpapers,
    RestoreDefaultWallpaper,
    WallpaperGalleryTab(usize),
    WallpaperCategory(usize),
    OnlineWallpaperCard(usize),
    DeleteSavedWallpaper(usize),
    MonsServerToggle,
    MonsServerPairCode,
    MonsServerSyncNow,
    MonsServerDevices,
    MonsServerDiagnostics,
    MonsServerUnlink,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn center(self) -> (f32, f32) {
        (self.x + self.w / 2., self.y + self.h / 2.)
    }
    pub fn inset(self, n: f32) -> Self {
        Self::new(self.x + n, self.y + n, self.w - 2. * n, self.h - 2. * n)
    }
}

#[derive(Clone, Debug)]
pub struct Control {
    pub target: Target,
    pub rect: Rect,
    pub scrollable: bool,
}

#[derive(Clone, Debug)]
pub enum Overlay {
    UpdateConfirmation {
        version: String,
    },
    Settings,
    Options {
        id: String,
        restore: Target,
    },
    Delete {
        id: String,
        restore: Target,
    },
    Recents {
        restore: Target,
    },
    /// The favourites: Anime, Movies and Series, opened by a quick press of green.
    TmdbFavorites {
        restore: Target,
    },
    Keyboard,
    SystemKeyboard,
    WallpaperUpload,
    TileEditor,
    BackgroundOptions {
        id: String,
        restore: Target,
    },
    BackgroundDelete {
        id: String,
        restore: Target,
    },
    WidgetOptions {
        cell: usize,
    },
    WidgetCatalog {
        cell: usize,
        restore: Target,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum Subpage {
    Market(HomeWidget),
    WidgetPosition(HomeWidget),
    Greeting,
    DateFormat,
    Weather,
    Shortcuts,
    OnlineWallpapers,
    Clock,
    ClockFormat,
    TimeFormat,
    Input(String),
    InputIcons(String),
    WeatherLocation,
    Temperature,
    WeatherStyle,
    Language,
    AppSorting,
    AppDrawerStyle,
    AppDrawer,
    RecentApps,
    TextRendering,
    WeatherIcons,
    Attributions,
    IptvSearchSettings,
    MonsServerSync,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum TextField {
    GreetingName,
    Market(HomeWidget),
    TmdbApiKey(HomeWidget),
    Location,
    InputName,
    IptvSearch,
    IptvServer,
    IptvUsername,
    IptvPassword,
}

#[derive(Clone, Copy, Debug)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, PartialEq)]
pub enum Effect {
    Save,
    /// Read the app inventory again, keeping decoded icons of unchanged apps.
    Refresh,
    /// Refresh apps: read the inventory and every app icon again.
    Reload,
    Launch(String),
    ResumeApp(String),
    Uninstall(String),
    DeleteWallpaper(String),
    /// Uploads from before the subtle gradient get their variant in the background.
    PrepareSubtleWallpapers,
    Recent {
        generation: u64,
        command: crate::recents::Command,
    },
    /// Reads the LG-IPTV favourites and episode progress off the SDL thread.
    IptvStore,
    /// Fire-and-forget HTTP request for a custom tile, off the SDL thread.
    FireWebhook(CustomTile),
    Quit,
    Weather(weather::Command),
    /// Read (`None`) or change Luma's TV input registration.
    TvInput(Option<bool>),
    /// Read (`None`) or set the TV's automatic screen-off delay in minutes.
    ScreenOffTimer(Option<u32>),
    EnergySaving {
        level: u8,
        backup: Option<crate::model::DimmerBackup>,
    },
    /// Read the TV's Energy Saving, so the pill shows what the TV is doing now.
    EnergySavingRead,
    /// The list of inputs, as the input key of the remote opens it.
    Inputs,
    LaunchWithParams {
        id: String,
        params: serde_json::Value,
    },
    UpdateDownload(String),
    InstallLgiptv,
}

#[derive(Clone, Debug)]
pub enum TmdbSectionState {
    Idle,
    Loading,
    Loaded(crate::tmdb::TmdbItems),
    Error { at: Instant },
}

#[derive(Clone, Debug, Default)]
pub struct IptvSearchState {
    pub open: bool,
    pub query: String,
    pub loading: bool,
    pub error: Option<String>,
    pub results: Vec<crate::iptv_search::IptvSearchItem>,
    /// A submitted query focuses its first result unless the user has moved away.
    pub focus_first: bool,
    live_due: Option<Instant>,
    last_key: usize,
    /// The overlay lists the blue-button recents instead of search results.
    pub recents: bool,
    generation: u64,
    /// Counts TMDB episode lookups, so a late reply for an earlier pick is ignored.
    episode_generation: u64,
    /// LG-IPTV deep-link params for an episode the worker resolved; the main loop takes them.
    episode_launch: Option<serde_json::Value>,
    /// What the next storage read is for; its reply does that and nothing else.
    store_intent: StoreIntent,
    /// A TMDB series or season opened: the main loop reads the storage once for its progress.
    store_wanted: bool,
    /// LG-IPTV favourites and watched titles, as last read from the app's storage.
    pub store: crate::iptv_store::IptvStore,
}

/// Why the LG-IPTV storage is being read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoreIntent {
    #[default]
    Nothing,
    /// The yellow button starts one of the favourites at random.
    RandomFavourite,
    /// The blue button lists what the app has watched.
    Recents,
}

/// A watched title as a blue-button recent entry.
fn watched_recent(watched: &crate::iptv_store::Watched) -> crate::iptv_search::IptvRecent {
    crate::iptv_search::IptvRecent {
        title: watched.title.clone(),
        id: watched.id.clone(),
        extension: watched.extension.clone(),
        icon: watched.icon.clone(),
        episode: watched
            .episode
            .as_ref()
            .map(|episode| crate::iptv_search::RecentEpisode {
                series_id: episode.series_id.clone(),
                season: episode.season,
                number: episode.number,
            }),
    }
}

/// A pseudo-random favourite. The clock's sub-second part is enough for a pick, and it avoids
/// a random-number dependency on the TV build.
fn random_favourite(favourites: &[String]) -> Option<String> {
    if favourites.is_empty() {
        return None;
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos()) as usize;
    favourites.get(nanos % favourites.len()).cloned()
}

fn iptv_search_config(preferences: &Preferences) -> crate::iptv_search::IptvSearchConfig {
    crate::iptv_search::IptvSearchConfig {
        server_url: preferences.iptv_server_url.trim().to_owned(),
        username: preferences.iptv_username.trim().to_owned(),
        password: preferences.iptv_password.clone(),
    }
}

/// Pause before asking the streaming platforms again after a failed refresh.
const NOVIDADES_REFETCH: Duration = Duration::from_secs(120);

/// Pause before asking the IPTV catalog again after a failed Novidades cross-match.
const NOVIDADES_RETRY: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 20_000 });

/// Cards per TMDB rail: the six slots of a 4×2 rail.
/// The LG system keyboard on the TV never delivers keys or text to Luma (the panel keeps the
/// remote), so webOS uses Luma's own remote-navigable keyboard instead.
pub const USE_SYSTEM_KEYBOARD: bool = false;
pub const TMDB_CARDS: usize = 4;
/// How long a TMDB rail shows one window before it moves on to the next.
pub const TMDB_ROTATE_EVERY: Duration = Duration::from_secs(60);

/// One card of a TMDB rail, as it is drawn and as its title is searched on IPTV.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TmdbCard {
    pub title: String,
    pub year: String,
    pub rating: f32,
    /// The poster's texture key, when the poster path is one the client accepts.
    #[serde(skip)]
    pub poster: Option<String>,
    /// TMDB ID for fetching details/seasons/episodes.
    pub tmdb_id: u32,
    /// Media type for proper IPTV matching and detail view.
    pub media_type: TmdbCardMediaType,
    /// The paths TMDB serves, kept so a favourite can draw the same artwork again later.
    pub poster_path: Option<String>,
    pub backdrop_path: Option<String>,
    /// The synopsis the movie detail banner shows.
    pub overview: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TmdbCardMediaType {
    Movie,
    Series,
    Anime,
    Dorama,
}

/// TMDB pages pooled per rail. Each rail rotates through every title of these pages, so a large
/// IPTV list shows many different banners instead of the same few.
const TMDB_POOL_PAGES: u32 = 8;

/// The favourites overlay's rows, top to bottom: Anime, Doramas, Series, Movies.
pub const FAVORITE_KINDS: [TmdbCardMediaType; 4] = [
    TmdbCardMediaType::Anime,
    TmdbCardMediaType::Dorama,
    TmdbCardMediaType::Series,
    TmdbCardMediaType::Movie,
];

/// A stored favourite as the card that the detail views and the favourites overlay draw.
fn favorite_card(favorite: &crate::model::TmdbFavorite) -> TmdbCard {
    TmdbCard {
        title: favorite.title.clone(),
        year: favorite.year.clone(),
        rating: favorite.rating,
        poster: favorite
            .poster_path
            .as_deref()
            .and_then(crate::tmdb_images::key)
            .or_else(|| {
                favorite
                    .backdrop_path
                    .as_deref()
                    .and_then(crate::tmdb_images::key)
            }),
        tmdb_id: favorite.tmdb_id,
        media_type: favorite.media,
        poster_path: favorite.poster_path.clone(),
        backdrop_path: favorite.backdrop_path.clone(),
        overview: favorite.overview.clone(),
    }
}

/// Adds the titles of a later TMDB page to a rail's pool, skipping titles already there.
fn merge_tmdb_pool(state: &mut TmdbSectionState, items: crate::tmdb::TmdbItems) {
    use crate::tmdb::TmdbItems;
    match (state, items) {
        (TmdbSectionState::Loaded(TmdbItems::Movies(have)), TmdbItems::Movies(more)) => {
            for movie in more.results {
                if !have.results.iter().any(|known| known.id == movie.id) {
                    have.results.push(movie);
                }
            }
        }
        (TmdbSectionState::Loaded(TmdbItems::Series(have)), TmdbItems::Series(more)) => {
            for show in more.results {
                if !have.results.iter().any(|known| known.id == show.id) {
                    have.results.push(show);
                }
            }
        }
        _ => {}
    }
}

/// The window of `items` shown at `rotation`:
/// - At `rotation == 0` (first boot of the TV), always shows the first TMDB_CARDS weekly releases.
/// - For `rotation >= 1`, alternates with a deterministic session-seeded shuffle so the rail keeps
///   cycling through fresh titles instead of repeating the same items.
fn tmdb_window<T, U>(items: &[T], rotation: usize, seed: u64, card: impl Fn(&T) -> U) -> Vec<U> {
    if items.is_empty() {
        return Vec::new();
    }
    let count = TMDB_CARDS.min(items.len());
    if rotation == 0 || items.len() <= TMDB_CARDS {
        return items.iter().take(count).map(card).collect();
    }
    // Deterministic Fisher-Yates permutation seeded by session boot seed, then window by rotation.
    let mut order: Vec<usize> = (0..items.len()).collect();
    let mut rng = seed ^ 0x9e37_79b9_7f4a_7c15;
    for i in (1..order.len()).rev() {
        rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let j = (rng as usize) % (i + 1);
        order.swap(i, j);
    }
    let offset = (rotation - 1).wrapping_mul(TMDB_CARDS) % order.len();
    order
        .iter()
        .cycle()
        .skip(offset)
        .take(count)
        .map(|&idx| card(&items[idx]))
        .collect()
}

fn tmdb_config(preferences: &Preferences) -> crate::tmdb::TmdbConfig {
    let api_key = preferences.tmdb_api_key.trim();
    crate::tmdb::TmdbConfig {
        api_key: (!api_key.is_empty()).then(|| api_key.to_owned()),
        language: preferences.tmdb_language.clone(),
        region: preferences.tmdb_region.clone(),
    }
}

pub const KEYS: [&str; 40] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S",
    "T", "U", "V", "W", "X", "Y", "Z", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "Space",
    "Delete", "Clear", "Done",
];

pub struct State {
    pub weekly: crate::cinema::Rotation,
    pub recent_art_start: usize,
    pub recent_art: [crate::cinema::Artwork; 5],
    pub cinema_art: crate::cinema::Artwork,
    pub cinema_browse: bool,
    pub cinema_offset: usize,
    pub widget_position_cell: usize,
    pub active_weather: HomeWidget,
    pub extra_weather: Vec<weather::Weather>,
    pub markets: crate::markets::Markets,
    pub tmdb_service: crate::tmdb::TmdbService,
    pub tmdb_sections: [TmdbSectionState; 7],
    /// Advances every TMDB_ROTATE_EVERY; each rail shows the window at this rotation.
    pub tmdb_rotation: usize,
    /// Per-session random seed used when rotating TMDB rails after the initial boot window.
    pub tmdb_shuffle_seed: u64,
    /// Per rail: the first TMDB page of its pool, the next page to add, and the last page allowed.
    pub tmdb_pool_first: [u32; 7],
    pub tmdb_pool_next: [u32; 7],
    pub tmdb_pool_last: [u32; 7],
    tmdb_rotated_at: Instant,
    tmdb_home_cache: Option<crate::tmdb_home_cache::HomeBannerCache>,
    pub tmdb_posters: crate::tmdb_images::PosterCache,
    /// TMDB detail view state: seasons for the selected series/anime.
    pub tmdb_detail_seasons: Vec<crate::tmdb::TmdbSeason>,
    /// TMDB detail view state: episodes for the selected season.
    pub tmdb_detail_episodes: Vec<crate::tmdb::TmdbEpisode>,
    /// Currently selected TMDB card for detail view (section, slot).
    pub tmdb_detail_card: Option<(usize, usize)>,
    /// The favourite a series or anime detail was opened from; it takes the place of a Home card.
    pub tmdb_detail_item: Option<TmdbCard>,
    /// TMDB TV ids already queued/checked for Anime/Dorama reclassification in this session.
    classified_tv_favorites: std::collections::HashSet<u32>,
    /// Set when favorites were modified/reclassified in the background and should be persisted.
    favorites_need_save: bool,
    /// The movie whose detail banner is open: its synopsis, a larger backdrop and the play button.
    pub tmdb_movie_card: Option<TmdbCard>,
    /// Loading state for detail view seasons/episodes.
    pub tmdb_detail_loading: bool,
    detail_request: Option<u64>,
    episode_due: Option<Instant>,
    enter_episodes: bool,
    /// Index of the season whose episodes the detail view lists.
    pub tmdb_detail_season: Option<usize>,
    /// A favourite opened from the favourites overlay: the overlay's restore target and the favourite's
    /// focus, so Back from its detail reopens the overlay on that card.
    pub library_filter: usize,
    pub library_index: usize,
    pub history_index: usize,
    pub favorite_return: Option<(Target, Target)>,
    /// Counter for generating unique TMDB request IDs.
    tmdb_request_counter: u64,
    pub iptv_search_service: crate::iptv_search::IptvSearchService,
    tmdb_iptv_titles: crate::iptv_search::CatalogTitles,
    tmdb_iptv_config: Option<crate::iptv_search::IptvSearchConfig>,
    tmdb_iptv_retry_at: Instant,
    pub iptv_search: IptvSearchState,
    pub novidades_service: crate::streaming_novidades::StreamingNovidadesService,
    pub novidades_releases: Vec<crate::streaming_novidades::StreamingRelease>,
    pub novidades_matched: Vec<crate::streaming_novidades::MatchedNovidade>,
    pub novidades_category_idx: usize,
    pub novidades_scroll: usize,
    pub novidades_loading: bool,
    pub novidades_error: Option<String>,
    pub novidades_last_updated_secs: Option<u64>,
    novidades_fetched_at: Option<Instant>,
    /// After a failed refresh: when to ask the platforms again, instead of 24h later.
    novidades_refetch_at: Option<Instant>,
    novidades_manual_at: Option<u64>,
    pub(crate) novidades_visible: bool,
    novidades_needs_cross: bool,
    novidades_cross_inflight: bool,
    /// Set after a failed cross-match (no network yet at power-on, provider down): when to retry.
    novidades_retry_at: Option<Instant>,
    novidades_last_iptv: Option<crate::iptv_search::IptvSearchConfig>,
    novidades_cache_dir: Option<std::path::PathBuf>,
    pub online_wp_service: crate::online_wallpapers::OnlineWallpaperService,
    pub online_wp_dir: Option<std::path::PathBuf>,
    pub online_wp_tab: crate::online_wallpapers::GalleryTab,
    pub online_wp_category: crate::online_wallpapers::WallpaperCategory,
    pub online_wp_items: Vec<crate::online_wallpapers::OnlineWallpaperItem>,
    pub online_wp_saved: Vec<crate::online_wallpapers::SavedWallpaper>,
    pub online_wp_storage: crate::online_wallpapers::StorageUsage,
    pub online_wp_loading: bool,
    pub home_text_dark: bool,
    pub home_weather_dark: bool,
    pub home_clock_dark: bool,
    home_contrast_source: String,
    pub monsserver: crate::monsserver::MonsServerClient,
    pub online_wp_downloading: Option<String>,
    pub online_wp_error: Option<String>,
    tmdb_applied_config: crate::tmdb::TmdbConfig,
    pub page: Page,
    pub focus: Target,
    pub inventory: Inventory,
    pub preferences: Preferences,
    pub section: usize,
    pub subpage: Option<Subpage>,
    pub scroll: f32,
    pub home_scroll: f32,
    pub drawer_visibility: f32,
    drawer_updated: Instant,
    input_status_visibility: std::collections::BTreeMap<String, f32>,
    pub overlay: Option<Overlay>,
    pub moving: Option<String>,
    pub loading: bool,
    /// Set by Refresh apps: the next inventory also reloads every app icon.
    pub reload_artwork: bool,
    /// System action consumed by the SDL loop, with disk work delegated to artwork's worker.
    pub reset_icon_cache: bool,
    pub launching: bool,
    pub uninstalling: Option<String>,
    pub notice: Option<(String, Instant)>,
    pub error: Option<String>,
    pub available_update: Option<String>,
    /// Version of this build; the Home chooser migration gate reads it (tests pin an older build).
    pub installed_version: String,
    pub update_status: crate::update::Status,
    pub update_check_requested: bool,
    /// Inventory loads that failed in a row while no apps were shown yet.
    pub inventory_failures: u32,
    pub dirty: bool,
    pub pointer: bool,
    /// The control under the pointer right now; unlike focus, cleared when it leaves.
    pub hover: Option<Target>,
    pub pressed: Option<Target>,
    pub previous_background: Option<(String, Instant)>,
    pub background_fade: f32,
    pub wallpapers: Vec<crate::wallpapers::Wallpaper>,
    pub deleting_wallpaper: Option<String>,
    pub wallpaper_upload: Option<Result<crate::wallpapers::Session, String>>,
    pub tile_editor: Option<Result<crate::companion::Session, String>>,
    /// Luma update (Settings → System), driven by the update worker.
    pub update: crate::update::InstallStatus,
    /// LGIPTV installation/update (Settings → System), driven by the update worker.
    pub lgiptv_install: crate::update::InstallStatus,
    pub lgiptv_installed_refresh: bool,
    pub panel_started: Option<Instant>,
    pub weather: weather::Weather,
    pub keyboard_field: TextField,
    pub input_name: String,
    pub recents: crate::recents::Recents,
    pub tv_input: TvInput,
    pub energy_saving_busy: bool,
    pub local_hour: u8,
    cinema_retry: Option<Instant>,
    pending_cinema: Option<bool>,
    /// The screen-off timer Luma set on the TV; `None` while it is off.
    pub screen_off_timer: Option<ScreenOffTimer>,
    pub screen_off_busy: bool,
    /// The content tab shown on the home page (Anime, Movies or Series).
    pub media: MediaTab,
}

impl State {
    pub fn widget_weather(&self, widget: HomeWidget) -> &weather::Weather {
        match widget {
            HomeWidget::ExtraWeather(i) => &self.extra_weather[usize::from(i)],
            _ => &self.weather,
        }
    }
    pub fn widget_weather_mut(&mut self, widget: HomeWidget) -> &mut weather::Weather {
        match widget {
            HomeWidget::ExtraWeather(i) => &mut self.extra_weather[usize::from(i)],
            _ => &mut self.weather,
        }
    }
    pub fn new(preferences: Preferences) -> Self {
        let tmdb_applied_config = tmdb_config(&preferences);
        Self {
            page: Page::Home,
            focus: Target::Nav(0),
            inventory: Inventory::default(),
            preferences,
            tmdb_service: crate::tmdb::TmdbService::new(),
            tmdb_sections: std::array::from_fn(|_| TmdbSectionState::Idle),
            tmdb_rotation: 0,
            tmdb_shuffle_seed: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1),
            tmdb_pool_first: [1; 7],
            tmdb_pool_next: [0; 7],
            tmdb_pool_last: [0; 7],
            tmdb_rotated_at: Instant::now(),
            tmdb_home_cache: None,
            weekly: Default::default(),
            recent_art_start: 0,
            recent_art: Default::default(),
            cinema_art: Default::default(),
            cinema_browse: false,
            cinema_offset: 0,
            tmdb_posters: Default::default(),
            tmdb_detail_seasons: Vec::new(),
            tmdb_detail_episodes: Vec::new(),
            tmdb_detail_card: None,
            tmdb_detail_item: None,
            classified_tv_favorites: std::collections::HashSet::new(),
            favorites_need_save: false,
            tmdb_movie_card: None,
            tmdb_detail_loading: false,
            detail_request: None,
            episode_due: None,
            enter_episodes: false,
            tmdb_detail_season: None,
            library_filter: 0,
            library_index: 0,
            history_index: 0,
            favorite_return: None,
            tmdb_request_counter: 0,
            iptv_search_service: crate::iptv_search::IptvSearchService::new(),
            tmdb_iptv_titles: Default::default(),
            tmdb_iptv_config: None,
            tmdb_iptv_retry_at: Instant::now() + Duration::from_secs(30),
            iptv_search: IptvSearchState::default(),
            novidades_service: crate::streaming_novidades::StreamingNovidadesService::new(),
            novidades_releases: Vec::new(),
            novidades_matched: Vec::new(),
            novidades_category_idx: 0,
            novidades_scroll: 0,
            novidades_loading: false,
            novidades_error: None,
            novidades_last_updated_secs: None,
            novidades_fetched_at: None,
            novidades_refetch_at: None,
            novidades_manual_at: None,
            novidades_visible: true,
            novidades_needs_cross: false,
            novidades_cross_inflight: false,
            novidades_retry_at: None,
            novidades_last_iptv: None,
            novidades_cache_dir: None,
            online_wp_service: crate::online_wallpapers::OnlineWallpaperService::new(),
            online_wp_dir: None,
            online_wp_tab: crate::online_wallpapers::GalleryTab::Explore,
            online_wp_category: crate::online_wallpapers::WallpaperCategory::Nature,
            online_wp_items: Vec::new(),
            online_wp_saved: Vec::new(),
            online_wp_storage: crate::online_wallpapers::StorageUsage::default(),
            online_wp_loading: false,
            home_text_dark: false,
            home_weather_dark: false,
            home_clock_dark: false,
            home_contrast_source: String::new(),
            monsserver: crate::monsserver::MonsServerClient::new(),
            online_wp_downloading: None,
            online_wp_error: None,
            tmdb_applied_config,
            section: 0,
            subpage: None,
            scroll: 0.,
            home_scroll: 0.,
            drawer_visibility: 0.,
            drawer_updated: Instant::now(),
            input_status_visibility: std::collections::BTreeMap::new(),
            overlay: None,
            moving: None,
            loading: false,
            reload_artwork: false,
            reset_icon_cache: false,
            launching: false,
            uninstalling: None,
            notice: None,
            error: None,
            available_update: None,
            installed_version: env!("CARGO_PKG_VERSION").to_owned(),
            update_status: crate::update::Status::Unchecked,
            update_check_requested: false,
            inventory_failures: 0,
            dirty: true,
            pointer: false,
            hover: None,
            pressed: None,
            previous_background: None,
            background_fade: BACKGROUND_FADE,
            wallpapers: vec![],
            deleting_wallpaper: None,
            wallpaper_upload: None,
            tile_editor: None,
            update: crate::update::InstallStatus::default(),
            lgiptv_install: crate::update::InstallStatus::default(),
            lgiptv_installed_refresh: false,
            panel_started: None,
            weather: weather::Weather::default(),
            markets: crate::markets::Markets::default(),
            active_weather: HomeWidget::Weather,
            widget_position_cell: 0,
            extra_weather: (0..HOME_GRID_CELLS)
                .map(|_| weather::Weather::default())
                .collect(),
            keyboard_field: TextField::InputName,
            input_name: String::new(),
            recents: crate::recents::Recents::default(),
            tv_input: TvInput::Unknown,
            screen_off_timer: None,
            screen_off_busy: false,
            media: MediaTab::default(),
            energy_saving_busy: false,
            local_hour: 12,
            cinema_retry: None,
            pending_cinema: None,
        }
    }

    /// The cards a TMDB rail shows now: its loaded results in the window for this rotation.
    /// The TMDB rails show only titles the user's IPTV account lists, once an account is set.
    fn tmdb_iptv_filter_active(&self) -> bool {
        let config = iptv_search_config(&self.preferences);
        !config.server_url.is_empty() && !config.username.is_empty()
    }

    fn tmdb_iptv_has(&self, title: &str) -> bool {
        self.tmdb_iptv_titles
            .contains(&crate::iptv_search::series_match_key(title))
    }

    fn sync_tmdb_catalog(&mut self, config: &crate::iptv_search::IptvSearchConfig) -> bool {
        let mut changed = false;
        let configured = !config.server_url.is_empty()
            && !config.username.is_empty()
            && !config.password.is_empty();
        if self.tmdb_iptv_config.as_ref() != Some(config) {
            let known_profile = self.tmdb_iptv_config.replace(config.clone()).is_some();
            self.tmdb_iptv_titles = Default::default();
            if known_profile && configured {
                self.iptv_search_service.warm(config.clone());
                self.tmdb_iptv_retry_at = Instant::now() + Duration::from_secs(30);
            }
            changed = true;
        }
        if let Some(titles) = self.iptv_search_service.titles(config) {
            if !std::sync::Arc::ptr_eq(&self.tmdb_iptv_titles, &titles) {
                self.tmdb_iptv_titles = titles;
                changed = true;
            }
        } else if configured && Instant::now() >= self.tmdb_iptv_retry_at {
            self.iptv_search_service.warm(config.clone());
            self.tmdb_iptv_retry_at = Instant::now() + Duration::from_secs(30);
        }
        changed
    }

    pub fn tmdb_cards(&self, section: crate::tmdb::TmdbSection) -> Vec<TmdbCard> {
        if let Some(cache) = &self.tmdb_home_cache
            && !cache.cards(section).is_empty()
        {
            return cache.cards(section).to_vec();
        }
        self.live_tmdb_cards(section)
    }

    fn live_tmdb_cards(&self, section: crate::tmdb::TmdbSection) -> Vec<TmdbCard> {
        self.tmdb_cards_at(section, self.tmdb_rotation)
    }

    fn tmdb_cards_at(&self, section: crate::tmdb::TmdbSection, rotation: usize) -> Vec<TmdbCard> {
        match &self.tmdb_sections[section.index()] {
            TmdbSectionState::Loaded(crate::tmdb::TmdbItems::Movies(response)) => {
                let media_type = match section {
                    crate::tmdb::TmdbSection::TrendingAnime => TmdbCardMediaType::Anime,
                    _ => TmdbCardMediaType::Movie,
                };
                let available = self.tmdb_iptv_filter_active();
                let movies: Vec<&crate::tmdb::TmdbMovie> = response
                    .results
                    .iter()
                    .filter(|movie| {
                        movie.poster_path.is_some()
                            && (!available || self.tmdb_iptv_has(&movie.title))
                    })
                    .collect();
                tmdb_window(&movies, rotation, self.tmdb_shuffle_seed, |movie| {
                    TmdbCard {
                        title: movie.title.clone(),
                        year: movie.release_date.get(..4).unwrap_or_default().to_owned(),
                        rating: movie.vote_average,
                        poster: movie
                            .poster_path
                            .as_deref()
                            .and_then(crate::tmdb_images::key),
                        tmdb_id: movie.id,
                        media_type,
                        poster_path: movie.poster_path.clone(),
                        backdrop_path: movie.backdrop_path.clone(),
                        overview: movie.overview.clone(),
                    }
                })
            }
            TmdbSectionState::Loaded(crate::tmdb::TmdbItems::Series(response)) => {
                let media_type = match section {
                    crate::tmdb::TmdbSection::TrendingAnime => TmdbCardMediaType::Anime,
                    crate::tmdb::TmdbSection::TrendingDoramas => TmdbCardMediaType::Dorama,
                    _ => TmdbCardMediaType::Series,
                };
                let available = self.tmdb_iptv_filter_active();
                let shows: Vec<&crate::tmdb::TmdbTvShow> = response
                    .results
                    .iter()
                    .filter(|show| {
                        show.poster_path.is_some() && (!available || self.tmdb_iptv_has(&show.name))
                    })
                    .collect();
                tmdb_window(&shows, rotation, self.tmdb_shuffle_seed, |show| TmdbCard {
                    title: show.name.clone(),
                    year: show.first_air_date.get(..4).unwrap_or_default().to_owned(),
                    rating: show.vote_average,
                    poster: show
                        .poster_path
                        .as_deref()
                        .and_then(crate::tmdb_images::key),
                    tmdb_id: show.id,
                    media_type,
                    poster_path: show.poster_path.clone(),
                    backdrop_path: show.backdrop_path.clone(),
                    overview: show.overview.clone(),
                })
            }
            _ => Vec::new(),
        }
    }

    /// Leaves the movie banner or the series detail for the Home card that opened it.
    fn leave_tmdb_detail(&mut self) -> Vec<Effect> {
        self.cancel_detail_load();
        let card = self.tmdb_detail_card.take();
        self.tmdb_detail_season = None;
        // A favourite came from the favourites overlay: Back returns there, on the same card.
        if let Some((restore, favorite)) = self.favorite_return.take() {
            self.overlay = Some(Overlay::TmdbFavorites { restore });
            self.focus = favorite;
            self.pressed = None;
            self.dirty = true;
            return vec![];
        }
        self.focus = match card {
            Some((section, slot)) => Target::TmdbCard(section, slot),
            None => self.first_content(),
        };
        self.pressed = None;
        vec![]
    }

    /// The favourites of one kind as cards, in the order they were starred.
    pub fn favorite_cards(&self, kind: TmdbCardMediaType) -> Vec<TmdbCard> {
        self.preferences
            .tmdb_favorites
            .iter()
            .filter(|favorite| favorite.media == kind)
            .map(favorite_card)
            .collect()
    }

    /// Opens a favourite: a movie shows its detail banner, a series or anime its seasons.
    fn open_favorite(&mut self, card: TmdbCard) {
        self.tmdb_detail_card = None;
        match card.media_type {
            TmdbCardMediaType::Movie => {
                self.tmdb_detail_item = None;
                self.tmdb_movie_card = Some(card);
                self.focus = Target::TmdbMoviePlay;
            }
            TmdbCardMediaType::Series | TmdbCardMediaType::Anime | TmdbCardMediaType::Dorama => {
                let tmdb_id = card.tmdb_id;
                self.tmdb_detail_item = Some(card);
                self.focus = Target::TmdbDetail {
                    section: usize::MAX,
                    slot: 0,
                };
                self.fetch_tmdb_seasons(tmdb_id);
            }
        }
        self.dirty = true;
    }

    /// Stars the card, or removes it when it is already starred, and saves the preferences.
    pub fn toggle_favorite(&mut self, card: &TmdbCard) -> Vec<Effect> {
        let language = self.preferences.language;
        let is_movie = card.media_type == TmdbCardMediaType::Movie;
        let position = self.preferences.tmdb_favorites.iter().position(|favorite| {
            let fav_is_movie = favorite.media == TmdbCardMediaType::Movie;
            fav_is_movie == is_movie && favorite.tmdb_id == card.tmdb_id
        });
        match position {
            Some(index) => {
                let removed = self.preferences.tmdb_favorites.remove(index);
                self.monsserver.enqueue_favorite(&removed, false);
                self.notify(language.t("tmdbFavoriteRemoved"));
            }
            None => {
                let fav = crate::model::TmdbFavorite {
                    media: card.media_type,
                    tmdb_id: card.tmdb_id,
                    title: card.title.clone(),
                    year: card.year.clone(),
                    rating: card.rating,
                    poster_path: card.poster_path.clone(),
                    backdrop_path: card.backdrop_path.clone(),
                    overview: card.overview.clone(),
                };
                self.monsserver.enqueue_favorite(&fav, true);
                self.preferences.tmdb_favorites.push(fav);
                if card.media_type == TmdbCardMediaType::Series {
                    self.reclassify_series_favorites();
                }
                self.notify(language.t("tmdbFavoriteAdded"));
            }
        }
        self.dirty = true;
        vec![Effect::Save]
    }

    pub fn take_favorites_need_save(&mut self) -> bool {
        let need = self.favorites_need_save;
        self.favorites_need_save = false;
        need
    }

    /// Deduplicates TV favourites (preferring Anime/Dorama over generic Series), immediately reclassifies
    /// any Series favourite already present in the loaded Anime/Dorama TMDB rails, and queues background
    /// TMDB `/tv/{id}` classification for remaining Series favourites so Anime/Dorama entries (e.g. One Piece)
    /// always appear in their proper row.
    pub fn reclassify_series_favorites(&mut self) -> bool {
        let mut changed = false;

        // 1. Deduplicate by (is_movie, tmdb_id), keeping the most specific media type (Anime/Dorama > Series)
        //    and preserving the best artwork/metadata.
        let mut deduped: Vec<crate::model::TmdbFavorite> =
            Vec::with_capacity(self.preferences.tmdb_favorites.len());
        for fav in self.preferences.tmdb_favorites.drain(..) {
            let is_movie = fav.media == TmdbCardMediaType::Movie;
            if let Some(existing) = deduped.iter_mut().find(|e| {
                (e.media == TmdbCardMediaType::Movie) == is_movie && e.tmdb_id == fav.tmdb_id
            }) {
                changed = true;
                if existing.media == TmdbCardMediaType::Series
                    && matches!(
                        fav.media,
                        TmdbCardMediaType::Anime | TmdbCardMediaType::Dorama
                    )
                {
                    existing.media = fav.media;
                }
                if existing.poster_path.is_none() && fav.poster_path.is_some() {
                    existing.poster_path = fav.poster_path;
                }
                if existing.backdrop_path.is_none() && fav.backdrop_path.is_some() {
                    existing.backdrop_path = fav.backdrop_path;
                }
                if existing.overview.is_empty() && !fav.overview.is_empty() {
                    existing.overview = fav.overview;
                }
                if existing.rating <= 0.0 && fav.rating > 0.0 {
                    existing.rating = fav.rating;
                }
            } else {
                deduped.push(fav);
            }
        }
        self.preferences.tmdb_favorites = deduped;

        // 2. Instant in-memory reclassification from already-loaded Anime / Doramas rails.
        let mut anime_ids = std::collections::HashSet::new();
        if let TmdbSectionState::Loaded(crate::tmdb::TmdbItems::Series(resp)) =
            &self.tmdb_sections[crate::tmdb::TmdbSection::TrendingAnime.index()]
        {
            for show in &resp.results {
                anime_ids.insert(show.id);
            }
        }
        let mut dorama_ids = std::collections::HashSet::new();
        if let TmdbSectionState::Loaded(crate::tmdb::TmdbItems::Series(resp)) =
            &self.tmdb_sections[crate::tmdb::TmdbSection::TrendingDoramas.index()]
        {
            for show in &resp.results {
                dorama_ids.insert(show.id);
            }
        }

        let mut to_classify = Vec::new();
        for fav in &mut self.preferences.tmdb_favorites {
            if fav.media != TmdbCardMediaType::Series || fav.tmdb_id == 0 {
                continue;
            }
            if anime_ids.contains(&fav.tmdb_id) {
                fav.media = TmdbCardMediaType::Anime;
                self.classified_tv_favorites.insert(fav.tmdb_id);
                changed = true;
            } else if dorama_ids.contains(&fav.tmdb_id) {
                fav.media = TmdbCardMediaType::Dorama;
                self.classified_tv_favorites.insert(fav.tmdb_id);
                changed = true;
            } else if !self.classified_tv_favorites.contains(&fav.tmdb_id) {
                to_classify.push(fav.tmdb_id);
            }
        }

        // 3. Queue background TMDB `/tv/{id}` classification for remaining Series favourites.
        let config = tmdb_config(&self.preferences);
        if config.api_key.is_some() {
            for tv_id in to_classify.into_iter().take(6) {
                let request_id = self.tmdb_next_request_id() + 1000;
                if self
                    .tmdb_service
                    .request_classify_tv(request_id, tv_id, config.clone())
                    .is_ok()
                {
                    self.classified_tv_favorites.insert(tv_id);
                }
            }
        }

        if changed {
            self.favorites_need_save = true;
            self.dirty = true;
        }
        changed
    }

    /// The green button. A quick press opens the favourites; a long press stars the focused title.
    pub fn green_release(&mut self, long: bool) -> Vec<Effect> {
        if !long {
            return self.open_favorites();
        }
        let card = match self.focus.clone() {
            Target::TmdbCard(section, slot) => crate::tmdb::TmdbSection::ALL
                .get(section)
                .copied()
                .and_then(|section| self.tmdb_cards(section).into_iter().nth(slot)),
            Target::FavoriteCard(kind, slot) => FAVORITE_KINDS
                .get(kind)
                .copied()
                .and_then(|kind| self.favorite_cards(kind).into_iter().nth(slot)),
            Target::TmdbMoviePlay => self.tmdb_movie_card.clone(),
            Target::TmdbDetail { .. } | Target::TmdbSeason(_) | Target::TmdbEpisode(_) => {
                self.tmdb_detail_item.clone()
            }
            Target::NovidadeCard(slot) => {
                self.novidades_window_items().get(slot).and_then(|item| {
                    let tmdb_id = item.release.tmdb_id?;
                    let media_type = match item.release.media_type {
                        crate::streaming_novidades::ReleaseMediaType::Movie => {
                            TmdbCardMediaType::Movie
                        }
                        crate::streaming_novidades::ReleaseMediaType::Series => {
                            TmdbCardMediaType::Series
                        }
                    };
                    Some(TmdbCard {
                        title: item.release.title.clone(),
                        year: item.release.year.map(|y| y.to_string()).unwrap_or_default(),
                        rating: 0.,
                        poster: item.release.poster_key.clone(),
                        tmdb_id,
                        media_type,
                        poster_path: None,
                        backdrop_path: None,
                        overview: item.release.overview.clone(),
                    })
                })
            }
            _ => None,
        };
        match card {
            Some(card) => {
                let effects = self.toggle_favorite(&card);
                if matches!(self.overlay, Some(Overlay::TmdbFavorites { .. })) {
                    self.select_library(self.library_index);
                }
                effects
            }
            None => {
                let message = self.preferences.language.t("tmdbFavoriteNoCard");
                self.notify(message);
                vec![]
            }
        }
    }

    /// The poster keys the TMDB art needs now: the Home rails on Home, the favourites' posters while
    /// the favourites overlay is open, and the movie banner's backdrop only while its banner is open.
    pub fn tmdb_poster_keys(&self, visible: bool) -> Vec<String> {
        if visible
            && self.page == Page::Settings
            && self.subpage == Some(Subpage::OnlineWallpapers)
            && self.online_wp_tab == crate::online_wallpapers::GalleryTab::Explore
        {
            return self
                .online_wp_items
                .iter()
                .take(12)
                .filter_map(|item| crate::tmdb_images::wallpaper_thumb_key(&item.thumb_url))
                .collect();
        }
        if !visible || self.page != Page::Home {
            return Vec::new();
        }
        let mut keys: Vec<String> = crate::tmdb::TmdbSection::ALL
            .into_iter()
            .filter(|section| {
                self.preferences.has_widget(section.widget())
                    && section
                        .widget()
                        .media()
                        .is_none_or(|media| media == self.media)
            })
            .flat_map(|section| self.tmdb_cards(section))
            .filter_map(|card| card.poster)
            .collect();
        if matches!(self.overlay, Some(Overlay::TmdbFavorites { .. })) {
            keys.extend(
                self.preferences
                    .tmdb_favorites
                    .iter()
                    .filter_map(|favorite| {
                        favorite
                            .poster_path
                            .as_deref()
                            .and_then(crate::tmdb_images::key)
                            .or_else(|| {
                                favorite
                                    .backdrop_path
                                    .as_deref()
                                    .and_then(crate::tmdb_images::key)
                            })
                    }),
            );
        }
        if matches!(self.overlay, Some(Overlay::TmdbFavorites { .. }))
            && let Some((_, card)) = self.library_selection()
            && let Some(key) = card
                .backdrop_path
                .as_deref()
                .and_then(crate::tmdb_images::backdrop_key)
        {
            keys.insert(0, key);
        }
        if self.iptv_search.open && !self.iptv_search.recents {
            keys.extend(
                self.iptv_search
                    .results
                    .iter()
                    .skip(self.search_window())
                    .take(5)
                    .filter_map(|i| i.image.as_deref().and_then(Self::search_cover)),
            );
        }
        if let Some(backdrop) = self
            .tmdb_movie_card
            .as_ref()
            .and_then(|card| card.backdrop_path.as_deref())
            .and_then(crate::tmdb_images::backdrop_key)
        {
            keys.push(backdrop);
        }
        if self.media == MediaTab::Novidades {
            for item in self.novidades_window_items() {
                if let Some(ref key) = item.release.poster_key {
                    keys.push(key.clone());
                }
            }
        }
        if self.history_open()
            || (self.preferences.home_theme == "brasa"
                && self.page == Page::Home
                && !self.cinema_browse)
        {
            for (i, item) in self
                .iptv_recent_rows()
                .iter()
                .enumerate()
                .skip(self.history_start())
                .take(5)
            {
                for key in self.recent_keys(i, item) {
                    if !keys.contains(&key) {
                        keys.push(key);
                    }
                }
            }
        }
        if let Some(key) = self.cinema_image() {
            keys.push(key);
        }
        if (self.movie_theme() || self.preferences.home_theme == "pulso")
            && let Some(key) = self.weekly.queued_image()
        {
            keys.push(key.clone());
        }
        keys
    }

    pub fn set_tmdb_home_cache_dir(&mut self, dir: &std::path::Path) {
        self.tmdb_home_cache = Some(crate::tmdb_home_cache::HomeBannerCache::new(
            dir,
            crate::tmdb_home_cache::context(&self.preferences),
        ));
    }

    fn update_tmdb_home_cache(&mut self, now: Instant, visible: bool) -> bool {
        let Some(mut cache) = self.tmdb_home_cache.take() else {
            return false;
        };
        let mut changed = cache.set_context(crate::tmdb_home_cache::context(&self.preferences));
        if visible && self.page == Page::Home && cache.sample_due(now) {
            let live = std::array::from_fn(|index| {
                let section = crate::tmdb::TmdbSection::ALL[index];
                if self.preferences.has_widget(section.widget()) {
                    self.live_tmdb_cards(section)
                } else {
                    Vec::new()
                }
            });
            changed |= cache.update(live, self.tmdb_rails_can_move(visible));
        }
        self.tmdb_home_cache = Some(cache);
        changed
    }

    pub fn next_tmdb_poster_keys(&self) -> Vec<String> {
        if self.page != Page::Home || self.overlay.is_some() {
            return Vec::new();
        }
        crate::tmdb::TmdbSection::ALL
            .into_iter()
            .filter(|section| {
                let widget = section.widget();
                self.preferences.has_widget(widget)
                    && widget.media().is_none_or(|media| media == self.media)
            })
            .flat_map(|section| self.tmdb_cards_at(section, self.tmdb_rotation.wrapping_add(1)))
            .filter_map(|card| card.poster)
            .take(TMDB_CARDS)
            .collect()
    }

    pub fn set_novidades_cache_dir(&mut self, dir: std::path::PathBuf) {
        self.novidades_cache_dir = Some(dir);
    }

    pub fn set_online_wallpapers_dir(&mut self, dir: std::path::PathBuf) {
        self.online_wp_saved = crate::online_wallpapers::load_saved_list(&dir);
        self.online_wp_storage = crate::online_wallpapers::measure_storage(&dir);
        self.online_wp_dir = Some(dir);
        self.refresh_home_text_contrast();
    }

    /// Measures contrast directly from the exact image file currently rendered as Home background.
    /// Runs only when the resolved background image path changes.
    pub fn sync_home_contrast(&mut self, image_path: &str) -> bool {
        if image_path == self.home_contrast_source {
            return false;
        }
        self.home_contrast_source = image_path.to_owned();
        let contrast =
            crate::online_wallpapers::measure_home_contrast(std::path::Path::new(image_path));
        let changed = self.home_text_dark != contrast.greeting_dark
            || self.home_weather_dark != contrast.weather_dark
            || self.home_clock_dark != contrast.clock_dark;
        self.home_text_dark = contrast.greeting_dark;
        self.home_weather_dark = contrast.weather_dark;
        self.home_clock_dark = contrast.clock_dark;
        if changed {
            self.dirty = true;
        }
        changed
    }

    pub fn refresh_home_text_contrast(&mut self) {
        // Force re-evaluation on next frame using the exact active background image path.
        self.home_contrast_source.clear();
    }

    pub fn set_monsserver_dir(&mut self, dir: std::path::PathBuf) {
        self.monsserver.set_storage_dir(dir);
        self.monsserver.trigger_sync(false);
    }

    pub fn monsserver_tick(&mut self) -> bool {
        let (changed, toast) = self.monsserver.poll(
            &mut self.iptv_search.store,
            &mut self.preferences.tmdb_favorites,
        );
        if let Some(msg) = toast {
            self.notify(msg);
        }
        if changed {
            self.reclassify_series_favorites();
            self.favorites_need_save = true;
        }
        changed
    }

    pub fn online_wallpapers_tick(&mut self) -> Option<Vec<Effect>> {
        let mut out_effects: Option<Vec<Effect>> = None;
        while let Ok(ev) = self.online_wp_service.try_recv() {
            match ev {
                crate::online_wallpapers::OnlineWallpaperEvent::Catalog { category, result } => {
                    if category == self.online_wp_category {
                        self.online_wp_loading = false;
                        match result {
                            Ok(items) => {
                                self.online_wp_items = items;
                                self.online_wp_error = None;
                            }
                            Err(err) => {
                                self.online_wp_items.clear();
                                self.online_wp_error = Some(err);
                            }
                        }
                        self.dirty = true;
                    }
                }
                crate::online_wallpapers::OnlineWallpaperEvent::Downloaded { item: _, result } => {
                    self.online_wp_downloading = None;
                    match result {
                        Ok((saved, usage)) => {
                            self.online_wp_storage = usage;
                            if let Some(ref dir) = self.online_wp_dir {
                                self.online_wp_saved =
                                    crate::online_wallpapers::load_saved_list(dir);
                                // Register immediately in state.wallpapers so it works offline right away
                                let wp_dir =
                                    crate::online_wallpapers::wallpapers_root(dir).join(&saved.id);
                                if !self.wallpapers.iter().any(|w| w.id == saved.id) {
                                    self.wallpapers.insert(
                                        0,
                                        crate::wallpapers::Wallpaper {
                                            id: saved.id.clone(),
                                            directory: wp_dir,
                                            has_original: false,
                                            has_subtle: false,
                                        },
                                    );
                                }
                            }
                            self.preferences.background = saved.id.clone();
                            self.refresh_home_text_contrast();
                            self.notify("Wallpaper baixado e aplicado!");
                            out_effects = Some(vec![Effect::Save]);
                        }
                        Err(err) => {
                            self.notify(err);
                        }
                    }
                    self.dirty = true;
                }
            }
        }
        out_effects
    }

    pub fn novidades_categories(&self) -> Vec<crate::streaming_novidades::NovidadeCategory> {
        crate::streaming_novidades::active_categories(&self.novidades_matched)
    }

    pub fn novidades_active_category(
        &self,
    ) -> Option<crate::streaming_novidades::NovidadeCategory> {
        let cats = self.novidades_categories();
        cats.get(self.novidades_category_idx)
            .or_else(|| cats.first())
            .copied()
    }

    pub fn novidades_category_items(&self) -> Vec<&crate::streaming_novidades::MatchedNovidade> {
        match self.novidades_active_category() {
            Some(cat) => {
                crate::streaming_novidades::items_for_category(&self.novidades_matched, cat)
            }
            None => Vec::new(),
        }
    }

    pub fn novidades_window_items(&self) -> Vec<&crate::streaming_novidades::MatchedNovidade> {
        let all = self.novidades_category_items();
        if all.is_empty() {
            return Vec::new();
        }
        let start = self.novidades_scroll.min(all.len().saturating_sub(1));
        all.into_iter().skip(start).take(TMDB_CARDS).collect()
    }

    fn novidades_tick(&mut self, iptv_config: &crate::iptv_search::IptvSearchConfig) -> bool {
        let mut changed = false;
        let has_iptv = !iptv_config.server_url.trim().is_empty()
            && !iptv_config.username.trim().is_empty()
            && !iptv_config.password.is_empty();

        // 1. Poll background streaming release fetcher (JustWatch BR + TMDB fallback)
        while let Ok(reply) = self.novidades_service.try_recv() {
            self.novidades_loading = false;
            let failed = reply.as_ref().map_or(true, |res| res.retry);
            self.novidades_fetched_at = (!failed).then(Instant::now);
            self.novidades_refetch_at = failed.then(|| Instant::now() + NOVIDADES_REFETCH);
            match reply {
                Ok(res) => {
                    let fresh = self.novidades_releases != res.releases;
                    self.novidades_releases = res.releases;
                    self.novidades_last_updated_secs = Some(res.fetched_at_secs);
                    self.novidades_error = None;
                    self.novidades_needs_cross |= fresh;
                }
                Err(err) => {
                    // Keep last valid results when an API is unavailable
                    if self.novidades_releases.is_empty() {
                        self.novidades_error = Some(err);
                    }
                }
            }
            changed = true;
        }

        // 2. Trigger automatic 24h / boot refresh only when Home is visible (never during IPTV playback)
        let should_fetch = has_iptv
            && self.novidades_visible
            && !self.novidades_loading
            && self
                .novidades_refetch_at
                .is_none_or(|at| Instant::now() >= at)
            && self
                .novidades_fetched_at
                .is_none_or(|t| t.elapsed() >= crate::streaming_novidades::REFRESH_INTERVAL);
        if should_fetch {
            self.novidades_loading = true;
            let key = self.preferences.tmdb_api_key.trim();
            let api_key = (!key.is_empty()).then(|| key.to_owned());
            self.novidades_service
                .request(self.novidades_cache_dir.clone(), api_key, false);
        }

        // 3. Re-cross releases against IPTV whenever IPTV profile changes or new releases arrive
        let current_opt = has_iptv.then(|| iptv_config.clone());
        if self.novidades_last_iptv != current_opt {
            self.weekly.reset(&[]);
            self.novidades_last_iptv = current_opt.clone();
            if !has_iptv {
                self.novidades_matched.clear();
                self.novidades_needs_cross = false;
                changed = true;
            } else if !self.novidades_releases.is_empty() {
                self.novidades_needs_cross = true;
            }
        }

        // A failed cross-match runs again while Home is visible, never during IPTV playback.
        if self.novidades_visible
            && self
                .novidades_retry_at
                .is_some_and(|at| Instant::now() >= at)
        {
            self.novidades_retry_at = None;
            self.novidades_needs_cross = true;
        }

        if self.novidades_needs_cross
            && !self.novidades_cross_inflight
            && !self.novidades_releases.is_empty()
            && has_iptv
        {
            self.novidades_needs_cross = false;
            self.novidades_cross_inflight = true;
            let sent = self.iptv_search_service.request_cross_match(
                0,
                self.novidades_releases.clone(),
                iptv_config.clone(),
            );
            if sent.is_err() {
                self.novidades_cross_failed();
            }
        }

        changed
    }

    /// The releases are still being matched with the IPTV catalog, or wait for another attempt.
    pub fn novidades_crossing(&self) -> bool {
        self.novidades_needs_cross
            || self.novidades_cross_inflight
            || self.novidades_retry_at.is_some()
    }

    fn novidades_cross_failed(&mut self) {
        self.novidades_cross_inflight = false;
        self.novidades_retry_at = Some(Instant::now() + NOVIDADES_RETRY);
    }

    fn tmdb_rails_can_move(&self, visible: bool) -> bool {
        visible
            && self.page == Page::Home
            && self.overlay.is_none()
            && !self.iptv_search.open
            && !matches!(
                self.focus,
                Target::TmdbCard(..)
                    | Target::TmdbMoviePlay
                    | Target::DetailClose
                    | Target::TmdbDetail { .. }
                    | Target::TmdbSeason(_)
                    | Target::TmdbEpisode(_)
            )
    }

    /// Moves the TMDB rails on to their next window once TMDB_ROTATE_EVERY has passed on Home.
    /// Rails hold still while Home is not on screen, an overlay or IPTV search is open, or a
    /// card has focus, so OK always searches the title the player is looking at. The timer
    /// restarts whenever they hold still.
    pub fn rotate_tmdb_rails(&mut self, now: Instant, visible: bool) -> bool {
        if !self.tmdb_rails_can_move(visible) {
            self.tmdb_rotated_at = now;
            return false;
        }
        if now.duration_since(self.tmdb_rotated_at) < TMDB_ROTATE_EVERY {
            return false;
        }
        self.tmdb_rotated_at = now;
        self.tmdb_rotation = self.tmdb_rotation.wrapping_add(1);
        true
    }

    /// Polls TMDB replies and starts requests for enabled Home widgets.
    pub fn tmdb_tick(&mut self, visible: bool) -> bool {
        self.novidades_visible = visible;
        let config = tmdb_config(&self.preferences);
        let mut changed = false;
        if config != self.tmdb_applied_config {
            self.cancel_detail_load();
            self.tmdb_applied_config = config.clone();
            self.tmdb_sections = std::array::from_fn(|_| TmdbSectionState::Idle);
            changed = true;
        }

        while let Ok(reply) = self.tmdb_service.try_recv() {
            if reply.config != self.tmdb_applied_config {
                continue;
            }
            // Detail requests use request_id > 1000 and section TrendingMovies with page 0. They
            // share this channel, so they are applied here, not skipped: skipping them dropped
            // every season and episode reply.
            if reply.request_id > 1000
                && reply.section == crate::tmdb::TmdbSection::TrendingMovies
                && reply.page == 0
            {
                let detail = self.detail_request == Some(reply.request_id);
                if !detail && !matches!(&reply.result, Ok(crate::tmdb::TmdbItems::TvKind(..))) {
                    continue;
                }
                if detail {
                    self.detail_request = None;
                }
                match reply.result {
                    Ok(crate::tmdb::TmdbItems::Seasons(seasons)) => {
                        // Season 0 holds specials. Dropping it here keeps every season index stable.
                        self.tmdb_detail_seasons = seasons
                            .into_iter()
                            .filter(|season| season.season_number != 0)
                            .collect();
                        self.tmdb_detail_seasons.sort_by_key(|s| s.season_number);
                        self.tmdb_detail_seasons.dedup_by_key(|s| s.season_number);
                        if matches!(self.focus, Target::TmdbDetail { .. })
                            && !self.tmdb_detail_seasons.is_empty()
                        {
                            self.focus = Target::TmdbSeason(0);
                        }
                        self.tmdb_detail_loading = false;
                    }
                    Ok(crate::tmdb::TmdbItems::Episodes(episodes)) => {
                        self.tmdb_detail_episodes = episodes;
                        self.tmdb_detail_episodes.sort_by_key(|e| e.episode_number);
                        self.tmdb_detail_loading = false;
                        if std::mem::take(&mut self.enter_episodes)
                            && !self.tmdb_detail_episodes.is_empty()
                            && matches!(self.focus, Target::TmdbSeason(_))
                        {
                            self.focus = Target::TmdbEpisode(0);
                        }
                    }
                    Ok(crate::tmdb::TmdbItems::TvKind(tv_id, kind)) => {
                        let target_media = match kind {
                            crate::tmdb::TvKind::Anime => Some(TmdbCardMediaType::Anime),
                            crate::tmdb::TvKind::Dorama => Some(TmdbCardMediaType::Dorama),
                            crate::tmdb::TvKind::Series => None,
                        };
                        if let Some(new_media) = target_media {
                            let mut updated = false;
                            for fav in &mut self.preferences.tmdb_favorites {
                                if fav.tmdb_id == tv_id && fav.media == TmdbCardMediaType::Series {
                                    fav.media = new_media;
                                    updated = true;
                                }
                            }
                            if updated {
                                self.favorites_need_save = true;
                                changed = true;
                            }
                        }
                        continue;
                    }
                    Ok(_) => {
                        self.tmdb_detail_loading = false;
                    }
                    Err(error) => {
                        eprintln!("TMDB detail error: {error}");
                        self.tmdb_detail_loading = false;
                    }
                }
                changed = true;
                continue;
            }
            let section = reply.section;
            let index = section.index();
            // A later page joins the rail's pool; a failed one leaves the pool as it is.
            let later_page = reply.page != self.tmdb_pool_first[index]
                && matches!(self.tmdb_sections[index], TmdbSectionState::Loaded(_));
            if later_page {
                match reply.result {
                    Ok(items) => merge_tmdb_pool(&mut self.tmdb_sections[index], items),
                    Err(error) => {
                        eprintln!("TMDB page {} for {section:?}: {error}", reply.page);
                        self.tmdb_pool_last[index] = 0;
                    }
                }
                changed = true;
                continue;
            }
            self.tmdb_sections[index] = match reply.result {
                Ok(items) => TmdbSectionState::Loaded(items),
                Err(_) => TmdbSectionState::Error { at: Instant::now() },
            };
            if matches!(
                section,
                crate::tmdb::TmdbSection::TrendingAnime | crate::tmdb::TmdbSection::TrendingDoramas
            ) {
                let _ = self.reclassify_series_favorites();
            }
            changed = true;
        }

        if config.api_key.is_some()
            && self.preferences.tmdb_favorites.iter().any(|fav| {
                fav.media == TmdbCardMediaType::Series
                    && fav.tmdb_id != 0
                    && !self.classified_tv_favorites.contains(&fav.tmdb_id)
            })
        {
            changed |= self.reclassify_series_favorites();
        }

        if visible && let Target::TmdbSeason(i) = self.focus {
            if self.tmdb_detail_season != Some(i) {
                self.preview_season(i);
                changed = true;
            }
            if self.episode_due.is_some_and(|t| Instant::now() >= t) {
                self.load_selected_season();
                changed = true;
            }
        }
        // Retry TMDB errors after 30 seconds
        let now = Instant::now();
        for status in &mut self.tmdb_sections {
            if let TmdbSectionState::Error { at } = status
                && now.duration_since(*at) > Duration::from_secs(30)
            {
                *status = TmdbSectionState::Idle;
                changed = true;
            }
        }

        changed |= self.rotate_tmdb_rails(now, visible);
        changed |= self.update_tmdb_home_cache(now, visible);

        // Always retry TMDB requests if we have an API key, regardless of visible/page state.
        // This ensures cold boot recovery even when TV isn't fully "visible" yet.
        if config.api_key.is_some() {
            for section in crate::tmdb::TmdbSection::ALL {
                let widget = section.widget();
                if !self.preferences.has_widget(widget) {
                    continue;
                }
                let page = self.preferences.tmdb_page(widget);
                let request_id = self.tmdb_next_request_id();
                let status = &mut self.tmdb_sections[section.index()];
                if matches!(
                    status,
                    TmdbSectionState::Idle | TmdbSectionState::Error { .. }
                ) {
                    match self
                        .tmdb_service
                        .request(request_id, section, page, config.clone())
                    {
                        Ok(()) => {
                            *status = TmdbSectionState::Loading;
                            changed = true;
                            let index = section.index();
                            self.tmdb_pool_first[index] = page;
                            self.tmdb_pool_next[index] = page + 1;
                            self.tmdb_pool_last[index] = page + TMDB_POOL_PAGES - 1;
                        }
                        Err(_) => *status = TmdbSectionState::Error { at: Instant::now() },
                    }
                }
            }
            // Later pages of each loaded rail, one request at a time per rail.
            for section in crate::tmdb::TmdbSection::ALL {
                let index = section.index();
                if !self.preferences.has_widget(section.widget()) {
                    continue;
                }
                let next = self.tmdb_pool_next[index];
                if next == 0 || next > self.tmdb_pool_last[index] {
                    continue;
                }
                let total = match &self.tmdb_sections[index] {
                    TmdbSectionState::Loaded(crate::tmdb::TmdbItems::Movies(response)) => {
                        response.total_pages
                    }
                    TmdbSectionState::Loaded(crate::tmdb::TmdbItems::Series(response)) => {
                        response.total_pages
                    }
                    _ => continue,
                };
                if next > total {
                    self.tmdb_pool_last[index] = 0;
                    continue;
                }
                let request_id = self.tmdb_next_request_id();
                if self
                    .tmdb_service
                    .request(request_id, section, next, config.clone())
                    .is_ok()
                {
                    self.tmdb_pool_next[index] = next + 1;
                    changed = true;
                }
            }
        }

        if !visible || self.page != Page::Home {
            return changed;
        }
        changed
    }

    fn tmdb_next_request_id(&mut self) -> u64 {
        self.tmdb_request_counter = self.tmdb_request_counter.wrapping_add(1);
        self.tmdb_request_counter
    }

    /// The series or anime the TMDB detail view shows: a favourite it was opened from, else the Home card.
    pub fn detail_card(&self) -> Option<TmdbCard> {
        if let Some(card) = &self.tmdb_detail_item {
            return Some(card.clone());
        }
        let (section, slot) = self.tmdb_detail_card?;
        let section = crate::tmdb::TmdbSection::ALL.get(section).copied()?;
        self.tmdb_cards(section).into_iter().nth(slot)
    }

    fn cancel_detail_load(&mut self) {
        self.detail_request = None;
        self.enter_episodes = false;
        self.episode_due = None;
        self.tmdb_detail_loading = false;
    }
    fn preview_season(&mut self, i: usize) {
        if self.tmdb_detail_seasons.get(i).is_none() || self.tmdb_detail_season == Some(i) {
            return;
        }
        self.cancel_detail_load();
        self.tmdb_detail_season = Some(i);
        self.tmdb_detail_episodes.clear();
        self.tmdb_detail_loading = true;
        self.episode_due = Some(Instant::now() + Duration::from_millis(150));
    }
    fn load_selected_season(&mut self) {
        self.episode_due = None;
        if let Some(season) = self
            .tmdb_detail_season
            .and_then(|i| self.tmdb_detail_seasons.get(i))
        {
            self.fetch_tmdb_episodes(season.season_number);
        }
    }
    fn enter_season(&mut self, i: usize) {
        self.preview_season(i);
        if !self.tmdb_detail_episodes.is_empty() {
            self.focus = Target::TmdbEpisode(0);
        } else {
            self.enter_episodes = true;
            if self.episode_due.is_some() || !self.tmdb_detail_loading {
                self.load_selected_season();
            }
        }
        self.dirty = true;
    }

    /// Request seasons for a TV show/anime in the detail view.
    pub fn fetch_tmdb_seasons(&mut self, tv_id: u32) {
        self.cancel_detail_load();
        self.tmdb_detail_seasons.clear();
        self.tmdb_detail_episodes.clear();
        self.tmdb_detail_season = None;
        self.tmdb_detail_loading = true;
        self.iptv_search.store_wanted = true;
        let request_id = 1000 + self.tmdb_next_request_id();
        self.detail_request = Some(request_id);
        if let Err(e) =
            self.tmdb_service
                .request_seasons(request_id, tv_id, tmdb_config(&self.preferences))
        {
            eprintln!("Failed to request TMDB seasons: {e}");
            self.tmdb_detail_loading = false;
        }
    }

    /// Request episodes for a season in the detail view.
    pub fn fetch_tmdb_episodes(&mut self, season_number: u32) {
        self.tmdb_detail_episodes.clear();
        self.tmdb_detail_loading = true;
        self.iptv_search.store_wanted = true;
        if let Some(card) = self.detail_card() {
            let request_id = 1000 + self.tmdb_next_request_id();
            self.detail_request = Some(request_id);
            if let Err(e) = self.tmdb_service.request_episodes(
                request_id,
                card.tmdb_id,
                season_number,
                tmdb_config(&self.preferences),
            ) {
                eprintln!("Failed to request TMDB episodes: {e}");
                self.tmdb_detail_loading = false;
            }
        } else {
            self.tmdb_detail_loading = false;
        }
    }

    // Keep typing local. Only the last query in a short burst reaches the catalog worker.
    fn poll_live_query(&mut self) {
        if !self.iptv_search.open || self.iptv_search.recents {
            return;
        }
        let query = self.input_name.trim();
        if self.text_input_active()
            && self.keyboard_field == TextField::IptvSearch
            && self.iptv_search.query != query
        {
            let search = &mut self.iptv_search;
            search.query = query.to_owned();
            search.generation = search.generation.wrapping_add(1);
            search.results.clear();
            search.error = None;
            search.focus_first = false;
            search.loading = !query.is_empty();
            search.live_due = search
                .loading
                .then(|| Instant::now() + Duration::from_millis(85));
            if matches!(self.focus, Target::IptvResult(_)) {
                self.focus = Target::Key(search.last_key);
            }
            self.dirty = true;
        }
        if self
            .iptv_search
            .live_due
            .is_some_and(|at| Instant::now() >= at)
        {
            self.search_iptv_catalog(self.iptv_search.query.clone());
            self.dirty = true;
        }
    }

    pub fn search_window(&self) -> usize {
        if let Target::IptvResult(i) = self.focus {
            i / 5 * 5
        } else {
            0
        }
    }

    /// Apply Xtream catalog replies on the SDL thread; network and catalog indexing stay on worker.
    pub fn iptv_search_tick(&mut self) -> bool {
        self.poll_live_query();
        let config = iptv_search_config(&self.preferences);
        let mut changed = self.novidades_tick(&config);
        changed |= self.sync_tmdb_catalog(&config);
        while let Ok(reply) = self.iptv_search_service.try_recv() {
            if reply.cross_failed {
                self.novidades_cross_failed();
                continue;
            }
            if let Some(matched) = reply.matched_novidades {
                self.novidades_cross_inflight = false;
                if reply.config == config {
                    self.novidades_matched = matched;
                    self.sync_banners();
                    let max_cat = self.novidades_categories().len().saturating_sub(1);
                    if self.novidades_category_idx > max_cat {
                        self.novidades_category_idx = 0;
                    }
                    self.novidades_scroll = 0;
                    changed = true;
                }
                continue;
            }
            if let Some(episode) = reply.episode {
                if reply.request_id == self.iptv_search.episode_generation && reply.config == config
                {
                    self.iptv_episode_reply(episode);
                    changed = true;
                }
                continue;
            }
            if reply.request_id != self.iptv_search.generation
                || reply.config != config
                || reply.query != self.iptv_search.query
            {
                continue;
            }
            self.iptv_search.loading = false;
            match reply.result {
                Ok(results) => {
                    self.iptv_search.results = results;
                    self.iptv_search.error = None;
                }
                Err(error) => {
                    self.iptv_search.results.clear();
                    self.iptv_search.error = Some(error);
                }
            }
            self.focus_search_reply();
            changed = true;
        }
        changed
    }

    pub(crate) fn focus_search_reply(&mut self) {
        if std::mem::take(&mut self.iptv_search.focus_first)
            && self.iptv_search.open
            && self.overlay.is_none()
            && !self.iptv_search.results.is_empty()
            && self.focus == Target::UniversalSearch
        {
            self.focus = Target::IptvResult(0);
        }
    }

    /// Resolves a TMDB or recent episode in the IPTV account on the worker. The reply queues the
    /// LG-IPTV launch, so the episode opens and saves its progress instead of showing a search.
    fn request_iptv_episode(&mut self, request: crate::iptv_search::EpisodeRequest) {
        let config = iptv_search_config(&self.preferences);
        if config.server_url.is_empty() {
            self.notify("Configure your LG-IPTV Xtream profile first");
            return;
        }
        self.iptv_search.episode_generation = self.iptv_search.episode_generation.wrapping_add(1);
        let id = self.iptv_search.episode_generation;
        if let Err(error) = self
            .iptv_search_service
            .request_episode(id, request, config)
        {
            self.notify(error);
        }
    }

    /// Turns a resolved episode into the LG-IPTV deep link, or says why it is not in the account.
    pub fn iptv_episode_reply(
        &mut self,
        episode: Result<crate::iptv_search::ResolvedEpisode, crate::iptv_search::EpisodeMiss>,
    ) {
        match episode {
            Ok(resolved) => {
                let recent = crate::iptv_search::IptvRecent {
                    title: resolved.series_title,
                    id: resolved.episode_id,
                    extension: resolved.extension,
                    icon: None,
                    episode: Some(crate::iptv_search::RecentEpisode {
                        series_id: resolved.series_id,
                        season: resolved.season,
                        number: resolved.episode,
                    }),
                };
                self.iptv_search.episode_launch = Some(recent.play_params());
                self.remember_iptv(recent);
                self.dirty = true;
            }
            Err(crate::iptv_search::EpisodeMiss::NotFound) => {
                self.notify(self.preferences.language.t("iptvNoResults"));
            }
            Err(crate::iptv_search::EpisodeMiss::Failed(error)) => self.notify(error),
        }
    }

    /// Records a movie or episode Luma opened, newest first, replacing an older entry for it.
    pub fn remember_iptv(&mut self, recent: crate::iptv_search::IptvRecent) {
        let recents = &mut self.preferences.iptv_recents;
        recents.retain(|existing| !existing.is_same_title(&recent));
        recents.insert(0, recent);
        recents.truncate(crate::iptv_search::MAX_RECENTS);
    }

    /// The blue-button rows: one per series, at its latest watched episode, and one per movie.
    /// The rows are what LG-IPTV has watched, newest first; Luma's own record is the fallback.
    /// An episode row also offers the next-episode icon, see `activate_iptv_next`.
    pub fn iptv_recent_rows(&self) -> Vec<crate::iptv_search::IptvRecent> {
        fn same_series_or_title(
            a: &crate::iptv_search::IptvRecent,
            b: &crate::iptv_search::IptvRecent,
        ) -> bool {
            match (&a.episode, &b.episode) {
                (Some(x), Some(y)) => x.series_id == y.series_id,
                (None, None) => a.id == b.id,
                _ => false,
            }
        }
        let history: Vec<crate::iptv_search::IptvRecent> =
            if self.iptv_search.store.watched.is_empty() {
                self.preferences.iptv_recents.clone()
            } else {
                self.iptv_search
                    .store
                    .watched
                    .iter()
                    .map(watched_recent)
                    .collect()
            };
        let mut rows: Vec<crate::iptv_search::IptvRecent> = Vec::new();
        for recent in history {
            // The first entry of a series is its latest episode, so later ones are older.
            if !rows.iter().any(|row| same_series_or_title(row, &recent)) {
                rows.push(recent);
            }
        }
        rows
    }

    /// Opens the blue-button list of movies and episodes Luma opened in LG-IPTV.
    pub fn open_iptv_recents(&mut self) {
        if let Some(Overlay::TmdbFavorites { .. }) = self.overlay {
            self.back();
        }
        self.iptv_search.live_due = None;
        self.history_index = 0;
        self.iptv_search.open = true;
        self.iptv_search.recents = true;
        self.iptv_search.query.clear();
        self.iptv_search.results.clear();
        self.iptv_search.error = None;
        self.iptv_search.loading = false;
        self.iptv_search.focus_first = false;
        self.focus = if self.iptv_recent_rows().is_empty() {
            Target::IptvSearchClose
        } else {
            Target::IptvResult(0)
        };
        self.dirty = true;
    }

    /// Runs one blue-button row: resume its latest episode or movie in LG-IPTV.
    fn activate_iptv_recent(&mut self, index: usize) -> Vec<Effect> {
        let Some(recent) = self.iptv_recent_rows().into_iter().nth(index) else {
            return vec![];
        };
        self.iptv_search.open = false;
        self.iptv_search.recents = false;
        self.dirty = true;
        let params = recent.play_params();
        self.remember_iptv(recent);
        vec![
            Effect::Save,
            Effect::LaunchWithParams {
                id: "com.sharktie.iptv".into(),
                params,
            },
        ]
    }

    /// Runs the next-episode icon of a blue-button row: ask the worker for the episode after it.
    fn activate_iptv_next(&mut self, index: usize) -> Vec<Effect> {
        let Some(recent) = self.iptv_recent_rows().into_iter().nth(index) else {
            return vec![];
        };
        let Some(episode) = recent.episode else {
            return vec![];
        };
        self.iptv_search.open = false;
        self.iptv_search.recents = false;
        self.dirty = true;
        self.request_iptv_episode(crate::iptv_search::EpisodeRequest {
            series_title: recent.title,
            series_id: Some(episode.series_id),
            season: episode.season,
            episode: episode.number,
            after: true,
        });
        vec![]
    }

    /// The LG-IPTV launch and the saved recents for an episode the worker resolved, once.
    pub fn take_iptv_launches(&mut self) -> Vec<Effect> {
        match self.iptv_search.episode_launch.take() {
            Some(params) => vec![
                Effect::Save,
                Effect::LaunchWithParams {
                    id: "com.sharktie.iptv".into(),
                    params,
                },
            ],
            None => Vec::new(),
        }
    }

    /// Yellow button: reads the LG-IPTV favourites, then starts one of them at random.
    pub fn request_random_favourite(&mut self) -> Vec<Effect> {
        self.iptv_search.store_intent = StoreIntent::RandomFavourite;
        vec![Effect::IptvStore]
    }

    /// The storage read the main loop owes after a TMDB series or season opened, if any.
    pub fn take_store_refresh(&mut self) -> Vec<Effect> {
        if std::mem::take(&mut self.iptv_search.store_wanted) {
            vec![Effect::IptvStore]
        } else {
            Vec::new()
        }
    }

    /// The title of the TMDB series whose detail is open, normalised for matching LG-IPTV titles.
    pub fn open_tmdb_series_key(&self) -> Option<String> {
        let (section, slot) = self.tmdb_detail_card?;
        let section = crate::tmdb::TmdbSection::ALL.get(section).copied()?;
        let title = self.tmdb_cards(section).into_iter().nth(slot)?.title;
        Some(crate::iptv_search::series_match_key(&title))
    }

    /// How far LG-IPTV has played an episode of the open series, from 0 to 1, when it has.
    pub fn watched_fraction(
        &self,
        series_key: &str,
        season_number: u32,
        episode_number: u32,
    ) -> Option<f32> {
        self.iptv_search.store.watched.iter().find_map(|watched| {
            let episode = watched.episode.as_ref()?;
            let same_episode = episode.season == season_number
                && episode.number == episode_number
                && crate::iptv_search::series_match_key(&watched.title) == series_key;
            (same_episode && watched.duration > 0.)
                .then(|| (watched.position / watched.duration).clamp(0., 1.) as f32)
        })
    }

    /// How far LG-IPTV has played the episode a Continue row resumes, from 0 to 1, when it has.
    pub fn recent_fraction(&self, recent: &crate::iptv_search::IptvRecent) -> Option<f32> {
        self.iptv_search.store.watched.iter().find_map(|watched| {
            (watched.id == recent.id && watched.duration > 0.)
                .then(|| (watched.position / watched.duration).clamp(0., 1.) as f32)
        })
    }

    /// Blue button: opens the list at once, then fills it from what LG-IPTV has watched.
    pub fn request_iptv_recents(&mut self) -> Vec<Effect> {
        self.open_iptv_recents();
        self.iptv_search.store_intent = StoreIntent::Recents;
        vec![Effect::IptvStore]
    }

    /// The storage read finished: keeps the favourites and watched titles, then does what the
    /// button asked for.
    pub fn iptv_store_reply(
        &mut self,
        result: Result<crate::iptv_store::IptvStore, String>,
    ) -> Vec<Effect> {
        let intent = std::mem::take(&mut self.iptv_search.store_intent);
        let store = match result {
            Ok(store) => store,
            Err(error) => {
                eprintln!("Luma IPTV store: {error}");
                return Vec::new();
            }
        };
        let channel = match intent {
            StoreIntent::RandomFavourite => random_favourite(&store.favourites),
            _ => None,
        };
        self.monsserver.enqueue_watched_snapshot(&store);
        self.iptv_search.store = store;
        self.monsserver
            .merge_cached_into(&mut self.iptv_search.store);
        if intent == StoreIntent::Recents {
            self.monsserver.trigger_sync(false);
        }
        if intent == StoreIntent::Recents && self.history_open() {
            self.select_history(self.history_index);
        }
        self.dirty = true;
        match channel {
            Some(channel_id) => vec![Effect::LaunchWithParams {
                id: "com.sharktie.iptv".into(),
                params: serde_json::json!({ "action": "play_live", "channel_id": channel_id }),
            }],
            None => Vec::new(),
        }
    }

    pub fn search_iptv_catalog(&mut self, query: String) {
        self.iptv_search.live_due = None;
        self.iptv_search.open = true;
        self.iptv_search.recents = false;
        self.iptv_search.query = query.trim().to_owned();
        self.iptv_search.results.clear();
        self.iptv_search.error = None;
        self.iptv_search.generation = self.iptv_search.generation.wrapping_add(1);
        let id = self.iptv_search.generation;
        if self.iptv_search.query.is_empty() {
            self.iptv_search.loading = false;
            return;
        }
        let config = iptv_search_config(&self.preferences);
        if config.server_url.is_empty() {
            self.iptv_search.loading = false;
            self.iptv_search.error = Some("Configure your LG-IPTV Xtream profile first".into());
            return;
        }
        self.iptv_search.loading = true;
        match self
            .iptv_search_service
            .try_search(id, self.iptv_search.query.clone(), config)
        {
            Ok(true) => {}
            Ok(false) => {
                self.iptv_search.live_due = Some(Instant::now() + Duration::from_millis(100))
            }
            Err(error) => {
                self.iptv_search.loading = false;
                self.iptv_search.error = Some(error);
            }
        }
    }

    /// Loads the IPTV catalog in the background once a profile is configured, so the first
    /// search after launch does not wait for the provider's full lists.
    pub fn warm_iptv_catalog(&self) {
        let config = iptv_search_config(&self.preferences);
        if config.server_url.is_empty() || config.username.is_empty() || config.password.is_empty()
        {
            return;
        }
        self.iptv_search_service.warm(config);
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
        self.dirty = true;
    }

    pub fn update_response(&mut self, result: Result<Option<String>, String>) {
        match result {
            Ok(latest) => {
                let announce = latest.is_some() && latest != self.available_update;
                self.available_update = latest;
                self.update_status = crate::update::Status::Checked;
                if announce {
                    self.notify(self.preferences.language.t("updateAvailable"));
                }
            }
            Err(error) => {
                eprintln!("Luma update check: {error}");
                self.update_status = crate::update::Status::Failed;
            }
        }
        if matches!(self.focus, Target::CheckUpdates | Target::InstallUpdate) {
            let target = if self.available_update.is_some() {
                Target::InstallUpdate
            } else {
                Target::CheckUpdates
            };
            if self.focus != target {
                self.focus = target;
                self.pressed = None;
            }
        }
        self.dirty = true;
    }

    pub fn update_busy(&self) -> bool {
        self.update_status == crate::update::Status::Checking
            || matches!(
                self.update,
                crate::update::InstallStatus::Downloading(_)
                    | crate::update::InstallStatus::Installing(_)
            )
    }

    pub fn install_response(&mut self, response: crate::update::Response) {
        use crate::update::{InstallStatus, Response};
        match response {
            Response::Progress(percent) => self.update = InstallStatus::Downloading(percent),
            Response::Installing(version) => {
                self.update = InstallStatus::Installing(version);
                self.notify(self.preferences.language.t("updateRestart"));
            }
            Response::Finished(result) => {
                self.available_update = None;
                match result {
                    Ok(()) => {
                        self.update = InstallStatus::Idle;
                        // This process may still run the old executable. Recheck rather
                        // than claim that its in-memory version was replaced.
                        self.update_status = crate::update::Status::Unchecked;
                    }
                    Err(error) => {
                        eprintln!("Luma update: {error}");
                        self.update = InstallStatus::Failed(error);
                        self.update_status = crate::update::Status::Failed;
                        self.notify(self.preferences.language.t("updateError"));
                    }
                }
                if self.focus == Target::InstallUpdate {
                    self.focus = Target::CheckUpdates;
                    self.pressed = None;
                }
            }
            Response::LgiptvProgress(percent) => {
                self.lgiptv_install = InstallStatus::Downloading(percent);
            }
            Response::LgiptvInstalling(version) => {
                self.lgiptv_install = InstallStatus::Installing(version);
            }
            Response::LgiptvFinished(result) => match result {
                Ok(version) => {
                    self.lgiptv_install = InstallStatus::Idle;
                    self.lgiptv_installed_refresh = true;
                    self.notify(&format!("LGIPTV {version} instalado"));
                }
                Err(error) => {
                    eprintln!("LGIPTV install: {error}");
                    self.lgiptv_install = InstallStatus::Failed(error);
                    self.notify("Falha ao instalar LGIPTV");
                }
            },
        }
        self.dirty = true;
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        let goal = if self.page == Page::Apps { 1. } else { 0. };
        let dt = now
            .duration_since(self.drawer_updated)
            .as_secs_f32()
            .min(0.05);
        self.drawer_updated = now;
        self.animate_input_status(dt);
        if self.drawer_visibility != goal {
            self.drawer_visibility = if self.preferences.reduced_motion {
                goal
            } else {
                let step = dt / 0.3;
                if goal > self.drawer_visibility {
                    (self.drawer_visibility + step).min(goal)
                } else {
                    (self.drawer_visibility - step).max(goal)
                }
            };
            self.dirty = true;
        }
        let recents_open = self.recents_open();
        if recents_open || self.recents.visibility > 0. {
            self.dirty |= self.recents.animate(
                recents_open,
                self.preferences.reduced_motion,
                self.pointer,
                Instant::now(),
            );
        }
        if let Some(start) = self.panel_started {
            self.dirty = true;
            let duration = if self.overlay.is_some() { 120 } else { 150 };
            if self.preferences.reduced_motion || start.elapsed() >= Duration::from_millis(duration)
            {
                self.panel_started = None;
            }
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, start)| start.elapsed() < Duration::from_millis(120))
            && !self.preferences.reduced_motion
        {
            self.dirty = true;
        }
        if let Some((_, start)) = &self.previous_background {
            self.dirty = true;
            if self.preferences.reduced_motion
                || start.elapsed().as_secs_f32() >= self.background_fade
            {
                self.previous_background = None;
            }
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, start)| start.elapsed() > Duration::from_secs(5))
        {
            self.notice = None;
            self.dirty = true;
        }
    }

    pub fn input_status_active(&self, id: &str) -> bool {
        let target = Target::Input(id.into());
        (!self.pointer && self.focus == target)
            || (self.pointer && self.hover.as_ref() == Some(&target))
            || self.pressed.as_ref() == Some(&target)
    }

    pub fn input_status_progress(&self, id: &str) -> f32 {
        let goal = if self.input_status_active(id) { 1. } else { 0. };
        let t = if self.preferences.reduced_motion {
            goal
        } else {
            self.input_status_visibility
                .get(id)
                .copied()
                .unwrap_or(goal)
        };
        t * t * (3. - 2. * t)
    }

    pub(crate) fn animate_input_status(&mut self, dt: f32) {
        self.input_status_visibility
            .retain(|id, _| self.inventory.inputs.iter().any(|input| &input.id == id));
        for input in &self.inventory.inputs {
            let goal = if self.input_status_active(&input.id) {
                1.
            } else {
                0.
            };
            let value = self
                .input_status_visibility
                .entry(input.id.clone())
                .or_insert(goal);
            if *value != goal {
                *value = if self.preferences.reduced_motion {
                    goal
                } else if goal > *value {
                    (*value + dt / 0.16).min(goal)
                } else {
                    (*value - dt / 0.16).max(goal)
                };
                self.dirty = true;
            }
        }
    }

    pub fn page_index(&self) -> usize {
        match self.page {
            Page::Home => self.media.index(),
            Page::Apps => self.media.index(),
            Page::Settings => MediaTab::ALL.len(),
        }
    }

    pub fn animating(&self) -> bool {
        (self.drawer_visibility != if self.page == Page::Apps { 1. } else { 0. })
            || (!self.preferences.reduced_motion
                && self.input_status_visibility.iter().any(|(id, value)| {
                    *value != if self.input_status_active(id) { 1. } else { 0. }
                }))
            || ((self.recents_open() || self.recents.visibility > 0.)
                && (self.recents.visibility != if self.recents_open() { 1. } else { 0. }
                    || self.recents.cards_animating(self.pointer)))
            || self.previous_background.is_some()
            || self.panel_started.is_some()
            || (!self.preferences.reduced_motion
                && self
                    .notice
                    .as_ref()
                    .is_some_and(|(_, start)| start.elapsed() < Duration::from_millis(120)))
    }

    /// Home's lifecycle relaunch returns directly to Home, even from an overlay.
    pub fn return_home(&mut self) -> Vec<Effect> {
        // Commit keyboard drafts before open() clears their settings subpage.
        let pending = self.finish_text_input();
        self.recents.pending = None;
        self.recents.visibility = 0.;
        self.recents.closing_focus = None;
        self.wallpaper_upload = None;
        self.pointer = false;
        self.hover = None;
        self.pressed = None;
        self.open(0);
        // A system relaunch reveals Home directly, not the previous app's drawer
        // closing over it. Ordinary navigation keeps its open/close animation.
        self.drawer_visibility = 0.;
        pending
    }

    /// Keep the selected dock tile on an external-app return if it is still on Home.
    pub fn resume_home(&mut self) -> Vec<Effect> {
        let previous = if self.page == Page::Home
            && self.overlay.is_none()
            && self.moving.is_none()
            && match &self.focus {
                Target::App(id) => self.dock_apps().iter().any(|app| app.id == *id),
                Target::HomeInputs => true,
                _ => false,
            } {
            Some((self.focus.clone(), self.home_scroll))
        } else {
            None
        };
        let previous_offset = self.cinema_offset;
        let pending = self.return_home();
        if previous.is_some() {
            self.cinema_offset = previous_offset;
        }
        if let Some((focus, scroll)) = previous {
            self.focus = focus;
            self.home_scroll = scroll;
        }
        pending
    }

    /// Shows one content tab on the home page and keeps focus on that tab.
    pub fn open_media(&mut self, media: MediaTab) {
        self.media = media;
        self.open(0);
        self.cinema_browse = matches!(self.preferences.home_theme.as_str(), "horizonte" | "brasa");
        self.focus = Target::Nav(media.index());
    }

    pub fn screen_off_response(
        &mut self,
        _request: Option<u32>,
        result: Result<u32, String>,
    ) -> Vec<Effect> {
        self.screen_off_busy = false;
        self.dirty = true;
        match result {
            Ok(minutes) => {
                // The countdown starts when the TV confirms the delay; zero switches the timer off.
                self.screen_off_timer = (minutes > 0).then(|| ScreenOffTimer {
                    minutes,
                    started: Instant::now(),
                });
                vec![]
            }
            Err(error) => {
                eprintln!("MonsLuma screen-off timer: {error}");
                self.notify(self.preferences.language.t("screenOffTimerError"));
                vec![]
            }
        }
    }

    /// Minutes left on Luma's screen-off timer, rounded up; `None` while no timer is running.
    pub fn screen_off_remaining(&self) -> Option<u32> {
        let timer = self.screen_off_timer.as_ref()?;
        let total = Duration::from_secs(u64::from(timer.minutes) * 60);
        let left = total.checked_sub(timer.started.elapsed())?;
        u32::try_from(left.as_secs().div_ceil(60).max(1)).ok()
    }

    /// The row's value: the countdown while a timer runs, and nothing while it is off.
    pub fn screen_off_value(&self) -> Option<String> {
        self.screen_off_remaining()
            .map(|minutes| format!("{minutes} min"))
    }

    pub fn open(&mut self, index: usize) {
        self.cinema_browse = false;
        self.cinema_offset = 0;
        self.weather.cancel_search();
        self.page = match index {
            1 => Page::Apps,
            2 => Page::Settings,
            _ => Page::Home,
        };
        self.focus = if self.page == Page::Settings {
            Target::Sidebar(self.section)
        } else {
            Target::Nav(self.page_index())
        };
        self.scroll = 0.;
        if self.page == Page::Home {
            self.home_scroll = 0.;
        }
        self.overlay = None;
        self.moving = None;
        self.subpage = None;
        self.panel_started = None;
        if self.page == Page::Home {
            self.focus = self.first_content();
        } else if self.page == Page::Settings {
            self.section = 0;
            self.focus = Target::Sidebar(0);
        }
        self.drawer_updated = Instant::now();
        // The settings strip must stay anchored even if the apps drawer was still moving.
        if self.preferences.reduced_motion || self.settings_with_dock() {
            self.drawer_visibility = if self.page == Page::Apps { 1. } else { 0. };
        }
        self.dirty = true;
    }

    pub fn managing_apps(&self) -> bool {
        self.page == Page::Settings && self.section == APPS_SECTION && self.subpage.is_none()
    }

    pub fn drawer_progress(&self) -> f32 {
        let t = self.drawer_visibility;
        t * t * (3. - 2. * t)
    }

    /// The fading grid's opacity. With smooth_drawer_fade it is opaque from 70% of the motion
    /// on: translucent cards cost the GPU their whole backdrop and shadow, so a shorter fade
    /// keeps the motion's last frames on the opaque path.
    pub fn drawer_content_alpha(&self) -> f32 {
        if self.preferences.smooth_drawer_fade {
            (self.drawer_progress() / 0.7).min(1.)
        } else {
            self.drawer_progress()
        }
    }

    pub fn dock_y(&self) -> f32 {
        let home_y = if self.preferences.home_theme == "geada" {
            632.
        } else {
            896.
        };
        home_y - (home_y - 164.8) * self.drawer_progress()
    }

    pub fn apps(&self) -> Vec<&App> {
        if self.page == Page::Home {
            return self.dock_apps();
        }
        self.app_list(self.page == Page::Apps)
    }

    pub fn drawer_apps(&self) -> Vec<&App> {
        self.app_list(true)
    }

    /// Count successful app launches only, never inputs, system actions or preview cards.
    pub fn record_app_launch(&mut self, id: &str) -> Vec<Effect> {
        if !self.inventory.apps.iter().any(|app| app.id == id)
            || crate::scroll_preview::is_placeholder(id)
            || self.preferences.custom_tile(id).is_some()
        {
            return vec![];
        }
        let count = self
            .preferences
            .app_launch_counts
            .entry(id.into())
            .or_default();
        *count = count.saturating_add(1);
        self.dirty = true;
        vec![Effect::Save]
    }

    fn app_list(&self, drawer: bool) -> Vec<&App> {
        let ids = self.preferences.favorites(&self.inventory.apps);
        let dock = if drawer { self.dock_apps() } else { vec![] };
        let mut apps: Vec<_> = self
            .inventory
            .apps
            .iter()
            .filter(|app| {
                (self.managing_apps() || !self.preferences.hidden.contains(&app.id))
                    && (!drawer || !dock.iter().any(|pinned| pinned.id == app.id))
            })
            .collect();
        apps.sort_by_cached_key(|app| {
            let rank = ids
                .iter()
                .position(|id| id == &app.id)
                .unwrap_or(usize::MAX);
            (rank, self.preferences.app_sort_key(app))
        });
        apps
    }

    pub fn favorite_apps(&self) -> Vec<&App> {
        self.preferences
            .favorites(&self.inventory.apps)
            .iter()
            .filter(|id| !self.preferences.hidden.contains(id))
            .filter_map(|id| self.inventory.apps.iter().find(|app| &app.id == id))
            .collect()
    }

    fn adaptive_dock(&self) -> bool {
        matches!(
            self.preferences.home_theme.as_str(),
            "" | "geada" | "mare" | "estacao"
        )
    }
    /// Give saved pins priority, then fill available slots with visible apps.
    pub fn dock_apps(&self) -> Vec<&App> {
        let mut apps = self.favorite_apps();
        let slots = if self.adaptive_dock() {
            HOME_DOCK_SLOTS
        } else {
            3
        };
        if apps.len() < slots {
            let mut remaining: Vec<_> = self
                .inventory
                .apps
                .iter()
                .filter(|app| {
                    !self.preferences.hidden.contains(&app.id)
                        && (!self.adaptive_dock()
                            || !self.preferences.dock_unpinned.contains(&app.id))
                        && !apps.iter().any(|pinned| pinned.id == app.id)
                })
                .collect();
            remaining.sort_by_cached_key(|app| self.preferences.app_sort_key(app));
            apps.extend(remaining.into_iter().take(slots - apps.len()));
        }
        apps
    }

    pub fn settings_with_dock(&self) -> bool {
        self.page == Page::Settings
            && matches!(self.preferences.home_theme.as_str(), "estacao" | "mare")
    }

    fn content_bottom(&self) -> f32 {
        if self.settings_with_dock() {
            self.dock_y() - 48.
        } else {
            1080.
        }
    }

    pub fn content_viewport(&self) -> Rect {
        Rect::new(64., 108.8, 1792., self.content_bottom() - 108.8)
    }

    fn scroll_bottom(&self) -> f32 {
        let viewport = self.content_viewport();
        viewport.y + viewport.h
            - if self.page == Page::Settings {
                if self.subpage == Some(Subpage::Language)
                    || ((self.section == 1 || self.section == APPS_SECTION)
                        && self.subpage.is_none())
                {
                    SETTINGS_LIST_BOTTOM_PADDING
                } else {
                    SETTINGS_BOTTOM_PADDING
                }
            } else if self.page == Page::Apps {
                // Scroll card-only hit regions far enough to reveal their names too.
                DRAWER_PADDING
                    + if self.preferences.show_drawer_app_names {
                        DRAWER_NAME_TOP + DRAWER_NAME_HEIGHT
                    } else {
                        0.
                    }
            } else {
                12.
            }
    }

    /// The favourites' glass card: their tiles scroll, draw and take pointer input only inside it.
    pub fn favorites_viewport(&self) -> Rect {
        self.dock_viewport_for(self.dock_apps().len())
    }
    // Use one geometry for painting, remote navigation, pointer hits and scrolling.
    pub fn dock_pitch_for(&self, count: usize) -> f32 {
        let n = count.clamp(1, HOME_DOCK_SLOTS) as f32;
        if (self.page == Page::Home || self.settings_with_dock())
            && self.preferences.home_theme != "geada"
        {
            // Keep 116px for Apps and at least 560px for the quick actions.
            HOME_TILE_PITCH.min((1040. + 24.) / n)
        } else {
            HOME_TILE_PITCH
        }
    }
    pub fn dock_viewport_for(&self, count: usize) -> Rect {
        let content = self.content_viewport();
        let n = if count == 0 {
            3
        } else {
            count.min(HOME_DOCK_SLOTS)
        };
        let tiles = n as f32 * self.dock_pitch_for(n) - 24.;
        let left = if self.page == Page::Apps {
            (1920. - tiles) / 2.
        } else {
            match self.preferences.home_theme.as_str() {
                "geada" => (1920. - tiles - 118.) / 2.,
                "estacao" => 423f32.min(1125. - tiles).max(HOME_STRIP_LEFT),
                _ => HOME_STRIP_LEFT,
            }
        };
        Rect::new(
            left - HOME_DOCK_PADDING,
            content.y,
            tiles + 2. * HOME_DOCK_PADDING,
            1080. - content.y,
        )
    }
    pub fn grid_button_x(&self) -> f32 {
        let card = self.favorites_viewport();
        card.x + card.w + 6.
    }
    fn dock_bounds(&self) -> (f32, f32) {
        let card = self.favorites_viewport();
        (
            card.x + HOME_DOCK_PADDING,
            card.x + card.w - HOME_DOCK_PADDING,
        )
    }

    pub fn apps_viewport(&self) -> Rect {
        let content = self.content_viewport();
        // Let scrolling cards continue behind the floating dock, up to its card edge.
        let top = 164.8;
        Rect::new(content.x, top, content.w, content.y + content.h - top)
    }

    pub fn drawer_grid_top(&self) -> f32 {
        // Pinned artwork height, glass inset, then the matching outer list padding.
        164.8 + 154.4 + 24. + DRAWER_PADDING
    }

    pub fn app_settings_viewport(&self) -> Rect {
        Rect::new(620., 148.8, 1160., self.content_bottom() - 148.8)
    }

    pub fn backgrounds_viewport(&self) -> Rect {
        let content = self.content_viewport();
        Rect::new(620., 244.8, 1160., content.y + content.h - 244.8)
    }

    pub fn attributions_viewport(&self) -> Rect {
        Rect::new(
            640.,
            164.8,
            1120.,
            self.content_bottom() - 164.8 - SETTINGS_BOTTOM_PADDING,
        )
    }

    fn scroll_attributions(&mut self, controls: &[Control], delta: f32) {
        let viewport = self.attributions_viewport();
        let height = controls
            .iter()
            .find(|control| control.target == Target::AttributionText)
            .map_or(viewport.h, |control| control.rect.h);
        self.scroll = (self.scroll + delta).clamp(0., (height - viewport.h).max(0.));
        self.dirty = true;
    }

    pub fn hit_test(&self, controls: &[Control], x: f32, y: f32) -> Option<Target> {
        controls
            .iter()
            .rev()
            .find(|control| {
                // Moving presentations are not pointer targets until they reach their layout.
                if matches!(control.target, Target::App(_) | Target::DockApp(_))
                    && ((self.page == Page::Apps && self.drawer_visibility < 1.)
                        || (self.page == Page::Home && self.drawer_visibility > 0.))
                {
                    return false;
                }
                let viewport = if control.target == Target::AttributionText {
                    self.attributions_viewport()
                } else if (self.page == Page::Home && matches!(control.target, Target::App(_)))
                    || matches!(control.target, Target::DockApp(_))
                {
                    self.favorites_viewport()
                } else if matches!(control.target, Target::Background(_)) {
                    self.backgrounds_viewport()
                } else if self.managing_apps() && matches!(control.target, Target::App(_)) {
                    self.app_settings_viewport()
                } else if self.page == Page::Apps {
                    self.apps_viewport()
                } else {
                    self.content_viewport()
                };
                control.rect.contains(x, y) && (!control.scrollable || viewport.contains(x, y))
            })
            .map(|control| control.target.clone())
    }

    /// Returns whether this wheel event scrolled favorites, so a pending card press is cancelled.
    pub fn wheel_scroll(
        &mut self,
        controls: &[Control],
        position: Option<(f32, f32)>,
        x: i32,
        y: i32,
    ) -> bool {
        if self.page == Page::Settings
            && self.subpage == Some(Subpage::Attributions)
            && self.overlay.is_none()
        {
            if position.is_none_or(|(x, y)| self.attributions_viewport().contains(x, y)) {
                self.scroll_attributions(controls, -y as f32 * 90.);
                self.pointer = true;
            }
            return false;
        }
        let backgrounds =
            self.page == Page::Settings && self.section == 1 && self.subpage.is_none();
        if self.managing_apps()
            && position.is_some_and(|(x, y)| !self.app_settings_viewport().contains(x, y))
        {
            return false;
        }
        if backgrounds && position.is_some_and(|(x, y)| !self.backgrounds_viewport().contains(x, y))
        {
            return false;
        }
        let over_favorites = (self.page == Page::Home || self.page == Page::Apps)
            && position.is_some_and(|(x, y)| {
                self.favorites_viewport().contains(x, y)
                    && controls.iter().any(|control| {
                        (self.page == Page::Home && matches!(control.target, Target::App(_))
                            || matches!(control.target, Target::DockApp(_)))
                            && control.rect.contains(x, y)
                    })
            });
        let favorites =
            (self.page == Page::Home || self.page == Page::Apps) && (x != 0 || over_favorites);
        if favorites {
            self.scroll_favorites(
                (if x != 0 { x } else { -y }) as f32 * self.dock_pitch_for(self.dock_apps().len()),
            );
        } else {
            let bottom = self.scroll_bottom();
            let max = controls
                .iter()
                .filter(|c| {
                    c.scrollable && (!backgrounds || matches!(c.target, Target::Background(_)))
                })
                .map(|c| c.rect.y + c.rect.h + self.scroll - bottom)
                .fold(0., f32::max);
            self.scroll = (self.scroll - y as f32 * 90.).clamp(0., max.max(0.));
        }
        self.pointer = true;
        self.dirty = true;
        favorites
    }

    pub fn scroll_favorites(&mut self, delta: f32) {
        let count = self.dock_apps().len();
        let max = count.saturating_sub(HOME_DOCK_SLOTS) as f32 * self.dock_pitch_for(count);
        let next = (self.home_scroll + delta).clamp(0., max.max(0.));
        if next != self.home_scroll {
            self.home_scroll = next;
            self.dirty = true;
        }
    }

    pub fn set_inventory(&mut self, next: Inventory, warning: Option<String>) {
        self.inventory.apps = next.apps;
        self.sync_custom_tiles();
        if let Some(warning) = warning {
            self.notify(warning);
        } else {
            self.inventory.inputs = next.inputs;
        }
        self.loading = false;
        self.error = None;
        self.inventory_failures = 0;
        self.dirty = true;
        self.reconcile_focus();
    }

    /// The named device that is on now: the inputs button of the home screen goes straight to it.
    pub fn live_input(&self) -> Option<(&crate::model::Input, &str)> {
        self.inventory
            .inputs
            .iter()
            .filter(|input| input.signal == Some(true) && !input.is_usb_storage())
            .find_map(|input| {
                let name = self.preferences.input_name(input).unwrap_or(&input.title);
                (name != input.port).then_some((input, name))
            })
    }

    /// Replace only input status; leave installed apps, artwork and saved preferences alone.
    pub fn set_inputs(&mut self, inputs: Vec<crate::model::Input>) {
        if self.inventory.inputs == inputs {
            return;
        }
        self.inventory.inputs = inputs;
        self.dirty = true;
        self.reconcile_focus();
        let missing = |id: &str| !self.inventory.inputs.iter().any(|input| input.id == id);
        if self.page == Page::Settings
            && (matches!(&self.subpage, Some(Subpage::Input(id) | Subpage::InputIcons(id)) if missing(id))
                || matches!(&self.focus, Target::InputMode(id) if missing(id)))
        {
            self.section = INPUTS_SECTION;
            self.subpage = None;
            self.scroll = 0.;
            self.focus = self
                .inventory
                .inputs
                .first()
                .map_or(Target::Sidebar(INPUTS_SECTION), |input| {
                    Target::InputMode(input.id.clone())
                });
        }
    }

    /// A failed inventory load. Right after a cold boot, or when the TV is short of memory, the
    /// Homebrew service that reads the inventory can take longer than one request allows. While
    /// no apps are shown yet, the screen keeps loading and the caller retries after the returned
    /// delay; the error and its Retry button only appear once those retries are used up.
    /// Custom tiles come from preferences, not the TV, so they don't count as loaded apps.
    pub fn inventory_failed(&mut self, error: String) -> Option<Duration> {
        self.dirty = true;
        let no_tv_apps = self
            .inventory
            .apps
            .iter()
            .all(|app| app.id.starts_with(CUSTOM_TILE_PREFIX));
        if no_tv_apps && self.inventory_failures < INVENTORY_RETRIES {
            self.inventory_failures += 1;
            return Some(INVENTORY_RETRY_DELAY);
        }
        self.inventory_failures = 0;
        self.loading = false;
        self.error = Some(error);
        None
    }

    /// Custom webhook tiles are never read from the TV. They are merged into
    /// the inventory on every refresh and edit, so favoriting, hiding and
    /// search treat them like any other app.
    pub fn sync_custom_tiles(&mut self) {
        self.inventory
            .apps
            .retain(|app| !app.id.starts_with(CUSTOM_TILE_PREFIX));
        self.inventory.apps.extend(self.preferences.custom_apps());
        self.dirty = true;
    }

    pub fn reconcile_focus(&mut self) {
        if self.page == Page::Home || self.page == Page::Apps {
            self.scroll_favorites(0.);
        }
        if let Target::App(id) = &self.focus
            && !self.apps().iter().any(|app| &app.id == id)
        {
            self.focus = self.first_content();
        }
        if let Target::DockApp(id) = &self.focus
            && !self.dock_apps().iter().any(|app| &app.id == id)
        {
            self.focus = self.first_content();
        }
        if let Target::Input(id) = &self.focus
            && !self
                .inventory
                .inputs
                .iter()
                .any(|input| &input.id == id && self.preferences.input_visible(input))
        {
            self.focus = self.first_input_target();
        }
    }

    /// Home: the top row of TMDB rail cards below the focused header control, nearest to it.
    fn home_header_card(&self, controls: &[Control]) -> Option<Target> {
        if self.page != Page::Home || self.overlay.is_some() {
            return None;
        }
        let focused = controls.iter().find(|c| c.target == self.focus)?;
        let (x, bottom) = (focused.rect.center().0, focused.rect.y + focused.rect.h);
        home_nearest(controls, x, false, |c| {
            matches!(c.target, Target::TmdbCard(..)) && c.rect.y >= bottom - 1.
        })
    }

    pub fn first_content(&self) -> Target {
        match self.page {
            Page::Home if self.cinema_home() => self
                .dock_apps()
                .first()
                .map(|a| Target::App(a.id.clone()))
                .unwrap_or(Target::HomeApps),
            Page::Home => self
                .apps()
                .get(
                    ((self.home_scroll - 0.01).max(0.)
                        / self.dock_pitch_for(self.dock_apps().len()))
                    .ceil() as usize,
                )
                .map(|app| Target::App(app.id.clone()))
                .unwrap_or(if self.error.is_some() {
                    Target::Retry
                } else if self.preferences.weather_visible()
                    && self.preferences.weather_location.is_none()
                {
                    Target::WeatherConfigure
                } else {
                    Target::SettingsMenu
                }),
            Page::Apps => self
                .apps()
                .first()
                .map(|app| Target::App(app.id.clone()))
                .or_else(|| {
                    self.dock_apps()
                        .first()
                        .map(|app| Target::DockApp(app.id.clone()))
                })
                .unwrap_or(Target::SettingsMenu),
            Page::Settings => Target::Sidebar(0),
        }
    }

    pub fn first_input_target(&self) -> Target {
        self.inventory
            .inputs
            .iter()
            .find(|input| self.preferences.input_visible(input))
            .map_or(Target::SettingsMenu, |input| {
                Target::Input(input.id.clone())
            })
    }

    pub fn focus(&mut self, target: Target, controls: &[Control]) {
        self.track_library(&target);
        if matches!(self.subpage, Some(Subpage::WidgetPosition(_)))
            && let Target::Choice(cell) = target
        {
            self.widget_position_cell = cell;
        }
        self.pointer = false;
        self.focus = target;
        self.reveal_focus(controls);
        if let Target::Sidebar(section) = self.focus {
            if self.subpage == Some(Subpage::WeatherLocation) {
                self.weather.cancel_search();
            }
            self.section = section;
            self.subpage = None;
        }
        self.dirty = true;
    }

    /// Remote focus is revealed after layout changes, including hide/reorder.
    /// Pointer paths deliberately do not call this method.
    pub fn reveal_focus(&mut self, controls: &[Control]) -> bool {
        let previous = self.scroll;
        let previous_home = self.home_scroll;
        if let Some(control) = controls.iter().find(|c| c.target == self.focus) {
            if (self.page == Page::Home
                && !self.cinema_home()
                && matches!(self.focus, Target::App(_)))
                || matches!(self.focus, Target::DockApp(_))
            {
                let (left, right) = self.dock_bounds();
                if control.rect.x < left {
                    self.home_scroll += control.rect.x - left;
                } else if control.rect.x + control.rect.w > right {
                    self.home_scroll += control.rect.x + control.rect.w - right;
                }
            }
            if matches!(
                self.focus,
                Target::Nav(_)
                    | Target::Input(_)
                    | Target::SettingsMenu
                    | Target::LumaSettings
                    | Target::Sidebar(_)
            ) {
                self.scroll = 0.;
            } else if control.scrollable
                && !matches!(self.focus, Target::DockApp(_) | Target::AttributionText)
                && self.page != Page::Home
            {
                let top = if self.managing_apps() {
                    self.app_settings_viewport().y + 16.
                } else if matches!(self.focus, Target::Background(_)) {
                    self.backgrounds_viewport().y + 8.
                } else if self.page == Page::Apps {
                    // Remote focus stays below the dock even though cards can draw behind it.
                    self.drawer_grid_top() - 8.
                } else {
                    120.8
                };
                if control.rect.y < top {
                    self.scroll = (self.scroll + control.rect.y - top).max(0.);
                }
                let bottom = self.scroll_bottom();
                if control.rect.y + control.rect.h > bottom {
                    self.scroll += control.rect.y + control.rect.h - bottom;
                }
            }
        }
        if self.page == Page::Home || self.page == Page::Apps {
            self.scroll_favorites(0.);
        }
        if self.scroll != previous || self.home_scroll != previous_home {
            self.dirty = true;
        }
        self.scroll != previous || self.home_scroll != previous_home
    }

    /// Hover and pointer-down must not move the control before pointer-up.
    pub fn pointer_focus(&mut self, target: Target) {
        self.track_library(&target);
        if matches!(self.subpage, Some(Subpage::WidgetPosition(_)))
            && let Target::Choice(cell) = target
        {
            self.widget_position_cell = cell;
        }
        if !self.pointer {
            self.dirty = true;
        }
        self.pointer = true;
        if self.focus == target {
            return;
        }
        if let Target::Sidebar(section) = target {
            if self.subpage == Some(Subpage::WeatherLocation) {
                self.weather.cancel_search();
            }
            if self.section != section || self.subpage.is_some() {
                self.scroll = 0.;
            }
            self.section = section;
            self.subpage = None;
        }
        self.focus = target;
        self.dirty = true;
    }

    pub fn background_count(&self) -> usize {
        self.background_ids().count()
    }

    pub fn cycle_wallpaper(&mut self, now: u64) -> bool {
        let ids: Vec<_> = self
            .background_ids()
            .filter(|id| self.deleting_wallpaper.as_deref() != Some(*id))
            .map(str::to_owned)
            .collect();
        let next = crate::wallpaper_cycle::next(&ids, &self.preferences.background);
        self.preferences.wallpaper_changed = now;
        let Some(id) = next else {
            return false;
        };
        if self.preferences.reduced_motion {
            self.previous_background = None;
        } else {
            self.previous_background = Some((self.preferences.background.clone(), Instant::now()));
            self.background_fade = CYCLE_FADE;
        }
        self.preferences.background = id;
        self.dirty = true;
        true
    }

    pub fn background_id(&self, index: usize) -> Option<&str> {
        self.background_ids().nth(index)
    }

    fn background_ids(&self) -> impl Iterator<Item = &str> {
        BACKGROUNDS
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| {
                *id == self.preferences.background
                    || !self
                        .preferences
                        .deleted_backgrounds
                        .iter()
                        .any(|deleted| deleted == id)
            })
            .chain(self.wallpapers.iter().map(|item| item.id.as_str()))
    }

    pub fn can_delete_background(&self, id: &str) -> bool {
        id != self.preferences.background && self.background_ids().any(|known| known == id)
    }

    fn background_target(&self, id: &str) -> Target {
        Target::Background(
            self.background_ids()
                .position(|known| known == id)
                .unwrap_or(0),
        )
    }

    pub fn wallpaper_deleted(&mut self, id: String, result: Result<(), String>) {
        if self.deleting_wallpaper.as_deref() != Some(&id) {
            return;
        }
        self.deleting_wallpaper = None;
        if let Err(error) = result {
            eprintln!("Luma background deletion: {error}");
            self.notify(self.preferences.language.t("deleteBackgroundError"));
            return;
        }
        self.finish_background_delete(&id);
    }

    fn finish_background_delete(&mut self, id: &str) {
        let index = self
            .background_ids()
            .position(|known| known == id)
            .unwrap_or(0);
        let focused = match self.focus {
            Target::Background(index) => self.background_id(index).map(str::to_owned),
            _ => None,
        };
        self.wallpapers.retain(|item| item.id != id);
        if BACKGROUNDS.iter().any(|(known, _)| *known == id) {
            self.preferences.deleted_backgrounds.push(id.to_owned());
        }
        if matches!(&self.overlay, Some(Overlay::BackgroundOptions { id: current, .. } | Overlay::BackgroundDelete { id: current, .. }) if current == id)
        {
            self.overlay = None;
            self.panel_started = None;
            self.focus = Target::Background(index.min(self.background_count().saturating_sub(1)));
            self.pointer = false;
        } else if let Some(focused) = focused {
            self.focus = self.background_target(&focused);
        }
        self.pressed = None;
        self.notify(self.preferences.language.t("backgroundDeleted"));
    }

    pub fn set_wallpapers(&mut self, wallpapers: Vec<crate::wallpapers::Wallpaper>) {
        // A newly uploaded ID can sort before existing entries. Keep the focused
        // image, rather than moving the pointer's target to a different photograph.
        let focused_id = if let Target::Background(index) = self.focus {
            self.background_id(index).map(str::to_owned)
        } else {
            None
        };
        self.wallpapers = wallpapers;
        if let Some(
            Overlay::BackgroundOptions { id, restore } | Overlay::BackgroundDelete { id, restore },
        ) = &self.overlay
            && !self.background_ids().any(|known| known == id)
        {
            let index = if let Target::Background(index) = restore {
                *index
            } else {
                0
            };
            self.focus = Target::Background(index.min(self.background_count().saturating_sub(1)));
            self.overlay = None;
            self.panel_started = None;
            self.pressed = None;
            self.pointer = false;
        }
        if let Some(id) = focused_id {
            let index = (0..self.background_count())
                .find(|&i| self.background_id(i) == Some(id.as_str()))
                .unwrap_or(0);
            self.focus = Target::Background(index);
        }
        self.dirty = true;
    }

    fn open_widget_catalog(&mut self, cell: usize) {
        self.overlay = Some(Overlay::WidgetCatalog {
            cell,
            restore: self.focus.clone(),
        });
        self.focus = HomeWidget::ALL
            .into_iter()
            .find_map(|kind| self.preferences.available_widget(kind))
            .map_or(Target::CloseDialog, Target::AddWidget);
        self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
    }

    fn section_entry(&self) -> Target {
        match self.section {
            THEMES_SECTION => Target::Theme(
                crate::model::THEMES
                    .iter()
                    .position(|t| t.0 == self.preferences.home_theme)
                    .unwrap_or(0),
            ),
            1 => Target::Background(
                (0..self.background_count())
                    .position(|index| {
                        self.background_id(index) == Some(self.preferences.background.as_str())
                    })
                    .unwrap_or(0),
            ),
            WIDGETS_SECTION => Target::WidgetAdd,
            INPUTS_SECTION => self
                .inventory
                .inputs
                .first()
                .map_or(Target::Setting(3), |input| {
                    Target::InputMode(input.id.clone())
                }),
            APPS_SECTION => self
                .apps()
                .first()
                .map_or(Target::Sidebar(APPS_SECTION), |app| {
                    Target::App(app.id.clone())
                }),
            SYSTEM_SECTION if self.available_update.is_some() => Target::InstallUpdate,
            SYSTEM_SECTION => Target::CheckUpdates,
            _ => Target::Setting(1),
        }
    }

    fn close_subpage(&mut self) {
        if self.subpage == Some(Subpage::WeatherLocation) {
            self.weather.cancel_search();
        }
        self.panel_started = None;
        self.pointer = false;
        self.focus = match self.subpage.take() {
            Some(Subpage::Market(kind)) => {
                Target::WidgetCell(self.preferences.widget_position(kind).cell())
            }
            Some(Subpage::WidgetPosition(widget)) => {
                Target::WidgetCell(self.preferences.widget_position(widget).cell())
            }
            Some(Subpage::Greeting) => {
                Target::WidgetCell(self.preferences.greeting_position.cell())
            }
            Some(Subpage::DateFormat) => {
                self.subpage = Some(Subpage::Greeting);
                Target::DateFormat
            }
            Some(Subpage::Weather) => {
                Target::WidgetCell(self.preferences.widget_position(self.active_weather).cell())
            }
            Some(Subpage::Shortcuts) => Target::Widget(2),
            Some(Subpage::Clock) => Target::Setting(1),
            Some(Subpage::ClockFormat) => {
                self.subpage = Some(Subpage::Clock);
                Target::ClockFormat
            }
            Some(Subpage::TimeFormat) => {
                self.subpage = Some(Subpage::Clock);
                Target::ClockTimeFormat
            }
            Some(Subpage::InputIcons(id)) => {
                self.subpage = Some(Subpage::Input(id));
                Target::InputIcon
            }
            Some(Subpage::Input(id)) => {
                self.section = INPUTS_SECTION;
                Target::InputMode(id)
            }
            Some(Subpage::WeatherLocation) => {
                self.subpage = Some(Subpage::Weather);
                Target::WeatherLocation
            }
            Some(Subpage::Temperature) => {
                self.subpage = Some(Subpage::Weather);
                Target::WeatherTemperature
            }
            Some(Subpage::WeatherStyle) => {
                self.subpage = Some(Subpage::Weather);
                Target::WeatherStyle
            }
            Some(Subpage::WeatherIcons) => {
                self.subpage = Some(Subpage::WeatherStyle);
                Target::WeatherIcons
            }
            Some(Subpage::Attributions) => Target::Attributions,
            Some(Subpage::OnlineWallpapers) => Target::OpenOnlineWallpapers,
            Some(Subpage::Language) => Target::Setting(4),
            Some(Subpage::TextRendering) => Target::Setting(7),
            Some(Subpage::AppSorting) => {
                self.subpage = Some(Subpage::AppDrawer);
                Target::Setting(10)
            }
            Some(Subpage::AppDrawerStyle) => {
                self.subpage = Some(Subpage::AppDrawer);
                Target::Setting(15)
            }
            Some(Subpage::AppDrawer) => Target::Setting(13),
            Some(Subpage::RecentApps) => Target::Setting(12),
            Some(Subpage::IptvSearchSettings) => Target::Setting(21),
            Some(Subpage::MonsServerSync) => Target::Setting(23),
            None => Target::Sidebar(self.section),
        };
        self.scroll = 0.;
        self.dirty = true;
    }

    // In visual order. The optional cancel control only exists during a countdown.
    fn home_actions(&self) -> Vec<Target> {
        let mut row = vec![
            Target::HomeApps,
            Target::Setting(ENERGY_SAVING_SETTING),
            Target::HomeRecents,
            Target::HomeFavorites,
            Target::Setting(SCREEN_OFF_SETTING),
        ];
        if self.screen_off_remaining().is_some() {
            row.push(Target::Setting(SCREEN_OFF_CANCEL_SETTING));
        }
        row
    }

    fn open_home_apps(&mut self) {
        self.open(1);
        self.focus = self.first_content();
    }

    /// Moves focus inside the TMDB detail view: seasons on the left, episodes on the right.
    /// Returns false when the focus is outside the detail view.
    fn tmdb_detail_direction(&mut self, direction: Direction, controls: &[Control]) -> bool {
        let seasons = self.tmdb_detail_seasons.len();
        let episodes = self.tmdb_detail_episodes.len();
        let next = match (self.focus.clone(), direction) {
            (Target::DetailClose, Direction::Down | Direction::Left) if seasons > 0 => {
                Target::TmdbSeason(self.tmdb_detail_season.unwrap_or(0))
            }
            (Target::DetailClose, _) => return true,
            (Target::TmdbDetail { .. }, _) if seasons > 0 => Target::TmdbSeason(0),
            (Target::TmdbSeason(index), Direction::Down) if index + 1 < seasons => {
                Target::TmdbSeason(index + 1)
            }
            (Target::TmdbSeason(index), Direction::Up) if index > 0 => {
                Target::TmdbSeason(index - 1)
            }
            (Target::TmdbSeason(i), Direction::Right) => {
                self.enter_season(i);
                return true;
            }
            (Target::TmdbEpisode(index), Direction::Down) if index + 1 < episodes => {
                Target::TmdbEpisode(index + 1)
            }
            (Target::TmdbEpisode(index), Direction::Up) if index > 0 => {
                Target::TmdbEpisode(index - 1)
            }
            (Target::TmdbEpisode(_), Direction::Left) => match self.tmdb_detail_season {
                Some(season) => Target::TmdbSeason(season),
                None => return true,
            },
            // Edges of the lists stay put; the detail view keeps the focus.
            (Target::TmdbDetail { .. } | Target::TmdbSeason(_) | Target::TmdbEpisode(_), _) => {
                return true;
            }
            _ => return false,
        };
        if let Target::TmdbSeason(i) = next {
            self.preview_season(i);
        }
        self.focus(next, controls);
        true
    }

    pub fn direction(&mut self, direction: Direction, controls: &[Control]) -> Vec<Effect> {
        self.pointer = false;
        self.dirty = true;
        if self.recents_open() {
            return self.recent_direction(direction);
        }
        if self.library_direction(direction) {
            return vec![];
        }
        if self.iptv_search.open && !self.iptv_search.recents {
            use Direction::*;
            use Target::*;
            if matches!(self.overlay, Some(Overlay::Keyboard))
                && self.keyboard_field == TextField::IptvSearch
            {
                let count = self.iptv_search.results.len();
                self.focus = match (&self.focus, direction) {
                    (Key(i), Left) if i % 10 == 0 && count > 0 => {
                        self.iptv_search.last_key = *i;
                        IptvResult(0)
                    }
                    (Key(i), Right) if i % 10 == 9 && count > 0 => {
                        self.iptv_search.last_key = *i;
                        IptvResult(0)
                    }
                    (Key(i), Down) if *i >= 30 && count > 0 => {
                        self.iptv_search.last_key = *i;
                        IptvResult(0)
                    }
                    (IptvResult(_), Left) | (IptvResult(0), Up) => Key(self.iptv_search.last_key),
                    (IptvResult(i), Up) => IptvResult(i - 1),
                    (IptvResult(i), Down) if i + 1 < count => IptvResult(i + 1),
                    (Key(i), Left) if i % 10 > 0 => Key(i - 1),
                    (Key(i), Right) if i % 10 < 9 => Key(i + 1),
                    (Key(i), Up) if *i >= 10 => Key(i - 10),
                    (Key(_), Up) => CloseDialog,
                    (CloseDialog, Down) => Key(9),
                    (Key(i), Down) if *i + 10 < KEYS.len() => Key(i + 10),
                    (Key(_), Down) => Key(KEYS.len() - 1),
                    _ => self.focus.clone(),
                };
                return vec![];
            }
            if self.overlay.is_none() {
                let count = self.iptv_search.results.len();
                self.focus = match (&self.focus, direction) {
                    (UniversalSearch, Right) => IptvProfile,
                    (IptvProfile, Left) => UniversalSearch,
                    (UniversalSearch | IptvProfile, Up) => IptvSearchClose,
                    (IptvSearchClose, Down | Left) => UniversalSearch,
                    (UniversalSearch | IptvProfile, Down) if count > 0 => IptvResult(0),
                    (IptvResult(0), Up) => UniversalSearch,
                    (IptvResult(i), Up) => IptvResult(i - 1),
                    (IptvResult(i), Down) if *i + 1 < count => IptvResult(i + 1),
                    _ => self.focus.clone(),
                };
                return vec![];
            }
        }
        if self.overlay.is_none() && self.tmdb_detail_direction(direction, controls) {
            return vec![];
        }
        if self.overlay.is_none()
            && self.page == Page::Settings
            && self.subpage == Some(Subpage::Attributions)
            && self.focus == Target::AttributionText
        {
            match direction {
                Direction::Up => self.scroll_attributions(controls, -180.),
                Direction::Down => self.scroll_attributions(controls, 180.),
                Direction::Left => self.close_subpage(),
                Direction::Right => {}
            }
            return vec![];
        }
        if self.overlay.is_none()
            && self.page == Page::Settings
            && self.section == WIDGETS_SECTION
            && self.subpage.is_none()
            && let Target::WidgetCell(index) = self.focus
        {
            let target = match direction {
                Direction::Left if index % HOME_GRID_COLUMNS == 0 => {
                    Target::Sidebar(WIDGETS_SECTION)
                }
                Direction::Left => Target::WidgetCell(index - 1),
                Direction::Right if index % HOME_GRID_COLUMNS + 1 < HOME_GRID_COLUMNS => {
                    Target::WidgetCell(index + 1)
                }
                Direction::Up if index >= HOME_GRID_COLUMNS => {
                    Target::WidgetCell(index - HOME_GRID_COLUMNS)
                }
                Direction::Up => {
                    if index % HOME_GRID_COLUMNS == 0 {
                        Target::Widget(2)
                    } else if index % HOME_GRID_COLUMNS == 1 {
                        Target::WidgetReset
                    } else {
                        Target::WidgetAdd
                    }
                }
                Direction::Down if index + HOME_GRID_COLUMNS < HOME_GRID_CELLS => {
                    Target::WidgetCell(index + HOME_GRID_COLUMNS)
                }
                _ => self.focus.clone(),
            };
            self.focus(target, controls);
            return vec![];
        }
        if self.overlay.is_none()
            && self.page == Page::Settings
            && self.section == WIDGETS_SECTION
            && self.subpage.is_none()
            && matches!(
                self.focus,
                Target::WidgetAdd | Target::WidgetReset | Target::Widget(2)
            )
        {
            let target = match direction {
                Direction::Left if self.focus == Target::WidgetAdd => Target::WidgetReset,
                Direction::Left if self.focus == Target::WidgetReset => Target::Widget(2),
                Direction::Left => Target::Sidebar(WIDGETS_SECTION),
                Direction::Right if self.focus == Target::Widget(2) => Target::WidgetReset,
                Direction::Right => Target::WidgetAdd,
                Direction::Up => Target::SettingsMenu,
                Direction::Down => Target::WidgetCell(0),
            };
            self.focus(target, controls);
            return vec![];
        }
        if self.overlay.is_none()
            && matches!(self.subpage, Some(Subpage::WidgetPosition(_)))
            && let Target::Choice(index) = self.focus
        {
            let next = match direction {
                Direction::Left if index % HOME_GRID_COLUMNS > 0 => index - 1,
                Direction::Right if index % HOME_GRID_COLUMNS + 1 < HOME_GRID_COLUMNS => index + 1,
                Direction::Up if index >= HOME_GRID_COLUMNS => index - HOME_GRID_COLUMNS,
                Direction::Down if index + HOME_GRID_COLUMNS < HOME_GRID_CELLS => {
                    index + HOME_GRID_COLUMNS
                }
                _ => index,
            };
            self.focus(Target::Choice(next), controls);
            self.widget_position_cell = next;
            return vec![];
        }
        if matches!(self.overlay, Some(Overlay::Settings)) {
            let targets = [Target::LumaSettings, Target::TvSettings];
            if let Some(index) = targets.iter().position(|target| *target == self.focus) {
                let next = match direction {
                    Direction::Up => index.saturating_sub(1),
                    Direction::Down => (index + 1).min(targets.len() - 1),
                    _ => index,
                };
                self.focus = targets[next].clone();
            }
            return vec![];
        }
        if matches!(self.overlay, Some(Overlay::SystemKeyboard)) {
            // The TV keyboard owns its arrows until Done/Back dismisses it.
            return vec![];
        }
        if matches!(
            self.overlay,
            Some(Overlay::WallpaperUpload | Overlay::TileEditor)
        ) {
            return vec![];
        }
        if let Some(id) = self.moving.clone() {
            let mut ids = self.preferences.favorites(&self.inventory.apps);
            let slots: Vec<_> = ids
                .iter()
                .enumerate()
                .filter_map(|(index, id)| {
                    (!self.preferences.hidden.contains(id)
                        && self.inventory.apps.iter().any(|app| &app.id == id))
                    .then_some(index)
                })
                .collect();
            if let Some(index) = slots.iter().position(|slot| ids[*slot] == id) {
                let next = match direction {
                    Direction::Left => index.saturating_sub(1),
                    Direction::Right => (index + 1).min(slots.len() - 1),
                    _ => index,
                };
                if next != index {
                    ids.swap(slots[index], slots[next]);
                    self.preferences.favorites = Some(ids);
                    self.dirty = true;
                    return vec![Effect::Save];
                }
            }
            return vec![];
        }
        if self.overlay.is_none() {
            if self.cinema_move(direction, controls) {
                return vec![];
            }
            if let Target::Theme(i) = self.focus {
                let target = match direction {
                    Direction::Left if i % 4 == 0 => Target::Sidebar(THEMES_SECTION),
                    Direction::Left => Target::Theme(i - 1),
                    Direction::Right => Target::Theme(
                        (i + 1)
                            .min(crate::model::THEMES.len() - 1)
                            .min((i / 4) * 4 + 3),
                    ),
                    Direction::Up => Target::Theme(i.checked_sub(4).unwrap_or(i)),
                    Direction::Down => Target::Theme(if i < 4 {
                        (i + 4).min(crate::model::THEMES.len() - 1)
                    } else {
                        i
                    }),
                };
                self.focus(target, controls);
                return vec![];
            }
            if self.page == Page::Home && !self.iptv_search.open {
                let nav = Target::Nav(self.media.index());
                let geada = self.preferences.home_theme == "geada";
                let station = self.preferences.home_theme == "estacao";
                let x = controls
                    .iter()
                    .find(|c| c.target == self.focus)
                    .map_or(960., |c| c.rect.center().0);
                let (left, right) = self.dock_bounds();
                let app = || {
                    home_nearest(controls, x, true, |c| {
                        matches!(c.target, Target::App(_))
                            && c.rect.x >= left - 0.1
                            && c.rect.x + c.rect.w <= right + 0.1
                    })
                    .unwrap_or(Target::HomeApps)
                };
                let shelf = || {
                    home_nearest(controls, x, false, |c| {
                        matches!(
                            c.target,
                            Target::TmdbCard(..)
                                | Target::NovidadeCategory(_)
                                | Target::RefreshNovidades
                        )
                    })
                };
                let dest = match (&self.focus, direction) {
                    (Target::Nav(i), Direction::Up) if station => Some(if *i == 0 {
                        self.first_input_target()
                    } else {
                        Target::Nav(i - 1)
                    }),
                    (Target::Nav(i), Direction::Down) if station => {
                        Some(if i + 1 < MediaTab::ALL.len() {
                            Target::Nav(i + 1)
                        } else {
                            app()
                        })
                    }
                    (Target::Nav(_), Direction::Right) if station => {
                        Some(shelf().unwrap_or_else(app))
                    }
                    (Target::Nav(_), Direction::Left) if station => Some(self.first_input_target()),
                    (Target::TmdbCard(_, 0) | Target::App(_), Direction::Left)
                        if station
                            && (matches!(self.focus, Target::TmdbCard(..))
                                || self
                                    .apps()
                                    .first()
                                    .is_some_and(|a| self.focus == Target::App(a.id.clone()))) =>
                    {
                        Some(nav)
                    }
                    (
                        Target::Nav(_) | Target::Input(_) | Target::UniversalSearch,
                        Direction::Down,
                    ) if geada => Some(app()),
                    (Target::SettingsMenu, Direction::Down) if geada => {
                        Some(Target::Setting(ENERGY_SAVING_SETTING))
                    }
                    (Target::App(_) | Target::HomeApps, Direction::Up) if geada => Some(
                        if controls
                            .iter()
                            .any(|c| c.target == Target::WeatherConfigure)
                        {
                            Target::WeatherConfigure
                        } else {
                            nav
                        },
                    ),
                    (Target::App(_) | Target::HomeApps, Direction::Down) if geada => {
                        if let Some(t) = shelf() {
                            Some(t)
                        } else {
                            self.open_home_apps();
                            return vec![];
                        }
                    }
                    (Target::TmdbCard(..), Direction::Up) if geada => {
                        let top = controls
                            .iter()
                            .find(|c| c.target == self.focus)
                            .map_or(0., |c| c.rect.y);
                        Some(
                            home_nearest(controls, x, true, |c| {
                                matches!(c.target, Target::TmdbCard(..)) && c.rect.y < top - 1.
                            })
                            .unwrap_or_else(app),
                        )
                    }
                    (Target::RefreshNovidades | Target::NovidadeCategory(_), Direction::Up)
                        if geada =>
                    {
                        Some(app())
                    }
                    (Target::NovidadeCard(_), Direction::Down) if geada => {
                        self.open_home_apps();
                        return vec![];
                    }
                    _ => None,
                };
                if let Some(t) = dest {
                    self.focus(t, controls);
                    return vec![];
                }
            }
            if self.page == Page::Home
                && !self.iptv_search.open
                && !matches!(self.focus, Target::App(_))
                && let Some(i) = self.home_actions().iter().position(|t| *t == self.focus)
            {
                let actions = self.home_actions();
                let target = match direction {
                    Direction::Left if i > 0 && self.preferences.home_theme == "geada" => {
                        Target::HomeApps
                    }
                    Direction::Up if i == 1 && self.preferences.home_theme == "geada" => {
                        Target::SettingsMenu
                    }
                    Direction::Up if i > 1 && self.preferences.home_theme == "geada" => {
                        actions[i - 1].clone()
                    }
                    Direction::Down if i > 0 && self.preferences.home_theme == "geada" => {
                        actions.get(i + 1).cloned().unwrap_or(Target::HomeApps)
                    }
                    Direction::Left if i == 0 => self
                        .dock_apps()
                        .last()
                        .map(|a| Target::App(a.id.clone()))
                        .unwrap_or(Target::HomeApps),
                    Direction::Left => actions[i - 1].clone(),
                    Direction::Right => actions[(i + 1).min(actions.len() - 1)].clone(),
                    Direction::Down => {
                        self.open_home_apps();
                        return vec![];
                    }
                    Direction::Up => home_nearest(controls, 960., true, |c| {
                        matches!(c.target, Target::TmdbCard(..) | Target::NovidadeCard(..))
                    })
                    .unwrap_or(Target::Nav(self.media.index())),
                };
                self.focus(target, controls);
                return vec![];
            }
            // Home: Down from the top Nav bar on Novidades goes directly to the category pills
            // (or Refresh button if no categories yet), making navigation 100% fluid without needing Search.
            if self.page == Page::Home
                && self.media == MediaTab::Novidades
                && matches!(self.focus, Target::Nav(_))
                && matches!(direction, Direction::Down)
            {
                let target = if !self.novidades_categories().is_empty() {
                    let idx = self
                        .novidades_category_idx
                        .min(self.novidades_categories().len() - 1);
                    Target::NovidadeCategory(idx)
                } else {
                    Target::RefreshNovidades
                };
                self.focus(target, controls);
                return vec![];
            }
            if self.page == Page::Home && self.focus == Target::RefreshNovidades {
                match direction {
                    Direction::Up => {
                        self.focus(Target::Nav(MediaTab::Novidades.index()), controls);
                        return vec![];
                    }
                    Direction::Down | Direction::Left => {
                        if !self.novidades_categories().is_empty() {
                            let idx = self
                                .novidades_category_idx
                                .min(self.novidades_categories().len() - 1);
                            self.focus(Target::NovidadeCategory(idx), controls);
                            return vec![];
                        }
                    }
                    Direction::Right => {}
                }
            }
            // Home: Up from a dock app goes to the rail card above it, nearest to the app.
            if self.page == Page::Home
                && matches!(direction, Direction::Up)
                && matches!(self.focus, Target::App(_))
                && let Some(current) = controls.iter().find(|c| c.target == self.focus)
            {
                let (x, top) = (current.rect.center().0, current.rect.y);
                if let Some(card) = home_nearest(controls, x, true, |c| {
                    matches!(c.target, Target::TmdbCard(..) | Target::NovidadeCard(..))
                        && c.rect.y + c.rect.h <= top + 1.
                }) {
                    self.focus(card, controls);
                    return vec![];
                }
            }
            if self.page == Page::Apps
                && let Target::DockApp(id) = &self.focus
            {
                let apps = self.dock_apps();
                if let Some(index) = apps.iter().position(|app| &app.id == id) {
                    let target = match direction {
                        Direction::Up => {
                            if index < 3 {
                                self.first_input_target()
                            } else {
                                Target::SettingsMenu
                            }
                        }
                        Direction::Down => self
                            .apps()
                            .get(index.min(self.apps().len().saturating_sub(1)))
                            .map_or_else(|| self.focus.clone(), |app| Target::App(app.id.clone())),
                        Direction::Left => {
                            Target::DockApp(apps[(index + apps.len() - 1) % apps.len()].id.clone())
                        }
                        Direction::Right => {
                            Target::DockApp(apps[(index + 1) % apps.len()].id.clone())
                        }
                    };
                    if matches!(direction, Direction::Up) {
                        self.open(0);
                    }
                    self.focus(target, controls);
                    return vec![];
                }
            }
            if matches!(self.focus, Target::Input(_) | Target::SettingsMenu) {
                let mut targets: Vec<_> = self
                    .inventory
                    .inputs
                    .iter()
                    .filter(|input| self.preferences.input_visible(input))
                    .map(|input| Target::Input(input.id.clone()))
                    .collect();
                // Header order, left to right: inputs, content tabs, search, clock.
                targets.extend((0..MediaTab::ALL.len()).map(Target::Nav));
                targets.push(Target::UniversalSearch);
                targets.push(Target::SettingsMenu);
                let index = targets
                    .iter()
                    .position(|target| *target == self.focus)
                    .unwrap_or(0);
                match direction {
                    Direction::Left => {
                        self.focus(targets[index.saturating_sub(1)].clone(), controls)
                    }
                    Direction::Right => self.focus(
                        targets[(index + 1).min(targets.len() - 1)].clone(),
                        controls,
                    ),
                    Direction::Down if self.page == Page::Home && self.dock_apps().is_empty() => {
                        self.open(1);
                        self.focus = self.first_content();
                    }
                    Direction::Down => {
                        let target = if self.page == Page::Home
                            && self.preferences.weather_visible()
                            && self.preferences.weather_location.is_none()
                        {
                            Target::WeatherConfigure
                        } else if let Some(card) = self.home_header_card(controls) {
                            card
                        } else {
                            self.first_content()
                        };
                        self.focus(target, controls);
                    }
                    Direction::Up => {}
                }
                return vec![];
            }
            if self.managing_apps()
                && let Target::App(id) = &self.focus
            {
                let apps = self.apps();
                if let Some(index) = apps.iter().position(|app| &app.id == id) {
                    let target = match direction {
                        Direction::Left if index % 3 == 0 => Target::Sidebar(APPS_SECTION),
                        Direction::Left => Target::App(apps[index - 1].id.clone()),
                        Direction::Up if index < 3 => Target::SettingsMenu,
                        Direction::Up => Target::App(apps[index - 3].id.clone()),
                        Direction::Down if (index / 3 + 1) * 3 < apps.len() => {
                            Target::App(apps[(index + 3).min(apps.len() - 1)].id.clone())
                        }
                        Direction::Right => {
                            Target::App(apps[(index + 1).min(apps.len() - 1)].id.clone())
                        }
                        _ => return vec![],
                    };
                    self.focus(target, controls);
                    return vec![];
                }
            }
            if self.page == Page::Home && self.focus == Target::WeatherConfigure {
                match direction {
                    Direction::Down
                        if self.focus == Target::WeatherConfigure
                            && !self.dock_apps().is_empty() =>
                    {
                        self.focus(self.first_content(), controls)
                    }
                    Direction::Down => {
                        self.open(1);
                        self.focus = self.first_content();
                    }
                    Direction::Up => self.focus(self.first_input_target(), controls),
                    _ => {}
                }
                return vec![];
            }
            if self.page == Page::Home
                && let Target::App(id) = &self.focus
            {
                let apps = self.apps();
                if let Some(index) = apps.iter().position(|app| &app.id == id) {
                    match direction {
                        Direction::Left | Direction::Right => {
                            if matches!(direction, Direction::Right) && index + 1 == apps.len() {
                                self.focus(Target::HomeApps, controls);
                                return vec![];
                            }
                            let next = if matches!(direction, Direction::Left) {
                                index.saturating_sub(1)
                            } else {
                                (index + 1) % apps.len()
                            };
                            let id = apps[next].id.clone();
                            self.focus(Target::App(id), controls);
                        }
                        Direction::Up => self.focus(
                            if index < 3 {
                                self.first_input_target()
                            } else {
                                Target::SettingsMenu
                            },
                            controls,
                        ),
                        Direction::Down => {
                            self.focus(Target::Setting(ENERGY_SAVING_SETTING), controls);
                        }
                    }
                    return vec![];
                }
            }
            if self.page == Page::Home
                && let Target::NovidadeCategory(idx) = self.focus
            {
                let count = self.novidades_categories().len();
                if count > 0 {
                    match direction {
                        Direction::Left => {
                            let prev = if idx == 0 { count - 1 } else { idx - 1 };
                            self.novidades_category_idx = prev;
                            self.novidades_scroll = 0;
                            self.focus(Target::NovidadeCategory(prev), controls);
                            return vec![];
                        }
                        Direction::Right => {
                            let next = (idx + 1) % count;
                            self.novidades_category_idx = next;
                            self.novidades_scroll = 0;
                            self.focus(Target::NovidadeCategory(next), controls);
                            return vec![];
                        }
                        Direction::Up => {
                            self.focus(Target::Nav(MediaTab::Novidades.index()), controls);
                            return vec![];
                        }
                        Direction::Down => {
                            if !self.novidades_window_items().is_empty() {
                                self.focus(Target::NovidadeCard(0), controls);
                                return vec![];
                            }
                        }
                    }
                }
            }
            if self.page == Page::Home
                && let Target::NovidadeCard(slot) = self.focus
            {
                let total = self.novidades_category_items().len();
                let visible_count = self.novidades_window_items().len();
                if visible_count > 0 {
                    match direction {
                        Direction::Left => {
                            if slot > 0 {
                                self.focus(Target::NovidadeCard(slot - 1), controls);
                            } else if self.novidades_scroll > 0 {
                                self.novidades_scroll -= 1;
                                self.dirty = true;
                            }
                            return vec![];
                        }
                        Direction::Right => {
                            if slot + 1 < visible_count {
                                self.focus(Target::NovidadeCard(slot + 1), controls);
                            } else if self.novidades_scroll + visible_count < total {
                                self.novidades_scroll += 1;
                                self.dirty = true;
                            }
                            return vec![];
                        }
                        Direction::Up => {
                            self.focus(
                                Target::NovidadeCategory(self.novidades_category_idx),
                                controls,
                            );
                            return vec![];
                        }
                        Direction::Down => {}
                    }
                }
            }
            if self.page == Page::Home
                && let Target::TmdbCard(section, slot) = self.focus
            {
                let section_enum = crate::tmdb::TmdbSection::ALL.get(section).copied();
                let cards = section_enum.map(|s| self.tmdb_cards(s)).unwrap_or_default();
                let count = cards.len();
                if count > 0 {
                    match direction {
                        Direction::Left => {
                            let prev = if slot == 0 { count - 1 } else { slot - 1 };
                            self.focus(Target::TmdbCard(section, prev), controls);
                        }
                        Direction::Right => {
                            let next = (slot + 1) % count;
                            self.focus(Target::TmdbCard(section, next), controls);
                        }
                        Direction::Up => {
                            // The rail above, else the header tab of the content on screen.
                            let above =
                                controls
                                    .iter()
                                    .find(|c| c.target == self.focus)
                                    .and_then(|c| {
                                        home_nearest(controls, c.rect.center().0, true, |other| {
                                            matches!(other.target, Target::TmdbCard(..))
                                                && other.rect.y + other.rect.h <= c.rect.y + 1.
                                        })
                                    });
                            self.focus(above.unwrap_or(Target::Nav(self.page_index())), controls);
                        }
                        Direction::Down => {
                            // The rail below, else the dock app under the card.
                            let below =
                                controls
                                    .iter()
                                    .find(|c| c.target == self.focus)
                                    .and_then(|c| {
                                        let bottom = c.rect.y + c.rect.h;
                                        let x = c.rect.center().0;
                                        home_nearest(controls, x, false, |other| {
                                            matches!(other.target, Target::TmdbCard(..))
                                                && other.rect.y >= bottom - 1.
                                        })
                                        .or_else(|| {
                                            home_nearest(controls, x, false, |other| {
                                                matches!(other.target, Target::App(_))
                                                    && other.rect.y >= bottom - 1.
                                            })
                                        })
                                    });
                            match below {
                                Some(target) => self.focus(target, controls),
                                None => {
                                    self.open(1);
                                    self.focus = self.first_content();
                                }
                            }
                        }
                    }
                    return vec![];
                }
            }
            let setting_rows: Option<&[Target]> = match self.subpage {
                Some(Subpage::Market(kind)) if kind.kind() == HomeWidget::Crypto => {
                    Some(&[Target::MarketSymbol(kind), Target::MarketCurrency])
                }
                Some(Subpage::Market(kind)) => Some(&[Target::MarketSymbol(kind)]),
                Some(Subpage::Greeting) => Some(&[
                    Target::DateToggle,
                    Target::DateFormat,
                    Target::GreetingName,
                    Target::GreetingNameReset,
                ]),
                Some(Subpage::Weather) => Some(&[
                    Target::WeatherLocation,
                    Target::WeatherTemperature,
                    Target::WeatherStyle,
                    Target::WeatherSize,
                ]),
                Some(Subpage::WeatherStyle) => Some(&[
                    Target::WeatherShowLocation,
                    Target::WeatherShowIcon,
                    Target::WeatherIcons,
                    Target::Choice(0),
                    Target::Choice(1),
                    Target::Choice(2),
                ]),
                Some(Subpage::Clock) => Some(&[Target::ClockFormat, Target::ClockTimeFormat]),
                Some(Subpage::IptvSearchSettings) => Some(&[
                    Target::IptvServer,
                    Target::IptvUsername,
                    Target::IptvPassword,
                ]),
                Some(Subpage::MonsServerSync) => Some(&[
                    Target::MonsServerToggle,
                    Target::MonsServerPairCode,
                    Target::MonsServerSyncNow,
                    Target::MonsServerDevices,
                    Target::MonsServerDiagnostics,
                    Target::MonsServerUnlink,
                ]),
                _ => None,
            };
            if let Some(rows) = setting_rows
                && let Some(index) = rows.iter().position(|target| *target == self.focus)
            {
                match direction {
                    Direction::Left => self.close_subpage(),
                    Direction::Up => self.focus(
                        if index == 0 {
                            Target::SettingsMenu
                        } else {
                            rows[index - 1].clone()
                        },
                        controls,
                    ),
                    Direction::Down if index + 1 < rows.len() => {
                        self.focus(rows[index + 1].clone(), controls)
                    }
                    Direction::Right
                        if matches!(
                            self.focus,
                            Target::ClockFormat
                                | Target::ClockTimeFormat
                                | Target::DateFormat
                                | Target::GreetingName
                                | Target::WeatherLocation
                                | Target::WeatherTemperature
                                | Target::WeatherStyle
                                | Target::WeatherIcons
                                | Target::MarketSymbol(_)
                                | Target::MoveWidget(_)
                        ) =>
                    {
                        return self.activate();
                    }
                    _ => {}
                }
                return vec![];
            }
            if let Target::Choice(index) = self.focus {
                let count = match self.subpage {
                    Some(
                        Subpage::ClockFormat
                        | Subpage::TimeFormat
                        | Subpage::Temperature
                        | Subpage::TextRendering
                        | Subpage::AppSorting
                        | Subpage::AppDrawerStyle,
                    ) => 2,
                    Some(Subpage::RecentApps) => crate::model::RecentAppsBehavior::ALL.len(),
                    Some(Subpage::WeatherIcons) => crate::model::WeatherIconStyle::ALL.len(),
                    Some(Subpage::InputIcons(_)) => crate::model::INPUT_ICONS.len() + 1,
                    Some(Subpage::Language) => Language::ALL.len(),
                    Some(Subpage::DateFormat) => crate::model::DateFormat::ALL.len(),
                    _ => 3,
                };
                match direction {
                    Direction::Left => self.close_subpage(),
                    Direction::Up => self.focus(
                        if index == 0 {
                            Target::SettingsMenu
                        } else {
                            Target::Choice(index - 1)
                        },
                        controls,
                    ),
                    Direction::Down
                        if index + 1 == count
                            && matches!(self.subpage, Some(Subpage::Input(_))) =>
                    {
                        self.focus(Target::InputRename, controls)
                    }
                    Direction::Down => self.focus(Target::Choice((index + 1) % count), controls),
                    Direction::Right => {}
                }
                return vec![];
            }
            if matches!(
                self.focus,
                Target::InputRename | Target::InputNameReset | Target::InputIcon
            ) {
                let mut rows = vec![Target::InputRename];
                if controls.iter().any(|c| c.target == Target::InputNameReset) {
                    rows.push(Target::InputNameReset);
                }
                rows.push(Target::InputIcon);
                let index = rows
                    .iter()
                    .position(|target| *target == self.focus)
                    .unwrap();
                match direction {
                    Direction::Left => self.close_subpage(),
                    Direction::Up => self.focus(
                        if index == 0 {
                            Target::Choice(2)
                        } else {
                            rows[index - 1].clone()
                        },
                        controls,
                    ),
                    Direction::Down if index + 1 < rows.len() => {
                        self.focus(rows[index + 1].clone(), controls)
                    }
                    Direction::Right if self.focus == Target::InputIcon => return self.activate(),
                    _ => {}
                }
                return vec![];
            }
            if let Target::Sidebar(index) = self.focus {
                let position = SETTINGS_ORDER
                    .iter()
                    .position(|section| *section == index)
                    .unwrap_or(0);
                match direction {
                    Direction::Right => {
                        let entry = if self.section == 1 {
                            Target::UploadWallpaper
                        } else {
                            self.section_entry()
                        };
                        self.focus(entry, controls);
                    }
                    Direction::Up => self.focus(
                        if position == 0 {
                            Target::SettingsMenu
                        } else {
                            Target::Sidebar(SETTINGS_ORDER[position - 1])
                        },
                        controls,
                    ),
                    Direction::Down => self.focus(
                        Target::Sidebar(SETTINGS_ORDER[(position + 1) % SECTION_COUNT]),
                        controls,
                    ),
                    Direction::Left => {}
                }
                return vec![];
            }
            if (matches!(
                self.focus,
                Target::TileEditor
                    | Target::Tile(_)
                    | Target::InputMode(_)
                    | Target::WeatherLocation
                    | Target::WeatherTemperature
                    | Target::WeatherStyle
                    | Target::Widget(_)
                    | Target::MoveWidget(_)
            ) || (self.focus == Target::Setting(3)
                && self.section == INPUTS_SECTION
                && self.subpage.is_none()))
                && matches!(direction, Direction::Left)
            {
                self.close_subpage();
                return vec![];
            }
            if matches!(
                self.focus,
                Target::Setting(0 | 1 | 4 | 7 | 10 | 13 | 15)
                    | Target::Widget(_)
                    | Target::MoveWidget(_)
                    | Target::InputMode(_)
                    | Target::WeatherLocation
                    | Target::WeatherTemperature
                    | Target::WeatherStyle
                    | Target::Attributions
            ) && matches!(direction, Direction::Right)
            {
                return self.activate();
            }
            if self.subpage == Some(Subpage::AppDrawer)
                && matches!(self.focus, Target::Setting(_))
                && matches!(direction, Direction::Left)
            {
                self.close_subpage();
                return vec![];
            }
            if matches!(self.focus, Target::Setting(n) if n != crate::state::ENERGY_SAVING_SETTING && n != crate::state::SCREEN_OFF_SETTING && n != crate::state::SCREEN_OFF_CANCEL_SETTING)
                && matches!(direction, Direction::Right)
            {
                return vec![];
            }
            if let Target::InputMode(id) = &self.focus
                && matches!(direction, Direction::Up)
                && self
                    .inventory
                    .inputs
                    .first()
                    .is_some_and(|input| &input.id == id)
            {
                self.focus(Target::SettingsMenu, controls);
                return vec![];
            }
            if self.focus == Target::Setting(1) && matches!(direction, Direction::Up) {
                self.focus(Target::SettingsMenu, controls);
                return vec![];
            }
            if matches!(
                self.focus,
                Target::WeatherQuery | Target::WeatherSearch | Target::WeatherClear
            ) {
                match direction {
                    Direction::Left => {
                        self.close_subpage();
                        return vec![];
                    }
                    Direction::Up => {
                        self.focus(
                            if self
                                .preferences
                                .weather_settings(self.active_weather)
                                .location
                                .is_some()
                                && self.focus != Target::WeatherClear
                            {
                                Target::WeatherClear
                            } else {
                                Target::SettingsMenu
                            },
                            controls,
                        );
                        return vec![];
                    }
                    Direction::Down => {
                        let target = if self.focus == Target::WeatherClear {
                            Some(Target::WeatherQuery)
                        } else if !self.weather.results.is_empty() {
                            Some(Target::WeatherResult(0))
                        } else if self.focus == Target::WeatherQuery {
                            Some(Target::WeatherSearch)
                        } else {
                            None
                        };
                        if let Some(target) = target {
                            self.focus(target, controls);
                        }
                        return vec![];
                    }
                    _ => {}
                }
            }
            if let Target::WeatherResult(index) = self.focus {
                match direction {
                    Direction::Left => self.close_subpage(),
                    Direction::Up => self.focus(
                        if index == 0 {
                            Target::WeatherQuery
                        } else {
                            Target::WeatherResult(index - 1)
                        },
                        controls,
                    ),
                    Direction::Down if index + 1 < self.weather.results.len() => {
                        self.focus(Target::WeatherResult(index + 1), controls)
                    }
                    _ => {}
                }
                return vec![];
            }
            if self.page == Page::Apps
                && let Target::App(id) = &self.focus
            {
                let apps = self.apps();
                if let Some(index) = apps.iter().position(|app| &app.id == id) {
                    // A preceding row may be above the visible scroll region.
                    // Its grid index still defines the route; reveal_focus then
                    // scrolls it into view, without letting the fixed nav steal Up.
                    let next = match direction {
                        Direction::Left => Some(Target::App(
                            apps[(index + apps.len() - 1) % apps.len()].id.clone(),
                        )),
                        Direction::Right => {
                            Some(Target::App(apps[(index + 1) % apps.len()].id.clone()))
                        }
                        Direction::Up if index < APPS_COLUMNS => {
                            let target = self
                                .dock_apps()
                                .get(index.min(self.dock_apps().len().saturating_sub(1)))
                                .map_or(
                                    if index < 3 {
                                        self.first_input_target()
                                    } else {
                                        Target::SettingsMenu
                                    },
                                    |app| Target::App(app.id.clone()),
                                );
                            // Reaching the favorites row returns to Home immediately,
                            // preserving the selected column instead of requiring another Up.
                            self.open(0);
                            Some(target)
                        }
                        Direction::Up => Some(Target::App(apps[index - APPS_COLUMNS].id.clone())),
                        Direction::Down
                            if (index / APPS_COLUMNS + 1) * APPS_COLUMNS < apps.len() =>
                        {
                            Some(Target::App(
                                apps[(index + APPS_COLUMNS).min(apps.len() - 1)].id.clone(),
                            ))
                        }
                        _ => None,
                    };
                    if let Some(next) = next {
                        self.focus(next, controls);
                    }
                    return vec![];
                }
            }
            if let Target::Background(index) = self.focus {
                match direction {
                    Direction::Right if index + 1 < self.background_count() => {
                        self.focus(Target::Background(index + 1), controls);
                        return vec![];
                    }
                    Direction::Right => return vec![],
                    Direction::Left if index % 3 != 0 => {
                        self.focus(Target::Background(index - 1), controls);
                        return vec![];
                    }
                    Direction::Up => {
                        self.focus(
                            if index == 2 {
                                Target::WallpaperCycle
                            } else if index == 1 {
                                Target::WallpaperGradient
                            } else if index == 0 {
                                Target::OpenOnlineWallpapers
                            } else if index < 3 {
                                Target::UploadWallpaper
                            } else {
                                Target::Background(index - 3)
                            },
                            controls,
                        );
                        return vec![];
                    }
                    Direction::Down => {
                        if (index / 3 + 1) * 3 < self.background_count() {
                            self.focus(
                                Target::Background((index + 3).min(self.background_count() - 1)),
                                controls,
                            );
                        }
                        return vec![];
                    }
                    _ => {}
                }
            }
            if self.focus == Target::UploadWallpaper {
                match direction {
                    Direction::Down => self.focus(Target::OpenOnlineWallpapers, controls),
                    Direction::Up => self.focus(Target::SettingsMenu, controls),
                    Direction::Left => self.focus(Target::Sidebar(1), controls),
                    Direction::Right => self.focus(Target::WallpaperGradient, controls),
                }
                return vec![];
            }
            if self.focus == Target::OpenOnlineWallpapers {
                match direction {
                    Direction::Up => self.focus(Target::UploadWallpaper, controls),
                    Direction::Down => self.focus(Target::Background(0), controls),
                    Direction::Left => self.focus(Target::Sidebar(1), controls),
                    Direction::Right => self.focus(Target::WallpaperGradient, controls),
                }
                return vec![];
            }
            if self.focus == Target::WallpaperGradient {
                match direction {
                    Direction::Right => self.focus(Target::WallpaperCycle, controls),
                    Direction::Left => self.focus(Target::UploadWallpaper, controls),
                    Direction::Up => self.focus(Target::SettingsMenu, controls),
                    Direction::Down => self.focus(
                        Target::Background(1.min(self.background_count().saturating_sub(1))),
                        controls,
                    ),
                }
                return vec![];
            }
            if self.focus == Target::WallpaperCycle {
                match direction {
                    Direction::Right => {}
                    Direction::Left => self.focus(Target::WallpaperGradient, controls),
                    Direction::Up => self.focus(Target::SettingsMenu, controls),
                    Direction::Down => self.focus(
                        Target::Background(2.min(self.background_count().saturating_sub(1))),
                        controls,
                    ),
                }
                return vec![];
            }
            if matches!(self.focus, Target::Nav(_)) && matches!(direction, Direction::Down) {
                if self.page == Page::Settings {
                    self.subpage = None;
                    self.section = 0;
                }
                // Home: straight down from a content tab lands on the rail under it.
                if let Some(card) = self.home_header_card(controls) {
                    self.focus(card, controls);
                    return vec![];
                }
                self.focus(self.first_content(), controls);
                return vec![];
            }
            // Explicit grid & tab navigation inside OnlineWallpapers so scrolling up/down
            // never gets blocked by the y < 150 header filter or clipped off-screen cards.
            if self.page == Page::Settings && self.subpage == Some(Subpage::OnlineWallpapers) {
                let count = match self.online_wp_tab {
                    crate::online_wallpapers::GalleryTab::Explore => {
                        self.online_wp_items.len().min(12)
                    }
                    crate::online_wallpapers::GalleryTab::MyWallpapers => {
                        self.online_wp_saved.len().min(12)
                    }
                };
                match self.focus {
                    Target::OnlineWallpaperCard(index) => {
                        let next_target = match direction {
                            Direction::Left => {
                                if index % 3 > 0 {
                                    Some(Target::OnlineWallpaperCard(index - 1))
                                } else {
                                    self.close_subpage();
                                    return vec![];
                                }
                            }
                            Direction::Right => {
                                if index % 3 < 2 && index + 1 < count {
                                    Some(Target::OnlineWallpaperCard(index + 1))
                                } else {
                                    None
                                }
                            }
                            Direction::Down => {
                                if index + 3 < count {
                                    Some(Target::OnlineWallpaperCard(index + 3))
                                } else if count > 0 && (index / 3) < ((count - 1) / 3) {
                                    Some(Target::OnlineWallpaperCard(count - 1))
                                } else {
                                    None
                                }
                            }
                            Direction::Up => {
                                if index >= 3 {
                                    Some(Target::OnlineWallpaperCard(index - 3))
                                } else {
                                    self.scroll = 0.;
                                    Some(match self.online_wp_tab {
                                        crate::online_wallpapers::GalleryTab::Explore => {
                                            let cat_idx =
                                                crate::online_wallpapers::WallpaperCategory::ALL
                                                    .iter()
                                                    .position(|c| *c == self.online_wp_category)
                                                    .unwrap_or(0);
                                            Target::WallpaperCategory(cat_idx)
                                        }
                                        crate::online_wallpapers::GalleryTab::MyWallpapers => {
                                            Target::WallpaperGalleryTab(1)
                                        }
                                    })
                                }
                            }
                        };
                        if let Some(target) = next_target {
                            if let Target::OnlineWallpaperCard(next_idx) = target {
                                let row = next_idx / 3;
                                self.scroll = if row <= 1 {
                                    0.
                                } else {
                                    (row - 1) as f32 * 222.
                                };
                            }
                            self.focus = target;
                            self.dirty = true;
                        }
                        return vec![];
                    }
                    Target::WallpaperCategory(idx) => {
                        let total = crate::online_wallpapers::WallpaperCategory::ALL.len();
                        match direction {
                            Direction::Left => {
                                if idx > 0 {
                                    self.focus = Target::WallpaperCategory(idx - 1);
                                } else {
                                    self.close_subpage();
                                }
                            }
                            Direction::Right => {
                                if idx + 1 < total {
                                    self.focus = Target::WallpaperCategory(idx + 1);
                                }
                            }
                            Direction::Up => {
                                self.scroll = 0.;
                                self.focus = Target::WallpaperGalleryTab(0);
                            }
                            Direction::Down => {
                                if count > 0 {
                                    self.scroll = 0.;
                                    self.focus = Target::OnlineWallpaperCard(0);
                                }
                            }
                        }
                        self.dirty = true;
                        return vec![];
                    }
                    Target::WallpaperGalleryTab(idx) => {
                        match direction {
                            Direction::Left => {
                                if idx > 0 {
                                    self.focus = Target::WallpaperGalleryTab(0);
                                } else {
                                    self.close_subpage();
                                }
                            }
                            Direction::Right => {
                                if idx == 0 {
                                    self.focus = Target::WallpaperGalleryTab(1);
                                } else {
                                    self.focus = Target::RestoreDefaultWallpaper;
                                }
                            }
                            Direction::Up => {}
                            Direction::Down => {
                                self.scroll = 0.;
                                if self.online_wp_tab
                                    == crate::online_wallpapers::GalleryTab::Explore
                                {
                                    let cat_idx = crate::online_wallpapers::WallpaperCategory::ALL
                                        .iter()
                                        .position(|c| *c == self.online_wp_category)
                                        .unwrap_or(0);
                                    self.focus = Target::WallpaperCategory(cat_idx);
                                } else if count > 0 {
                                    self.focus = Target::OnlineWallpaperCard(0);
                                }
                            }
                        }
                        self.dirty = true;
                        return vec![];
                    }
                    Target::RestoreDefaultWallpaper => {
                        match direction {
                            Direction::Left => {
                                self.focus = Target::WallpaperGalleryTab(1);
                            }
                            Direction::Down => {
                                self.scroll = 0.;
                                if self.online_wp_tab
                                    == crate::online_wallpapers::GalleryTab::Explore
                                {
                                    let cat_idx = crate::online_wallpapers::WallpaperCategory::ALL
                                        .iter()
                                        .position(|c| *c == self.online_wp_category)
                                        .unwrap_or(0);
                                    self.focus = Target::WallpaperCategory(cat_idx);
                                } else if count > 0 {
                                    self.focus = Target::OnlineWallpaperCard(0);
                                }
                            }
                            Direction::Right | Direction::Up => {}
                        }
                        self.dirty = true;
                        return vec![];
                    }
                    _ => {}
                }
            }
            if self.page == Page::Settings
                && matches!(direction, Direction::Left)
                && !matches!(
                    self.focus,
                    Target::Nav(_)
                        | Target::UniversalSearch
                        | Target::Sidebar(_)
                        | Target::TvSettings
                        | Target::RestoreDefaultWallpaper
                        | Target::DeleteSavedWallpaper(_)
                )
            {
                if let Target::Background(index) = self.focus {
                    if index % 3 != 0 { /* left follows gallery order */
                    } else {
                        self.focus(Target::Sidebar(self.section), controls);
                        return vec![];
                    }
                } else if let Target::OnlineWallpaperCard(index) = self.focus {
                    if index % 3 != 0 { /* left follows online wallpaper grid */
                    } else {
                        self.close_subpage();
                        return vec![];
                    }
                } else if let Target::WallpaperCategory(index) = self.focus {
                    if index > 0 { /* left moves to previous category chip */
                    } else {
                        self.close_subpage();
                        return vec![];
                    }
                } else if let Target::WallpaperGalleryTab(index) = self.focus {
                    if index > 0 { /* left moves to Explorar tab */
                    } else {
                        self.close_subpage();
                        return vec![];
                    }
                } else {
                    self.focus(Target::Sidebar(self.section), controls);
                    return vec![];
                }
            }
        }
        let Some(current) = controls.iter().find(|c| c.target == self.focus) else {
            self.focus(self.first_content(), controls);
            return vec![];
        };
        let (x, y) = current.rect.center();
        let (left, right) = self.dock_bounds();
        let next = controls
            .iter()
            .filter(|candidate| candidate.target != self.focus)
            .filter(|candidate| {
                self.page != Page::Home
                    || !matches!(candidate.target, Target::App(_))
                    || (candidate.rect.x >= left - 0.1
                        && candidate.rect.x + candidate.rect.w <= right + 0.1)
            })
            .filter_map(|candidate| {
                // Header controls never steal an Up route from the active tab.
                if self.overlay.is_none()
                    && matches!(direction, Direction::Up)
                    && candidate.rect.y < 150.
                    && candidate.target != Target::Nav(self.page_index())
                {
                    return None;
                }
                let (cx, cy) = candidate.rect.center();
                let (primary, cross, overlap) = match direction {
                    Direction::Up => (
                        y - cy,
                        (x - cx).abs(),
                        (current.rect.w + candidate.rect.w) / 2.,
                    ),
                    Direction::Down => (
                        cy - y,
                        (x - cx).abs(),
                        (current.rect.w + candidate.rect.w) / 2.,
                    ),
                    Direction::Left => (
                        x - cx,
                        (y - cy).abs(),
                        (current.rect.h + candidate.rect.h) / 2.,
                    ),
                    Direction::Right => (
                        cx - x,
                        (y - cy).abs(),
                        (current.rect.h + candidate.rect.h) / 2.,
                    ),
                };
                (primary > 1.).then_some((
                    candidate.target.clone(),
                    primary + cross * 2. + if cross >= overlap { 10000. } else { 0. },
                ))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(target, _)| target);
        if let Some(next) = next {
            self.focus(next, controls);
        }
        vec![]
    }

    pub fn options(&mut self) {
        if self.overlay.is_some() || self.moving.is_some() {
            return;
        }
        if let Target::Background(index) = self.focus {
            if let Some(id) = self.background_id(index).map(str::to_owned) {
                self.overlay = Some(Overlay::BackgroundOptions {
                    id,
                    restore: self.focus.clone(),
                });
                self.focus = Target::UseBackground;
                if !self.preferences.reduced_motion {
                    self.panel_started = Some(Instant::now());
                }
                self.dirty = true;
            }
        } else if let Target::Tile(id) = &self.focus {
            if self.preferences.custom_tile(id).is_none() {
                return;
            }
            self.overlay = Some(Overlay::Options {
                id: id.clone(),
                restore: self.focus.clone(),
            });
            self.focus = Target::TileTest(id.clone());
            self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            self.dirty = true;
        } else if let Target::App(id) | Target::DockApp(id) = &self.focus {
            self.overlay = Some(Overlay::Options {
                id: id.clone(),
                restore: self.focus.clone(),
            });
            self.focus = Target::OpenApp;
            if !self.preferences.reduced_motion {
                self.panel_started = Some(Instant::now());
            }
            self.dirty = true;
        }
    }

    /// The first time the System section shows, read whether LG lists Luma as an input.
    pub fn tv_input_due(&mut self) -> Option<Effect> {
        if self.page != Page::Settings
            || self.section != SYSTEM_SECTION
            || self.tv_input != TvInput::Unknown
        {
            return None;
        }
        self.tv_input = TvInput::Busy;
        self.dirty = true;
        Some(Effect::TvInput(None))
    }

    pub fn tv_input_response(
        &mut self,
        request: Option<bool>,
        result: Result<bool, String>,
    ) -> Vec<Effect> {
        self.dirty = true;
        match result {
            Ok(registered) => {
                self.tv_input = TvInput::Known(registered);
                vec![]
            }
            Err(error) => {
                eprintln!("Luma TV input: {error}");
                self.tv_input = TvInput::Unavailable;
                if request.is_none() {
                    return vec![];
                }
                self.notify(self.preferences.language.t("tvInputError"));
                // The helper rolls back a failed add; read what the TV actually lists now.
                self.tv_input = TvInput::Busy;
                vec![Effect::TvInput(None)]
            }
        }
    }

    pub fn dimmer_title(&self) -> &'static str {
        if self.preferences.language == crate::i18n::Language::Pt {
            "Brilho"
        } else {
            "Brightness"
        }
    }

    /// Shows the TV's real Energy Saving. The pill used to show only what Luma last sent, so a level
    /// changed in LG's own menu never reached it. A read that lands while Luma is changing the
    /// setting is ignored: that change reports its own result.
    pub fn dimmer_level_label(&self) -> &'static str {
        let pt = self.preferences.language == crate::i18n::Language::Pt;
        if self.preferences.cinema_brightness {
            return "Cinema";
        }
        match self.preferences.dimmer_level {
            1 => {
                if pt {
                    "Noturno 1"
                } else {
                    "Night 1"
                }
            }
            2 => {
                if pt {
                    "Noturno 2"
                } else {
                    "Night 2"
                }
            }
            3 => {
                if pt {
                    "Ultra Escuro"
                } else {
                    "Ultra Dark"
                }
            }
            _ => {
                if self.preferences.energy_saving_restore_mode.is_some() {
                    if pt { "Ligado" } else { "On" }
                } else if pt {
                    "Desligado"
                } else {
                    "Off"
                }
            }
        }
    }

    fn scheduled_level(hour: u8) -> u8 {
        match hour {
            6..=18 => 0,
            19..=22 => 1,
            _ => 2,
        }
    }

    pub fn cinema_brightness_tick(&mut self, hour: u8) -> Vec<Effect> {
        self.local_hour = hour;
        if !self.preferences.cinema_brightness
            || self.energy_saving_busy
            || self
                .cinema_retry
                .is_some_and(|deadline| Instant::now() < deadline)
        {
            return vec![];
        }
        self.apply_brightness(Self::scheduled_level(hour), true)
    }

    fn cycle_brightness(&mut self) -> Vec<Effect> {
        if self.energy_saving_busy {
            return vec![];
        }
        if self.preferences.cinema_brightness {
            return self.apply_brightness(1, false);
        }
        if self.preferences.dimmer_level == 0 {
            return self.apply_brightness(Self::scheduled_level(self.local_hour), true);
        }
        self.apply_brightness((self.preferences.dimmer_level + 1) % 4, false)
    }

    fn cinema_notice(&mut self) {
        self.notify(if self.preferences.language == crate::i18n::Language::Pt {
            "Modo Cinema · 19h Noturno 1 · 23h Noturno 2 · 6h Normal"
        } else {
            "Cinema · 19:00 Night 1 · 23:00 Night 2 · 06:00 Normal"
        });
    }

    fn apply_brightness(&mut self, level: u8, cinema: bool) -> Vec<Effect> {
        if self.preferences.dimmer_level == level {
            if self.preferences.cinema_brightness == cinema {
                return vec![];
            }
            self.preferences.cinema_brightness = cinema;
            self.dirty = true;
            if cinema {
                self.cinema_notice();
            } else {
                self.notify(self.dimmer_level_label());
            }
            return vec![Effect::Save];
        }
        self.pending_cinema = Some(cinema);
        self.energy_saving_busy = true;
        self.dirty = true;
        vec![Effect::EnergySaving {
            level,
            backup: self.preferences.dimmer_backup.clone(),
        }]
    }

    /// Emergency / quick restore (e.g. holding the Red button for 3 seconds): turns off Screen
    /// Dimmer and restores the TV's saved original picture settings.
    pub fn restore_dimmer(&mut self) -> Vec<Effect> {
        if self.energy_saving_busy {
            return vec![];
        }
        if self.preferences.cinema_brightness && self.preferences.dimmer_level == 0 {
            return self.apply_brightness(0, false);
        }
        self.pending_cinema = Some(false);
        self.energy_saving_busy = true;
        self.dirty = true;
        vec![Effect::EnergySaving {
            level: 0,
            backup: self.preferences.dimmer_backup.clone(),
        }]
    }

    pub fn energy_saving_read(&mut self, result: Result<bool, String>) -> Vec<Effect> {
        if self.energy_saving_busy || self.preferences.dimmer_level > 0 {
            return vec![];
        }
        match result {
            Ok(enabled) => {
                let mode = enabled.then(|| "max".to_owned());
                if self.preferences.energy_saving_restore_mode == mode {
                    return vec![];
                }
                self.preferences.energy_saving_restore_mode = mode;
                self.dirty = true;
                vec![Effect::Save]
            }
            Err(error) => {
                eprintln!("MonsLuma Energy Saving read: {error}");
                vec![]
            }
        }
    }

    pub fn energy_saving_response(
        &mut self,
        level: u8,
        result: Result<Option<crate::model::DimmerBackup>, String>,
    ) -> Vec<Effect> {
        self.energy_saving_busy = false;
        let mode = self.pending_cinema.take();
        let pt = self.preferences.language == crate::i18n::Language::Pt;
        match result {
            Ok(backup) => {
                self.cinema_retry = None;
                if let Some(cinema) = mode {
                    self.preferences.cinema_brightness = cinema;
                }
                self.preferences.dimmer_level = level;
                self.preferences.dimmer_backup = backup;
                self.preferences.energy_saving_restore_mode = (level > 0).then(|| "max".to_owned());
                self.dirty = true;
                if self.preferences.cinema_brightness {
                    self.cinema_notice();
                } else if level == 0 {
                    self.notify(if pt {
                        "Brilho restaurado"
                    } else {
                        "Brightness restored"
                    });
                } else {
                    let title = self.dimmer_title();
                    let lbl = self.dimmer_level_label();
                    self.notify(if pt {
                        format!("{title}: {lbl} · segure Vermelho 3s para restaurar")
                    } else {
                        format!("{title}: {lbl} · hold Red 3s to restore")
                    });
                }
                vec![Effect::Save]
            }
            Err(error) => {
                self.cinema_retry = Some(Instant::now() + std::time::Duration::from_secs(60));
                eprintln!("MonsLuma Dimmer: {error}");
                self.notify(self.preferences.language.t("energySavingError"));
                vec![]
            }
        }
    }

    pub fn uninstall_response(&mut self, id: String, result: Result<(), String>) -> Vec<Effect> {
        if self.uninstalling.as_ref() != Some(&id) {
            return vec![];
        }
        self.uninstalling = None;
        self.dirty = true;
        if let Err(error) = result {
            eprintln!("Luma uninstall: {error}");
            self.notify(self.preferences.language.t("deleteAppError"));
            if matches!(&self.overlay, Some(Overlay::Delete { id: current, .. } | Overlay::Options { id: current, .. }) if current == &id)
            {
                if let Some(Overlay::Delete { restore, .. } | Overlay::Options { restore, .. }) =
                    self.overlay.take()
                {
                    self.focus = restore;
                }
                self.panel_started = None;
                self.pressed = None;
                self.reconcile_focus();
            }
            // Even an uncertain/failed mutation may have changed TV inventory.
            // Refresh is read-only, and also clears a stale card after late removal.
            return vec![Effect::Refresh];
        }
        let old_ids: Vec<_> = self.apps().iter().map(|app| app.id.clone()).collect();
        let index = old_ids.iter().position(|item| item == &id).unwrap_or(0);
        let mut favorites = self.preferences.favorites(&self.inventory.apps);
        favorites.retain(|item| item != &id);
        self.preferences.favorites = Some(favorites);
        self.preferences.hidden.retain(|item| item != &id);
        self.inventory.apps.retain(|app| app.id != id);
        if matches!(&self.overlay, Some(Overlay::Delete { id: current, .. } | Overlay::Options { id: current, .. }) if current == &id)
        {
            self.overlay = None;
            self.panel_started = None;
            self.focus = Target::App(id.clone());
        }
        if self.focus == Target::App(id) {
            self.focus = self
                .apps()
                .get(index.min(self.apps().len().saturating_sub(1)))
                .map(|app| Target::App(app.id.clone()))
                .unwrap_or_else(|| self.first_content());
        }
        self.reconcile_focus();
        self.notify(self.preferences.language.t("appDeleted"));
        vec![Effect::Save, Effect::Refresh]
    }

    pub fn hold(&mut self) {
        if self.page == Page::Home && self.overlay.is_none() {
            if let Target::App(id) = &self.focus
                && self
                    .preferences
                    .favorites(&self.inventory.apps)
                    .contains(id)
            {
                self.moving = Some(id.clone());
                self.notice = None;
                self.dirty = true;
            }
        } else {
            self.options();
        }
    }

    pub fn text(&mut self, text: &str) {
        if self.text_input_active() {
            if self.keyboard_field == TextField::Location {
                let mut query = self.weather.query.clone();
                query.extend(
                    text.chars()
                        .filter(|c| !c.is_control())
                        .take(120usize.saturating_sub(query.chars().count())),
                );
                self.weather.edit(query);
                self.dirty = true;
                return;
            }
            let length = self.input_name.chars().count();
            self.input_name.extend(
                text.chars()
                    .filter(|c| !c.is_control())
                    .take(INPUT_NAME_LIMIT.saturating_sub(length)),
            );
            self.dirty = true;
        }
    }

    pub fn delete(&mut self) {
        if self.text_input_active() {
            if self.keyboard_field == TextField::Location {
                let mut query = self.weather.query.clone();
                query.pop();
                self.weather.edit(query);
            } else {
                self.input_name.pop();
            }
            self.dirty = true;
        }
    }

    pub fn text_input_active(&self) -> bool {
        matches!(
            self.overlay,
            Some(Overlay::Keyboard | Overlay::SystemKeyboard)
        )
    }

    pub fn finish_text_input(&mut self) -> Vec<Effect> {
        if self.text_input_active() {
            self.overlay = None;
            self.panel_started = None;
            if let TextField::TmdbApiKey(widget) = self.keyboard_field {
                let cell = self.preferences.widget_position(widget).cell();
                self.overlay = Some(Overlay::WidgetOptions { cell });
                self.focus = Target::ConfigureWidget(widget);
            } else {
                self.focus = self.keyboard_return();
            }
            self.pointer = false;
            self.dirty = true;
            return self.commit_text_input();
        }
        vec![]
    }

    fn commit_text_input(&mut self) -> Vec<Effect> {
        match self.keyboard_field {
            TextField::IptvSearch => {
                let query = std::mem::take(&mut self.input_name);
                self.iptv_search.focus_first = true;
                if query.trim() == self.iptv_search.query && !self.iptv_search.results.is_empty() {
                    self.focus_search_reply();
                } else if query.trim() != self.iptv_search.query
                    || self.iptv_search.live_due.is_some()
                    || !self.iptv_search.loading
                {
                    self.search_iptv_catalog(query);
                }
                return vec![];
            }
            TextField::IptvServer | TextField::IptvUsername | TextField::IptvPassword => {
                let value = std::mem::take(&mut self.input_name).trim().to_owned();
                let saved = match self.keyboard_field {
                    TextField::IptvServer => &mut self.preferences.iptv_server_url,
                    TextField::IptvUsername => &mut self.preferences.iptv_username,
                    TextField::IptvPassword => &mut self.preferences.iptv_password,
                    _ => unreachable!(),
                };
                if *saved != value {
                    *saved = value;
                    self.dirty = true;
                    return vec![Effect::Save];
                }
                return vec![];
            }
            _ => {}
        }
        if matches!(self.keyboard_field, TextField::TmdbApiKey(_)) {
            let key = std::mem::take(&mut self.input_name).trim().to_owned();
            if !key.is_empty() && self.preferences.tmdb_api_key != key {
                self.preferences.tmdb_api_key = key;
                self.notify(self.preferences.language.t("tmdbApiKeySaved"));
                return vec![Effect::Save];
            }
            return vec![];
        }
        if self.keyboard_field == TextField::GreetingName {
            let name = clean_input_name(&std::mem::take(&mut self.input_name));
            if !name.is_empty() && self.preferences.greeting_name != name {
                self.preferences.greeting_name = name;
                return vec![Effect::Save];
            }
            return vec![];
        }
        if let TextField::Market(kind) = self.keyboard_field {
            let draft = std::mem::take(&mut self.input_name);
            if draft.trim().is_empty() {
                return vec![];
            }
            if let Some(symbol) = crate::markets::normalize_symbol(kind, &draft) {
                let config = crate::markets::settings_mut(&mut self.preferences, kind);
                if config.symbol != symbol {
                    config.symbol = symbol;
                    return vec![Effect::Save];
                }
            } else {
                self.notify(self.preferences.language.t("invalidMarketSymbol"));
            }
            return vec![];
        }
        self.commit_input_name()
    }

    /// Closing the keyboard by any route keeps a typed input name. An empty
    /// field leaves the saved name unchanged; Clear name removes it explicitly.
    fn commit_input_name(&mut self) -> Vec<Effect> {
        let name = std::mem::take(&mut self.input_name);
        if self.keyboard_field != TextField::InputName || clean_input_name(&name).is_empty() {
            return vec![];
        }
        let Some(Subpage::Input(id)) = self.subpage.clone() else {
            return vec![];
        };
        if self.preferences.set_input_name(&id, &name) {
            vec![Effect::Save]
        } else {
            vec![]
        }
    }

    /// Applies the tile list edited on a phone or computer. New tiles join
    /// the end of the Home favorites and removed ones leave favorites and hidden apps.
    pub fn replace_tiles(&mut self, tiles: Vec<CustomTile>) -> Vec<Effect> {
        let removed: Vec<_> = self
            .preferences
            .custom_tiles
            .iter()
            .filter(|old| !tiles.iter().any(|tile| tile.id == old.id))
            .map(|old| old.id.clone())
            .collect();
        for id in &removed {
            self.preferences.remove_tile(id);
        }
        let added: Vec<_> = tiles
            .iter()
            .filter(|tile| self.preferences.custom_tile(&tile.id).is_none())
            .map(|tile| tile.id.clone())
            .collect();
        self.preferences.custom_tiles = tiles;
        self.preferences.sanitize();
        self.sync_custom_tiles();
        if let Target::Tile(id) | Target::TileRemove(id) | Target::TileTest(id) = &self.focus
            && self.preferences.custom_tile(id).is_none()
        {
            if matches!(
                &self.overlay,
                Some(Overlay::Options {
                    restore: Target::Tile(_),
                    ..
                })
            ) {
                self.overlay = None;
                self.panel_started = None;
            }
            self.focus = Target::TileEditor;
        }
        if !added.is_empty() {
            let mut favorites = self.preferences.favorites(&self.inventory.apps);
            for id in added {
                if self.preferences.custom_tile(&id).is_some() && !favorites.contains(&id) {
                    favorites.push(id);
                }
            }
            self.preferences.favorites = Some(favorites);
        }
        vec![Effect::Save]
    }

    fn send_tile(&mut self, tile: CustomTile) -> Vec<Effect> {
        self.notify(
            self.preferences
                .language
                .format("tileSending", &[("tile", &tile.title)]),
        );
        vec![Effect::FireWebhook(tile)]
    }

    pub fn delete_surrounding_text(&mut self, offset: i32, length: i32) {
        if !self.text_input_active() || length <= 0 {
            return;
        }
        // SDL-webOS forwards the native text model's UTF-8 byte offsets,
        // relative to the insertion cursor (at the end of our query).
        let mut query = self.editing_text().to_owned();
        let mut start =
            (query.len() as i64 + i64::from(offset)).clamp(0, query.len() as i64) as usize;
        let mut end = start.saturating_add(length as usize).min(query.len());
        while !query.is_char_boundary(start) {
            start -= 1;
        }
        while !query.is_char_boundary(end) {
            end += 1;
        }
        query.replace_range(start..end, "");
        if self.keyboard_field == TextField::Location {
            self.weather.edit(query);
        } else {
            self.input_name = query;
        }
        self.dirty = true;
    }

    pub fn editing_text(&self) -> &str {
        if self.keyboard_field == TextField::Location {
            &self.weather.query
        } else {
            &self.input_name
        }
    }
    pub fn open_keyboard(&mut self, field: TextField) {
        self.keyboard_field = field;
        if matches!(
            field,
            TextField::InputName
                | TextField::GreetingName
                | TextField::Market(_)
                | TextField::TmdbApiKey(_)
                | TextField::IptvServer
                | TextField::IptvUsername
                | TextField::IptvPassword
                | TextField::IptvSearch
        ) {
            // The TV keyboard starts empty, so a new name replaces the old one.
            self.input_name.clear();
        }
        if USE_SYSTEM_KEYBOARD
            && cfg!(all(
                feature = "webos",
                target_os = "linux",
                target_arch = "arm"
            ))
        {
            self.overlay = Some(Overlay::SystemKeyboard);
            self.focus = match field {
                TextField::Location => Target::WeatherQuery,
                TextField::InputName => Target::InputRename,
                TextField::GreetingName => Target::GreetingName,
                TextField::Market(kind) => Target::MarketSymbol(kind),
                TextField::TmdbApiKey(widget) => Target::TmdbApiKey(widget),
                TextField::IptvSearch => Target::UniversalSearch,
                TextField::IptvServer => Target::IptvServer,
                TextField::IptvUsername => Target::IptvUsername,
                TextField::IptvPassword => Target::IptvPassword,
            };
            self.panel_started = None;
            self.dirty = true;
            return;
        }
        self.overlay = Some(Overlay::Keyboard);
        self.focus = Target::Key(0);
        if !self.preferences.reduced_motion {
            self.panel_started = Some(Instant::now());
        }
        self.dirty = true;
    }
    /// Replaces a system keyboard that never became active with the in-app keyboard,
    /// keeping the field it was opened for.
    pub fn open_custom_keyboard(&mut self) {
        if !matches!(self.overlay, Some(Overlay::SystemKeyboard)) {
            return;
        }
        self.overlay = Some(Overlay::Keyboard);
        self.focus = Target::Key(0);
        self.panel_started = if self.preferences.reduced_motion {
            None
        } else {
            Some(Instant::now())
        };
        self.dirty = true;
    }

    fn open_location(&mut self) {
        self.weather.edit(String::new());
        self.subpage = Some(Subpage::WeatherLocation);
        self.focus = Target::WeatherQuery;
        self.scroll = 0.;
        if !self.preferences.reduced_motion {
            self.panel_started = Some(Instant::now());
        }
        self.dirty = true;
    }
    fn keyboard_return(&self) -> Target {
        match self.keyboard_field {
            TextField::Location => Target::WeatherSearch,
            TextField::InputName => Target::InputRename,
            TextField::GreetingName => Target::GreetingName,
            TextField::Market(kind) => Target::MarketSymbol(kind),
            TextField::TmdbApiKey(widget) => Target::TmdbApiKey(widget),
            TextField::IptvSearch => Target::UniversalSearch,
            TextField::IptvServer => Target::IptvServer,
            TextField::IptvUsername => Target::IptvUsername,
            TextField::IptvPassword => Target::IptvPassword,
        }
    }

    fn launch_weekly(&mut self, item: crate::streaming_novidades::MatchedNovidade) -> Vec<Effect> {
        if item.release.media_type == crate::streaming_novidades::ReleaseMediaType::Movie {
            self.remember_iptv(crate::iptv_search::IptvRecent {
                title: item.iptv_title.clone(),
                id: item.iptv_id.clone(),
                extension: item.iptv_extension.clone(),
                episode: None,
                icon: item.iptv_image.clone(),
            });
        }
        let params = match item.release.media_type {
            crate::streaming_novidades::ReleaseMediaType::Movie => {
                let mut p = serde_json::json!({
                    "action": "play_movie",
                    "movie_id": item.iptv_id,
                    "title": item.iptv_title,
                });
                if let Some(ext) = item.iptv_extension {
                    p["ext"] = serde_json::Value::String(ext);
                }
                if let Some(icon) = item.iptv_image {
                    p["icon"] = serde_json::Value::String(icon);
                }
                p
            }
            crate::streaming_novidades::ReleaseMediaType::Series => serde_json::json!({
                "action": "play_series",
                "series_id": item.iptv_id,
                "title": item.iptv_title,
            }),
        };
        self.dirty = true;
        return vec![
            Effect::Save,
            Effect::LaunchWithParams {
                id: "com.sharktie.iptv".into(),
                params,
            },
        ];
    }

    pub fn activate(&mut self) -> Vec<Effect> {
        if self.recents_open() {
            use crate::recents::Command;
            return match self.focus.clone() {
                Target::Recent(id) => self.recent_request(Command::Launch(id)),
                Target::RecentRetry => self.recent_request(Command::List),
                Target::RecentClear => self.recent_clear_all(),
                _ => vec![],
            };
        }
        if self.moving.take().is_some() {
            // Order was saved at every move. A fresh OK release finishes the
            // mode and keeps the selected favorite, rather than launching it.
            self.dirty = true;
            return vec![];
        }
        self.dirty = true;
        if !self.managing_apps()
            && let Target::App(id) | Target::DockApp(id) = &self.focus
            && let Some(tile) = self.preferences.custom_tile(id).cloned()
        {
            return self.send_tile(tile);
        }
        match self.focus.clone() {
            Target::CinemaHome => {
                self.cinema_browse = false;
                self.cinema_offset = 0;
                self.focus = self.first_content();
                self.dirty = true;
            }
            Target::CinemaLive => {
                return vec![Effect::LaunchWithParams {
                    id: "com.sharktie.iptv".into(),
                    params: serde_json::json!({"action":"open_live"}),
                }];
            }
            Target::CinemaRecent(i) => return self.activate_iptv_recent(i),
            Target::CinemaHero => {
                if self.preferences.home_theme == "horizonte" {
                    if let Some(recent) = self.last_series() {
                        let params = recent.play_params();
                        self.remember_iptv(recent);
                        return vec![
                            Effect::Save,
                            Effect::LaunchWithParams {
                                id: "com.sharktie.iptv".into(),
                                params,
                            },
                        ];
                    }
                    return self.request_iptv_recents();
                }
                if let Some(item) = self.weekly.current().cloned() {
                    return self.launch_weekly(item);
                }
                self.open_media(MediaTab::Novidades);
            }
            Target::Theme(index) => {
                if let Some(&(id, _)) = crate::model::THEMES.get(index) {
                    self.preferences.home_theme = id.into();
                    self.sync_banners();
                    self.cinema_offset = 0;
                    self.cinema_browse = false;
                    self.preferences.background = id.into();
                    self.preferences.deleted_backgrounds.retain(|s| s != id);
                    self.preferences.wallpaper_gradient = true;
                    self.preferences.wallpaper_cycle = false;
                    self.previous_background = None;
                    self.home_scroll = 0.;
                    self.dirty = true;
                    return vec![Effect::Save];
                }
            }
            Target::HomeApps => self.open_home_apps(),
            Target::HomeInputs => {
                if self.launching {
                    return vec![];
                }
                let live = self.live_input().map(|(input, _)| input.id.clone());
                return vec![live.map_or(Effect::Inputs, Effect::Launch)];
            }
            Target::HomeRecents => return self.request_iptv_recents(),
            Target::HomeFavorites => return self.open_favorites(),
            Target::Nav(index) => {
                if let Some(media) = MediaTab::ALL.get(index) {
                    self.open_media(*media);
                }
            }
            Target::SettingsMenu => {
                self.overlay = Some(Overlay::Settings);
                self.focus = Target::LumaSettings;
            }
            Target::LumaSettings => {
                self.open(2);
                self.section = 0;
                self.focus = Target::Sidebar(0);
            }
            Target::Retry => return vec![Effect::Reload],
            Target::DismissNotice => self.notice = None,
            Target::CloseDialog => return self.back(),
            Target::UploadWallpaper => {
                self.wallpaper_upload = None;
                self.overlay = Some(Overlay::WallpaperUpload);
                self.focus = Target::CloseDialog;
                self.pressed = None;
            }
            Target::TileEditor => {
                self.tile_editor = None;
                self.overlay = Some(Overlay::TileEditor);
                self.focus = Target::CloseDialog;
                self.pressed = None;
            }
            Target::TvSettings => {
                if matches!(self.overlay, Some(Overlay::Settings)) {
                    self.back();
                }
                return vec![Effect::Launch("com.palm.app.settings".into())];
            }
            Target::App(_) if self.managing_apps() && !self.launching => self.options(),
            Target::DockApp(id) | Target::App(id)
                if !self.launching
                    && (matches!(self.focus, Target::DockApp(_)) || self.page == Page::Home)
                    && !id.starts_with("luma.usb.") =>
            {
                return vec![Effect::ResumeApp(id)];
            }
            Target::App(id) | Target::DockApp(id) | Target::Input(id) if !self.launching => {
                return vec![Effect::Launch(id)];
            }
            Target::OpenApp if !self.launching => {
                if let Some(Overlay::Options { id, .. }) = &self.overlay
                    && self.inventory.apps.iter().any(|app| &app.id == id)
                {
                    let id = id.clone();
                    self.back();
                    if let Some(tile) = self.preferences.custom_tile(&id).cloned() {
                        return self.send_tile(tile);
                    }
                    return vec![Effect::Launch(id)];
                }
            }
            Target::UniversalSearch => {
                self.iptv_search.open = true;
                self.iptv_search.recents = false;
                self.open_keyboard(TextField::IptvSearch);
                self.input_name = self.iptv_search.query.clone();
                self.iptv_search.focus_first = false;
                self.iptv_search.last_key = 0;
            }
            Target::IptvSearchClose => {
                self.iptv_search.open = false;
                self.focus = if self.page == Page::Home && self.iptv_search.recents {
                    Target::HomeRecents
                } else {
                    Target::UniversalSearch
                };
                self.dirty = true;
            }
            Target::IptvProfile => {
                self.iptv_search.open = false;
                self.open(2);
                self.section = SYSTEM_SECTION;
                self.subpage = Some(Subpage::IptvSearchSettings);
                self.focus = Target::IptvServer;
                self.scroll = 0.;
                self.panel_started = None;
            }
            Target::IptvServer => self.open_keyboard(TextField::IptvServer),
            Target::IptvUsername => self.open_keyboard(TextField::IptvUsername),
            Target::IptvPassword => self.open_keyboard(TextField::IptvPassword),
            Target::TmdbCard(section, slot) => {
                let Some(section) = crate::tmdb::TmdbSection::ALL.get(section).copied() else {
                    return vec![];
                };
                let Some(card) = self.tmdb_cards(section).into_iter().nth(slot) else {
                    return vec![];
                };
                match card.media_type {
                    TmdbCardMediaType::Movie => {
                        // Movies open a detail banner with the synopsis; its play button searches IPTV.
                        // Back returns to this card, as it does from a series.
                        self.tmdb_detail_item = None;
                        self.tmdb_detail_card = Some((section.index(), slot));
                        self.favorite_return = None;
                        self.tmdb_movie_card = Some(card);
                        self.focus = Target::TmdbMoviePlay;
                        self.dirty = true;
                    }
                    TmdbCardMediaType::Series
                    | TmdbCardMediaType::Anime
                    | TmdbCardMediaType::Dorama => {
                        // Series/Anime: open detail view to select season/episode
                        self.tmdb_detail_item = None;
                        self.tmdb_detail_card = Some((section.index(), slot));
                        self.favorite_return = None;
                        self.focus = Target::TmdbDetail {
                            section: section.index(),
                            slot,
                        };
                        self.dirty = true;
                        // Fetch seasons in background
                        self.fetch_tmdb_seasons(card.tmdb_id);
                    }
                }
            }
            Target::TmdbMoviePlay => {
                let Some(card) = self.tmdb_movie_card.take() else {
                    return vec![];
                };
                // Play searches the IPTV catalogue for the title and launches the match, as before.
                self.iptv_search.focus_first = true;
                self.search_iptv_catalog(card.title);
                self.focus = Target::UniversalSearch;
                self.dirty = true;
            }
            Target::DetailClose => {
                self.tmdb_detail_item = None;
                return self.leave_tmdb_detail();
            }
            Target::LibraryClose => return self.back(),
            Target::LibraryFilter(n) => {
                self.library_filter = n;
                self.select_library(0);
            }
            Target::LibraryDetails | Target::LibraryRemove => {
                if let Some((target, card)) = self.library_selection() {
                    if self.focus == Target::LibraryRemove {
                        let effects = self.toggle_favorite(&card);
                        self.select_library(self.library_index);
                        return effects;
                    }
                    self.focus = target;
                    return self.activate();
                }
            }
            Target::HistoryPlay => return self.activate_iptv_recent(self.history_index),
            Target::FavoriteCard(kind, slot) => {
                let origin = Target::FavoriteCard(kind, slot);
                let Some(kind) = FAVORITE_KINDS.get(kind).copied() else {
                    return vec![];
                };
                let Some(card) = self.favorite_cards(kind).into_iter().nth(slot) else {
                    return vec![];
                };
                // The detail opens over the overlay's place: its Back returns to this card.
                let restore = match self.overlay.take() {
                    Some(Overlay::TmdbFavorites { restore }) => Some(restore),
                    _ => None,
                };
                self.favorite_return = restore.map(|restore| (restore, origin));
                self.open_favorite(card);
            }
            Target::TmdbDetail {
                section: _,
                slot: _,
            } => {
                // Enter detail view - focus first season
                if !self.tmdb_detail_seasons.is_empty() {
                    self.focus = Target::TmdbSeason(0);
                    self.dirty = true;
                } else if !self.tmdb_detail_loading
                    && let Some(card) = self.detail_card()
                {
                    self.fetch_tmdb_seasons(card.tmdb_id);
                    self.dirty = true;
                }
            }
            Target::TmdbSeason(season_idx) => self.enter_season(season_idx),
            Target::TmdbEpisode(episode_idx) => {
                // Select episode - resolve its id in the IPTV account and open it in LG-IPTV
                if let Some(episode) = self.tmdb_detail_episodes.get(episode_idx).cloned()
                    && let Some(card) = self.detail_card()
                {
                    self.request_iptv_episode(crate::iptv_search::EpisodeRequest {
                        series_title: card.title,
                        series_id: None,
                        season: episode.season_number,
                        episode: episode.episode_number,
                        after: false,
                    });
                    self.dirty = true;
                }
            }
            Target::IptvNext(index) if self.iptv_search.recents => {
                return self.activate_iptv_next(index);
            }
            Target::IptvResult(index) => {
                if self.iptv_search.recents {
                    return self.activate_iptv_recent(index);
                }
                let Some(item) = self.iptv_search.results.get(index).cloned() else {
                    return vec![];
                };
                if matches!(self.overlay, Some(Overlay::Keyboard)) {
                    self.overlay = None;
                    self.panel_started = None;
                }
                self.focus = Target::UniversalSearch;
                if item.kind == crate::iptv_search::IptvKind::Movie {
                    self.remember_iptv(crate::iptv_search::IptvRecent {
                        title: item.title.clone(),
                        id: item.id.clone(),
                        extension: item.extension.clone(),
                        episode: None,
                        icon: item.image.clone(),
                    });
                }
                // The LG-IPTV app's own deep links: play_movie resolves the stream from its saved
                // profile and starts playback; play_series opens the series page.
                let params = match item.kind {
                    crate::iptv_search::IptvKind::Movie => {
                        let mut params = serde_json::json!({
                            "action": "play_movie",
                            "movie_id": item.id,
                            "title": item.title,
                        });
                        if let Some(extension) = item.extension {
                            params["ext"] = serde_json::Value::String(extension);
                        }
                        params
                    }
                    crate::iptv_search::IptvKind::Series => serde_json::json!({
                        "action": "play_series",
                        "series_id": item.id,
                        "title": item.title,
                    }),
                };
                self.iptv_search.open = false;
                self.dirty = true;
                return vec![
                    Effect::Save,
                    Effect::LaunchWithParams {
                        id: "com.sharktie.iptv".into(),
                        params,
                    },
                ];
            }
            Target::NovidadeCategory(idx) => {
                let len = self.novidades_categories().len();
                if idx < len {
                    self.novidades_category_idx = idx;
                    self.novidades_scroll = 0;
                    self.dirty = true;
                }
                return vec![];
            }
            Target::RefreshNovidades => {
                let now_secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                if self.novidades_loading {
                    self.notify("Atualização já em andamento...");
                    return vec![];
                }
                if let Some(last) = self.novidades_manual_at
                    && now_secs.saturating_sub(last)
                        < crate::streaming_novidades::MANUAL_REFRESH_COOLDOWN_SECS
                {
                    self.notify("Aguarde alguns minutos antes de atualizar novamente.");
                    return vec![];
                }
                self.novidades_manual_at = Some(now_secs);
                self.novidades_loading = true;
                let key = self.preferences.tmdb_api_key.trim();
                let api_key = (!key.is_empty()).then(|| key.to_owned());
                self.novidades_service
                    .request(self.novidades_cache_dir.clone(), api_key, true);
                self.notify("Atualizando Novidades da Semana...");
                self.dirty = true;
                return vec![];
            }
            Target::NovidadeCard(slot) => {
                let Some(item) = self.novidades_window_items().get(slot).cloned().cloned() else {
                    return vec![];
                };
                return self.launch_weekly(item);
            }
            Target::TmdbApiKey(widget) => self.open_keyboard(TextField::TmdbApiKey(widget)),
            Target::MarketSymbol(kind) => self.open_keyboard(TextField::Market(kind)),
            Target::MarketCurrency => {
                let kind = if let Some(Subpage::Market(kind)) = self.subpage {
                    kind
                } else {
                    HomeWidget::Crypto
                };
                let currencies = crate::markets::CURRENCIES;
                let current = currencies
                    .iter()
                    .position(|currency| {
                        *currency == crate::markets::settings(&self.preferences, kind).currency
                    })
                    .unwrap_or(0);
                crate::markets::settings_mut(&mut self.preferences, kind).currency =
                    currencies[(current + 1) % currencies.len()].into();
                return vec![Effect::Save];
            }
            Target::WeatherConfigure => {
                self.active_weather = HomeWidget::Weather;
                self.open(2);
                self.section = WIDGETS_SECTION;
                self.open_location();
                self.open_keyboard(TextField::Location);
            }
            Target::WeatherLocation => self.open_location(),
            Target::WeatherTemperature => {
                self.subpage = Some(Subpage::Temperature);
                self.focus = Target::Choice(usize::from(
                    self.preferences.weather_settings(self.active_weather).unit == Unit::Fahrenheit,
                ));
                if !self.preferences.reduced_motion {
                    self.panel_started = Some(Instant::now());
                }
            }
            Target::WeatherSize => {
                if let Some(Overlay::WidgetOptions { cell }) = self.overlay
                    && let Some(widget) =
                        WidgetPosition::from_cell(cell).and_then(|p| self.preferences.widget_at(p))
                {
                    self.active_weather = widget;
                }
                self.preferences
                    .toggle_weather_widget_size(self.active_weather);
                if matches!(self.overlay, Some(Overlay::WidgetOptions { .. })) {
                    // A non-anchor cell may disappear on shrink, and expanding
                    // at an edge may relocate Weather. Keep its popup attached.
                    self.overlay = Some(Overlay::WidgetOptions {
                        cell: self.preferences.widget_position(self.active_weather).cell(),
                    });
                }
                return vec![Effect::Save];
            }
            Target::WeatherStyle => {
                self.subpage = Some(Subpage::WeatherStyle);
                self.focus = Target::Choice(
                    self.preferences
                        .weather_settings(self.active_weather)
                        .style
                        .index(),
                );
                self.scroll = 0.;
                if !self.preferences.reduced_motion {
                    self.panel_started = Some(Instant::now());
                }
            }
            Target::WeatherShowLocation => {
                self.preferences
                    .edit_weather(self.active_weather, |config| {
                        config.show_location = !config.show_location;
                    });
                return vec![Effect::Save];
            }
            Target::WeatherShowIcon => {
                self.preferences
                    .edit_weather(self.active_weather, |config| {
                        config.show_icon = !config.show_icon;
                    });
                return vec![Effect::Save];
            }
            Target::WeatherIcons => {
                self.subpage = Some(Subpage::WeatherIcons);
                self.focus = Target::Choice(
                    self.preferences
                        .weather_settings(self.active_weather)
                        .icons
                        .index(),
                );
                self.scroll = 0.;
                self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            }
            Target::Attributions => {
                self.subpage = Some(Subpage::Attributions);
                self.focus = Target::AttributionText;
                self.scroll = 0.;
                self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            }
            Target::OpenOnlineWallpapers => {
                self.subpage = Some(Subpage::OnlineWallpapers);
                self.online_wp_tab = crate::online_wallpapers::GalleryTab::Explore;
                self.focus = Target::WallpaperCategory(0);
                self.scroll = 0.;
                if let Some(ref dir) = self.online_wp_dir {
                    self.online_wp_saved = crate::online_wallpapers::load_saved_list(dir);
                    self.online_wp_storage = crate::online_wallpapers::measure_storage(dir);
                }
                if self.online_wp_items.is_empty() && !self.online_wp_loading {
                    self.online_wp_loading = true;
                    self.online_wp_service
                        .fetch_category(self.online_wp_category);
                }
                self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            }
            Target::RestoreDefaultWallpaper => {
                self.preferences.background = "midnight".to_string();
                self.refresh_home_text_contrast();
                self.notify("Wallpaper padrão restaurado");
                self.dirty = true;
                return vec![Effect::Save];
            }
            Target::WallpaperGalleryTab(idx) => {
                self.online_wp_tab = if idx == 0 {
                    crate::online_wallpapers::GalleryTab::Explore
                } else {
                    crate::online_wallpapers::GalleryTab::MyWallpapers
                };
                self.scroll = 0.;
                if self.online_wp_tab == crate::online_wallpapers::GalleryTab::MyWallpapers
                    && let Some(ref dir) = self.online_wp_dir
                {
                    self.online_wp_saved = crate::online_wallpapers::load_saved_list(dir);
                    self.online_wp_storage = crate::online_wallpapers::measure_storage(dir);
                }
                self.dirty = true;
            }
            Target::WallpaperCategory(idx) => {
                if let Some(&cat) = crate::online_wallpapers::WallpaperCategory::ALL.get(idx) {
                    self.online_wp_category = cat;
                    self.online_wp_items.clear();
                    self.online_wp_error = None;
                    self.online_wp_loading = true;
                    self.scroll = 0.;
                    self.online_wp_service.fetch_category(cat);
                    self.dirty = true;
                }
            }
            Target::OnlineWallpaperCard(idx) => match self.online_wp_tab {
                crate::online_wallpapers::GalleryTab::Explore => {
                    if let Some(item) = self.online_wp_items.get(idx).cloned()
                        && let Some(dir) = self.online_wp_dir.clone()
                    {
                        let custom_id = crate::online_wallpapers::wallpaper_custom_id(&item.id);
                        if self.online_wp_saved.iter().any(|w| w.id == custom_id) {
                            self.preferences.background = custom_id;
                            self.refresh_home_text_contrast();
                            self.notify("Wallpaper aplicado (offline)!");
                            self.dirty = true;
                            return vec![Effect::Save];
                        }
                        if self.online_wp_downloading.is_none() {
                            self.online_wp_downloading = Some(item.id.clone());
                            self.notify("Baixando wallpaper (1920×1080 JPEG)...");
                            self.online_wp_service.download(
                                dir,
                                item,
                                self.preferences.background.clone(),
                            );
                        }
                    }
                }
                crate::online_wallpapers::GalleryTab::MyWallpapers => {
                    if let Some(saved) = self.online_wp_saved.get(idx) {
                        self.preferences.background = saved.id.clone();
                        self.refresh_home_text_contrast();
                        self.notify("Wallpaper aplicado!");
                        self.dirty = true;
                        return vec![Effect::Save];
                    }
                }
            },
            Target::DeleteSavedWallpaper(idx) => {
                if let Some(saved) = self.online_wp_saved.get(idx).cloned()
                    && let Some(ref dir) = self.online_wp_dir
                {
                    match crate::online_wallpapers::delete_saved_wallpaper(
                        dir,
                        &saved.id,
                        &self.preferences.background,
                    ) {
                        Ok(usage) => {
                            self.online_wp_storage = usage;
                            self.online_wp_saved = crate::online_wallpapers::load_saved_list(dir);
                            self.wallpapers.retain(|w| w.id != saved.id);
                            self.notify("Wallpaper excluído");
                        }
                        Err(err) => self.notify(err),
                    }
                    self.dirty = true;
                }
            }
            Target::MonsServerToggle => {
                self.monsserver.toggle_enabled();
                let label = if self.monsserver.persisted.enabled {
                    "Sincronização MonsServer ativada"
                } else {
                    "Sincronização MonsServer desativada"
                };
                self.notify(label);
                self.dirty = true;
            }
            Target::MonsServerPairCode => {
                if self.monsserver.is_paired() {
                    self.monsserver.request_pairing_code();
                    self.notify("Gerando código temporário...");
                } else {
                    self.notify("Pareie usando o código do MonsFlix ou monsserver_sync.json");
                }
                self.dirty = true;
            }
            Target::MonsServerSyncNow => {
                if self.monsserver.is_paired() {
                    self.monsserver.trigger_sync(true);
                    self.notify("Sincronizando com MonsServer...");
                } else {
                    self.notify("Dispositivo ainda não pareado ao MonsServer");
                }
                self.dirty = true;
            }
            Target::MonsServerDevices => {
                if self.monsserver.is_paired() {
                    self.monsserver.request_devices();
                    self.notify("Atualizando dispositivos vinculados...");
                } else {
                    self.notify("Dispositivo não pareado");
                }
                self.dirty = true;
            }
            Target::MonsServerDiagnostics => {
                self.monsserver.request_diagnostics();
                self.notify("Executando diagnóstico MonsServer...");
                self.dirty = true;
            }
            Target::MonsServerUnlink => {
                self.monsserver.unlink();
                self.notify("Dispositivo desvinculado (histórico local preservado)");
                self.dirty = true;
            }
            Target::AttributionText => {}
            Target::WeatherQuery => self.open_keyboard(TextField::Location),
            Target::DateToggle => {
                self.preferences.show_date = !self.preferences.show_date;
                return vec![Effect::Save];
            }
            Target::DateFormat => {
                self.subpage = Some(Subpage::DateFormat);
                self.focus = Target::Choice(self.preferences.date_format.index());
                self.scroll = 0.;
                if !self.preferences.reduced_motion {
                    self.panel_started = Some(Instant::now());
                }
            }
            Target::ClockFormat | Target::ClockTimeFormat => {
                let format = self.focus == Target::ClockFormat;
                self.subpage = Some(if format {
                    Subpage::ClockFormat
                } else {
                    Subpage::TimeFormat
                });
                self.focus = Target::Choice(usize::from(if format {
                    self.preferences.hour_24
                } else {
                    self.preferences.show_seconds
                }));
                self.scroll = 0.;
                if !self.preferences.reduced_motion {
                    self.panel_started = Some(Instant::now());
                }
            }
            Target::InputIcon => {
                if let Some(Subpage::Input(id)) = self.subpage.clone() {
                    let selected = self
                        .preferences
                        .input_icon(&id)
                        .and_then(|saved| {
                            crate::model::INPUT_ICONS
                                .iter()
                                .position(|(icon, _)| *icon == saved)
                        })
                        .map_or(0, |index| index + 1);
                    self.subpage = Some(Subpage::InputIcons(id));
                    self.focus = Target::Choice(selected);
                    self.scroll = 0.;
                    if !self.preferences.reduced_motion {
                        self.panel_started = Some(Instant::now());
                    }
                }
            }
            Target::InputRename => self.open_keyboard(TextField::InputName),
            Target::GreetingName => self.open_keyboard(TextField::GreetingName),
            Target::GreetingNameReset => {
                self.focus = Target::GreetingName;
                if !self.preferences.greeting_name.is_empty() {
                    self.preferences.greeting_name.clear();
                    return vec![Effect::Save];
                }
            }
            Target::WidgetCell(cell) if cell < HOME_GRID_CELLS => {
                if let Some(widget) = WidgetPosition::from_cell(cell)
                    .and_then(|position| self.preferences.widget_at(position))
                {
                    self.overlay = Some(Overlay::WidgetOptions { cell });
                    self.focus = Target::ConfigureWidget(widget);
                } else {
                    self.open_widget_catalog(cell);
                }
                self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
            }
            Target::WidgetAdd => {
                self.open_widget_catalog(0);
            }
            Target::WidgetReset => {
                if self.preferences.reset_widgets() {
                    return vec![Effect::Save];
                }
            }
            Target::AddWidget(widget) => {
                if self.preferences.has_widget(widget) {
                    return vec![];
                }
                if let Some(Overlay::WidgetCatalog { cell, .. }) = self.overlay.take() {
                    self.preferences.prepare_widget(widget);
                    self.subpage = Some(Subpage::WidgetPosition(widget));
                    let cell = WidgetPosition::from_cell(cell)
                        .filter(|position| self.preferences.can_place_widget(widget, *position))
                        .or_else(|| {
                            (0..HOME_GRID_CELLS)
                                .filter_map(WidgetPosition::from_cell)
                                .find(|position| {
                                    self.preferences.can_place_widget(widget, *position)
                                })
                        })
                        .map_or(cell, WidgetPosition::cell);
                    self.focus = Target::Choice(cell);
                    self.widget_position_cell = cell;
                    self.panel_started = None;
                    self.scroll = 0.;
                }
            }
            Target::RemoveWidget(widget) => {
                if let Some(Overlay::WidgetOptions { cell }) = self.overlay.take() {
                    self.preferences.set_widget_present(widget, false);
                    if widget.kind() == HomeWidget::Weather {
                        self.widget_weather_mut(widget).invalidate_forecast();
                    }
                    self.focus = Target::WidgetCell(cell);
                    self.panel_started = None;
                    return vec![Effect::Save];
                }
            }
            Target::ConfigureWidget(widget) => {
                if widget.kind().is_tmdb_widget() {
                    self.open_keyboard(TextField::TmdbApiKey(widget));
                    return vec![];
                }
                if self.page != Page::Settings {
                    self.open(2);
                }
                self.section = WIDGETS_SECTION;
                self.overlay = None;
                if widget.kind() == HomeWidget::Weather {
                    self.active_weather = widget;
                }
                self.subpage = Some(match widget.kind() {
                    HomeWidget::Greeting => Subpage::Greeting,
                    HomeWidget::Weather => Subpage::Weather,
                    HomeWidget::Crypto | HomeWidget::Stocks => Subpage::Market(widget),
                    _ => unreachable!(),
                });
                self.focus = match widget.kind() {
                    HomeWidget::Greeting => Target::DateToggle,
                    HomeWidget::Weather => Target::WeatherLocation,
                    HomeWidget::Crypto | HomeWidget::Stocks => Target::MarketSymbol(widget),
                    _ => unreachable!(),
                };
                self.scroll = 0.;
                self.panel_started = None;
            }
            Target::Widget(index) => {
                self.active_weather = HomeWidget::Weather;
                let (subpage, focus) = match index {
                    0 => (Subpage::Greeting, Target::DateToggle),
                    1 => (Subpage::Weather, Target::WeatherLocation),
                    2 => (Subpage::Shortcuts, Target::TileEditor),
                    _ => return vec![],
                };
                self.section = WIDGETS_SECTION;
                self.subpage = Some(subpage);
                self.focus = focus;
                self.scroll = 0.;
                if !self.preferences.reduced_motion {
                    self.panel_started = Some(Instant::now());
                }
            }
            Target::MoveWidget(widget) => {
                self.overlay = None;
                let position = self.preferences.widget_position(widget);
                self.subpage = Some(Subpage::WidgetPosition(widget));
                self.focus = Target::Choice(position.cell());
                self.widget_position_cell = position.cell();
                self.scroll = 0.;
                self.panel_started = None;
            }
            Target::InstallUpdate => {
                if !self.update_busy()
                    && let Some(version) = &self.available_update
                {
                    let version = version.clone();
                    if crate::update::requires_home_chooser_confirmation(
                        &self.installed_version,
                        &version,
                    ) {
                        self.overlay = Some(Overlay::UpdateConfirmation { version });
                        self.focus = Target::CloseDialog;
                        self.pressed = None;
                        self.panel_started = None;
                        return vec![];
                    }
                    self.update = crate::update::InstallStatus::Downloading(0);
                    return vec![Effect::UpdateDownload(version)];
                }
            }
            Target::ConfirmUpdate => {
                if !self.update_busy()
                    && let Some(Overlay::UpdateConfirmation { version }) = &self.overlay
                    && self.available_update.as_ref() == Some(version)
                {
                    let version = version.clone();
                    self.overlay = None;
                    self.focus = Target::InstallUpdate;
                    self.pressed = None;
                    self.update = crate::update::InstallStatus::Downloading(0);
                    return vec![Effect::UpdateDownload(version)];
                }
            }
            Target::CheckUpdates => {
                if !crate::update::AUTO_UPDATE_ENABLED {
                    self.notify("Atualização automática desativada nesta compilação");
                    return vec![];
                }
                if !self.update_busy() {
                    self.update = crate::update::InstallStatus::Idle;
                    self.update_status = crate::update::Status::Checking;
                    self.update_check_requested = true;
                    self.dirty = true;
                }
            }
            Target::Tile(_) => self.options(),
            Target::TileTest(id) => {
                if matches!(&self.overlay, Some(Overlay::Options { id: current, restore: Target::Tile(_), .. }) if current == &id)
                    && let Some(tile) = self.preferences.custom_tile(&id).cloned()
                {
                    return self.send_tile(tile);
                }
            }
            Target::TileRemove(id) => {
                if matches!(&self.overlay, Some(Overlay::Options { id: current, restore: Target::Tile(_), .. }) if current == &id)
                    && let Some(tile) = self.preferences.remove_tile(&id)
                {
                    self.overlay = None;
                    self.notify(
                        self.preferences
                            .language
                            .format("tileRemoved", &[("tile", &tile.title)]),
                    );
                    self.subpage = Some(Subpage::Shortcuts);
                    self.panel_started = None;
                    self.scroll = 0.;
                    self.sync_custom_tiles();
                    self.focus = Target::TileEditor;
                    return vec![Effect::Save];
                }
            }
            Target::InputNameReset => {
                if let Some(Subpage::Input(id)) = &self.subpage
                    && self.preferences.input_names.remove(id).is_some()
                {
                    self.focus = Target::InputRename;
                    return vec![Effect::Save];
                }
            }
            Target::WeatherSearch => {
                return self
                    .weather
                    .search(self.preferences.language)
                    .map(|command| vec![Effect::Weather(command)])
                    .unwrap_or_default();
            }
            Target::WeatherClear => {
                self.preferences
                    .edit_weather(self.active_weather, |config| config.location = None);
                self.widget_weather_mut(self.active_weather)
                    .remove_location();
                self.weather.cancel_search();
                self.focus = Target::WeatherSearch;
                return vec![
                    Effect::Save,
                    Effect::Weather(match self.active_weather {
                        HomeWidget::ExtraWeather(index) => {
                            weather::Command::ClearWidgetCache(index)
                        }
                        _ => weather::Command::ClearCache,
                    }),
                ];
            }
            Target::WeatherResult(index) => {
                if let Some(place) = self.weather.results.get(index).cloned() {
                    self.preferences
                        .edit_weather(self.active_weather, |config| config.location = Some(place));
                    self.widget_weather_mut(self.active_weather)
                        .invalidate_forecast();
                    self.weather.cancel_search();
                    self.focus = Target::WeatherSearch;
                    return vec![Effect::Save];
                }
            }
            Target::Sidebar(index) => {
                self.section = index;
                self.scroll = 0.;
                self.subpage = None;
                self.focus = self.section_entry();
            }
            Target::Setting(index) => {
                match index {
                    14 => {
                        self.preferences.show_drawer_app_names =
                            !self.preferences.show_drawer_app_names
                    }
                    SMOOTH_DRAWER_FADE_SETTING => {
                        self.preferences.smooth_drawer_fade = !self.preferences.smooth_drawer_fade
                    }
                    13 => {
                        self.subpage = Some(Subpage::AppDrawer);
                        self.focus = Target::Setting(15);
                        self.scroll = 0.;
                        self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
                        return vec![];
                    }
                    15 => {
                        self.subpage = Some(Subpage::AppDrawerStyle);
                        self.focus = Target::Choice(usize::from(
                            self.preferences.app_drawer_style
                                == crate::model::AppDrawerStyle::Minimal,
                        ));
                        self.scroll = 0.;
                        self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
                        return vec![];
                    }
                    10 => {
                        self.subpage = Some(Subpage::AppSorting);
                        self.focus = Target::Choice(usize::from(
                            self.preferences.app_sorting == crate::model::AppSorting::Usage,
                        ));
                        self.scroll = 0.;
                        if !self.preferences.reduced_motion {
                            self.panel_started = Some(Instant::now());
                        }
                        return vec![];
                    }
                    1 => {
                        self.subpage = Some(Subpage::Clock);
                        self.scroll = 0.;
                        if !self.preferences.reduced_motion {
                            self.panel_started = Some(Instant::now());
                        }
                        self.focus = Target::ClockFormat;
                        return vec![];
                    }
                    2 => self.preferences.reduced_motion = !self.preferences.reduced_motion,
                    11 => self.preferences.ui_sounds = !self.preferences.ui_sounds,
                    12 => {
                        self.subpage = Some(Subpage::RecentApps);
                        self.focus = Target::Choice(
                            crate::model::RecentAppsBehavior::ALL
                                .iter()
                                .position(|mode| *mode == self.preferences.recent_apps_behavior)
                                .unwrap_or(1),
                        );
                        self.scroll = 0.;
                        self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
                        return vec![];
                    }
                    21 => {
                        self.subpage = Some(Subpage::IptvSearchSettings);
                        self.focus = Target::IptvServer;
                        self.scroll = 0.;
                        self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
                        return vec![];
                    }
                    23 => {
                        self.subpage = Some(Subpage::MonsServerSync);
                        self.focus = Target::MonsServerToggle;
                        self.scroll = 0.;
                        self.panel_started = (!self.preferences.reduced_motion).then(Instant::now);
                        if self.monsserver.is_paired() {
                            self.monsserver.request_devices();
                        }
                        return vec![];
                    }
                    25 => {
                        if matches!(
                            self.lgiptv_install,
                            crate::update::InstallStatus::Downloading(_)
                                | crate::update::InstallStatus::Installing(_)
                        ) {
                            return vec![];
                        }
                        let has_lgiptv = self
                            .inventory
                            .apps
                            .iter()
                            .any(|app| app.id == crate::update::LGIPTV_ID);
                        if has_lgiptv && !crate::update::AUTO_UPDATE_ENABLED {
                            self.notify("Atualização automática desativada nesta compilação");
                            return vec![];
                        }
                        self.lgiptv_install = crate::update::InstallStatus::Downloading(0);
                        self.dirty = true;
                        return vec![Effect::InstallLgiptv];
                    }
                    4 => {
                        self.subpage = Some(Subpage::Language);
                        self.focus = Target::Choice(self.preferences.language.index());
                        if !self.preferences.reduced_motion {
                            self.panel_started = Some(Instant::now());
                        }
                        return vec![];
                    }
                    5 => return vec![Effect::Quit],
                    TV_INPUT_ROW => {
                        let enable = match self.tv_input {
                            TvInput::Busy => return vec![],
                            TvInput::Known(registered) => !registered,
                            TvInput::Unknown | TvInput::Unavailable => true,
                        };
                        self.tv_input = TvInput::Busy;
                        self.dirty = true;
                        return vec![Effect::TvInput(Some(enable))];
                    }
                    SCREEN_OFF_SETTING => {
                        if self.screen_off_busy {
                            return vec![];
                        }
                        // Off, then each Soneca step, then Off again. Only a running timer is a step.
                        let current = if self.screen_off_remaining().is_some() {
                            self.screen_off_timer
                                .as_ref()
                                .map_or(0, |timer| timer.minutes)
                        } else {
                            0
                        };
                        let next = SCREEN_OFF_CHOICES
                            .into_iter()
                            .find(|minutes| *minutes > current)
                            .unwrap_or(0);
                        self.screen_off_busy = true;
                        self.dirty = true;
                        return vec![Effect::ScreenOffTimer(Some(next))];
                    }
                    SCREEN_OFF_CANCEL_SETTING => {
                        if self.screen_off_busy {
                            return vec![];
                        }
                        self.screen_off_busy = true;
                        self.focus = Target::Setting(SCREEN_OFF_SETTING);
                        self.dirty = true;
                        return vec![Effect::ScreenOffTimer(Some(0))];
                    }
                    ENERGY_SAVING_SETTING => return self.cycle_brightness(),
                    9 => {
                        self.reset_icon_cache = true;
                        return vec![];
                    }
                    7 => {
                        self.subpage = Some(Subpage::TextRendering);
                        self.focus = Target::Choice(self.preferences.text_rendering.index());
                        self.scroll = 0.;
                        if !self.preferences.reduced_motion {
                            self.panel_started = Some(Instant::now());
                        }
                        return vec![];
                    }
                    _ => return vec![Effect::Reload],
                }
                return vec![Effect::Save];
            }
            Target::Background(_) => {
                self.options();
            }
            Target::WallpaperCycle => {
                self.preferences.wallpaper_cycle = !self.preferences.wallpaper_cycle;
                self.preferences.wallpaper_changed = unix_now();
                return vec![Effect::Save];
            }
            Target::WallpaperGradient => {
                // On, then subtle (for uploaded photos), then off.
                let preferences = &mut self.preferences;
                match (
                    preferences.wallpaper_gradient,
                    preferences.subtle_photo_gradient,
                ) {
                    (true, false) => {
                        preferences.subtle_photo_gradient = true;
                        return vec![Effect::Save, Effect::PrepareSubtleWallpapers];
                    }
                    (true, true) => preferences.wallpaper_gradient = false,
                    (false, _) => {
                        preferences.wallpaper_gradient = true;
                        preferences.subtle_photo_gradient = false;
                    }
                }
                return vec![Effect::Save];
            }
            Target::UseBackground => {
                let Some(Overlay::BackgroundOptions { id, .. }) = self.overlay.clone() else {
                    return vec![];
                };
                if self.deleting_wallpaper.as_deref() == Some(&id) {
                    return vec![];
                }
                if !self.background_ids().any(|known| known == id) {
                    return self.back();
                }
                if !self.preferences.reduced_motion && self.preferences.background != id {
                    self.previous_background =
                        Some((self.preferences.background.clone(), Instant::now()));
                    self.background_fade = BACKGROUND_FADE;
                }
                self.preferences.background = id;
                self.preferences.wallpaper_changed = unix_now();
                self.back();
                return vec![Effect::Save];
            }
            Target::DeleteBackground => {
                if let Some(Overlay::BackgroundOptions { id, restore }) = self.overlay.clone()
                    && self.can_delete_background(&id)
                    && self.deleting_wallpaper.is_none()
                {
                    self.overlay = Some(Overlay::BackgroundDelete { id, restore });
                    self.focus = Target::CancelDelete;
                    self.pointer = false;
                    self.pressed = None;
                    self.panel_started = None;
                }
            }
            Target::InputMode(id) => {
                let mode = self
                    .preferences
                    .input_modes
                    .get(&id)
                    .copied()
                    .unwrap_or_default();
                self.subpage = Some(Subpage::Input(id));
                if !self.preferences.reduced_motion {
                    self.panel_started = Some(Instant::now());
                }
                self.focus = Target::Choice(match mode {
                    InputMode::On => 0,
                    InputMode::Off => 1,
                    InputMode::Auto => 2,
                });
            }
            Target::Choice(index) => {
                match self.subpage.clone() {
                    Some(Subpage::WidgetPosition(widget)) => {
                        let Some(position) = WidgetPosition::from_cell(index) else {
                            return vec![];
                        };
                        if !self.preferences.can_place_widget(widget, position) {
                            return vec![];
                        }
                        let added = !self.preferences.has_widget(widget);
                        let changed = self.preferences.place_widget(widget, position);
                        self.preferences.set_widget_present(widget, true);
                        if added && widget.kind() == HomeWidget::Weather {
                            self.widget_weather_mut(widget).invalidate_forecast();
                        }
                        self.close_subpage();
                        return if changed || added {
                            vec![Effect::Save]
                        } else {
                            vec![]
                        };
                    }
                    Some(Subpage::WeatherStyle) => {
                        self.preferences.set_weather_widget_style(
                            self.active_weather,
                            crate::model::WeatherStyle::ALL
                                [index.min(crate::model::WeatherStyle::ALL.len() - 1)],
                        );
                    }
                    Some(Subpage::WeatherIcons) => {
                        let Some(style) = crate::model::WeatherIconStyle::ALL.get(index) else {
                            return vec![];
                        };
                        self.preferences
                            .edit_weather(self.active_weather, |config| config.icons = *style);
                    }
                    Some(Subpage::AppDrawerStyle) => {
                        self.preferences.app_drawer_style =
                            crate::model::AppDrawerStyle::ALL[index.min(1)];
                    }
                    Some(Subpage::AppSorting) => {
                        self.preferences.app_sorting = crate::model::AppSorting::ALL[index.min(1)];
                    }
                    Some(Subpage::RecentApps) => {
                        self.preferences.recent_apps_behavior =
                            crate::model::RecentAppsBehavior::ALL[index.min(2)];
                    }
                    Some(Subpage::ClockFormat) => self.preferences.hour_24 = index == 1,
                    Some(Subpage::TimeFormat) => self.preferences.show_seconds = index == 1,
                    Some(Subpage::DateFormat) => {
                        self.preferences.date_format = crate::model::DateFormat::ALL[index.min(3)];
                    }
                    Some(Subpage::InputIcons(id)) => {
                        let icon = if index == 0 {
                            ""
                        } else if let Some((icon, _)) = crate::model::INPUT_ICONS.get(index - 1) {
                            *icon
                        } else {
                            return vec![];
                        };
                        let changed = self.preferences.set_input_icon(&id, icon);
                        self.close_subpage();
                        return if changed { vec![Effect::Save] } else { vec![] };
                    }
                    Some(Subpage::Input(id)) => {
                        self.preferences.input_modes.insert(
                            id,
                            [InputMode::On, InputMode::Off, InputMode::Auto][index.min(2)],
                        );
                    }
                    Some(Subpage::Temperature) => {
                        self.preferences
                            .edit_weather(self.active_weather, |config| {
                                config.unit = if index == 1 {
                                    Unit::Fahrenheit
                                } else {
                                    Unit::Celsius
                                }
                            });
                    }
                    Some(Subpage::Language) => {
                        self.preferences.language =
                            Language::ALL[index.min(Language::ALL.len() - 1)];
                        self.weather.cancel_search();
                    }
                    Some(Subpage::TextRendering) => {
                        let mode = TextRendering::ALL[index.min(TextRendering::ALL.len() - 1)];
                        if mode != self.preferences.text_rendering {
                            self.preferences.text_rendering = mode;
                            self.notify(self.preferences.language.t("textRenderingRestart"));
                        }
                    }
                    Some(
                        Subpage::WeatherLocation
                        | Subpage::Market(_)
                        | Subpage::Greeting
                        | Subpage::Clock
                        | Subpage::AppDrawer
                        | Subpage::Weather
                        | Subpage::Shortcuts
                        | Subpage::Attributions
                        | Subpage::OnlineWallpapers,
                    ) => {
                        return vec![];
                    }
                    Some(Subpage::IptvSearchSettings) => return vec![],
                    Some(Subpage::MonsServerSync) => return vec![],
                    None => return vec![],
                }
                self.close_subpage();
                return vec![Effect::Save];
            }
            Target::MoveApp => {
                if let Some(Overlay::Options { id, .. }) = &self.overlay
                    && self.managing_apps()
                    && self.favorite_apps().iter().any(|app| &app.id == id)
                {
                    let id = id.clone();
                    self.open(0);
                    self.focus = Target::App(id.clone());
                    if let Some(index) = self.dock_apps().iter().position(|app| app.id == id) {
                        self.scroll_favorites(
                            index as f32 * self.dock_pitch_for(self.dock_apps().len()),
                        );
                    }
                    self.moving = Some(id);
                    self.notice = None;
                    self.pointer = false;
                    self.pressed = None;
                }
                return vec![];
            }
            Target::Option(index) => {
                if index == 2 {
                    if let Some(Overlay::Options { id, restore }) = &self.overlay
                        && crate::platform::can_uninstall(id)
                        && self.uninstalling.is_none()
                        && self.inventory.apps.iter().any(|app| &app.id == id)
                    {
                        self.overlay = Some(Overlay::Delete {
                            id: id.clone(),
                            restore: restore.clone(),
                        });
                        self.focus = Target::CancelDelete;
                        self.pointer = false;
                        self.pressed = None;
                        self.panel_started = None;
                    }
                    return vec![];
                }
                let Some(Overlay::Options { id, restore }) = self.overlay.take() else {
                    return vec![];
                };
                self.panel_started = None;
                let old_ids: Vec<_> = self.apps().iter().map(|a| a.id.clone()).collect();
                let old_index = old_ids.iter().position(|item| item == &id).unwrap_or(0);
                let mut favorites = self.preferences.favorites(&self.inventory.apps);
                let title = self
                    .inventory
                    .apps
                    .iter()
                    .find(|app| app.id == id)
                    .map_or(id.clone(), |app| app.title.clone());
                if index == 0 {
                    self.preferences.dock_unpinned.retain(|item| item != &id);
                    if favorites.contains(&id) {
                        self.preferences.dock_unpinned.push(id.clone());
                        favorites.retain(|item| item != &id);
                        self.notify(
                            self.preferences
                                .language
                                .format("favoriteRemoved", &[("app", &title)]),
                        );
                    } else {
                        favorites.push(id.clone());
                        self.notify(
                            self.preferences
                                .language
                                .format("favoriteAdded", &[("app", &title)]),
                        );
                    }
                    self.preferences.hidden.retain(|item| item != &id);
                    self.preferences.favorites = Some(favorites);
                } else if index == 1 {
                    if self.preferences.hidden.contains(&id) {
                        self.preferences.hidden.retain(|item| item != &id);
                        self.notify(
                            self.preferences
                                .language
                                .format("appRestored", &[("app", &title)]),
                        );
                    } else {
                        self.preferences.hidden.push(id.clone());
                        self.notify(
                            self.preferences
                                .language
                                .format("appHidden", &[("app", &title)]),
                        );
                    }
                }
                self.focus = restore;
                self.pointer = false;
                if let Target::App(id) = &self.focus {
                    let apps = self.apps();
                    if !apps.iter().any(|app| &app.id == id) {
                        self.focus = apps
                            .get(old_index.min(apps.len().saturating_sub(1)))
                            .map(|app| Target::App(app.id.clone()))
                            .unwrap_or_else(|| self.first_content());
                    }
                }
                self.reconcile_focus();
                return if index < 2 {
                    vec![Effect::Save]
                } else {
                    vec![]
                };
            }
            Target::CancelDelete => return self.back(),
            Target::ConfirmDelete => {
                if let Some(Overlay::BackgroundDelete { id, .. }) = self.overlay.clone() {
                    if self.can_delete_background(&id) && self.deleting_wallpaper.is_none() {
                        if crate::wallpapers::valid_id(&id) {
                            self.deleting_wallpaper = Some(id.clone());
                            self.focus = Target::CancelDelete;
                            return vec![Effect::DeleteWallpaper(id)];
                        }
                        // Packaged assets remain intact; persist removal from the gallery.
                        self.finish_background_delete(&id);
                        return vec![Effect::Save];
                    }
                    return vec![];
                }
                if let Some(Overlay::Delete { id, .. }) = &self.overlay
                    && self.uninstalling.is_none()
                    && crate::platform::can_uninstall(id)
                    && self.inventory.apps.iter().any(|app| &app.id == id)
                {
                    self.uninstalling = Some(id.clone());
                    self.focus = Target::CancelDelete;
                    return vec![Effect::Uninstall(id.clone())];
                }
            }
            Target::Key(index) => match KEYS[index] {
                "Space" => self.text(" "),
                "Delete" => self.delete(),
                "Clear" => match self.keyboard_field {
                    TextField::Location => self.weather.edit(String::new()),
                    TextField::InputName => self.input_name.clear(),
                    TextField::GreetingName => self.input_name.clear(),
                    TextField::Market(_) => self.input_name.clear(),
                    TextField::TmdbApiKey(_) => self.input_name.clear(),
                    TextField::IptvSearch
                    | TextField::IptvServer
                    | TextField::IptvUsername
                    | TextField::IptvPassword => self.input_name.clear(),
                },
                "Done" => return self.finish_text_input(),
                key => self.text(key),
            },
            _ => {}
        }
        vec![]
    }

    pub fn back(&mut self) -> Vec<Effect> {
        self.pointer = false;
        self.dirty = true;
        if self.moving.take().is_some() {
            return vec![];
        }
        if self.text_input_active() {
            return self.finish_text_input();
        }
        if self.iptv_search.open {
            self.iptv_search.open = false;
            self.focus = if self.page == Page::Home && self.iptv_search.recents {
                Target::HomeRecents
            } else {
                Target::UniversalSearch
            };
            self.dirty = true;
            return vec![];
        }
        if let Some(overlay) = self.overlay.take() {
            self.panel_started = None;
            if matches!(overlay, Overlay::UpdateConfirmation { .. }) {
                self.focus = Target::InstallUpdate;
                self.pressed = None;
                self.reconcile_focus();
                return vec![];
            }
            if let Overlay::WidgetCatalog { restore, .. } = overlay {
                self.focus = restore;
                self.pressed = None;
                return vec![];
            }
            if let Overlay::WidgetOptions { cell } = overlay {
                self.focus = Target::WidgetCell(cell);
                self.pressed = None;
                return vec![];
            }
            if matches!(overlay, Overlay::Settings) {
                self.focus = Target::SettingsMenu;
                self.pressed = None;
                return vec![];
            }
            if let Overlay::BackgroundDelete { id, restore } = overlay {
                self.overlay = Some(Overlay::BackgroundOptions { id, restore });
                self.focus = Target::DeleteBackground;
                self.pressed = None;
                return vec![];
            }
            if let Overlay::BackgroundOptions { id, .. } = overlay {
                self.focus = self.background_target(&id);
                self.pressed = None;
                return vec![];
            }
            if matches!(overlay, Overlay::WallpaperUpload) {
                self.wallpaper_upload = None;
                self.focus = Target::UploadWallpaper;
                self.pressed = None;
                return vec![];
            }
            if matches!(overlay, Overlay::TileEditor) {
                self.tile_editor = None;
                self.focus = Target::TileEditor;
                self.pressed = None;
                return vec![];
            }
            if let Overlay::Delete { id, restore } = overlay {
                self.overlay = Some(Overlay::Options { id, restore });
                self.focus = Target::Option(2);
                self.pressed = None;
                return vec![];
            }
            if matches!(overlay, Overlay::Recents { .. }) {
                self.recents.closing_focus = Some(self.focus.clone());
                self.recents.updated = Instant::now();
                self.pressed = None;
                if self.preferences.reduced_motion {
                    self.recents.visibility = 0.;
                    self.recents.closing_focus = None;
                }
            }
            if let Overlay::Options { restore, .. }
            | Overlay::Recents { restore }
            | Overlay::TmdbFavorites { restore } = overlay
            {
                self.focus = restore;
                self.recents.pending = None;
                self.reconcile_focus();
                return vec![];
            }
            self.focus = self.keyboard_return();
            return self.commit_text_input();
        }
        if matches!(self.focus, Target::TmdbMoviePlay) {
            // Back leaves the movie banner for the Home card that opened it.
            self.tmdb_movie_card = None;
            return self.leave_tmdb_detail();
        }
        // One level at a time: an episode goes back to its season, a season to the series page, and
        // the series page leaves the detail, to the favourites or the Home card it came from.
        match self.focus {
            Target::TmdbEpisode(_) => {
                self.focus = Target::TmdbSeason(self.tmdb_detail_season.unwrap_or(0));
                self.pressed = None;
                return vec![];
            }
            Target::TmdbSeason(_) => {
                self.cancel_detail_load();
                self.tmdb_detail_season = None;
                self.focus = self.tmdb_detail_card.map_or(
                    Target::TmdbDetail {
                        section: usize::MAX,
                        slot: 0,
                    },
                    |(section, slot)| Target::TmdbDetail { section, slot },
                );
                self.pressed = None;
                return vec![];
            }
            Target::TmdbDetail { .. } | Target::DetailClose => {
                self.tmdb_detail_item = None;
                return self.leave_tmdb_detail();
            }
            _ => {}
        }
        if self.cinema_home() && self.cinema_browse {
            self.cinema_browse = false;
            self.focus = Target::CinemaHome;
            return vec![];
        }
        if self.page == Page::Settings && matches!(self.focus, Target::Sidebar(_)) {
            self.open(0);
            return vec![];
        }
        if self.page == Page::Settings && self.subpage.is_some() {
            self.close_subpage();
            return vec![];
        }
        if self.page == Page::Settings && !matches!(self.focus, Target::Nav(_)) {
            self.focus = Target::Sidebar(self.section);
            self.scroll = 0.;
            return vec![];
        }
        if self.page != Page::Home {
            self.open(0);
            self.focus = self.first_content();
        }
        vec![]
    }
}

include!("cinema_state.rs");
include!("library_state.rs");

#[cfg(test)]
mod panel_request_tests {
    use super::*;
    use crate::tmdb::{TmdbItems, TmdbReply, TmdbSection, TmdbService};
    #[test]
    fn seasons_preview_only_accepts_current_episode_reply() {
        let mut prefs = Preferences::default();
        prefs.tmdb_api_key.clear();
        prefs.tmdb_language = "es-ES".into();
        let mut s = State::new(prefs);
        let (service, replies, request) = TmdbService::test_queue();
        s.tmdb_service = service;
        s.preferences
            .tmdb_favorites
            .push(crate::model::TmdbFavorite {
                media: TmdbCardMediaType::Anime,
                tmdb_id: 42,
                title: "Test".into(),
                year: String::new(),
                rating: 0.,
                poster_path: None,
                backdrop_path: None,
                overview: String::new(),
            });
        s.focus = Target::HomeFavorites;
        s.activate();
        s.activate();
        let (id, tv, season, config) = request();
        assert_eq!((tv, season), (42, None));
        assert_eq!(config.language, "es-ES");
        let reply = |request_id, result| {
            replies
                .send(TmdbReply {
                    request_id,
                    section: TmdbSection::TrendingMovies,
                    page: 0,
                    config: config.clone(),
                    result: Ok(result),
                })
                .unwrap()
        };
        let seasons=serde_json::from_value(serde_json::json!([{"season_number":2,"air_date":null},{"season_number":1,"overview":null}])).unwrap();
        reply(id, TmdbItems::Seasons(seasons));
        s.tmdb_tick(true);
        assert_eq!(s.focus, Target::TmdbSeason(0));
        assert_eq!(s.tmdb_detail_season, Some(0));
        s.episode_due = Some(Instant::now());
        s.tmdb_tick(true);
        let (first, _, n, _) = request();
        assert_eq!(n, Some(1));
        s.direction(Direction::Down, &[]);
        s.direction(Direction::Right, &[]);
        let (second, _, n, _) = request();
        assert_eq!(n, Some(2));
        let episodes = |season| {
            TmdbItems::Episodes(serde_json::from_value(serde_json::json!([{"season_number":season,"episode_number":1,"air_date":null,"name":null}])).unwrap())
        };
        reply(first, episodes(1));
        s.tmdb_tick(true);
        assert!(s.tmdb_detail_episodes.is_empty() && s.tmdb_detail_loading);
        reply(second, episodes(2));
        s.tmdb_tick(true);
        assert_eq!(s.tmdb_detail_episodes[0].season_number, 2);
        assert_eq!(s.focus, Target::TmdbEpisode(0));
        s.back();
        assert_eq!(s.focus, Target::TmdbSeason(1));
        s.focus = Target::DetailClose;
        s.activate();
        assert_eq!(s.focus, Target::FavoriteCard(0, 0));
    }
}
