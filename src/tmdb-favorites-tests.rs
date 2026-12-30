//! Favourites and the movie detail banner: starring with green, the favourites overlay and leaving it.
use crate::{
    model::Preferences,
    state::{Direction, Effect, Overlay, State, Target, TmdbCard, TmdbCardMediaType},
    tmdb::{TmdbItems, TmdbMovie, TmdbResponse, TmdbSection},
};

fn card(id: u32, media_type: TmdbCardMediaType) -> TmdbCard {
    TmdbCard {
        title: format!("Title {id}"),
        year: "2001".to_owned(),
        rating: 7.5,
        poster: None,
        tmdb_id: id,
        media_type,
        poster_path: Some(format!("/p{id}.jpg")),
        backdrop_path: Some(format!("/b{id}.jpg")),
        overview: format!("Synopsis {id}"),
    }
}

fn titles(state: &State, kind: TmdbCardMediaType) -> Vec<String> {
    state
        .favorite_cards(kind)
        .into_iter()
        .map(|card| card.title)
        .collect()
}

#[test]
fn starred_titles_are_kept_by_kind_and_removed_when_starred_again() {
    let mut state = State::new(Preferences::default());
    let movie = card(1, TmdbCardMediaType::Movie);
    assert_eq!(state.toggle_favorite(&movie), vec![Effect::Save]);
    state.toggle_favorite(&card(2, TmdbCardMediaType::Series));
    assert_eq!(titles(&state, TmdbCardMediaType::Movie), ["Title 1"]);
    assert_eq!(titles(&state, TmdbCardMediaType::Series), ["Title 2"]);
    assert!(titles(&state, TmdbCardMediaType::Anime).is_empty());
    state.toggle_favorite(&movie);
    assert!(titles(&state, TmdbCardMediaType::Movie).is_empty());
}

#[test]
fn quick_green_opens_favourites_and_long_green_stars_the_focused_title() {
    let mut state = State::new(Preferences::default());
    // Even an empty collection has a filter and a way back.
    assert!(state.green_release(false).is_empty());
    assert_eq!(state.focus, Target::LibraryFilter(0));
    state.back();
    // A long press on the movie banner stars its title.
    state.tmdb_movie_card = Some(card(7, TmdbCardMediaType::Movie));
    state.focus = Target::TmdbMoviePlay;
    assert_eq!(state.green_release(true), vec![Effect::Save]);
    assert_eq!(titles(&state, TmdbCardMediaType::Movie), ["Title 7"]);
    // A quick press now opens the favourites on the first starred title; another closes them.
    assert!(state.green_release(false).is_empty());
    assert!(matches!(state.overlay, Some(Overlay::TmdbFavorites { .. })));
    assert_eq!(state.focus, Target::FavoriteCard(3, 0));
    state.green_release(false);
    assert!(state.overlay.is_none());
}

#[test]
fn starred_movie_opens_its_banner_and_back_leaves_it() {
    let mut state = State::new(Preferences::default());
    state.toggle_favorite(&card(3, TmdbCardMediaType::Movie));
    state.overlay = Some(Overlay::TmdbFavorites {
        restore: Target::Nav(0),
    });
    state.focus = Target::FavoriteCard(3, 0);
    assert!(state.activate().is_empty());
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::TmdbMoviePlay);
    assert_eq!(
        state
            .tmdb_movie_card
            .as_ref()
            .map(|card| card.overview.as_str()),
        Some("Synopsis 3")
    );
    assert!(state.back().is_empty());
    assert!(state.tmdb_movie_card.is_none());
    // Back returns to the favourites overlay on the same title; another Back closes it.
    assert!(matches!(state.overlay, Some(Overlay::TmdbFavorites { .. })));
    assert_eq!(state.focus, Target::FavoriteCard(3, 0));
    assert!(state.back().is_empty());
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::Nav(0));
}

#[test]
fn back_from_a_favourite_series_returns_to_the_overlay_and_back_again_closes_it() {
    let mut state = State::new(Preferences::default());
    state.toggle_favorite(&card(5, TmdbCardMediaType::Series));
    state.overlay = Some(Overlay::TmdbFavorites {
        restore: Target::Nav(0),
    });
    state.focus = Target::FavoriteCard(2, 0);
    state.activate();
    assert!(state.overlay.is_none());
    assert!(matches!(state.focus, Target::TmdbDetail { .. }));
    assert!(state.back().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::TmdbFavorites { .. })));
    assert_eq!(state.focus, Target::FavoriteCard(2, 0));
    assert!(state.back().is_empty());
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::Nav(0));
}

#[test]
fn back_in_a_favourite_series_goes_one_level_at_a_time() {
    let mut state = State::new(Preferences::default());
    state.toggle_favorite(&card(6, TmdbCardMediaType::Series));
    state.overlay = Some(Overlay::TmdbFavorites {
        restore: Target::Nav(0),
    });
    state.focus = Target::FavoriteCard(2, 0);
    state.activate();
    // An episode of the second season: Back goes to that season, then to the series page.
    state.focus = Target::TmdbEpisode(0);
    state.tmdb_detail_season = Some(1);
    assert!(state.back().is_empty());
    assert_eq!(state.focus, Target::TmdbSeason(1));
    assert_eq!(state.tmdb_detail_season, Some(1));
    assert!(state.back().is_empty());
    assert_eq!(state.tmdb_detail_season, None);
    assert!(matches!(state.focus, Target::TmdbDetail { .. }));
    // The series page leaves the detail and returns to the favourites overlay.
    assert!(state.back().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::TmdbFavorites { .. })));
    assert_eq!(state.focus, Target::FavoriteCard(2, 0));
}

#[test]
fn mixed_rail_filters_keep_original_card_identity() {
    let mut state = State::new(Preferences::default());
    state.toggle_favorite(&card(1, TmdbCardMediaType::Anime));
    state.toggle_favorite(&card(2, TmdbCardMediaType::Anime));
    state.toggle_favorite(&card(3, TmdbCardMediaType::Series));
    state.overlay = Some(Overlay::TmdbFavorites {
        restore: Target::Nav(0),
    });
    state.focus = Target::FavoriteCard(0, 0);
    state.direction(Direction::Right, &[]);
    assert_eq!(state.focus, Target::FavoriteCard(0, 1));
    state.direction(Direction::Right, &[]);
    assert_eq!(state.focus, Target::FavoriteCard(2, 0));
    state.direction(Direction::Up, &[]);
    assert_eq!(state.focus, Target::LibraryFilter(0));
    state.direction(Direction::Right, &[]);
    state.activate();
    assert_eq!(state.focus, Target::FavoriteCard(0, 0));
    state.direction(Direction::Right, &[]);
    state.direction(Direction::Right, &[]);
    assert_eq!(state.focus, Target::FavoriteCard(0, 1));
    state.direction(Direction::Up, &[]);
    state.direction(Direction::Up, &[]);
    state.direction(Direction::Right, &[]);
    assert_eq!(state.focus, Target::LibraryRemove);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.focus, Target::FavoriteCard(0, 0));
    assert_eq!(titles(&state, TmdbCardMediaType::Anime), ["Title 1"]);
    assert_eq!(titles(&state, TmdbCardMediaType::Series), ["Title 3"]);
}

#[test]
fn home_movie_card_opens_its_banner_with_the_synopsis_not_a_search() {
    let mut state = State::new(Preferences::default());
    let movie = TmdbMovie {
        id: 9,
        title: "Film Nine".to_owned(),
        original_title: "Film Nine".to_owned(),
        overview: "A story".to_owned(),
        poster_path: Some("/p9.jpg".to_owned()),
        backdrop_path: Some("/b9.jpg".to_owned()),
        release_date: "2010-01-01".to_owned(),
        vote_average: 6.0,
        genre_ids: Vec::new(),
        adult: false,
    };
    let section = TmdbSection::TrendingMovies;
    state.tmdb_sections[section.index()] =
        crate::state::TmdbSectionState::Loaded(TmdbItems::Movies(TmdbResponse {
            page: 1,
            results: vec![movie],
            total_pages: 1,
            total_results: 1,
        }));
    state.focus = Target::TmdbCard(section.index(), 0);
    assert!(state.activate().is_empty());
    assert_eq!(state.focus, Target::TmdbMoviePlay);
    assert_eq!(
        state
            .tmdb_movie_card
            .as_ref()
            .map(|card| card.overview.as_str()),
        Some("A story")
    );
    // The rails stay still under the banner, so Back lands on the same title.
    let later = std::time::Instant::now() + crate::state::TMDB_ROTATE_EVERY;
    assert!(!state.rotate_tmdb_rails(later, true));
    // Back returns to the Home card that opened the banner.
    assert!(state.back().is_empty());
    assert_eq!(state.focus, Target::TmdbCard(section.index(), 0));
}

#[test]
fn history_actions_and_filters_keep_focus_inside_each_panel() {
    use Direction::*;
    for (theme, _) in crate::model::THEMES {
        let mut s = super::ready();
        s.preferences.home_theme = theme.into();
        s.preferences.iptv_recents=(0..12).map(|i|serde_json::from_value(serde_json::json!({"title":format!("Title {i}"),"id":i.to_string(),"episode":{"series_id":i.to_string(),"season":1,"number":2}})).unwrap()).collect();
        s.open(0);
        s.focus = Target::HomeRecents;
        s.activate();
        let step = |s: &mut State, d| {
            s.direction(d, &super::controls(s));
            assert!(
                super::controls(s).iter().any(|c| c.target == s.focus),
                "{theme} {:?}",
                s.focus
            );
        };
        for _ in 0..11 {
            step(&mut s, Right)
        }
        assert_eq!(s.focus, Target::IptvResult(11));
        step(&mut s, Up);
        step(&mut s, Right);
        assert_eq!(s.focus, Target::IptvNext(11));
        step(&mut s, Up);
        s.activate();
        assert_eq!(s.focus, Target::HomeRecents);
        for i in 1..12 {
            s.toggle_favorite(&card(i, TmdbCardMediaType::Movie));
        }
        s.focus = Target::HomeFavorites;
        s.activate();
        for _ in 0..10 {
            step(&mut s, Right)
        }
        assert_eq!(s.focus, Target::FavoriteCard(3, 10));
        step(&mut s, Up);
        step(&mut s, Up);
        s.activate();
        assert_eq!(s.focus, Target::TmdbMoviePlay);
        s.back();
        assert_eq!(s.focus, Target::FavoriteCard(3, 10));
        s.back();
        assert_eq!(s.focus, Target::HomeFavorites);
    }
}
