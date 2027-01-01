use crate::{
    model::{App, Input, InputMode, Preferences, demo_inventory},
    platform::{normalize_apps, normalize_inputs},
    state::{Direction, Effect, Overlay, Page, State, Target},
    storage, view,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant},
};

#[path = "recents-tests.rs"]
mod recent_tests;

#[path = "wallpapers-ui-tests.rs"]
mod wallpaper_tests;

#[path = "input-refresh-tests.rs"]
mod input_refresh_tests;

#[path = "tmdb-favorites-tests.rs"]
mod tmdb_favorites_tests;

#[path = "input-icon-tests.rs"]
mod input_icon_tests;

#[path = "glass-home-tests.rs"]
mod glass_home_tests;

#[path = "app-sorting-tests.rs"]
mod app_sorting_tests;

#[path = "app-drawer-tests.rs"]
mod app_drawer_tests;

#[path = "markets-ui-tests.rs"]
mod markets_ui_tests;
#[path = "weather-style-tests.rs"]
mod weather_style_tests;

#[path = "settings-contrast-tests.rs"]
mod settings_contrast_tests;

#[path = "attributions-tests.rs"]
mod attributions_tests;

fn ready() -> State {
    let mut state = State::new(Preferences::default());
    // Tests start with no weather configured.
    state.preferences.weather_location = None;
    // Placement tests were written against the arrangement before the TV layout became the
    // default, so they keep its cells: greeting top left, weather in the cell below it.
    state.preferences.greeting_position = crate::model::WidgetPosition { column: 0, row: 0 };
    state.preferences.weather_position = crate::model::WidgetPosition { column: 0, row: 1 };
    // The default TMDB rails occupy grid cells; widget-placement tests start from a bare grid.
    // Rail behaviour has its own tests.
    state.preferences.trending_movies.enabled = false;
    state.preferences.trending_series.enabled = false;
    state.preferences.trending_anime.enabled = false;
    state.preferences.trending_doramas.enabled = false;
    state.set_inventory(demo_inventory(), None);
    state
}

#[test]
fn magic_remote_hold_threshold_does_not_change_remote_ok_threshold() {
    use std::time::{Duration, Instant};
    let mut press = crate::Press {
        target: Target::App("netflix".into()),
        start: Instant::now(),
        held: false,
        pointer: false,
        pointer_gap: None,
    };
    assert_eq!(press.hold_after(), Duration::from_millis(600));
    press.pointer = true;
    assert_eq!(press.hold_after(), Duration::from_millis(1100));
}

#[test]
fn pointer_gap_blocks_holds_and_expires_without_more_motion() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let mut press = crate::Press {
        target: Target::App("netflix".into()),
        start: now - Duration::from_millis(1200),
        held: false,
        pointer: true,
        pointer_gap: None,
    };
    assert!(press.hold_ready(now));
    assert!(press.pointer_motion(None, now));
    // Even at the hold threshold, an off-target cursor cannot open move/options.
    assert!(!press.hold_ready(now));
    // More empty-space motion must not restart the grace period.
    assert!(press.pointer_motion(None, now + Duration::from_millis(100)));
    let expired = now + crate::Press::POINTER_GAP_GRACE;
    assert!(press.gap_expired(expired));
    assert!(!press.hold_ready(expired));
    assert!(!press.pointer_motion(Some(&press.target.clone()), expired));
}

#[test]
fn pointer_gap_reentry_preserves_only_brief_same_target_presses() {
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let mut press = crate::Press {
        target: Target::App("netflix".into()),
        start: now - Duration::from_millis(1100),
        held: false,
        pointer: true,
        pointer_gap: None,
    };
    assert!(press.pointer_motion(None, now));
    assert!(press.pointer_motion(Some(&press.target.clone()), now + Duration::from_millis(50)));
    assert!(press.pointer_gap.is_none());
    assert!(press.hold_ready(now + Duration::from_millis(50)));
    assert!(!press.pointer_motion(Some(&Target::SettingsMenu), now));
}

#[test]
fn mixed_pointer_and_ok_releases_do_not_consume_each_other() {
    use std::time::Instant;
    for pointer in [false, true] {
        let mut press = Some(crate::Press {
            target: Target::App("netflix".into()),
            start: Instant::now(),
            held: false,
            pointer,
            pointer_gap: None,
        });
        assert!(crate::Press::release(&mut press, !pointer).is_none());
        assert!(press.is_some());
        assert!(crate::Press::release(&mut press, pointer).is_some());
        assert!(press.is_none());
        assert!(crate::Press::release(&mut press, pointer).is_none());
    }
}

#[test]
fn animations_are_paced_when_vsync_is_unavailable() {
    use std::time::Duration;

    assert_eq!(crate::animation_wait(false, Duration::ZERO), 16);
    assert_eq!(crate::animation_wait(false, Duration::from_millis(5)), 11);
    assert_eq!(crate::animation_wait(false, Duration::from_millis(16)), 0);
    assert_eq!(crate::animation_wait(false, Duration::from_millis(30)), 0);
    assert_eq!(crate::animation_wait(true, Duration::ZERO), 0);
}

#[test]
fn tv_app_and_device_settings_launches_are_quiet_and_guarded() {
    for (id, resume) in [("netflix", true), ("com.palm.app.settings", false)] {
        let mut state = ready();
        let mut requests = Vec::new();
        crate::launch_app(&mut state, true, id.into(), resume, |request| {
            requests.push(request)
        });
        assert!(state.launching);
        assert!(state.notice.is_none());
        assert!(match &requests[..] {
            [crate::Request::ResumeApp(app)] if resume => app == id,
            [crate::Request::Launch(app)] if !resume => app == id,
            _ => false,
        });
        crate::launch_app(&mut state, true, id.into(), resume, |_| {
            panic!("a pending launch must not be sent twice")
        });
        assert!(state.notice.is_none());
    }
}

#[test]
fn desktop_app_and_device_settings_launches_keep_preview_notices() {
    for id in ["netflix", "com.palm.app.settings"] {
        let mut state = ready();
        crate::launch_app(&mut state, false, id.into(), false, |_| {
            panic!("desktop previews must not call TV services")
        });
        assert!(!state.launching);
        let title = state
            .inventory
            .apps
            .iter()
            .find(|app| app.id == id)
            .map_or(id, |app| app.title.as_str());
        assert_eq!(
            state.notice.as_ref().unwrap().0,
            state
                .preferences
                .language
                .format("desktopPreview", &[("app", title)])
        );
    }
}

#[test]
fn scroll_preview_launches_still_show_a_notice_without_sending_requests() {
    for webos in [false, true] {
        let mut state = ready();
        crate::launch_app(
            &mut state,
            webos,
            "com.luma.scroll-preview.000".into(),
            true,
            |_| panic!("scroll-preview placeholders must never launch"),
        );
        assert!(!state.launching);
        assert_eq!(
            state.notice.unwrap().0,
            state.preferences.language.t("scrollTestOnly")
        );
    }
}

#[test]
fn ui_sounds_default_off_and_toggle_without_moving_controls() {
    assert!(!Preferences::default().ui_sounds);
    let legacy: Preferences = serde_json::from_value(json!({"hour_24": true})).unwrap();
    assert!(!legacy.ui_sounds);
    assert!(legacy.hour_24);
    for pointer in [false, true] {
        let mut state = ready();
        state.open(2);
        state.direction(Direction::Right, &controls(&state));
        for _ in 0..2 {
            state.direction(Direction::Down, &controls(&state));
        }
        assert_eq!(state.focus, Target::Setting(11));
        state.pointer = pointer;
        let before = controls(&state)
            .into_iter()
            .find(|c| c.target == state.focus)
            .unwrap()
            .rect;
        assert_eq!(state.activate(), [Effect::Save]);
        assert!(state.preferences.ui_sounds);
        assert_eq!(state.focus, Target::Setting(11));
        let loaded: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&state.preferences).unwrap()).unwrap();
        assert!(loaded.ui_sounds);
        assert_eq!(loaded.hour_24, state.preferences.hour_24);
        let after = controls(&state)
            .into_iter()
            .find(|c| c.target == state.focus)
            .unwrap()
            .rect;
        assert_eq!(
            (before.x, before.y, before.w, before.h),
            (after.x, after.y, after.w, after.h)
        );
        assert_eq!(state.activate(), [Effect::Save]);
        assert!(!state.preferences.ui_sounds);
        state.back();
        assert!(!state.preferences.ui_sounds);
    }
}

fn manage_apps(state: &mut State) {
    state.open(2);
    state.section = crate::state::APPS_SECTION;
}

#[test]
fn automatic_home_inventory_refresh_coalesces_lifecycle_events() {
    let now = Instant::now();
    let mut last = None;
    assert!(!crate::home_inventory_due(&mut last, true, now));
    assert!(crate::home_inventory_due(&mut last, false, now));
    assert!(!crate::home_inventory_due(
        &mut last,
        false,
        now + Duration::from_secs(29)
    ));
    assert!(crate::home_inventory_due(
        &mut last,
        false,
        now + Duration::from_secs(30)
    ));
}

#[test]
fn home_resume_preserves_a_focused_dock_tile() {
    let mut state = ready();
    state.preferences.favorites = Some(vec!["youtube.leanback.v4".into(), "netflix".into()]);
    state.open(0);
    state.focus = Target::App("netflix".into());
    state.home_scroll = 10.;
    assert!(state.resume_home().is_empty());
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert_eq!(state.home_scroll, 10.);
}

#[test]
fn home_focus_recovery_selects_the_first_favorite_and_ignores_stationary_pointer_events() {
    let mut state = ready();
    state.preferences.favorites = Some(vec!["youtube.leanback.v4".into(), "netflix".into()]);
    state.open(2);
    assert!(!crate::home_on_focus(&state, true, false));
    state.open(1);
    assert!(crate::home_on_focus(&state, true, false));
    assert!(!crate::home_on_focus(&state, false, false));
    assert!(!crate::home_on_focus(&state, true, true));
    state.loading = true;
    assert!(!crate::home_on_focus(&state, true, false));
    state.loading = false;
    state.overlay = Some(Overlay::SystemKeyboard);
    assert!(!crate::home_on_focus(&state, true, false));
    state.overlay = None;
    state.hover = Some(Target::UniversalSearch);
    state.return_home();
    assert_eq!(state.focus, Target::App("youtube.leanback.v4".into()));
    assert!(state.hover.is_none());
    assert!(!crate::pointer_motion_active(&state, 0, 0));
    assert!(crate::pointer_motion_active(&state, 1, 0));
    assert!(crate::pointer_motion_active(&state, 0, -1));
    state.pointer = true;
    assert!(crate::pointer_motion_active(&state, 0, 0));
    state.set_inventory(demo_inventory(), None);
    assert_eq!(state.focus, Target::App("youtube.leanback.v4".into()));
}

#[test]
fn restored_pointer_position_does_not_steal_home_focus_even_with_a_relative_delta() {
    let mut state = ready();
    let mut motion = crate::PointerMotion::default();
    let favorite = Target::App("netflix".into());
    for (x, y) in [(1800, 100), (1600, 120), (1700, 90)] {
        state.pointer_focus(Target::UniversalSearch);
        let now = Instant::now();
        motion.reset_at(now);
        let resumed = now + Duration::from_millis(750);
        state.return_home();
        assert_eq!(state.focus, favorite);
        assert!(!motion.accept_at(&state, (x, y), (x, y), resumed));
        assert!(!motion.accept_at(&state, (x, y), (5, -3), resumed));
        assert!(!motion.accept_at(&state, (x, y), (0, 0), resumed));
        assert_eq!(state.focus, favorite);
        // Real movement after the position baseline still enables pointer use.
        assert!(motion.accept_at(&state, (x + 1, y), (1, 0), resumed));
        state.pointer_focus(Target::UniversalSearch);
        assert!(state.pointer);
        assert!(motion.accept_at(&state, (x + 2, y), (1, 0), resumed));
    }
}

#[test]
fn home_return_suppresses_continuing_pointer_motion_until_the_grace_period_ends() {
    let mut state = ready();
    let mut motion = crate::PointerMotion::default();
    let now = Instant::now();
    motion.reset_at(now);
    state.return_home();
    for millis in [0, 100, 400, 749] {
        let x = 1600 + millis as i32;
        assert!(!motion.accept_at(
            &state,
            (x, 100),
            (10, 2),
            now + Duration::from_millis(millis)
        ));
        assert_eq!(state.focus, Target::App("netflix".into()));
    }
    let resumed = now + Duration::from_millis(750);
    // No stale hover is applied on expiry. A fresh position change is required.
    assert!(!motion.accept_at(&state, (2349, 100), (10, 2), resumed));
    assert!(motion.accept_at(&state, (2350, 100), (1, 0), resumed));
    // Explicit clicks bypass hover suppression and can still focus immediately.
    motion.reset_at(resumed);
    state.pointer_focus(Target::UniversalSearch);
    assert_eq!(state.focus, Target::UniversalSearch);
    assert!(state.pointer);
    assert!(!motion.accept_at(&state, (1600, 100), (10, 2), resumed));
}

#[test]
fn general_settings_follow_the_visible_order_for_remote_navigation() {
    let mut state = ready();
    state.open(2);
    state.direction(Direction::Right, &controls(&state));
    for index in [1, 4, 11, 13, 12, 2] {
        assert_eq!(state.focus, Target::Setting(index));
        state.direction(Direction::Down, &controls(&state));
    }
}

#[test]
fn home_relaunch_returns_from_apps_and_settings() {
    for page in [1, 2] {
        let mut state = ready();
        state.open(page);
        state.scroll = 400.;
        state.subpage = Some(crate::state::Subpage::Clock);
        state.pointer = true;
        state.pressed = Some(Target::Nav(page));
        state.dirty = false;

        assert!(state.return_home().is_empty());
        assert_eq!(state.page, Page::Home);
        assert_eq!(state.focus, Target::App("netflix".into()));
        assert_eq!(state.scroll, 0.);
        assert!(state.subpage.is_none());
        assert!(!state.pointer);
        assert!(state.pressed.is_none());
        assert!(state.dirty);
        assert!(state.return_home().is_empty());
        assert!(state.overlay.is_none(), "Home again must not open Recents");
    }
}

#[test]
fn foreground_home_key_is_native_only_without_a_takeover_or_chooser_requirement() {
    let key = sdl2::keyboard::Keycode::from_i32(crate::sdl_events::WEBOS_HOME_KEYCODE).unwrap();
    assert!(crate::is_home(key, true));
    assert!(!crate::is_home(key, false));
    for key in [
        sdl2::keyboard::Keycode::AcBack,
        sdl2::keyboard::Keycode::Escape,
        sdl2::keyboard::Keycode::Return,
    ] {
        assert!(!crate::is_home(key, true));
    }
}

#[test]
fn foreground_home_navigation_stays_at_root_and_a_second_delivery_is_harmless() {
    for page in [0, 1, 2] {
        let mut state = ready();
        state.open(page);
        state.pressed = Some(Target::Nav(page));
        for _ in 0..2 {
            assert!(state.return_home().is_empty());
            assert_eq!(state.page, Page::Home);
            assert_eq!(state.drawer_visibility, 0.);
            assert!(state.pressed.is_none());
            assert!(state.overlay.is_none());
            assert_eq!(state.recents.visibility, 0.);
        }
    }
}

#[test]
fn home_relaunch_skips_drawer_animation_and_restores_home_scene() {
    for (style, reduced_motion) in [
        (crate::model::AppDrawerStyle::Minimal, false),
        (crate::model::AppDrawerStyle::Minimal, true),
        (crate::model::AppDrawerStyle::Tvos, false),
        (crate::model::AppDrawerStyle::Tvos, true),
    ] {
        for visibility in [0., 0.4, 1.] {
            let mut state = ready();
            state.preferences.app_drawer_style = style;
            state.preferences.reduced_motion = reduced_motion;
            state.preferences.favorites = Some(vec!["netflix".into()]);
            state.open(0);
            let home_draws = scene(&state).draw.len();
            let home_dock_y = state.dock_y();
            let dock_cards = state.dock_apps().len();
            state.open(1);
            state.drawer_visibility = visibility;
            state.focus = Target::App("youtube.leanback.v4".into());

            assert!(state.return_home().is_empty());
            assert_eq!(state.drawer_visibility, 0.);
            assert_eq!(state.dock_y(), home_dock_y);
            assert!(!state.animating());
            let rendered = scene(&state);
            assert_eq!(
                rendered
                    .controls
                    .iter()
                    .filter(|control| matches!(control.target, Target::App(_)))
                    .count(),
                dock_cards
            );
            assert_eq!(rendered.draw.len(), home_draws);
            state.tick();
            assert_eq!(state.drawer_visibility, 0.);
        }
    }
}

#[test]
fn home_relaunch_dismisses_overlays_without_cancelling_mutations() {
    for overlay in [
        Overlay::Options {
            id: "test.app".into(),
            restore: Target::Nav(1),
        },
        Overlay::Delete {
            id: "test.app".into(),
            restore: Target::Nav(1),
        },
        Overlay::WallpaperUpload,
        Overlay::UpdateConfirmation {
            version: "4.0.0".into(),
        },
        Overlay::BackgroundOptions {
            id: "dunes".into(),
            restore: Target::Sidebar(1),
        },
        Overlay::BackgroundDelete {
            id: "dunes".into(),
            restore: Target::Sidebar(1),
        },
    ] {
        let mut state = ready();
        state.open(2);
        state.overlay = Some(overlay);
        state.panel_started = Some(std::time::Instant::now());
        state.wallpaper_upload = Some(Err("test".into()));
        state.uninstalling = Some("test.app".into());
        state.deleting_wallpaper = Some("dunes".into());
        state.moving = Some("test.app".into());

        assert!(state.return_home().is_empty());
        assert_eq!(state.page, Page::Home);
        assert!(state.overlay.is_none());
        assert!(state.panel_started.is_none());
        assert!(state.wallpaper_upload.is_none());
        assert!(state.moving.is_none());
        assert_eq!(state.uninstalling.as_deref(), Some("test.app"));
        assert_eq!(state.deleting_wallpaper.as_deref(), Some("dunes"));
    }
}

#[test]
fn home_relaunch_commits_keyboard_edits_before_clearing_the_subpage() {
    for system in [false, true] {
        let mut state = ready();
        state.open(2);
        state.subpage = Some(crate::state::Subpage::Input("HDMI_1".into()));
        state.open_keyboard(crate::state::TextField::InputName);
        if system {
            state.overlay = Some(Overlay::SystemKeyboard);
        }
        state.text("Console");

        assert_eq!(state.return_home(), vec![Effect::Save]);
        assert_eq!(
            state
                .preferences
                .input_names
                .get("HDMI_1")
                .map(String::as_str),
            Some("Console")
        );
        assert_eq!(state.page, Page::Home);
        assert_eq!(state.focus, Target::App("netflix".into()));
        assert!(!state.text_input_active());
        assert!(state.subpage.is_none());
    }
}

#[test]
fn home_relaunch_dismisses_recents_and_ignores_its_pending_reply() {
    let mut state = ready();
    state.open(1);
    state.open_recents();
    state.recents.visibility = 1.;
    state.recents.closing_focus = Some(Target::RecentEmpty);
    assert!(state.recents.pending.is_some());
    let generation = state.recents.generation;
    let command = state.recents.pending.clone().unwrap();

    assert!(state.return_home().is_empty());
    assert_eq!(state.page, Page::Home);
    assert!(state.overlay.is_none());
    assert!(state.recents.pending.is_none());
    assert_eq!(state.recents.visibility, 0.);
    assert!(state.recents.closing_focus.is_none());
    assert!(
        state
            .recent_response(generation, command, Ok(Some(vec![])))
            .is_empty()
    );
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.overlay.is_none());
}

fn scene(state: &State) -> view::Scene {
    let assets = view::Assets {
        root: PathBuf::new(),
        version: "test".into(),
        metrics: BTreeMap::new(),
        artwork: crate::app_artwork::Service::new(false),
    };
    view::scene(state, &assets, time::OffsetDateTime::UNIX_EPOCH)
}

fn controls(state: &State) -> Vec<crate::state::Control> {
    scene(state).controls
}

#[test]
fn launcher_brasa_home_marker_and_up_follow_the_visible_shelf() {
    use crate::renderer::Draw;
    let mut s = ready();
    s.preferences.home_theme = "brasa".into();
    s.preferences.iptv_recents = serde_json::from_value(json!([{
        "title":"Demo", "id":"111", "extension":"mp4",
        "episode":{"series_id":"7","season":1,"number":2}
    }]))
    .unwrap();
    s.open(0);
    for tab in [Target::Nav(0), Target::Nav(2), Target::CinemaHome] {
        s.focus = tab.clone();
        s.activate();
        s.focus = Target::HomeRecents;
        let page = scene(&s);
        for item in &page.controls {
            if matches!(item.target, Target::CinemaHome | Target::Nav(_)) {
                let r = item.rect;
                let marked = page.draw.iter().any(|d| {
                    matches!(d,Draw::Shape(m,..)
                    if m.h == 4. && m.x == r.x + 23. && m.y == r.y + r.h - 6.)
                });
                assert_eq!(marked, item.target == tab, "{tab:?} / {:?}", item.target);
            }
        }
        assert_eq!(
            page.controls
                .iter()
                .any(|c| c.target == Target::CinemaRecent(0)),
            tab == Target::CinemaHome
        );
        s.direction(Direction::Up, &page.controls);
        assert_eq!(s.focus, tab);
    }
}

#[test]
fn launcher_settings_keep_real_app_tiles_anchored() {
    use crate::renderer::Draw;
    for theme in ["mare", "estacao"] {
        let mut s = ready();
        s.preferences.home_theme = theme.into();
        s.preferences.reduced_motion = false;
        s.open(0);
        let app = controls(&s)
            .into_iter()
            .find(|c| matches!(c.target, Target::App(_)))
            .unwrap();
        s.focus = Target::SettingsMenu;
        for full in [false, true] {
            if full {
                s.drawer_visibility = 0.9;
            }
            s.activate();
            let page = scene(&s);
            assert!(page.controls.iter().any(|c| c.target == s.focus));
            assert!(!page.controls.iter().any(|c| c.target == app.target));
            assert!(
                page.draw.iter().any(|d| matches!(d, Draw::Shadow(r,..)
                if r.x == app.rect.x && r.y == app.rect.y + 9. && r.w == app.rect.w)),
                "{theme} full={full}"
            );
        }
        s.back();
        assert_eq!(s.page, Page::Home);
        assert!(controls(&s).iter().any(|c| c.target == s.focus));
    }
}

#[test]
fn launcher_theme_navigation_keeps_focus_on_visible_controls() {
    let mut errors = vec![];
    for (theme, _) in crate::model::THEMES {
        let mut s = ready();
        s.preferences.home_theme = theme.into();
        s.open(0);
        let home = controls(&s);
        for target in [
            s.focus.clone(),
            Target::SettingsMenu,
            Target::UniversalSearch,
            // Horizonte has the inputs there; down from the dock still opens the apps.
            if theme == "horizonte" {
                Target::HomeInputs
            } else {
                Target::HomeApps
            },
        ] {
            if !home.iter().any(|c| c.target == target) {
                errors.push(format!("{theme} missing {target:?}"));
            }
        }
        for item in &home {
            for dir in [
                Direction::Up,
                Direction::Down,
                Direction::Left,
                Direction::Right,
            ] {
                s.open(0);
                s.focus = item.target.clone();
                s.direction(dir, &home);
                if !controls(&s).iter().any(|c| c.target == s.focus) {
                    errors.push(format!(
                        "{theme} {:?} {dir:?} -> {:?}",
                        item.target, s.focus
                    ));
                }
            }
        }
    }
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn favorites_stay_inside_their_card_for_drawing_hits_and_wheel() {
    let mut state = ready();
    let favorites: Vec<_> = state
        .inventory
        .apps
        .iter()
        .take(9)
        .map(|app| app.id.clone())
        .collect();
    state.preferences.favorites = Some(favorites.clone());
    let card = state.favorites_viewport();
    let pitch = state.dock_pitch_for(9);
    let y = state.dock_y() + 61.;
    assert_eq!((card.x, (card.x + card.w).round()), (72., 1160.));
    // The seventh tile lies beyond the card, so it is neither drawn there nor a target.
    assert!(!matches!(
        state.hit_test(&controls(&state), 1163., y),
        Some(Target::App(_))
    ));
    assert!(!state.wheel_scroll(&controls(&state), Some((1163., y)), 0, -1));
    assert_eq!(state.home_scroll, 0.);
    assert_eq!(
        state.hit_test(&controls(&state), 1060., y),
        Some(Target::App(favorites[5].clone()))
    );
    assert!(state.wheel_scroll(&controls(&state), Some((1060., y)), 0, -1));
    assert!((state.home_scroll - pitch).abs() < 0.01);
    assert_eq!(state.scroll, 0.);
    // After scrolling, the first tile has left the card at the left.
    assert!(state.hit_test(&controls(&state), 40., y).is_none());
    let scene = scene(&state);
    assert!(scene.draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::Clip(Some(rect)) if rect.x == card.x && rect.w == card.w)));
    assert!(state.wheel_scroll(&scene.controls, Some((200., y)), 0, 1));
    assert_eq!(state.home_scroll, 0.);
    assert_eq!(state.scroll, 0.);
}

#[test]
fn widening_favorites_does_not_widen_apps_or_unclip_offscreen_rows() {
    let mut state = ready();
    state.open(1);
    state.drawer_visibility = 1.;
    let control = crate::state::Control {
        target: Target::App("sample".into()),
        rect: crate::state::Rect::new(0., 500., 1920., 600.),
        scrollable: true,
    };
    let controls = [control];
    assert!(state.hit_test(&controls, 40., 600.).is_none());
    assert!(state.hit_test(&controls, 1860., 600.).is_none());
    assert_eq!(
        state.hit_test(&controls, 100., 1000.),
        Some(Target::App("sample".into()))
    );
    assert!(state.hit_test(&controls, 100., 1080.).is_none());
    assert_eq!(
        state.hit_test(&controls, 100., 600.),
        Some(Target::App("sample".into()))
    );
    assert!(!state.wheel_scroll(&controls, Some((1860., 600.)), 0, -1));
    assert_eq!(state.home_scroll, 0.);
    let viewport = state.content_viewport();
    let scroll_limit = controls[0].rect.y + controls[0].rect.h - (viewport.y + viewport.h - 24.);
    assert_eq!(state.scroll, 90_f32.min(scroll_limit));
}

#[test]
fn remote_routes_from_header_and_back_through_settings() {
    let mut state = ready();
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::App("netflix".into()));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, state.first_input_target());
    state.open(2);
    assert_eq!(state.focus, Target::Sidebar(0));
    state.activate();
    assert_eq!(state.focus, Target::Setting(1));
    assert!(state.back().is_empty());
    assert_eq!(state.focus, Target::Sidebar(0));
    state.back();
    assert_eq!(state.page, Page::Home);
    let focus = state.focus.clone();
    assert!(state.back().is_empty());
    assert!(!state.recents_open());
    assert_eq!(state.focus, focus);
}

#[test]
fn hiding_keeps_the_management_card_available_for_restoring() {
    let mut state = ready();
    manage_apps(&mut state);
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.hidden.contains(&"netflix".into()));
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.apps().iter().any(|app| app.id == "netflix"));
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(1);
    state.activate();
    assert!(state.preferences.hidden.is_empty());
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn reorder_persists_order_and_keeps_selected_identity() {
    let mut state = ready();
    state.focus = Target::App("netflix".into());
    state.hold();
    assert_eq!(
        state.direction(Direction::Right, &controls(&state)),
        vec![Effect::Save]
    );
    assert_eq!(
        &state.preferences.favorites(&state.inventory.apps)[..2],
        &["youtube.leanback.v4", "netflix"]
    );
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.back().is_empty());
    assert!(state.moving.is_none());
}

#[test]
fn keyboard_is_modal_and_back_restores_its_setting_after_editing() {
    let mut state = ready();
    state.open(2);
    state.subpage = Some(crate::state::Subpage::Input("com.webos.app.hdmi1".into()));
    state.focus = Target::InputRename;
    state.activate();
    assert!(
        controls(&state)
            .iter()
            .all(|c| matches!(c.target, Target::Key(_) | Target::CloseDialog))
    );
    state.text("netflix");
    state.delete();
    state.text("x");
    state.back();
    assert_eq!(
        state.preferences.input_names["com.webos.app.hdmi1"],
        "netflix"
    );
    assert_eq!(state.focus, Target::InputRename);
    state.back();
    assert_eq!(state.focus, Target::InputMode("com.webos.app.hdmi1".into()));
    assert_eq!(state.page, Page::Settings);
}

#[test]
fn partial_refresh_preserves_valid_inputs_and_never_invents_tv_apps() {
    let mut state = ready();
    state.set_inventory(
        crate::model::Inventory::default(),
        Some("Inputs unavailable".into()),
    );
    assert!(state.inventory.apps.is_empty());
    assert_eq!(state.inventory.inputs.len(), 3);
    assert_eq!(state.first_content(), Target::WeatherConfigure);
}

#[test]
fn inventory_filters_system_apps_duplicates_and_unsafe_identifiers() {
    let apps = normalize_apps(&json!([
        {"id":"netflix","title":" Netflix\n"}, {"id":"netflix","title":"Duplicate"},
        {"id":"bad;command","title":"Bad"}, {"id":"com.webos.app.hidden","title":"Internal"},
        {"id":"com.webos.app.livetv","visible":false,"title":"Live TV"},
        {"id":"com.luma.launcher.native","visible":true},
        {"id":"com.webos.app.hdmi1","visible":true},
        {"id":"hidden","visible":"false"}
    ]))
    .unwrap();
    assert_eq!(apps.len(), 2);
    assert_eq!(
        apps.iter().find(|a| a.id == "netflix").unwrap().title,
        "Netflix"
    );
    assert!(normalize_apps(&json!({"apps":[]})).is_err());
    let inputs = normalize_inputs(&json!([
        {"appId":"com.webos.app.hdmi1","id":"HDMI_1","port":1,"connected":true},
        {"appId":"com.webos.app.hdmi2","id":"HDMI_4"},
        {"appId":"com.webos.app.hdmi3"}, {"appId":"com.webos.app.hdmi3"},
        {"appId":"com.webos.app.hdmi4","label":"Console"}
    ]))
    .unwrap();
    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[1].connected, None);
}

#[test]
fn inventory_visibility_cases_match_the_launcher_filters() {
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("../tests/fixtures/app-visibility.json")).unwrap();
    let inventory: Vec<_> = cases.iter().map(|case| case["app"].clone()).collect();
    let actual: std::collections::BTreeSet<_> = normalize_apps(&json!(inventory))
        .unwrap()
        .into_iter()
        .map(|app| app.id)
        .collect();
    let expected: std::collections::BTreeSet<_> = cases
        .iter()
        .filter(|case| case["include"] == true)
        .map(|case| case["app"]["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn asset_loading_and_unknown_app_cards_do_not_require_collected_artwork() {
    let root = std::env::temp_dir().join(format!("luma-assets-no-dumps-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("version.txt"), "test").unwrap();
    std::fs::write(root.join("font-metrics.json"), "{}").unwrap();
    for webos in [false, true] {
        let assets = view::Assets::load(root.clone(), webos).unwrap();
        let mut state = State::new(Preferences::default());
        state.set_inventory(
            crate::model::Inventory {
                apps: vec![App::new("com.example.regional", "Regional App")],
                inputs: vec![],
            },
            None,
        );
        state.open(1);
        let scene = view::scene(&state, &assets, time::OffsetDateTime::UNIX_EPOCH);
        assert!(scene.draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::TintedImage(path, ..) if path.ends_with("ui-icons/generic.lvec"))));
        assert!(scene.draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::Text(value, ..) if value == "Regional App")));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn auto_input_visibility_requires_a_positive_connection_report() {
    let mut preferences = Preferences::default();
    let mut input = Input {
        id: "com.webos.app.hdmi1".into(),
        title: "Console".into(),
        port: "HDMI 1".into(),
        connected: None,
        signal: None,
    };
    assert!(!preferences.input_visible(&input));
    input.connected = Some(true);
    assert!(preferences.input_visible(&input));
    preferences
        .input_modes
        .insert(input.id.clone(), InputMode::Off);
    assert!(!preferences.input_visible(&input));
    preferences
        .input_modes
        .insert(input.id.clone(), InputMode::On);
    input.connected = Some(false);
    assert!(preferences.input_visible(&input));
}

#[test]
fn preferences_round_trip_and_corrupt_data_is_not_silently_overwritten() {
    let directory = std::env::temp_dir().join(format!("luma-native-test-{}", std::process::id()));
    let path = directory.join("preferences.json");
    let mut preferences = Preferences {
        favorites: Some(vec![]),
        home_theme: "geada".into(),
        background: "custom-00000000000000000000000000000001".into(),
        ..Preferences::default()
    };
    preferences
        .input_modes
        .insert("com.webos.app.hdmi1".into(), InputMode::Off);
    storage::save(&path, &preferences).unwrap();
    let loaded = storage::load(&path).unwrap();
    assert_eq!(loaded.favorites, Some(vec![]));
    assert_eq!(loaded.background, "custom-00000000000000000000000000000001");
    assert_eq!(loaded.input_modes["com.webos.app.hdmi1"], InputMode::Off);
    std::fs::write(&path, "broken").unwrap();
    assert!(storage::load(&path).is_err());
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn gallery_and_grid_navigation_scroll_to_keep_focus_visible() {
    let mut state = ready();
    state.set_wallpapers(
        (1..=9)
            .map(|index| crate::wallpapers::Wallpaper {
                id: format!("custom-{index:032x}"),
                directory: PathBuf::from(format!("/preview/wallpapers/custom-{index:032x}")),
                has_original: true,
                has_subtle: false,
            })
            .collect(),
    );
    state.open(2);
    state.section = 1;
    state.focus = Target::Background(0);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Background(3));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Background(6));
    assert_eq!(state.scroll, 0., "the first three gallery rows fit");
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Background(9));
    assert!(state.scroll > 0., "the fourth gallery row must scroll");
    let control = controls(&state)
        .into_iter()
        .find(|c| c.target == state.focus)
        .unwrap();
    let viewport = state.backgrounds_viewport();
    assert!(control.rect.y >= viewport.y);
    assert!(control.rect.y + control.rect.h <= viewport.y + viewport.h);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(1));
    state.open(1);
    let last = state.apps().last().unwrap().id.clone();
    state.focus(Target::App(last), &controls(&state));
    assert!(
        state.scroll > 0.,
        "library focus includes its wrapped caption"
    );
}

#[test]
fn cancelling_options_preserves_identity_and_does_not_save() {
    let mut state = ready();
    state.focus = Target::App("netflix".into());
    state.options();
    assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
    state.focus = Target::CloseDialog;
    assert!(state.activate().is_empty());
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.overlay.is_none());
}

#[test]
fn pointer_focus_does_not_scroll_the_clicked_control() {
    let mut state = ready();
    state.open(1);
    state.scroll = 150.;
    state.pointer_focus(Target::App("netflix".into()));
    assert_eq!(state.scroll, 150.);
    state.focus(Target::SettingsMenu, &controls(&state));
    assert_eq!(state.scroll, 0.);
}

#[test]
fn gallery_right_crosses_rows_in_gallery_order() {
    let mut state = ready();
    state.set_wallpapers(
        (1..=3)
            .map(|index| crate::wallpapers::Wallpaper {
                id: format!("custom-{index:032x}"),
                directory: PathBuf::from(format!("/preview/wallpapers/custom-{index:032x}")),
                has_original: true,
                has_subtle: false,
            })
            .collect(),
    );
    state.open(2);
    state.section = 1;
    state.focus = Target::Background(2);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::Background(3));
}

#[test]
fn reordering_skips_hidden_and_unavailable_favorite_slots() {
    let mut state = ready();
    state.preferences.favorites = Some(vec![
        "netflix".into(),
        "missing".into(),
        "youtube.leanback.v4".into(),
        "amazon".into(),
    ]);
    state.preferences.hidden.push("youtube.leanback.v4".into());
    state.focus = Target::App("netflix".into());
    state.hold();
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(
        state.preferences.favorites.unwrap(),
        vec!["amazon", "missing", "youtube.leanback.v4", "netflix"]
    );
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn settings_header_moves_between_controls_without_switching_pages() {
    let mut state = ready();
    state.open(2);
    let last = state
        .inventory
        .inputs
        .iter()
        .rfind(|input| state.preferences.input_visible(input))
        .unwrap()
        .id
        .clone();
    state.focus = Target::Input(last.clone());
    // Header order: inputs, content tabs, search, clock. Walking right must reach the clock.
    for _ in 0..12 {
        if state.focus == Target::SettingsMenu {
            break;
        }
        state.direction(Direction::Right, &controls(&state));
    }
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.focus, Target::SettingsMenu);
    let mut trail = vec![];
    for _ in 0..12 {
        if state.focus == Target::Input(last.clone()) {
            break;
        }
        state.direction(Direction::Left, &controls(&state));
        trail.push(format!("{:?}", state.focus));
    }
    assert_eq!(state.page, Page::Settings);
    let header: Vec<String> = controls(&state)
        .iter()
        .filter(|c| c.rect.y < 150.)
        .map(|c| {
            format!(
                "{:?}@{:.0},{:.0},{:.0}",
                c.target, c.rect.x, c.rect.y, c.rect.w
            )
        })
        .collect();
    assert_eq!(
        state.focus,
        Target::Input(last),
        "left trail: {trail:?} header: {header:?}"
    );
}

#[test]
fn header_tabs_are_reachable_from_inputs_and_open_their_content() {
    let mut state = ready();
    state.focus = state.first_input_target();
    for _ in 0..12 {
        if matches!(state.focus, Target::Nav(_)) {
            break;
        }
        state.direction(Direction::Right, &controls(&state));
    }
    assert_eq!(state.focus, Target::Nav(0));
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::Nav(1));
    state.activate();
    assert_eq!(state.page, Page::Home);
    assert_eq!(state.media, crate::model::MediaTab::ALL[1]);
    assert_eq!(state.focus, Target::Nav(1));
}

#[test]
fn greeting_configuration_offers_date_and_name_options() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Widget(0);
    assert!(
        state
            .direction(Direction::Right, &controls(&state))
            .is_empty()
    );
    assert_eq!(state.subpage, Some(crate::state::Subpage::Greeting));
    assert_eq!(state.focus, Target::DateToggle);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::DateFormat);
    assert!(!state.text_input_active());
    assert_eq!(
        controls(&state)
            .iter()
            .filter(|control| control.scrollable)
            .count(),
        4
    );
    assert!(state.back().is_empty());
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::WidgetCell(0));
}

#[test]
fn input_name_replacement_commits_on_every_keyboard_completion_route() {
    for route in 0..3 {
        let mut state = ready();
        state
            .preferences
            .input_names
            .insert("com.webos.app.hdmi1".into(), "HDMI".into());
        state.open(2);
        state.subpage = Some(crate::state::Subpage::Input("com.webos.app.hdmi1".into()));
        state.focus = Target::InputRename;
        state.activate();
        assert!(state.editing_text().is_empty());
        state.text("  BobX ");
        state.delete_surrounding_text(-3, 3);
        assert_eq!(state.editing_text(), "  Bo");
        state.text("b  ");
        assert_eq!(state.preferences.input_names["com.webos.app.hdmi1"], "HDMI");
        let effects = match route {
            0 => {
                state.overlay = Some(Overlay::SystemKeyboard);
                state.finish_text_input()
            }
            1 => state.back(),
            _ => {
                state.focus = Target::Key(crate::state::KEYS.len() - 1);
                state.activate()
            }
        };
        assert_eq!(effects, vec![Effect::Save]);
        assert_eq!(state.preferences.input_names["com.webos.app.hdmi1"], "Bob");
        assert_eq!(state.focus, Target::InputRename);
        assert!(state.finish_text_input().is_empty());
        state.activate();
        state.text("   ");
        assert!(state.back().is_empty());
        assert_eq!(state.preferences.input_names["com.webos.app.hdmi1"], "Bob");
    }
}

#[test]
fn legacy_greeting_names_are_restored_and_saved() {
    let mut state = ready();
    state.preferences = serde_json::from_value(json!({"greeting_name":"Ana"})).unwrap();
    assert_eq!(
        serde_json::to_value(&state.preferences).unwrap()["greeting_name"],
        "Ana"
    );
    state.open(2);
    state.focus = Target::Widget(0);
    state.activate();
    let page = scene(&state);
    for expected in ["Ana", "Name", "Clear name"] {
        assert!(page.draw.iter().any(
            |draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == expected)
        ));
    }
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::DateFormat);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::WidgetCell(0));
    assert!(state.subpage.is_none());
}

#[test]
fn greeting_name_editing_commits_every_keyboard_route_and_clears_explicitly() {
    use crate::state::Subpage;
    for route in 0..4 {
        let mut state = ready();
        state.preferences.greeting_name = "Ana".into();
        state.open(2);
        state.subpage = Some(Subpage::Greeting);
        state.focus = Target::DateFormat;
        state.direction(Direction::Down, &controls(&state));
        assert_eq!(state.focus, Target::GreetingName);
        state.direction(Direction::Right, &controls(&state));
        assert!(state.text_input_active());
        assert!(state.editing_text().is_empty());
        state.text("  小明X");
        state.delete_surrounding_text(-1, 1);
        state.text("  ");
        assert_eq!(state.preferences.greeting_name, "Ana");
        let effects = match route {
            0 => {
                state.overlay = Some(Overlay::SystemKeyboard);
                state.finish_text_input()
            }
            1 => state.back(),
            2 => {
                state.focus = Target::Key(crate::state::KEYS.len() - 1);
                state.activate()
            }
            _ => state.return_home(),
        };
        assert_eq!(effects, [Effect::Save]);
        assert_eq!(state.preferences.greeting_name, "小明");
        let loaded: Preferences =
            serde_json::from_slice(&serde_json::to_vec(&state.preferences).unwrap()).unwrap();
        assert_eq!(loaded.greeting_name, "小明");
        state.open(2);
        state.subpage = Some(Subpage::Greeting);
        state.focus = Target::GreetingName;
        state.activate();
        state.text("   ");
        assert!(state.back().is_empty());
        assert_eq!(state.preferences.greeting_name, "小明");
        state.direction(Direction::Down, &controls(&state));
        assert_eq!(state.focus, Target::GreetingNameReset);
        assert_eq!(state.activate(), [Effect::Save]);
        assert!(state.preferences.greeting_name.is_empty());
        assert_eq!(state.focus, Target::GreetingName);
        state.focus = Target::GreetingNameReset;
        assert!(state.activate().is_empty());
    }
}

#[test]
fn native_greeting_name_row_shows_the_live_draft_and_pointer_opens_it() {
    let mut state = ready();
    state.preferences.greeting_name = "Ana".into();
    state.open(2);
    state.subpage = Some(crate::state::Subpage::Greeting);
    let rendered = scene(&state);
    let control = rendered
        .controls
        .iter()
        .find(|control| control.target == Target::GreetingName)
        .unwrap();
    let (x, y) = control.rect.center();
    assert_eq!(
        state.hit_test(&rendered.controls, x, y),
        Some(Target::GreetingName)
    );
    state.focus = Target::GreetingName;
    state.activate();
    state.overlay = Some(Overlay::SystemKeyboard);
    state.text("Zoë");
    let rendered = scene(&state);
    assert!(
        rendered
            .draw
            .iter()
            .any(|draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == "Zoë|"))
    );
    assert_eq!(state.preferences.greeting_name, "Ana");
    assert_eq!(state.finish_text_input(), [Effect::Save]);
    assert_eq!(state.preferences.greeting_name, "Zoë");
    assert_eq!(state.focus, Target::GreetingName);
}

#[test]
fn greeting_names_are_sanitized_and_limited_without_changing_unrelated_preferences() {
    let mut preferences: Preferences =
        serde_json::from_value(json!({"greeting_name":"  A\nna\t  ", "hour_24":true})).unwrap();
    preferences.sanitize();
    assert_eq!(preferences.greeting_name, "Ana");
    assert!(preferences.hour_24);
    preferences.greeting_name = "明".repeat(100);
    preferences.sanitize();
    assert_eq!(
        preferences.greeting_name.chars().count(),
        crate::model::INPUT_NAME_LIMIT
    );

    let mut state = ready();
    state.open(2);
    state.subpage = Some(crate::state::Subpage::Greeting);
    state.focus = Target::GreetingName;
    state.activate();
    state.text(&"明".repeat(100));
    assert_eq!(
        state.editing_text().chars().count(),
        crate::model::INPUT_NAME_LIMIT
    );
    state.delete();
    assert_eq!(
        state.editing_text().chars().count(),
        crate::model::INPUT_NAME_LIMIT - 1
    );
}

#[test]
fn app_name_settings_are_removed_and_legacy_preferences_are_ignored() {
    let old: Preferences = serde_json::from_value(
        json!({"show_names": true, "show_home_names": true, "show_app_names": true}),
    )
    .unwrap();
    let saved = serde_json::to_value(old).unwrap();
    assert!(saved.get("show_home_names").is_none());
    assert!(saved.get("show_app_names").is_none());
    let mut state = ready();
    state.open(2);
    assert!(
        !controls(&state)
            .iter()
            .any(|control| control.target == Target::Setting(0))
    );
    assert!(!scene(&state).draw.iter().any(
        |draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == "App names")
    ));
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::Setting(1));
}

#[test]
fn all_app_galleries_are_artwork_only_even_with_legacy_caption_preferences() {
    let mut state = ready();
    for (home, apps) in [(false, true), (true, false), (true, true), (false, false)] {
        state.preferences = serde_json::from_value(
            json!({"show_home_names": home, "show_app_names": apps, "reduced_motion": true}),
        )
        .unwrap();
        for page in [0, 1, 2] {
            state.open(page);
            if page == 2 {
                state.section = crate::state::APPS_SECTION;
            }
            let scene = scene(&state);
            let caption = scene.draw.iter().any(
                |draw| matches!(draw, crate::renderer::Draw::Text(value, ..) if value == "Netflix"),
            );
            assert!(!caption, "Home={home}, Apps={apps}, page={page}");
            let card = scene
                .controls
                .iter()
                .find(|c| {
                    c.target
                        == if page != 1 {
                            Target::App("netflix".into())
                        } else {
                            Target::DockApp("netflix".into())
                        }
                })
                .unwrap();
            // Home tiles keep their proportions when the strip narrows them to fit six.
            let expected = match page {
                0 => 122. * card.rect.w / crate::state::HOME_TILE_WIDTH,
                1 => 154.4,
                _ => 202.5,
            };
            assert!(
                (card.rect.h - expected).abs() < 0.01,
                "Hidden captions must not reserve space"
            );
        }
    }
}

#[test]
fn input_name_actions_only_highlight_the_focused_row_and_keep_the_saved_mode() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state
        .preferences
        .set_input_name("com.webos.app.hdmi1", "Console");
    state.open(2);
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    state.focus = Target::InputMode("com.webos.app.hdmi1".into());
    state.activate();
    for target in [Target::InputRename, Target::InputNameReset] {
        state.pointer_focus(target.clone());
        let scene = scene(&state);
        let highlighted: Vec<_> = scene
            .draw
            .iter()
            .filter_map(|draw| match draw {
                crate::renderer::Draw::Glass(rect, _, tint)
                    if rect.x == 640. && rect.w == 1120. && tint[0] > 0.5 =>
                {
                    Some(rect.y)
                }
                _ => None,
            })
            .collect();
        let focused = scene.controls.iter().find(|c| c.target == target).unwrap();
        assert_eq!(highlighted, vec![focused.rect.y]);
        assert!(scene.draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::TintedImage(path, ..) if path.ends_with("check.lvec"))));
        assert_eq!(
            state
                .preferences
                .input_modes
                .get("com.webos.app.hdmi1")
                .copied()
                .unwrap_or_default(),
            InputMode::Auto
        );
        assert!(scene.draw.iter().any(
            |draw| matches!(draw, crate::renderer::Draw::Text(value, ..) if value == "Clear name")
        ));
    }
}

#[test]
fn clock_choices_only_highlight_focus_while_preserving_saved_checkmarks() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.preferences.show_seconds = true;
    state.open(2);
    state.focus = Target::Setting(1);
    state.activate();
    state.activate();
    for index in 0..2 {
        state.pointer_focus(Target::Choice(index));
        let scene = scene(&state);
        let highlighted: Vec<_> = scene
            .draw
            .iter()
            .filter_map(|draw| match draw {
                crate::renderer::Draw::Glass(rect, _, tint)
                    if rect.x == 640. && rect.w == 1120. && tint[0] > 0.5 =>
                {
                    Some(rect.y)
                }
                _ => None,
            })
            .collect();
        let focused = scene
            .controls
            .iter()
            .find(|c| c.target == Target::Choice(index))
            .unwrap();
        assert_eq!(highlighted, vec![focused.rect.y]);
        let checks = scene.draw.iter().filter(|draw| matches!(draw, crate::renderer::Draw::TintedImage(path, ..) if path.ends_with("check.lvec"))).count();
        assert_eq!(checks, 1);
        assert!(!state.preferences.hour_24);
        assert!(state.preferences.show_seconds);
    }
}

#[test]
fn clock_format_subpage_saves_and_restores_its_parent_row() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Setting(1);
    assert!(
        state
            .direction(Direction::Right, &controls(&state))
            .is_empty()
    );
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockFormat);
    assert!(
        state
            .direction(Direction::Right, &controls(&state))
            .is_empty()
    );
    assert_eq!(state.subpage, Some(crate::state::Subpage::ClockFormat));
    assert_eq!(state.focus, Target::Choice(0));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.hour_24);
    assert!(!state.preferences.show_seconds);
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockFormat);
    state.direction(Direction::Left, &controls(&state));
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::Setting(1));
    state.activate();
    state.activate();
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockFormat);
    state.back();
    assert_eq!(state.focus, Target::Setting(1));
    assert!(state.subpage.is_none());
}

#[test]
fn time_format_selects_seconds_without_changing_the_hour_format() {
    let mut state = ready();
    state.preferences.hour_24 = true;
    state.open(2);
    state.focus = Target::Setting(1);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert!(!state.preferences.show_seconds);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::ClockTimeFormat);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.subpage, Some(crate::state::Subpage::TimeFormat));
    assert_eq!(state.focus, Target::Choice(0));
    assert!(
        !controls(&state)
            .iter()
            .any(|c| c.target == Target::Choice(2))
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Choice(1));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.show_seconds);
    assert!(state.preferences.hour_24);
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockTimeFormat);
    state.activate();
    assert_eq!(state.focus, Target::Choice(1));
    state.back();
    assert_eq!(state.subpage, Some(crate::state::Subpage::Clock));
    assert_eq!(state.focus, Target::ClockTimeFormat);
    state.activate();
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.show_seconds);
    assert!(state.preferences.hour_24);
    state.back();
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::Setting(1));
}

#[test]
fn system_version_is_inside_the_update_status_card_without_a_separate_row() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.panel_started = None;
    let system = scene(&state);
    assert!(system.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Glass(rect, _, color)
            if rect.x == 640. && rect.y == 164.8 && rect.w == 1120. && rect.h == 220. && color[3] == 0.96
    )));
    assert!(system.draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Text(label, _, style, color, _)
            if label == "Current version: test" && style.size == 20.8 && style.weight == 450 && color[3] == 0.73
    )));
    assert_eq!(state.hit_test(&system.controls, 900., 200.), None);
    state.focus = Target::Sidebar(crate::state::SYSTEM_SECTION);
    state.direction(Direction::Right, &system.controls);
    assert_eq!(state.focus, Target::CheckUpdates);
}

#[test]
fn system_category_owns_refresh_and_quit_and_restores_sidebar_focus() {
    let mut state = ready();
    state.open(2);
    assert!(
        !controls(&state)
            .iter()
            .any(|c| matches!(c.target, Target::Setting(3 | 5 | 9)))
    );
    assert!(
        controls(&state)
            .iter()
            .any(|c| c.target == Target::Sidebar(crate::state::SYSTEM_SECTION))
    );
    state.focus = Target::Sidebar(crate::state::SYSTEM_SECTION - 1);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(crate::state::SYSTEM_SECTION));
    assert_eq!(state.section, crate::state::SYSTEM_SECTION);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::CheckUpdates);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Setting(7));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Setting(3));
    assert_eq!(state.activate(), vec![Effect::Reload]);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Setting(9));
    let preferences = serde_json::to_value(&state.preferences).unwrap();
    assert!(state.activate().is_empty());
    assert!(state.reset_icon_cache);
    assert_eq!(
        serde_json::to_value(&state.preferences).unwrap(),
        preferences
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Setting(crate::state::TV_INPUT_ROW));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(
        state.focus,
        Target::Setting(crate::state::ENERGY_SAVING_SETTING)
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(
        state.focus,
        Target::Setting(crate::state::SCREEN_OFF_SETTING)
    );
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Setting(21));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Setting(25));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Setting(23));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Setting(5));
    assert_eq!(state.activate(), vec![Effect::Quit]);
    state.back();
    assert_eq!(state.focus, Target::Sidebar(crate::state::SYSTEM_SECTION));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(0));
    assert_eq!(state.section, 0);
}

#[test]
fn system_maintenance_actions_share_an_icon_and_group_below_text_rendering() {
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.panel_started = None;
    let system = scene(&state);
    let rect = |index| {
        system
            .controls
            .iter()
            .find(|control| control.target == Target::Setting(index))
            .unwrap()
            .rect
    };
    let text = rect(7);
    let refresh = rect(3);
    let reset = rect(9);
    let quit = rect(5);
    let gap = |above: crate::state::Rect, below: crate::state::Rect| below.y - above.y - above.h;
    assert!(gap(text, refresh) > gap(refresh, reset));
    assert!(gap(reset, quit) > gap(refresh, reset));
    assert!((gap(refresh, reset) - 12.).abs() < 0.01);
    for action in [refresh, reset] {
        assert!(system.draw.iter().any(|draw| matches!(draw,
            crate::renderer::Draw::TintedImage(path, icon, ..)
                if path.ends_with("ui-icons/refresh.lvec")
                    && icon.y >= action.y && icon.y + icon.h <= action.y + action.h
        )));
    }
    state.focus = Target::Setting(9);
    state.direction(Direction::Up, &system.controls);
    assert_eq!(state.focus, Target::Setting(3));
    state.direction(Direction::Up, &system.controls);
    assert_eq!(state.focus, Target::Setting(7));
}

#[test]
fn text_rendering_preferences_default_to_msaa_and_recover_invalid_values() {
    use crate::text_rendering::TextRendering;
    for value in [
        json!({}),
        json!({"text_rendering": "unknown"}),
        json!({"text_rendering": null}),
        json!({"text_rendering": 4}),
    ] {
        let mut value = value;
        value["show_greeting"] = json!(false);
        let preferences: Preferences = serde_json::from_value(value).unwrap();
        assert_eq!(preferences.text_rendering, TextRendering::Msaa);
        assert!(!preferences.show_greeting);
    }
}

#[test]
fn text_rendering_choices_persist_and_back_restores_the_system_row() {
    use crate::{state::Subpage, text_rendering::TextRendering};
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.focus = Target::Setting(7);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.subpage, Some(Subpage::TextRendering));
    assert_eq!(state.focus, Target::Choice(0));
    assert!(scene(&state).draw.iter().any(|draw| matches!(
        draw,
        crate::renderer::Draw::Text(label, ..) if label == "Restart Luma to apply changes."
    )));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Choice(1));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.text_rendering, TextRendering::Analytic);
    assert_eq!(state.focus, Target::Setting(7));
    assert!(state.subpage.is_none());
    let saved = serde_json::to_value(&state.preferences).unwrap();
    assert_eq!(saved["text_rendering"], "analytic");
    let mut restored = State::new(serde_json::from_value(saved).unwrap());
    restored.open(2);
    restored.section = crate::state::SYSTEM_SECTION;
    restored.focus = Target::Setting(7);
    restored.activate();
    assert_eq!(restored.focus, Target::Choice(1));
    restored.direction(Direction::Down, &controls(&restored));
    assert_eq!(restored.focus, Target::Choice(0));
    restored.back();
    assert_eq!(restored.focus, Target::Setting(7));
    assert_eq!(restored.preferences.text_rendering, TextRendering::Analytic);
    restored.activate();
    restored.direction(Direction::Up, &controls(&restored));
    assert_eq!(restored.activate(), vec![Effect::Save]);
    assert_eq!(restored.preferences.text_rendering, TextRendering::Msaa);
}

#[test]
fn input_visibility_has_explicit_choices_and_returns_to_the_same_input() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    let id = "com.webos.app.hdmi1".to_string();
    state.focus = Target::InputMode(id.clone());
    state.activate();
    assert_eq!(state.focus, Target::Choice(2));
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.input_modes[&id], InputMode::Off);
    assert_eq!(state.focus, Target::InputMode(id.clone()));
    assert!(!state.preferences.input_visible(&state.inventory.inputs[0]));
    state.activate();
    state.back();
    assert_eq!(state.focus, Target::InputMode(id));
    assert_eq!(state.subpage, None);
    state.back();
    assert_eq!(state.focus, Target::Sidebar(crate::state::INPUTS_SECTION));
}

#[test]
fn background_sidebar_right_focuses_upload_and_ok_restores_the_applied_background() {
    let mut state = ready();
    state.open(2);
    state.preferences.background = "midnight".into();
    state.focus = Target::Sidebar(1);
    state.section = 1;
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::UploadWallpaper);
    assert_eq!(state.preferences.background, "midnight");
    assert!(!state.preferences.wallpaper_cycle);
    assert!(state.overlay.is_none());
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::WallpaperGradient);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::WallpaperCycle);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::WallpaperGradient);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::UploadWallpaper);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(1));
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::UploadWallpaper);
    state.back();
    state.activate();
    let Target::Background(applied) = state.focus else {
        panic!("{:?}", state.focus)
    };
    assert_eq!(state.background_id(applied), Some("midnight"));
}

#[test]
fn hidden_apps_stay_out_of_the_drawer_but_remain_manageable() {
    let mut state = ready();
    state.open(1);
    let id = state.apps()[0].id.clone();
    state.preferences.hidden.push(id.clone());
    assert!(!state.apps().iter().any(|app| app.id == id));
    manage_apps(&mut state);
    assert!(state.apps().iter().any(|app| app.id == id));
}

#[test]
fn a_notice_does_not_escape_modal_focus_and_closing_restores_the_app() {
    let mut state = ready();
    manage_apps(&mut state);
    state.notify("Saved");
    state.focus = Target::App("netflix".into());
    state.options();
    assert!(controls(&state).iter().all(|c| matches!(
        c.target,
        Target::OpenApp | Target::MoveApp | Target::Option(_)
    )));
    state.focus = Target::Option(1);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Option(2));
    state.back();
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn delete_confirmation_defaults_to_cancel_and_back_restores_side_popup() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    manage_apps(&mut state);
    state.focus = Target::App("netflix".into());
    let card = controls(&state)
        .into_iter()
        .find(|c| c.target == state.focus)
        .unwrap()
        .rect;
    let parent_draw_count = scene(&state).draw.len();
    state.options();
    let popup_scene = scene(&state);
    let popup = popup_scene.modal.unwrap();
    assert!(popup_scene.controls.iter().all(|control| matches!(
        control.target,
        Target::OpenApp | Target::MoveApp | Target::Option(_)
    )));
    assert!(!popup_scene.draw[parent_draw_count..].iter().any(|draw| matches!(draw,
        crate::renderer::Draw::Text(value, rect, ..) if popup.contains(rect.x, rect.y)
            && ["Netflix", "Streaming", "Select", "Close", "OK", "Back"].contains(&value.as_str()))));
    let action_icons: Vec<_> = popup_scene.draw[parent_draw_count..]
        .iter()
        .filter_map(|draw| match draw {
            crate::renderer::Draw::Image(_, rect, ..)
            | crate::renderer::Draw::TintedImage(_, rect, ..)
                if popup.contains(rect.x, rect.y) =>
            {
                Some(rect)
            }
            _ => None,
        })
        .collect();
    assert_eq!(action_icons.len(), 5);
    assert!(
        action_icons
            .iter()
            .all(|rect| rect.x > popup.x + popup.w - 80.)
    );
    assert!(
        popup.w <= 600. && card.w == 360.,
        "management keeps the gallery artwork and a compact action popup"
    );
    state.focus = Target::Option(2);
    let focused_scene = scene(&state);
    let delete_rect = focused_scene
        .controls
        .iter()
        .find(|c| c.target == Target::Option(2))
        .unwrap()
        .rect;
    assert!(focused_scene.draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::Shape(rect, _, _, color) if rect.x == delete_rect.x && rect.y == delete_rect.y
            && *color == [214. / 255., 59. / 255., 53. / 255., 1.])));
    assert!(focused_scene.draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::Text(label, rect, _, color, _) if label == "Delete app" && delete_rect.contains(rect.x, rect.y)
            && *color == crate::renderer::WHITE)));
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::Delete { .. })));
    assert_eq!(state.focus, Target::CancelDelete);
    let confirmation = scene(&state).modal.unwrap();
    assert_eq!(confirmation.w, 640.);
    assert!(confirmation.h < confirmation.w);
    assert!(
        controls(&state)
            .iter()
            .all(|c| matches!(c.target, Target::ConfirmDelete | Target::CancelDelete))
    );
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
    assert_eq!(state.focus, Target::Option(2));
    state.activate();
    state.back();
    assert_eq!(state.focus, Target::Option(2));
    state.back();
    assert_eq!(state.focus, Target::App("netflix".into()));
}

#[test]
fn opening_side_popup_preserves_card_artwork_geometry_with_or_without_captions() {
    for page in [0] {
        for names in [false, true] {
            let mut state = ready();
            state.preferences =
                serde_json::from_value(json!({"show_app_names": names, "show_home_names": names}))
                    .unwrap();
            state.open(page);
            state.focus = Target::App("netflix".into());
            let before = scene(&state);
            let logo_rect = |draws: &[crate::renderer::Draw]| {
                draws
                    .iter()
                    .filter_map(|draw| match draw {
                        crate::renderer::Draw::Image(path, rect, ..)
                        | crate::renderer::Draw::TintedImage(path, rect, ..)
                            if path.contains("netflix") =>
                        {
                            Some([rect.x, rect.y, rect.w, rect.h])
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let original = logo_rect(&before.draw);
            assert!(!original.is_empty());
            state.options();
            let lifted = logo_rect(&scene(&state).draw);
            assert_eq!(lifted.len(), original.len() * 2);
            for (actual, expected) in lifted.iter().zip(original.iter().cycle()) {
                for (a, b) in actual.iter().zip(expected) {
                    assert!(
                        (a - b).abs() < 0.001,
                        "Artwork bounds changed: {actual:?} vs {expected:?}"
                    );
                }
            }
            let hearts = |draws: &[crate::renderer::Draw]| {
                draws
                    .iter()
                    .filter_map(|draw| match draw {
                        crate::renderer::Draw::Image(path, rect, ..)
                        | crate::renderer::Draw::TintedImage(path, rect, ..)
                            if path.contains("heart-filled") && rect.x < 350. =>
                        {
                            Some([rect.x, rect.y, rect.w, rect.h])
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let original_hearts = hearts(&before.draw);
            assert_eq!(original_hearts.len(), usize::from(page == 1));
            let popup_hearts = hearts(&scene(&state).draw);
            assert_eq!(popup_hearts.len(), original_hearts.len() + 1);
            if page == 1 {
                assert_eq!(popup_hearts, vec![original_hearts[0], original_hearts[0]]);
            }
        }
    }
}

#[test]
fn protected_apps_cannot_be_deleted_through_ui_or_worker() {
    for id in [
        crate::platform::APP_ID,
        crate::platform::HOME_ID,
        "com.webos.app.livetv",
        "com.webos.app.browser",
        "com.webos.app.settings",
        "com.webos.service.applicationmanager",
        "com.palm.app.settings",
        "com.palm.app.input",
        "com.lge.app.store",
        "com.lge.service.example",
        "com.luma.launcher",
        "com.luma.native",
        "com.luma.launcher.native",
        "org.webosbrew.hbchannel",
        "org.webosbrew.hbchannel.service",
        "org.webosbrew.homechooser",
        "custom.lamp",
        "invalid';command",
    ] {
        assert!(crate::platform::uninstall_request(id).is_err());
        let mut state = ready();
        state.inventory.apps.push(App::new(id, "Renamed app"));
        state.open(1);
        state.focus = Target::App(id.into());
        state.options();
        assert!(
            !controls(&state)
                .iter()
                .any(|c| c.target == Target::Option(2))
        );
        state.focus = Target::Option(2);
        assert!(state.activate().is_empty());
        assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
        state.overlay = Some(Overlay::Delete {
            id: id.into(),
            restore: Target::App(id.into()),
        });
        state.focus = Target::ConfirmDelete;
        assert!(state.activate().is_empty());
    }
    assert_eq!(
        crate::platform::uninstall_request("netflix").unwrap(),
        (
            "luna://com.webos.appInstallService/remove",
            json!({"id": "netflix", "subscribe": true})
        )
    );
    for id in [
        "com.example.app",
        "com.webosbrew.app",
        "com.palmtree.app",
        "com.lgeneric.app",
    ] {
        assert!(
            crate::platform::can_uninstall(id),
            "Unexpectedly protected: {id}"
        );
    }
}

#[test]
fn deletion_is_single_flight_and_only_success_cleans_up_preferences() {
    let mut state = ready();
    manage_apps(&mut state);
    state.preferences.favorites = Some(vec!["netflix".into(), "youtube.leanback.v4".into()]);
    state.preferences.hidden.push("netflix".into());
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(2);
    state.activate();
    state.focus = Target::ConfirmDelete;
    let cancel_before = controls(&state)
        .into_iter()
        .find(|c| c.target == Target::CancelDelete)
        .unwrap()
        .rect;
    assert_eq!(state.activate(), vec![Effect::Uninstall("netflix".into())]);
    assert_eq!(state.focus, Target::CancelDelete);
    let cancel_after = controls(&state)
        .into_iter()
        .find(|c| c.target == Target::CancelDelete)
        .unwrap()
        .rect;
    assert_eq!(
        [
            cancel_before.x,
            cancel_before.y,
            cancel_before.w,
            cancel_before.h
        ],
        [
            cancel_after.x,
            cancel_after.y,
            cancel_after.w,
            cancel_after.h
        ]
    );
    assert!(
        !controls(&state)
            .iter()
            .any(|c| c.target == Target::ConfirmDelete)
    );
    state.focus = Target::ConfirmDelete;
    assert!(state.activate().is_empty());
    assert!(state.uninstall_response("other".into(), Ok(())).is_empty());
    assert_eq!(state.uninstalling.as_deref(), Some("netflix"));
    assert_eq!(
        state.uninstall_response("netflix".into(), Err("denied".into())),
        vec![Effect::Refresh]
    );
    assert!(state.inventory.apps.iter().any(|a| a.id == "netflix"));
    assert!(state.preferences.hidden.contains(&"netflix".into()));
    assert_eq!(state.preferences.favorites.as_ref().unwrap().len(), 2);
    assert_eq!(state.focus, Target::App("netflix".into()));
    assert!(state.overlay.is_none());
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(2);
    state.activate();
    state.focus = Target::ConfirmDelete;
    state.activate();
    assert_eq!(
        state.uninstall_response("netflix".into(), Ok(())),
        vec![Effect::Save, Effect::Refresh]
    );
    assert!(!state.inventory.apps.iter().any(|a| a.id == "netflix"));
    assert!(state.preferences.hidden.is_empty());
    assert_eq!(
        state.preferences.favorites,
        Some(vec!["youtube.leanback.v4".into()])
    );
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::App("youtube.leanback.v4".into()));
}

#[test]
fn deletion_completion_does_not_steal_focus_after_dismissal() {
    let mut state = ready();
    state.uninstalling = Some("netflix".into());
    state.open(2);
    state.uninstall_response("netflix".into(), Ok(()));
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.focus, Target::Sidebar(0));
    assert!(state.overlay.is_none());
}

#[test]
fn main_ui_launches_directly_and_settings_opens_management() {
    for (page, effect) in [
        (0, Effect::ResumeApp("netflix".into())),
        (1, Effect::Launch("netflix".into())),
    ] {
        let mut state = ready();
        state.open(page);
        state.focus = Target::App("netflix".into());
        assert_eq!(state.activate(), vec![effect]);
        assert!(state.overlay.is_none());
        assert_eq!(state.focus, Target::App("netflix".into()));
    }
    let mut state = ready();
    manage_apps(&mut state);
    state.focus = Target::App("netflix".into());
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
    assert_eq!(state.focus, Target::OpenApp);
}

#[test]
fn uncertain_deletion_uses_complete_inventory_instead_of_visible_app_filtering() {
    use crate::platform::inventory_confirms_removal;
    assert_eq!(inventory_confirms_removal(&json!([]), "netflix"), Ok(true));
    assert_eq!(
        inventory_confirms_removal(&json!([{"id": "youtube.leanback.v4"}]), "netflix"),
        Ok(true)
    );
    assert_eq!(
        inventory_confirms_removal(&json!([{"id": "netflix", "visible": false}]), "netflix"),
        Ok(false)
    );
    assert!(inventory_confirms_removal(&json!({}), "netflix").is_err());
    assert!(inventory_confirms_removal(&json!([{}]), "netflix").is_err());
}

#[test]
fn failed_deletion_refreshes_inventory_and_closes_stale_confirmation() {
    let mut state = ready();
    manage_apps(&mut state);
    state.focus = Target::App("netflix".into());
    state.options();
    state.focus = Target::Option(2);
    state.activate();
    state.focus = Target::ConfirmDelete;
    state.activate();
    assert_eq!(
        state.uninstall_response("netflix".into(), Err("timeout".into())),
        vec![Effect::Refresh]
    );
    assert!(state.overlay.is_none());
    assert_eq!(state.focus, Target::App("netflix".into()));
    let mut inventory = demo_inventory();
    inventory.apps.retain(|app| app.id != "netflix");
    state.set_inventory(inventory, None);
    assert!(!state.apps().iter().any(|app| app.id == "netflix"));
    assert_ne!(state.focus, Target::App("netflix".into()));
}

#[test]
fn remote_header_focus_normalizes_scroll_but_hover_does_not() {
    let mut state = ready();
    state.open(1);
    state.scroll = 100.;
    state.pointer_focus(Target::UniversalSearch);
    assert_eq!(state.scroll, 100.);
    state.focus(Target::SettingsMenu, &controls(&state));
    assert_eq!(state.scroll, 0.);
}

#[test]
fn long_app_titles_do_not_reserve_caption_space() {
    let mut state = ready();
    state.open(1);
    let id = state.drawer_apps()[0].id.clone();
    state.inventory.apps.iter_mut().find(|app| app.id == id).unwrap().title = "A very long installed application title that needs more than two lines to remain fully readable".into();
    let targets = controls(&state);
    let title = targets
        .iter()
        .find(|c| c.target == Target::App(id.clone()))
        .unwrap();
    let next_id = state.apps()[6].id.clone();
    let next = targets
        .iter()
        .find(|c| c.target == Target::App(next_id.clone()))
        .unwrap();
    assert_eq!(title.rect.h, 154.4);
    assert!(next.rect.y > title.rect.y + title.rect.h);
}

#[test]
fn reduced_motion_disables_panel_wallpaper_and_notification_animation() {
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.focus = Target::Setting(1);
    state.activate();
    assert!(!state.animating());
    state.back();
    state.focus = Target::Background(6);
    state.activate();
    state.notify("Saved");
    assert!(!state.animating());
}

#[test]
fn pinning_a_hidden_app_restores_it_and_leaves_hidden_when_empty() {
    let mut state = ready();
    manage_apps(&mut state);
    state.preferences.hidden.push("org.jellyfin.webos".into());
    state.focus = Target::App("org.jellyfin.webos".into());
    state.options();
    assert_eq!(state.focus, Target::OpenApp);
    state.focus = Target::Option(0);
    state.activate();
    assert!(state.preferences.hidden.is_empty());
    assert!(
        state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&"org.jellyfin.webos".into())
    );
    assert_eq!(state.focus, Target::App("org.jellyfin.webos".into()));
}

#[test]
fn weather_location_keyboard_back_and_sidebar_routes_restore_focus() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(crate::state::WIDGETS_SECTION);
    state.section = crate::state::WIDGETS_SECTION;
    state.activate();
    assert_eq!(state.focus, Target::WidgetAdd);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::WidgetCell(0));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::WidgetCell(6));
    state.activate();
    assert_eq!(
        state.focus,
        Target::ConfigureWidget(crate::model::HomeWidget::Weather)
    );
    state.activate();
    assert_eq!(state.focus, Target::WeatherLocation);
    state.activate();
    assert_eq!(state.focus, Target::WeatherQuery);
    state.activate();
    state.text("Vienna");
    state.back();
    assert_eq!(state.focus, Target::WeatherSearch);
    assert_eq!(state.weather.query, "Vienna");
    assert_eq!(state.subpage, Some(crate::state::Subpage::WeatherLocation));
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::WeatherLocation);
    assert_eq!(state.subpage, Some(crate::state::Subpage::Weather));
    state.back();
    assert_eq!(state.focus, Target::WidgetCell(6));
    assert!(state.subpage.is_none());
    state.back();
    assert_eq!(state.focus, Target::Sidebar(crate::state::WIDGETS_SECTION));
}

#[test]
fn weather_units_save_without_replacing_celsius_cache_and_removal_keeps_city() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Widget(1);
    state.activate();
    let place = crate::weather::Location {
        name: "Vienna".into(),
        region: "Vienna".into(),
        country: "Austria".into(),
        latitude: 48.2085,
        longitude: 16.3721,
    };
    state.preferences.weather_location = Some(place.clone());
    state.weather.cache = Some(crate::weather::Cache {
        key: place.key(),
        updated_at: 1000,
        reading: crate::weather::Reading {
            temperature: 14.2,
            code: 2,
            is_day: true,
        },
    });
    state.focus = Target::WeatherTemperature;
    state.activate();
    assert_eq!(state.focus, Target::Choice(0));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(
        state.preferences.temperature_unit,
        crate::weather::Unit::Fahrenheit
    );
    assert_eq!(
        state.weather.cache.as_ref().unwrap().reading.temperature,
        14.2
    );
    assert_eq!(state.focus, Target::WeatherTemperature);
    state.back();
    state.activate();
    state.focus = Target::RemoveWidget(crate::model::HomeWidget::Weather);
    state.activate();
    assert!(!state.preferences.show_weather);
    assert_eq!(state.preferences.weather_location, Some(place));
}

#[test]
fn home_weather_setup_returns_through_the_widgets_weather_parent() {
    use crate::state::{Subpage, WIDGETS_SECTION};
    let mut state = ready();
    state.focus = Target::WeatherConfigure;
    state.activate();
    assert_eq!(state.page, Page::Settings);
    assert_eq!(state.section, WIDGETS_SECTION);
    assert_eq!(state.subpage, Some(Subpage::WeatherLocation));
    assert!(state.text_input_active());
    state.back();
    state.back();
    assert_eq!(state.subpage, Some(Subpage::Weather));
    assert_eq!(state.focus, Target::WeatherLocation);
    state.back();
    assert!(state.subpage.is_none());
    assert_eq!(state.focus, Target::WidgetCell(6));
}

#[test]
fn removing_weather_location_clears_cache_and_cancels_pending_results() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Widget(1);
    state.activate();
    state.focus = Target::WeatherLocation;
    state.activate();
    state.focus = Target::WeatherClear;
    let effects = state.activate();
    assert_eq!(
        effects,
        vec![
            Effect::Save,
            Effect::Weather(crate::weather::Command::ClearCache)
        ]
    );
    assert!(state.weather.cache.is_none());
    assert!(state.preferences.weather_location.is_none());
    assert_eq!(state.focus, Target::WeatherSearch);
}

#[test]
fn language_selection_restores_its_parent_and_is_saved_with_preferences() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Setting(4);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.subpage, Some(crate::state::Subpage::Language));
    assert_eq!(
        state.focus,
        Target::Choice(crate::i18n::Language::En.index())
    );
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.language, crate::i18n::Language::De);
    assert_eq!(state.focus, Target::Setting(4));
    state.activate();
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Setting(4));
}

#[test]
fn language_picker_round_trip_and_scroll_boundary_after_hungarian() {
    use crate::i18n::Language;
    let mut state = ready();
    state.preferences.language = Language::Zh;
    state.preferences.reduced_motion = true;
    state.open(2);
    state.focus = Target::Setting(4);
    state.activate();
    assert_eq!(state.focus, Target::Choice(14));
    for _ in 0..13 {
        state.direction(Direction::Up, &controls(&state));
    }
    assert_eq!(state.focus, Target::Choice(Language::De.index()));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.language, Language::De);

    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.focus = Target::Setting(4);
    state.activate();
    for _ in 0..7 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::Choice(Language::Pt.index()));
    assert_eq!(state.scroll, 0.);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Choice(Language::Sv.index()));
    assert!(state.scroll > 0.);
    let selected = controls(&state)
        .into_iter()
        .find(|control| control.target == state.focus)
        .unwrap();
    assert!(selected.rect.y + selected.rect.h <= 1032.1);
}

#[test]
fn remote_can_select_and_restore_every_language() {
    for (index, language) in crate::i18n::Language::ALL.into_iter().enumerate() {
        let mut state = ready();
        state.open(2);
        state.focus = Target::Setting(4);
        state.activate();
        for _ in 0..crate::i18n::Language::En.index() {
            state.direction(Direction::Up, &controls(&state));
        }
        for _ in 0..index {
            state.direction(Direction::Down, &controls(&state));
        }
        assert_eq!(state.focus, Target::Choice(index));
        let focused = controls(&state)
            .into_iter()
            .find(|control| control.target == state.focus)
            .unwrap();
        let viewport = state.content_viewport();
        assert!(focused.rect.y >= viewport.y);
        assert!(focused.rect.y + focused.rect.h <= viewport.y + viewport.h);
        assert_eq!(state.activate(), vec![Effect::Save]);
        assert_eq!(state.preferences.language, language);
        assert_eq!(state.focus, Target::Setting(4));

        let saved = serde_json::to_value(&state.preferences).unwrap();
        let mut restored = State::new(serde_json::from_value(saved).unwrap());
        restored.open(2);
        restored.focus = Target::Setting(4);
        restored.activate();
        assert_eq!(restored.preferences.language, language);
        assert_eq!(restored.focus, Target::Choice(index));
        restored.direction(Direction::Down, &controls(&restored));
        assert_eq!(
            restored.focus,
            Target::Choice((index + 1) % crate::i18n::Language::ALL.len())
        );
    }
}

#[test]
fn settings_order_language_sort_and_shortcut_empty_card() {
    use crate::{i18n::Language, renderer::Draw, state::Subpage};
    assert!(
        Language::ALL
            .windows(2)
            .all(|pair| pair[0].name().to_lowercase() < pair[1].name().to_lowercase())
    );
    for (index, language) in Language::ALL.into_iter().enumerate() {
        assert_eq!(language.index(), index);
    }
    let mut state = ready();
    state.open(2);
    let general = controls(&state);
    let language = general
        .iter()
        .find(|control| control.target == Target::Setting(4))
        .unwrap();
    let motion = general
        .iter()
        .find(|control| control.target == Target::Setting(2))
        .unwrap();
    assert!(language.rect.y < motion.rect.y);
    state.subpage = Some(Subpage::Shortcuts);
    let empty = scene(&state);
    assert!(empty.draw.iter().any(|draw| matches!(draw,
        Draw::Glass(rect, radius, color) if rect.x == 640. && rect.y == 248.8 && rect.h == 220.
            && *radius == 20. && color[3] == 0.96
    )));
    assert!(empty.draw.iter().any(|draw| matches!(draw,
        Draw::Text(label, _, style, ..) if label == state.preferences.language.t("noTiles") && style.size == 24.
    )));
    assert!(empty.draw.iter().any(|draw| matches!(draw,
        Draw::Text(label, ..) if label == "Press Configure to add your first shortcut."
    )));
    assert!(
        empty
            .controls
            .iter()
            .any(|control| control.target == Target::TileEditor)
    );
}

#[test]
fn unsupported_language_preferences_recover_without_losing_other_choices() {
    let preferences: Preferences = serde_json::from_value(
        json!({"language":"unknown","favorites":["netflix"],"show_home_names":true}),
    )
    .unwrap();
    assert_eq!(preferences.language, crate::i18n::Language::En);
    assert!(
        serde_json::to_value(&preferences)
            .unwrap()
            .get("show_home_names")
            .is_none()
    );
    assert_eq!(preferences.favorites, Some(vec!["netflix".into()]));
}

#[test]
fn unrelated_app_ids_and_titles_keep_their_installed_artwork() {
    for (id, title) in [
        ("com.tvweb.dashboard", "Glasshouse"),
        ("com.example.ardent", "Notes"),
        ("com.example.3ard", "Notes"),
        ("com.example.ard3", "Notes"),
        ("com.example.plexus", "Notes"),
        ("com.example.media", "Standard dashboard"),
        ("com.example.media", "netflixer"),
        ("com.example.media", "preNetflix"),
        ("amazon.alexa.view", "Amazon Alexa"),
        ("com.example.spotify", "Spotify tools"),
        ("com.example.media", "Plex"),
        ("com.example.browser", "Web Browser"),
        ("com.example.livetv", "Live TV"),
    ] {
        let app = App::new(id, title);
        assert_eq!(
            (app.brand.as_str(), app.category.as_str()),
            ("generic", "Utilities"),
            "An unrelated application must not be rebranded: {id} / {title}"
        );
    }
}

#[test]
fn curated_branding_does_not_use_title_words_or_partial_id_matches() {
    for (id, title) in [
        ("com.example.ard_more", "Notes"),
        ("com.example.more-ard", "Notes"),
        ("com.example.ARD", "Notes"),
        ("com.example.media", "ARD"),
        ("com.example.media", "(ARD)"),
        ("com.example.media", "ARD미디어테크"),
        ("com.example.media", "아에르데ARD"),
        ("com.example.media", "아에르데ARD미디어테크"),
        ("com.example.dashboard", "ARD"),
        ("com.example.media", "standard ardent ARD"),
    ] {
        let app = App::new(id, title);
        assert_eq!(
            (app.brand.as_str(), app.category.as_str()),
            ("generic", "Utilities"),
            "Only an exact app ID may select curated artwork: {id} / {title}"
        );
    }
}

#[test]
fn known_app_ids_preserve_the_curated_brands_and_categories() {
    let apps = demo_inventory().apps;
    let expected = [
        ("com.webos.app.livetv", "live-tv", "Streaming"),
        ("netflix", "netflix", "Streaming"),
        ("youtube.leanback.v4", "youtube", "Streaming"),
        ("com.apple.appletv", "apple-tv", "Streaming"),
        ("com.disney.disneyplus-prod", "disney-plus", "Streaming"),
        ("amazon", "prime-video", "Streaming"),
        ("plex", "plex", "Streaming"),
        ("spotify-beehive", "spotify", "Music"),
        ("org.jellyfin.webos", "jellyfin", "Streaming"),
        ("org.xbmc.kodi", "kodi", "Streaming"),
        ("com.limelight.webos", "moonlight", "Gaming"),
        ("org.webosbrew.hbchannel", "homebrew", "Utilities"),
        ("com.webos.app.browser", "browser", "Utilities"),
        ("com.arte.tv", "arte", "Streaming"),
        ("de.zdf.app.zdfm3", "zdf", "Streaming"),
        ("ard.mediathek", "das-erste", "Streaming"),
    ];
    for (id, brand, category) in expected {
        let app = apps.iter().find(|app| app.id == id).unwrap();
        assert_eq!(
            (app.brand.as_str(), app.category.as_str()),
            (brand, category),
            "Known app {id} must retain its curated brand and category"
        );
    }
}

#[test]
fn hdmi_plug_in_reports_the_cable_state_when_connected_only_means_present() {
    let inputs = normalize_inputs(&json!([
        {"id":"HDMI_1","label":"HDMI 1","port":1,"connected":true,"appId":"com.webos.app.hdmi1","hdmiPlugIn":false},
        {"id":"HDMI_2","label":"AVR-X1800H","port":2,"connected":true,"appId":"com.webos.app.hdmi2","hdmiPlugIn":true},
        {"id":"HDMI_3","label":"HDMI 3","port":3,"connected":true,"appId":"com.webos.app.hdmi3","hdmiPlugIn":false},
        {"id":"HDMI_4","label":"HDMI 4","port":4,"connected":true,"appId":"com.webos.app.hdmi4","hdmiPlugIn":false}
    ]))
    .unwrap();
    let connected: Vec<_> = inputs
        .iter()
        .map(|input| (input.id.as_str(), input.connected))
        .collect();
    assert_eq!(
        connected,
        [
            ("com.webos.app.hdmi1", Some(false)),
            ("com.webos.app.hdmi2", Some(true)),
            ("com.webos.app.hdmi3", Some(false)),
            ("com.webos.app.hdmi4", Some(false)),
        ]
    );
    assert_eq!(inputs[1].title, "AVR-X1800H");
    let preferences = Preferences::default();
    let visible: Vec<_> = inputs
        .iter()
        .filter(|input| preferences.input_visible(input))
        .map(|input| input.id.as_str())
        .collect();
    assert_eq!(visible, ["com.webos.app.hdmi2"]);
}

#[test]
fn inputs_without_hdmi_plug_in_keep_the_connected_report() {
    let inputs = normalize_inputs(&json!([
        {"appId":"com.webos.app.hdmi1","id":"HDMI_1","port":1,"connected":true},
        {"appId":"com.webos.app.hdmi2","id":"HDMI_2","port":2,"connected":false},
        {"appId":"com.webos.app.hdmi3","connected":true,"hdmiPlugIn":"yes"},
        {"appId":"com.webos.app.hdmi4"}
    ]))
    .unwrap();
    let connected: Vec<_> = inputs.iter().map(|input| input.connected).collect();
    assert_eq!(connected, [Some(true), Some(false), Some(true), None]);
}

#[test]
fn input_names_are_sanitized_and_old_preferences_load_without_them() {
    let old: Preferences = serde_json::from_value(json!({"background": "forest"})).unwrap();
    assert!(old.input_names.is_empty());
    let mut preferences: Preferences = serde_json::from_value(json!({
        "input_names": {
            "com.webos.app.hdmi1": "  Play\nStation\t5  ",
            "com.webos.app.hdmi2": "   ",
            "bad;id": "Ignored",
            "com.webos.app.hdmi3": "A".repeat(60),
        }
    }))
    .unwrap();
    preferences.sanitize();
    assert_eq!(
        preferences.input_names,
        BTreeMap::from([
            (
                "com.webos.app.hdmi1".to_string(),
                "PlayStation5".to_string()
            ),
            (
                "com.webos.app.hdmi3".to_string(),
                "A".repeat(crate::model::INPUT_NAME_LIMIT)
            ),
        ])
    );
    assert!(preferences.set_input_name("com.webos.app.hdmi2", " DENON "));
    assert!(!preferences.set_input_name("com.webos.app.hdmi2", "DENON"));
    assert_eq!(preferences.input_names["com.webos.app.hdmi2"], "DENON");
    assert!(preferences.set_input_name("com.webos.app.hdmi2", ""));
    assert!(!preferences.input_names.contains_key("com.webos.app.hdmi2"));
    assert!(!preferences.set_input_name("bad;id", "Name"));
}

#[test]
fn custom_input_names_keep_the_label_port_and_status_as_detail() {
    let mut preferences = Preferences::default();
    let input = Input {
        id: "com.webos.app.hdmi2".into(),
        title: "AVR-X1800H".into(),
        port: "HDMI 2".into(),
        connected: Some(true),
        signal: None,
    };
    let language = preferences.language;
    let status = |preferences: &Preferences| {
        view::input_status(&input, preferences.input_name(&input).is_some(), language)
    };
    assert_eq!(preferences.input_title(&input), "HDMI 2");
    assert_eq!(status(&preferences), "AVR-X1800H · Connected");
    preferences.set_input_name(&input.id, "DENON");
    assert_eq!(preferences.input_title(&input), "DENON");
    assert_eq!(status(&preferences), "AVR-X1800H · HDMI 2 · Connected");
    let plain = Input {
        title: "HDMI 2".into(),
        ..input.clone()
    };
    assert_eq!(
        view::input_status(&plain, true, language),
        "HDMI 2 · Connected"
    );
    assert_eq!(view::input_status(&plain, false, language), "Connected");
}

#[test]
fn remote_renames_and_resets_an_input_from_its_settings_page() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    let id = "com.webos.app.hdmi2".to_string();
    state.focus = Target::InputMode(id.clone());
    state.activate();
    assert_eq!(state.focus, Target::Choice(2));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::InputRename);
    assert!(
        !controls(&state)
            .iter()
            .any(|c| c.target == Target::InputNameReset)
    );
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::Keyboard)));
    state.text("DENONX");
    state.delete();
    assert_eq!(state.back(), vec![Effect::Save]);
    assert_eq!(state.focus, Target::InputRename);
    assert_eq!(state.preferences.input_names[&id], "DENON");
    assert_eq!(
        state.preferences.input_title(&state.inventory.inputs[1]),
        "DENON"
    );
    // Dismissing an empty keyboard keeps the saved name.
    state.activate();
    assert!(state.finish_text_input().is_empty());
    assert_eq!(state.preferences.input_names[&id], "DENON");
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::InputNameReset);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.input_names.is_empty());
    assert_eq!(state.focus, Target::InputRename);
    state.direction(Direction::Up, &controls(&state));
    assert_eq!(state.focus, Target::Choice(2));
    state.focus = Target::InputRename;
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::InputMode(id));
    assert_eq!(state.subpage, None);
}

#[test]
fn keyboard_done_saves_a_typed_input_name() {
    let mut state = ready();
    state.open(2);
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    state.focus = Target::InputMode("com.webos.app.hdmi1".into());
    state.activate();
    state.focus = Target::InputRename;
    state.activate();
    state.text("PS5");
    state.focus = Target::Key(
        crate::state::KEYS
            .iter()
            .position(|k| *k == "Done")
            .unwrap(),
    );
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.input_names["com.webos.app.hdmi1"], "PS5");
    assert!(state.overlay.is_none());
}

#[test]
fn home_preload_launches_start_hidden() {
    for key in ["nid", "appId"] {
        for id in [crate::platform::HOME_ID, crate::platform::FULL_HOME_ID] {
            for mode in [
                "full",
                "semi-full",
                "partial",
                "minimal",
                "criu",
                "future-mode",
            ] {
                let mut options = crate::Options::default();
                options.apply_launch_metadata(&json!({
                    "@system_native_app": true,
                    (key): id,
                    "preload": mode,
                }));
                assert!(options.webos_home);
                assert_eq!(options.preload.as_deref(), Some(mode));
                assert!(options.start_hidden(), "{key}={id}, preload={mode}");
            }
        }
    }
}

#[test]
fn ordinary_home_launches_do_not_start_hidden() {
    for metadata in [
        json!({"nid": crate::platform::HOME_ID}),
        json!({"nid": crate::platform::HOME_ID, "preload": ""}),
        json!({"nid": crate::platform::HOME_ID, "preload": true}),
        json!({"nid": crate::platform::HOME_ID, "preload": null}),
        json!({"nid": crate::platform::HOME_ID, "preload": 1}),
    ] {
        let mut options = crate::Options::default();
        options.apply_launch_metadata(&metadata);
        assert!(options.webos_home);
        assert_eq!(options.preload, None);
        assert!(!options.start_hidden(), "{metadata}");
    }
}

#[test]
fn normal_app_preload_does_not_change_startup_visibility() {
    for metadata in [
        json!({"nid": crate::platform::APP_ID, "preload": "full"}),
        json!({"appId": crate::platform::APP_ID, "preload": "full"}),
        json!({"preload": "full"}),
        json!({}),
    ] {
        let mut options = crate::Options::default();
        options.apply_launch_metadata(&metadata);
        assert!(!options.webos_home);
        assert_eq!(options.preload, None);
        assert!(!options.start_hidden(), "{metadata}");
    }
}

#[test]
fn direct_lifecycle_registration_preserves_app_and_legacy_home_identities() {
    use crate::platform::{APP_ID, direct_lifecycle_id, home_id};
    // Home Chooser and tile launches are the installed app, regardless of root status.
    assert_eq!(direct_lifecycle_id(false, false), Some(APP_ID));
    assert_eq!(direct_lifecycle_id(false, true), Some(APP_ID));
    // Executable replacement keeps LG's identity; staged Home retains its existing fallback.
    assert_eq!(direct_lifecycle_id(true, true), Some(home_id()));
    assert_eq!(direct_lifecycle_id(true, false), None);
}

#[test]
fn home_lifecycle_replies_map_for_both_registration_versions() {
    use crate::platform::Lifecycle;
    // Lifecycle v2 (registerApp, in place of LG's Home executable) names it in "event".
    assert_eq!(
        Lifecycle::from_reply(&json!({"event": "relaunch", "reason": "hotKey"})),
        Some(Lifecycle::Relaunch)
    );
    assert_eq!(
        Lifecycle::from_reply(&json!({"event": "close"})),
        Some(Lifecycle::Close)
    );
    // Lifecycle v1 (registerNativeApp for a staged Home manifest on webOS 10/11) in "message".
    assert_eq!(
        Lifecycle::from_reply(&json!({
            "parameters": {"launchType": "homeKey", "activateType": "home"},
            "returnValue": true,
            "message": "relaunch"
        })),
        Some(Lifecycle::Relaunch)
    );
    assert_eq!(
        Lifecycle::from_reply(&json!({"returnValue": true, "message": "close"})),
        Some(Lifecycle::Close)
    );
    // Acknowledgements and keep-alive need no action.
    for reply in [
        json!({"returnValue": true, "message": "registered"}),
        json!({"event": "registered"}),
        json!({"event": "pause", "reason": "keepAlive"}),
        json!({"returnValue": false, "errorText": "refused"}),
    ] {
        assert_eq!(Lifecycle::from_reply(&reply), None, "{reply}");
    }
}

#[test]
fn staged_home_retries_once_after_cooldown_or_reboot() {
    use crate::platform::{home_lifecycle_allowed, record_home_fallback};
    let directory = std::env::temp_dir().join(format!(
        "luma-lifecycle-fallback-test-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let marker = directory.join("no-lifecycle");
    let allowed = |version, boot, now| home_lifecycle_allowed(&marker, version, Some((boot, now)));
    assert!(allowed("3.6.2", "boot-a", 10));

    for legacy in ["", r#"{"version":"3.6.2"}"#] {
        std::fs::write(&marker, legacy).unwrap();
        assert!(allowed("3.6.2", "boot-a", 10));
        assert!(!allowed("3.6.2", "boot-a", 11));
    }
    record_home_fallback(&marker, "3.6.2", Some(("boot-a", 20))).unwrap();
    assert!(!allowed("3.6.2", "boot-a", 319));
    assert!(allowed("3.6.2", "boot-a", 320));
    assert!(!allowed("3.6.2", "boot-a", 321));
    assert!(allowed("3.6.2", "boot-b", 10));
    assert!(!allowed("3.6.2", "boot-b", 11));
    assert!(allowed("3.6.3", "boot-b", 12));
    assert!(!home_lifecycle_allowed(&marker, "3.6.3", None));

    for contents in ["broken", "{}", r#"{"version":null}"#, r#"{"version":""}"#] {
        std::fs::write(&marker, contents).unwrap();
        assert!(!allowed("3.6.3", "boot-b", 1_000), "{contents}");
    }
    assert!(!home_lifecycle_allowed(
        &directory,
        "3.6.3",
        Some(("boot-b", 1_000))
    ));
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn foreground_check_needs_focus_after_a_relaunch_from_the_background() {
    use crate::platform::ForegroundCheck;
    use std::time::{Duration, Instant};
    let start = Instant::now();
    let late = start + ForegroundCheck::TIMEOUT;

    // Relaunch while hidden, then only Shown (SDL emits it for SDL_ShowWindow itself): fails.
    let mut check = ForegroundCheck::default();
    check.relaunched(start, false);
    assert!(!check.failed(start + Duration::from_secs(1)));
    assert!(check.failed(late));
    // Reported once.
    assert!(!check.failed(late + Duration::from_secs(1)));

    // FocusGained or a remote key in time: no failure.
    let mut check = ForegroundCheck::default();
    check.relaunched(start, false);
    check.confirmed();
    assert!(!check.failed(late));

    // Already focused and visible (Home pressed on Home): nothing to check.
    let mut check = ForegroundCheck::default();
    check.relaunched(start, true);
    assert!(!check.failed(late));

    // A later relaunch from the background is checked again.
    check.relaunched(late, false);
    assert!(check.failed(late + ForegroundCheck::TIMEOUT));
}

#[test]
fn prewarm_waits_while_recents_replaces_the_page() {
    let mut state = ready();
    let mut jobs = vec![Page::Settings, Page::Apps];
    state.open_recents();
    state.recents.visibility = 1.;
    // As after the frame that showed it.
    state.dirty = false;
    // The Apps scene would be Recents only, so preparing it now would be wasted.
    let apps_controls = |state: &mut State| {
        let current = std::mem::replace(&mut state.page, Page::Apps);
        let found = controls(state)
            .iter()
            .any(|control| matches!(control.target, Target::App(_)));
        state.page = current;
        found
    };
    assert!(!apps_controls(&mut state));
    assert_eq!(crate::next_prewarm(&mut jobs, &state, true), None);
    assert_eq!(jobs, [Page::Settings, Page::Apps]);
    // Once Recents is gone the retained jobs run, in order.
    state.overlay = None;
    state.recents.visibility = 0.;
    state.dirty = false;
    assert!(apps_controls(&mut state));
    assert_eq!(crate::next_prewarm(&mut jobs, &state, false), None);
    assert_eq!(
        crate::next_prewarm(&mut jobs, &state, true),
        Some(Page::Apps)
    );
    assert_eq!(
        crate::next_prewarm(&mut jobs, &state, true),
        Some(Page::Settings)
    );
    assert_eq!(crate::next_prewarm(&mut jobs, &state, true), None);
}

#[test]
fn failed_first_inventory_keeps_loading_until_retries_are_used_up() {
    let mut state = State::new(Preferences::default());
    state.loading = true;
    for attempt in 1..=crate::state::INVENTORY_RETRIES {
        assert_eq!(
            state.inventory_failed("The TV service timed out".into()),
            Some(crate::state::INVENTORY_RETRY_DELAY)
        );
        assert_eq!(state.inventory_failures, attempt);
        assert!(state.loading && state.error.is_none());
    }
    assert_eq!(
        state.inventory_failed("The TV service timed out".into()),
        None
    );
    assert!(!state.loading);
    assert_eq!(state.error.as_deref(), Some("The TV service timed out"));
    assert_eq!(state.first_content(), Target::Retry);
    // Retry by hand starts a fresh round of automatic retries.
    assert_eq!(state.inventory_failures, 0);
}

#[test]
fn inventory_success_resets_failures_and_later_failures_show_at_once() {
    let mut state = State::new(Preferences::default());
    state.loading = true;
    assert!(state.inventory_failed("timeout".into()).is_some());
    state.set_inventory(demo_inventory(), None);
    assert_eq!(state.inventory_failures, 0);
    state.loading = true;
    // Apps are on screen already: a failed refresh is reported, not retried behind them.
    assert_eq!(state.inventory_failed("timeout".into()), None);
    assert!(!state.loading && state.error.is_some());
    assert!(!state.inventory.apps.is_empty());
}

#[test]
fn tile_urls_need_a_host_the_request_client_accepts() {
    use crate::model::valid_tile_url;
    for url in [
        "http://homeassistant.local:8123/api/webhook/lamp",
        "http://ha/api/webhook/lamp",
        "http://my_nas.lan/hook",
        "https://example.com",
        "HTTPS://example.com/",
        "http://192.168.188.10:8123/api/webhook/lamp?on=1",
        "http://[::1]:8123/api/webhook/lamp",
        "http://[fd00::10]/hook",
        "http://user:secret@ha.local/hook",
        "http://ha.local:65535/",
    ] {
        assert!(valid_tile_url(url), "{url} should be valid");
    }
    for url in [
        "http://",
        "http:///",
        "http:////api",
        "http://:8123/foo",
        "http://user@/foo",
        "http://ha.local:/foo",
        "http://ha.local:0/foo",
        "http://ha.local:65536/foo",
        "http://ha.local:80a/foo",
        "http://ha.local:+80/foo",
        "http://ha.local:80:81/foo",
        "http://ha..local/foo",
        "http://-ha.local/foo",
        "http://ha%2elocal/foo",
        "http://999.1.1.1/foo",
        "http://192.168.1/foo",
        "http://[::1/foo",
        "http://[not-ip]/foo",
        "http://::1/foo",
        "http://ha.local/a b",
        "ftp://ha.local/foo",
    ] {
        assert!(!valid_tile_url(url), "{url} should be invalid");
    }
}

#[test]
fn custom_tiles_are_sanitized_and_get_stable_unique_ids() {
    use crate::model::{TileMethod, new_tile_id, valid_app_id};
    let mut preferences: Preferences = serde_json::from_value(json!({
        "custom_tiles": [
            {"id": "custom.lamp", "title": "  Lamp ", "url": " http://ha.local/api/webhook/a "},
            {"id": "custom.lamp", "title": "Duplicate", "url": "http://ha.local/b"},
            {"id": "custom.get", "title": "Get", "url": "HTTPS://ha.local/c", "method": "GET", "icon": "netflix"},
            {"id": "netflix", "title": "Not custom", "url": "http://ha.local/d"},
            {"id": "custom.ftp", "title": "FTP", "url": "ftp://ha.local/e"},
            {"id": "custom.space", "title": "Space", "url": "http://ha local/f"},
            {"id": "custom.bare", "title": "Bare", "url": "http://"},
            {"id": "custom.blank", "title": "  ", "url": "http://ha.local/g"}
        ]
    }))
    .unwrap();
    preferences.sanitize();
    let tiles: Vec<_> = preferences
        .custom_tiles
        .iter()
        .map(|tile| {
            (
                tile.id.as_str(),
                tile.title.as_str(),
                tile.url.as_str(),
                tile.method,
            )
        })
        .collect();
    assert_eq!(
        tiles,
        [
            (
                "custom.lamp",
                "Lamp",
                "http://ha.local/api/webhook/a",
                TileMethod::Post
            ),
            ("custom.get", "Get", "HTTPS://ha.local/c", TileMethod::Get),
        ]
    );
    // Only interface icons from the list are kept.
    assert!(preferences.custom_tiles[1].icon.is_empty());
    assert_eq!(preferences.custom_tiles[1].icon(), "weather-moon");
    assert_eq!(
        new_tile_id(&preferences.custom_tiles, "Lamp"),
        "custom.lamp-2"
    );
    assert_eq!(
        new_tile_id(&preferences.custom_tiles, "Licht Küche!"),
        "custom.licht-k-che"
    );
    assert_eq!(new_tile_id(&preferences.custom_tiles, "灯"), "custom.tile");
    assert!(valid_app_id(&new_tile_id(
        &preferences.custom_tiles,
        &"x".repeat(200)
    )));
}

#[test]
fn shortcut_settings_offer_qr_editing_and_a_test_remove_popup() {
    use crate::state::{Subpage, WIDGETS_SECTION};
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.focus = Target::Widget(2);
    state.activate();
    assert_eq!(state.section, WIDGETS_SECTION);
    assert_eq!(state.subpage, Some(Subpage::Shortcuts));
    assert_eq!(
        controls(&state)
            .into_iter()
            .filter(|c| c.scrollable)
            .map(|c| c.target)
            .collect::<Vec<_>>(),
        vec![Target::TileEditor]
    );
    let tile = crate::model::CustomTile {
        id: "custom.lamp".into(),
        title: "Lamp".into(),
        url: "http://127.0.0.1:9/hook".into(),
        ..Default::default()
    };
    assert_eq!(state.replace_tiles(vec![tile.clone()]), vec![Effect::Save]);
    assert_eq!(state.subpage, Some(Subpage::Shortcuts));
    assert!(!state.text_input_active());
    assert_eq!(
        controls(&state)
            .into_iter()
            .filter(|c| c.scrollable)
            .map(|c| c.target)
            .collect::<Vec<_>>(),
        vec![Target::Tile(tile.id.clone()), Target::TileEditor]
    );
    assert_eq!(
        state.hit_test(&controls(&state), 800., 280.),
        Some(Target::Tile(tile.id.clone()))
    );
    let page = scene(&state);
    assert!(page.draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::Text(label, _, _, color, _) if label == "Lamp" && color[3] == 0.73)));
    assert!(page.draw.iter().any(|draw| matches!(draw,
        crate::renderer::Draw::Glass(rect, radius, color)
            if rect.x == 640. && rect.h == 90.7 && *radius == 20. && color[3] == 0.96
    )));
    assert!(
        !page
            .controls
            .iter()
            .any(|control| matches!(control.target, Target::TileRemove(_)))
    );
    assert!(!page.draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::TintedImage(path, rect, ..) if path.ends_with("right.lvec") && rect.x >= 640.)));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Tile(tile.id.clone()));
    state.activate();
    assert_eq!(state.focus, Target::TileTest(tile.id.clone()));
    let popup = scene(&state);
    assert!(popup.modal.is_some());
    assert_eq!(
        popup
            .controls
            .iter()
            .map(|control| control.target.clone())
            .collect::<Vec<_>>(),
        vec![
            Target::TileTest(tile.id.clone()),
            Target::TileRemove(tile.id.clone())
        ]
    );
    assert!(
        matches!(state.activate().as_slice(), [Effect::FireWebhook(sent)] if sent.id == tile.id)
    );
    state.back();
    assert_eq!(state.focus, Target::Tile(tile.id.clone()));
    state.activate();
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::TileRemove(tile.id.clone()));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.custom_tiles.is_empty());
    assert!(
        !state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&tile.id)
    );
    assert!(!state.inventory.apps.iter().any(|app| app.id == tile.id));
    assert_eq!(state.subpage, Some(Subpage::Shortcuts));
    assert_eq!(state.focus, Target::TileEditor);
    state.back();
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::Widget(2));
}

#[test]
fn widgets_group_existing_settings_and_restore_each_parent_without_changing_preferences() {
    use crate::state::{SECTION_COUNT, Subpage, WIDGETS_SECTION};
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.preferences.show_weather = false;
    state.preferences.weather_location = Some(crate::weather::Location {
        name: "Vienna".into(),
        region: "Vienna".into(),
        country: "Austria".into(),
        latitude: 48.2085,
        longitude: 16.3721,
    });
    state.replace_tiles(vec![crate::model::CustomTile {
        id: "custom.lamp".into(),
        title: "Lamp".into(),
        url: "http://127.0.0.1:9/hook".into(),
        icon: "power".into(),
        ..Default::default()
    }]);
    let saved = serde_json::to_value(&state.preferences).unwrap();
    state.open(2);
    assert_eq!(SECTION_COUNT, 7);
    assert!(
        !controls(&state)
            .iter()
            .any(|control| control.target == Target::Setting(6))
    );
    for _ in 0..5 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::Sidebar(WIDGETS_SECTION));
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::WidgetAdd);
    let widget_order: Vec<_> = controls(&state)
        .into_iter()
        .filter_map(|control| match control.target {
            Target::Widget(index) => Some(index),
            _ => None,
        })
        .collect();
    assert_eq!(widget_order, [2]);
    for (index, subpage) in [Subpage::Shortcuts].into_iter().enumerate() {
        state.focus = Target::Widget(index + 2);
        state.activate();
        assert_eq!(state.subpage, Some(subpage));
        state.back();
        assert!(state.subpage.is_none());
        assert_eq!(state.focus, Target::Widget(index + 2));
    }
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(WIDGETS_SECTION));
    assert_eq!(serde_json::to_value(&state.preferences).unwrap(), saved);
    state.inventory.inputs.clear();
    state.focus = Target::Sidebar(crate::state::INPUTS_SECTION);
    state.activate();
    assert_eq!(state.subpage, None);
    assert_eq!(state.focus, Target::Setting(3));
    assert_eq!(state.activate(), vec![Effect::Reload]);
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::Sidebar(crate::state::INPUTS_SECTION));
}

#[test]
fn companion_removal_updates_the_shortcut_list_on_close() {
    use crate::state::Subpage;
    let mut state = ready();
    let tile = crate::model::CustomTile {
        id: "custom.lamp".into(),
        title: "Lamp".into(),
        url: "http://127.0.0.1:9/hook".into(),
        ..Default::default()
    };
    state.replace_tiles(vec![tile.clone()]);
    state.open(2);
    state.focus = Target::Widget(2);
    state.activate();
    state.activate();
    assert!(matches!(state.overlay, Some(Overlay::TileEditor)));
    state.replace_tiles(vec![]);
    assert_eq!(state.subpage, Some(Subpage::Shortcuts));
    assert_eq!(state.focus, Target::CloseDialog);
    state.back();
    assert_eq!(state.focus, Target::TileEditor);
    assert!(
        !state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&tile.id)
    );
    state.back();
    assert_eq!(state.focus, Target::Widget(2));
}

#[test]
fn widgets_are_localized_without_legacy_sidebar_entries() {
    use crate::state::WIDGETS_SECTION;
    for language in crate::i18n::Language::ALL {
        let mut state = ready();
        state.preferences.language = language;
        state.open(2);
        state.pointer_focus(Target::Sidebar(WIDGETS_SECTION));
        let page = scene(&state);
        assert_eq!(
            page.controls
                .iter()
                .filter(|c| matches!(c.target, Target::Sidebar(_)))
                .count(),
            crate::state::SECTION_COUNT
        );
        assert_eq!(
            page.controls
                .iter()
                .filter(|c| matches!(c.target, Target::Widget(_)))
                .count(),
            1
        );
        for key in ["widgets", "weather", "shortcuts", "inputs", "greeting"] {
            assert!(page.draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == language.t(key))), "{key}/{language:?}");
        }
        state.pointer_focus(Target::Sidebar(0));
        assert!(!scene(&state).draw.iter().any(|draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == language.t("greeting"))));
    }
}

#[test]
fn shortcut_list_scroll_and_pointer_focus_preserve_control_positions() {
    let mut state = ready();
    state.replace_tiles(
        (0..20)
            .map(|index| crate::model::CustomTile {
                id: format!("custom.tile-{index}"),
                title: format!("Tile {index}"),
                url: "http://127.0.0.1:9/hook".into(),
                ..Default::default()
            })
            .collect(),
    );
    state.open(2);
    state.focus = Target::Widget(2);
    state.activate();
    for _ in 0..20 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::Tile("custom.tile-19".into()));
    assert!(state.scroll > 0.);
    let before: Vec<_> = controls(&state)
        .iter()
        .map(|c| (c.target.clone(), c.rect.y))
        .collect();
    let scroll = state.scroll;
    let target = controls(&state)
        .into_iter()
        .find(|c| matches!(c.target, Target::Tile(_)) && c.rect.y > state.content_viewport().y)
        .unwrap();
    state.pointer_focus(target.target);
    assert_eq!(state.scroll, scroll);
    assert_eq!(
        before,
        controls(&state)
            .iter()
            .map(|c| (c.target.clone(), c.rect.y))
            .collect::<Vec<_>>()
    );
}

#[test]
fn settings_lists_keep_bottom_padding_for_remote_and_wheel_scrolling() {
    use crate::state::{SETTINGS_LIST_BOTTOM_PADDING, Subpage};
    for backgrounds in [false, true] {
        let mut state = ready();
        state.preferences.reduced_motion = true;
        state.open(2);
        if backgrounds {
            state.set_wallpapers(
                (1..=16)
                    .map(|index| crate::wallpapers::Wallpaper {
                        id: format!("custom-{index:032x}"),
                        directory: std::path::PathBuf::from(".build/padding-fixture"),
                        has_original: true,
                        has_subtle: false,
                    })
                    .collect(),
            );
        }
        state.section = if backgrounds { 1 } else { 0 };
        state.subpage = if backgrounds {
            None
        } else {
            Some(Subpage::Language)
        };
        let last = if backgrounds {
            Target::Background(state.background_count() - 1)
        } else {
            Target::Choice(crate::i18n::Language::ALL.len() - 1)
        };
        state.focus = last.clone();
        state.reveal_focus(&controls(&state));
        let bottom =
            state.content_viewport().y + state.content_viewport().h - SETTINGS_LIST_BOTTOM_PADDING;
        let rect = controls(&state)
            .into_iter()
            .find(|c| c.target == last)
            .unwrap()
            .rect;
        assert!(rect.y + rect.h <= bottom + 0.01);
        state.wheel_scroll(&controls(&state), Some((1000., 600.)), 0, -1000);
        let rect = controls(&state)
            .into_iter()
            .find(|c| c.target == last)
            .unwrap()
            .rect;
        assert!((rect.y + rect.h - bottom).abs() < 0.01);
    }
}

#[test]
fn language_list_scrolls_under_fixed_ui_without_clipping_or_fades() {
    use crate::{renderer::Draw, state::Subpage};
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.subpage = Some(Subpage::Language);
    state.scroll = 180.;
    let rendered = scene(&state);
    assert!(
        !rendered
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Clip(Some(_)) | Draw::EdgeFade(Some(_))))
    );
    let first = rendered
        .controls
        .iter()
        .find(|control| control.target == Target::Choice(0))
        .unwrap();
    assert!(first.rect.y < state.content_viewport().y);
    let last_language = rendered
        .draw
        .iter()
        .rposition(|draw| {
            matches!(draw,
                Draw::Text(label, ..) if label == crate::i18n::Language::ALL.last().unwrap().name()
            )
        })
        .unwrap();
    for key in ["interface", "apps"] {
        let label = state.preferences.language.t(key);
        let fixed = rendered
            .draw
            .iter()
            .position(|draw| {
                matches!(draw,
                    Draw::Text(text, ..) if text == label
                )
            })
            .unwrap();
        assert!(fixed > last_language);
    }
    let nav = rendered
        .controls
        .iter()
        .find(|control| control.target == Target::SettingsMenu)
        .unwrap();
    let (x, y) = nav.rect.center();
    assert_eq!(
        state.hit_test(&rendered.controls, x, y),
        Some(Target::SettingsMenu)
    );
}

#[test]
fn drawer_grid_is_clipped_below_the_fixed_dock() {
    use crate::renderer::Draw;
    let mut state = ready();
    state.open(1);
    state.drawer_visibility = 1.;
    state.scroll = 400.;
    let rendered = scene(&state);
    assert!(
        rendered.draw.iter().any(
            |draw| matches!(draw, Draw::Clip(Some(rect)) if rect.y == state.apps_viewport().y)
        )
    );
    let nav = rendered
        .controls
        .iter()
        .find(|control| control.target == Target::SettingsMenu)
        .unwrap();
    let (x, y) = nav.rect.center();
    assert_eq!(
        state.hit_test(&rendered.controls, x, y),
        Some(Target::SettingsMenu)
    );
}

#[test]
fn pinned_dock_stays_fixed_above_scrolling_cards_and_keeps_pointer_priority() {
    for names in [false, true] {
        let mut state = ready();
        state.open(1);
        state.drawer_visibility = 1.;
        state.preferences = serde_json::from_value(json!({"show_home_names": names})).unwrap();
        let before = controls(&state);
        state.scroll = 200.;
        let rendered = scene(&state);
        for control in before.iter().filter(|control| {
            matches!(
                control.target,
                Target::UniversalSearch | Target::SettingsMenu
            )
        }) {
            let fixed = rendered
                .controls
                .iter()
                .find(|item| item.target == control.target)
                .unwrap();
            assert_eq!(fixed.rect.y, control.rect.y);
            assert!(!fixed.scrollable);
            let (x, y) = fixed.rect.center();
            assert_eq!(
                state.hit_test(&rendered.controls, x, y),
                Some(fixed.target.clone())
            );
        }
        let pinned = rendered
            .controls
            .iter()
            .find(|control| matches!(control.target, Target::DockApp(_)))
            .unwrap();
        let (x, y) = pinned.rect.center();
        assert_eq!(
            state.hit_test(&rendered.controls, x, y),
            Some(pinned.target.clone())
        );
        let first = before
            .iter()
            .find(|control| matches!(control.target, Target::App(_)))
            .unwrap();
        let scrolled = rendered
            .controls
            .iter()
            .find(|control| control.target == first.target)
            .unwrap();
        assert_eq!(first.rect.y - scrolled.rect.y, state.scroll);
        state.focus = first.target.clone();
        state.reveal_focus(&rendered.controls);
        let revealed = controls(&state)
            .into_iter()
            .find(|control| control.target == first.target)
            .unwrap();
        assert!(revealed.rect.y >= state.apps_viewport().y);
    }
}

#[test]
fn app_drawer_has_no_categories_or_search() {
    let mut state = ready();
    state.open(1);
    state.drawer_visibility = 1.;
    let rendered = scene(&state);
    assert!(!rendered.controls.iter().any(|control| matches!(
        control.target,
        Target::LibraryFilter(_) | Target::IptvResult(_)
    )));
    assert!(
        rendered
            .controls
            .iter()
            .any(|control| matches!(control.target, Target::App(_)))
    );
}

#[test]
fn drawer_ignores_iptv_search_and_favorite_filters() {
    let mut state = ready();
    state.open(1);
    state.drawer_visibility = 1.;
    let original: Vec<_> = state.apps().iter().map(|app| app.id.clone()).collect();
    state.iptv_search.query = "nonexistent app".into();
    state.library_filter = 1;
    assert_eq!(
        state
            .apps()
            .iter()
            .map(|app| app.id.clone())
            .collect::<Vec<_>>(),
        original
    );
}
#[test]
fn obsolete_navigation_indexes_cannot_open_settings() {
    let mut s = ready();
    s.open(0);
    s.focus = Target::Nav(crate::model::MediaTab::ALL.len());
    s.activate();
    assert_eq!(s.page, Page::Home);
    s.focus = Target::SettingsMenu;
    s.activate();
    assert_eq!(s.focus, Target::LumaSettings);
    s.activate();
    assert_eq!(s.page, Page::Settings);
}
#[test]
fn iptv_keyboard_edits_only_the_iptv_field() {
    let mut s = ready();
    s.focus = Target::UniversalSearch;
    s.activate();
    s.text("Série");
    s.delete_surrounding_text(-2, 2);
    assert_eq!(s.editing_text(), "Sér");
    s.delete();
    assert_eq!(s.editing_text(), "Sé");
}

#[test]
fn clock_stays_readable_with_combined_greeting_and_no_input_descriptions() {
    use crate::renderer::Draw;
    for language in crate::i18n::Language::ALL {
        let mut state = ready();
        state.preferences.language = language;
        let rendered = scene(&state);
        let now = time::OffsetDateTime::UNIX_EPOCH;
        let label = language.clock(
            now,
            state.preferences.hour_24,
            state.preferences.show_seconds,
        );
        assert!(rendered.draw.iter().any(|draw| matches!(draw,
            Draw::Text(text, rect, style, ..) if text == &label && style.size == 30. && rect.h >= 30.
        )));
        let input = &state.inventory.inputs[0];
        let description = view::input_status(
            input,
            state.preferences.input_name(input).is_some(),
            language,
        );
        assert!(!rendered.draw.iter().any(|draw| matches!(draw,
            Draw::Text(text, ..) if text == &description
        )));
        assert!(
            rendered
                .draw
                .iter()
                .any(|draw| matches!(draw,Draw::Text(text,..) if text==&language.date(now)))
        );
    }
}

#[test]
fn clock_menu_is_aligned_top_right() {
    let rendered = scene(&ready());
    let button = rendered
        .controls
        .iter()
        .find(|control| control.target == Target::SettingsMenu)
        .unwrap();
    assert_eq!(button.rect.y, 48.);
    assert_eq!(button.rect.h, 64.);
    assert_eq!(button.rect.w, 64.);
    assert_eq!(button.rect.x + button.rect.w, 1828.);
    let (x, y) = button.rect.center();
    assert_eq!(
        ready().hit_test(&rendered.controls, x, y),
        Some(Target::SettingsMenu)
    );
}

#[test]
fn greeting_removal_persists_and_hides_the_combined_widget() {
    use crate::{model::HomeWidget, renderer::Draw};
    let legacy: Preferences = serde_json::from_str(r#"{"greeting_name":"Ana"}"#).unwrap();
    assert!(legacy.show_greeting);
    let mut state = ready();
    state.preferences = legacy;
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    state.focus = Target::WidgetCell(1);
    state.activate();
    state.focus = Target::RemoveWidget(HomeWidget::Greeting);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.show_greeting);
    let saved = serde_json::to_string(&state.preferences).unwrap();
    let restored: Preferences = serde_json::from_str(&saved).unwrap();
    assert!(!restored.show_greeting);
    assert_eq!(state.focus, Target::WidgetCell(1));
    state.open(0);
    let hidden = scene(&state);
    let language = state.preferences.language;
    let now = time::OffsetDateTime::UNIX_EPOCH;
    let greeting = language.greeting(now.hour(), &state.preferences.greeting_name);
    assert!(
        !hidden
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Text(label, ..) if label == &greeting))
    );
    assert!(
        !hidden
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Text(label, ..) if label == &language.date(now)))
    );
    state.open(2);
    state.section = crate::state::WIDGETS_SECTION;
    state.focus = Target::WidgetCell(0);
    state.activate();
    assert_eq!(state.focus, Target::AddWidget(HomeWidget::Greeting));
    state.activate();
    state.focus = Target::Choice(0);
    state.activate();
    assert!(state.preferences.show_greeting);
    state.open(0);
    assert!(
        scene(&state)
            .draw
            .iter()
            .any(|draw| matches!(draw, Draw::Text(label, ..) if label == &greeting))
    );
}

#[test]
fn greeting_date_settings_persist_and_restore_parent_focus() {
    use crate::{model::DateFormat, state::Subpage};
    let legacy: Preferences = serde_json::from_str("{}").unwrap();
    assert!(legacy.show_date);
    assert_eq!(legacy.date_format, DateFormat::Localized);
    let mut state = ready();
    state.open(2);
    state.focus = Target::Widget(0);
    state.activate();
    assert_eq!(state.subpage, Some(Subpage::Greeting));
    assert_eq!(state.focus, Target::DateToggle);
    let before = controls(&state);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(!state.preferences.show_date);
    let after = controls(&state);
    for (a, b) in before.iter().zip(&after) {
        assert_eq!(a.target, b.target);
        assert_eq!((a.rect.x, a.rect.y), (b.rect.x, b.rect.y));
    }
    state.direction(Direction::Down, &after);
    assert_eq!(state.focus, Target::DateFormat);
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.subpage, Some(Subpage::DateFormat));
    assert_eq!(state.focus, Target::Choice(0));
    for index in 1..4 {
        state.direction(Direction::Down, &controls(&state));
        assert_eq!(state.focus, Target::Choice(index));
    }
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::Choice(0));
    for _ in 0..3 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::Choice(3));
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert_eq!(state.preferences.date_format, DateFormat::YearMonthDay);
    assert_eq!(state.subpage, Some(Subpage::Greeting));
    assert_eq!(state.focus, Target::DateFormat);
    state.activate();
    assert_eq!(state.focus, Target::Choice(3));
    state.back();
    assert_eq!(state.focus, Target::DateFormat);
    state.back();
    assert_eq!(state.focus, Target::WidgetCell(0));
    let saved: Preferences =
        serde_json::from_str(&serde_json::to_string(&state.preferences).unwrap()).unwrap();
    assert!(!saved.show_date);
    assert_eq!(saved.date_format, DateFormat::YearMonthDay);
    state.open(0);
    let date = saved
        .date_format
        .format(saved.language, time::OffsetDateTime::UNIX_EPOCH);
    assert!(
        !scene(&state)
            .draw
            .iter()
            .any(|draw| matches!(draw, crate::renderer::Draw::Text(label, ..) if label == &date))
    );
}

#[test]
fn date_formats_preserve_localized_default_and_pad_numeric_dates() {
    use crate::{i18n::Language, model::DateFormat};
    let now = time::Date::from_calendar_date(2026, time::Month::February, 3)
        .unwrap()
        .midnight()
        .assume_utc();
    for language in Language::ALL {
        assert_eq!(
            DateFormat::Localized.format(language, now),
            language.date(now)
        );
        assert_eq!(DateFormat::DayMonthYear.format(language, now), "03.02.2026");
        assert_eq!(DateFormat::MonthDayYear.format(language, now), "02/03/2026");
        assert_eq!(DateFormat::YearMonthDay.format(language, now), "2026-02-03");
        for key in ["date", "dateFormat", "dateLocalized"] {
            assert_ne!(language.t(key), key);
        }
    }
}

#[test]
fn update_card_shows_both_versions_and_explicitly_starts_installation() {
    use crate::{i18n::Language, renderer::Draw};
    for language in Language::ALL {
        let mut state = ready();
        state.preferences.language = language;
        state.open(2);
        state.section = crate::state::SYSTEM_SECTION;
        assert!(
            !controls(&state)
                .iter()
                .any(|control| control.target == Target::InstallUpdate)
        );
        state.available_update = Some("3.99.0".into());
        let rendered = scene(&state);
        for label in [
            language.t("updateAvailable").to_owned(),
            language.format("installUpdate", &[("version", "3.99.0")]),
            language.format(
                "updateVersions",
                &[("current", "test"), ("latest", "3.99.0")],
            ),
        ] {
            assert!(
                rendered
                    .draw
                    .iter()
                    .any(|draw| matches!(draw, Draw::Text(text, ..) if text == &label))
            );
        }
        state.focus = Target::Sidebar(crate::state::SYSTEM_SECTION);
        state.direction(Direction::Right, &rendered.controls);
        assert_eq!(state.focus, Target::InstallUpdate);
        assert_eq!(
            state.activate(),
            vec![Effect::UpdateDownload("3.99.0".into())]
        );
        let button = rendered
            .controls
            .iter()
            .find(|control| control.target == Target::InstallUpdate)
            .unwrap();
        let (x, y) = button.rect.center();
        assert_eq!(
            state.hit_test(&rendered.controls, x, y),
            Some(Target::InstallUpdate)
        );
        state.direction(Direction::Down, &rendered.controls);
        assert_eq!(state.focus, Target::Setting(7)); // Text rendering precedes maintenance actions.
        state.direction(Direction::Down, &rendered.controls);
        assert_eq!(state.focus, Target::Setting(3)); // Refresh apps & inputs.
        state.focus = Target::InstallUpdate;
        state.direction(Direction::Left, &rendered.controls);
        assert_eq!(state.focus, Target::Sidebar(crate::state::SYSTEM_SECTION));
    }
}

#[test]
fn update_card_keeps_status_surface_and_button_only_action() {
    use crate::renderer::Draw;
    for available in [false, true] {
        for focused in [false, true] {
            let mut state = ready();
            state.open(2);
            state.section = crate::state::SYSTEM_SECTION;
            state.available_update = available.then(|| "9.0.0".into());
            let target = if available {
                Target::InstallUpdate
            } else {
                Target::CheckUpdates
            };
            state.focus = if focused {
                target.clone()
            } else {
                Target::Sidebar(crate::state::SYSTEM_SECTION)
            };
            let rendered = scene(&state);
            let control = rendered
                .controls
                .iter()
                .find(|control| control.target == target)
                .unwrap();
            assert_eq!(
                (
                    control.rect.x,
                    control.rect.y,
                    control.rect.w,
                    control.rect.h
                ),
                (664., 296.8, 1072., 64.)
            );
            let surfaces: Vec<_> = rendered
                .draw
                .iter()
                .filter_map(|draw| match draw {
                    Draw::Glass(rect, _, color) | Draw::Shape(rect, _, 0., color)
                        if crate::state::Rect::new(640., 164.8, 1120., 220.)
                            .contains(rect.x, rect.y) =>
                    {
                        Some((rect, color))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                surfaces.len(),
                2,
                "the status card and its action retain separate surfaces"
            );
            assert_eq!(surfaces[0].0.h, 220.);
            assert_eq!(surfaces[0].1[3], 0.96);
            assert_eq!(surfaces[1].0.h, control.rect.h);
            assert_eq!(surfaces[1].1[3], if focused { 1. } else { 0.96 });
            for (x, y) in [(650., 175.), (1200., 275.), (1750., 375.)] {
                assert_eq!(state.hit_test(&rendered.controls, x, y), None);
            }
            assert_eq!(
                state.hit_test(&rendered.controls, 1000., 328.),
                Some(target)
            );
        }
    }
}

#[test]
fn v4_upgrade_defaults_to_close_and_requires_explicit_confirmation() {
    use crate::{i18n::Language, renderer::Draw, update::InstallStatus};
    for language in Language::ALL {
        let mut state = ready();
        state.preferences.language = language;
        state.open(2);
        state.section = crate::state::SYSTEM_SECTION;
        // The Home chooser gate applies to builds before v4; this fixture stands in for one.
        state.installed_version = "3.14.0".into();
        state.available_update = Some("4.0.0".into());
        state.focus = Target::InstallUpdate;
        assert!(state.activate().is_empty());
        assert_eq!(state.update, InstallStatus::Idle);
        assert_eq!(state.focus, Target::CloseDialog);
        let modal = scene(&state);
        assert!(modal.modal.is_some());
        assert_eq!(modal.controls.len(), 2);
        assert_eq!(modal.controls[0].target, Target::CloseDialog);
        assert_eq!(modal.controls[1].target, Target::ConfirmUpdate);
        for direction in [
            Direction::Up,
            Direction::Left,
            Direction::Down,
            Direction::Right,
        ] {
            state.direction(direction, &modal.controls);
            assert!(matches!(
                state.focus,
                Target::CloseDialog | Target::ConfirmUpdate
            ));
        }
        state.focus = Target::CloseDialog;
        for key in [
            "homeChooserUpgradeDefault",
            "homeChooserUpgradeDisable",
            "homeChooserUpgradeInstall",
            "homeChooserUpgradeSelect",
        ] {
            assert!(
                modal
                    .draw
                    .iter()
                    .any(|draw| matches!(draw, Draw::Text(value, ..) if value == language.t(key)))
            );
        }
        assert!(
            state.activate().is_empty(),
            "a second OK closes, never installs"
        );
        assert!(state.overlay.is_none());
        assert_eq!(state.focus, Target::InstallUpdate);
        assert_eq!(state.update, InstallStatus::Idle);
        assert!(state.activate().is_empty());
        assert!(state.back().is_empty());
        assert_eq!(state.focus, Target::InstallUpdate);
        assert!(state.activate().is_empty());
        state.direction(Direction::Right, &controls(&state));
        assert_eq!(state.focus, Target::ConfirmUpdate);
        assert_eq!(
            state.activate(),
            vec![Effect::UpdateDownload("4.0.0".into())]
        );
        assert!(state.overlay.is_none());
        assert_eq!(state.update, InstallStatus::Downloading(0));
        assert!(state.activate().is_empty());
    }
}

#[test]
fn upgrade_confirmation_cannot_install_without_a_matching_pending_version() {
    let mut state = ready();
    state.available_update = Some("4.0.0".into());
    state.focus = Target::ConfirmUpdate;
    assert!(state.activate().is_empty());
    state.overlay = Some(Overlay::UpdateConfirmation {
        version: "4.0.0".into(),
    });
    state.available_update = Some("4.0.1".into());
    assert!(state.activate().is_empty());
    assert_eq!(state.update, crate::update::InstallStatus::Idle);
}

#[test]
fn pointer_upgrade_confirmation_requires_the_explicit_confirm_button() {
    let mut state = ready();
    state.installed_version = "3.14.0".into();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.available_update = Some("4.0.1".into());
    state.focus = Target::InstallUpdate;
    assert!(state.activate().is_empty());
    let modal = scene(&state);
    assert!(state.hit_test(&modal.controls, 10., 10.).is_none());
    for target in [Target::CloseDialog, Target::ConfirmUpdate] {
        let button = modal
            .controls
            .iter()
            .find(|control| control.target == target)
            .unwrap();
        let (x, y) = button.rect.center();
        assert_eq!(state.hit_test(&modal.controls, x, y), Some(target.clone()));
        state.pointer = true;
        state.focus(target.clone(), &modal.controls);
        assert_eq!(state.focus, target);
    }
    assert_eq!(
        state.activate(),
        vec![Effect::UpdateDownload("4.0.1".into())]
    );
}

#[test]
fn update_status_card_only_claims_latest_after_success_and_allows_single_flight_retry() {
    use crate::{renderer::Draw, update::Status};
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.focus = Target::CheckUpdates;
    assert_eq!(state.update_status, Status::Unchecked);
    assert!(!scene(&state).draw.iter().any(|draw| matches!(draw,
        Draw::Text(label, ..) if label == state.preferences.language.t("latestVersionInstalled")
    )));
    assert!(state.activate().is_empty());
    assert_eq!(state.update_status, Status::Checking);
    assert!(std::mem::take(&mut state.update_check_requested));
    state.activate();
    assert!(!state.update_check_requested);
    state.update_response(Err("offline".into()));
    assert_eq!(state.update_status, Status::Failed);
    assert!(!scene(&state).draw.iter().any(|draw| matches!(draw,
        Draw::Text(label, ..) if label == state.preferences.language.t("latestVersionInstalled")
    )));
    state.activate();
    assert!(std::mem::take(&mut state.update_check_requested));
    state.update_response(Ok(None));
    assert_eq!(state.update_status, Status::Checked);
    for key in ["latestVersionInstalled", "checkAgain"] {
        assert!(scene(&state).draw.iter().any(|draw| matches!(draw,
            Draw::Text(label, ..) if label == state.preferences.language.t(key)
        )));
    }
    state.activate();
    state.update_response(Ok(Some("9.0.0".into())));
    assert_eq!(state.focus, Target::InstallUpdate);
    state.update_response(Err("offline".into()));
    assert_eq!(state.available_update.as_deref(), Some("9.0.0"));
}

#[test]
fn shortcut_tiles_keep_apps_options_and_never_launch_or_uninstall_a_platform_app() {
    let tile = crate::model::CustomTile {
        id: "custom.lamp".into(),
        title: "Lamp".into(),
        url: "http://127.0.0.1:9/hook".into(),
        ..Default::default()
    };
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.replace_tiles(vec![tile.clone()]);
    state.open(0);
    state.focus = Target::App(tile.id.clone());
    assert_eq!(state.activate(), vec![Effect::FireWebhook(tile.clone())]);
    state.options();
    assert_eq!(state.activate(), vec![Effect::FireWebhook(tile.clone())]);

    manage_apps(&mut state);
    state.focus = Target::App(tile.id.clone());
    assert!(state.activate().is_empty());
    assert_eq!(state.focus, Target::OpenApp);
    assert!(matches!(state.overlay, Some(Overlay::Options { .. })));
    assert!(
        !controls(&state)
            .iter()
            .any(|c| c.target == Target::Option(2))
    );
    assert_eq!(state.activate(), vec![Effect::FireWebhook(tile.clone())]);
    assert!(state.overlay.is_none());

    state.focus = Target::App(tile.id.clone());
    state.options();
    state.focus = Target::Option(0);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(
        !state
            .preferences
            .favorites(&state.inventory.apps)
            .contains(&tile.id)
    );
    state.options();
    state.focus = Target::Option(1);
    assert_eq!(state.activate(), vec![Effect::Save]);
    assert!(state.preferences.hidden.contains(&tile.id));
    assert_eq!(state.preferences.custom_tile(&tile.id), Some(&tile));
}

#[test]
fn shortcut_tiles_alone_do_not_stop_inventory_retries() {
    let mut preferences: Preferences = serde_json::from_value(json!({
        "custom_tiles": [{"id": "custom.lamp", "title": "Lamp", "url": "http://ha.local/hook"}]
    }))
    .unwrap();
    preferences.sanitize();
    let mut state = State::new(preferences);
    state.loading = true;
    state.sync_custom_tiles();
    assert!(!state.inventory.apps.is_empty());
    assert_eq!(
        state.inventory_failed("timeout".into()),
        Some(crate::state::INVENTORY_RETRY_DELAY)
    );
    assert!(state.loading && state.error.is_none());
}

#[test]
fn shortcut_tiles_open_a_modal_editor_for_another_device() {
    use crate::state::WIDGETS_SECTION;
    let mut state = ready();
    state.preferences.reduced_motion = true;
    state.open(2);
    state.focus = Target::Widget(2);
    state.activate();
    assert_eq!(state.focus, Target::TileEditor);
    assert!(state.activate().is_empty());
    assert!(matches!(state.overlay, Some(Overlay::TileEditor)));
    assert_eq!(state.focus, Target::CloseDialog);
    let modal = scene(&state);
    assert!(modal.modal.is_some());
    assert_eq!(modal.controls.len(), 1);
    assert_eq!(modal.controls[0].target, Target::CloseDialog);
    assert!(state.direction(Direction::Up, &modal.controls).is_empty());
    assert_eq!(state.focus, Target::CloseDialog);
    state.tile_editor = Some(Err("offline".into()));
    state.activate();
    assert!(state.overlay.is_none());
    assert!(state.tile_editor.is_none());
    assert_eq!(state.focus, Target::TileEditor);
    assert_eq!(state.section, WIDGETS_SECTION);
}

#[test]
fn tiles_edited_elsewhere_join_and_leave_home_like_tv_edits() {
    use crate::model::CustomTile;
    let tile = |id: &str, title: &str| CustomTile {
        id: id.into(),
        title: title.into(),
        url: "http://10.0.0.2/hook".into(),
        ..Default::default()
    };
    let mut state = ready();
    let before = state.preferences.favorites(&state.inventory.apps);
    let saved = state.replace_tiles(vec![
        tile("custom.gate", "Gate"),
        tile("custom.lights", "Lights"),
    ]);
    assert_eq!(saved, vec![Effect::Save]);
    let favorites = state.preferences.favorites.clone().unwrap();
    assert_eq!(&favorites[..before.len()], &before[..]);
    assert_eq!(&favorites[before.len()..], ["custom.gate", "custom.lights"]);
    assert!(
        state
            .inventory
            .apps
            .iter()
            .any(|app| app.id == "custom.gate")
    );
    state.preferences.hidden.push("custom.lights".into());
    // A rename keeps the favorite in place; a removal clears it from favorites and hidden.
    state.replace_tiles(vec![tile("custom.gate", "Garage")]);
    assert_eq!(state.preferences.custom_tiles[0].title, "Garage");
    let favorites = state.preferences.favorites.clone().unwrap();
    assert_eq!(&favorites[before.len()..], ["custom.gate"]);
    assert!(state.preferences.hidden.is_empty());
    assert!(
        !state
            .inventory
            .apps
            .iter()
            .any(|app| app.id == "custom.lights")
    );
    let app = state
        .inventory
        .apps
        .iter()
        .find(|app| app.id == "custom.gate")
        .unwrap();
    assert_eq!(app.title, "Garage");
}

#[test]
fn update_card_shows_progress_restores_retry_and_ignores_presses_while_busy() {
    use crate::update::{InstallStatus, Response, Status};
    let mut state = ready();
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    state.focus = Target::CheckUpdates;
    assert!(state.activate().is_empty());
    assert_eq!(state.update_status, Status::Checking);
    assert!(
        state.activate().is_empty(),
        "no second check while one runs"
    );
    state.update_response(Ok(Some("3.99.9".into())));
    assert!(scene(&state).draw.iter().any(|draw| {
        matches!(draw, crate::renderer::Draw::Text(text, ..) if text == "Install 3.99.9")
    }));
    let initial = scene(&state);
    assert!(
        !initial
            .controls
            .iter()
            .any(|control| control.target == Target::Setting(8))
    );
    assert_eq!(
        state.activate(),
        vec![Effect::UpdateDownload("3.99.9".into())]
    );
    assert_eq!(state.update, InstallStatus::Downloading(0));
    assert!(state.activate().is_empty());
    state.install_response(Response::Progress(45));
    assert!(scene(&state).draw.iter().any(|draw| {
        matches!(draw, crate::renderer::Draw::Text(text, ..) if text == "Downloading 45 %")
    }));
    let geometry = |items: Vec<crate::state::Control>| {
        items
            .into_iter()
            .map(|item| {
                (
                    item.target,
                    item.rect.x,
                    item.rect.y,
                    item.rect.w,
                    item.rect.h,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        geometry(controls(&state)),
        geometry(initial.controls),
        "progress must not move hit targets"
    );
    state.install_response(Response::Installing("3.99.9".into()));
    assert!(state.activate().is_empty());
    state.pressed = Some(Target::InstallUpdate);
    state.install_response(Response::Finished(Err("disk full".into())));
    assert_eq!(state.focus, Target::CheckUpdates);
    assert!(state.pressed.is_none());
    assert!(state.available_update.is_none());
    assert!(!state.update_busy());
    state.activate();
    assert_eq!(state.update_status, Status::Checking);
    assert_eq!(state.update, InstallStatus::Idle);
    state.install_response(Response::Finished(Ok(())));
    assert_eq!(state.update_status, Status::Unchecked);
}

#[test]
fn lumas_virtual_input_is_hidden_from_its_own_input_row() {
    let inputs = normalize_inputs(&json!([
        {"appId":"com.monsluma", "id":"LUMA", "label":"Luma"},
        {"appId":"com.webos.app.hdmi1", "id":"HDMI_1", "port":1}
    ]))
    .unwrap();
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0].id, "com.webos.app.hdmi1");
}

#[test]
fn tv_input_row_reads_once_toggles_and_rereads_after_a_failed_change() {
    use crate::state::{TV_INPUT_ROW, TvInput};
    let mut state = ready();
    assert_eq!(state.tv_input_due(), None);
    state.open(2);
    state.section = crate::state::SYSTEM_SECTION;
    assert_eq!(state.tv_input_due(), Some(Effect::TvInput(None)));
    assert_eq!(state.tv_input_due(), None);
    assert!(
        controls(&state)
            .iter()
            .any(|c| c.target == Target::Setting(TV_INPUT_ROW))
    );
    state.focus = Target::Setting(TV_INPUT_ROW);
    assert_eq!(state.activate(), vec![]);
    assert!(state.tv_input_response(None, Ok(false)).is_empty());
    assert_eq!(state.activate(), vec![Effect::TvInput(Some(true))]);
    assert_eq!(state.tv_input, TvInput::Busy);
    assert!(state.tv_input_response(Some(true), Ok(true)).is_empty());
    assert_eq!(state.tv_input, TvInput::Known(true));
    assert_eq!(state.activate(), vec![Effect::TvInput(Some(false))]);
    assert_eq!(
        state.tv_input_response(Some(false), Err("denied".into())),
        vec![Effect::TvInput(None)]
    );
    assert!(state.notice.is_some());
    assert!(
        state
            .tv_input_response(None, Err("no root".into()))
            .is_empty()
    );
    assert_eq!(state.tv_input, TvInput::Unavailable);
    assert_eq!(state.activate(), vec![Effect::TvInput(Some(true))]);
}

#[test]
fn hovering_corner_controls_keeps_their_geometry_and_does_not_change_pages() {
    use crate::renderer::Draw;
    let mut state = ready();
    let gear = |state: &State| {
        let scene = scene(state);
        let rect = scene
            .controls
            .iter()
            .find(|c| c.target == Target::SettingsMenu)
            .unwrap()
            .rect;
        let icon = scene.draw.iter().find_map(|draw| match draw {
            Draw::TintedImage(path, r, _, _, color)
                if path.ends_with("settings.lvec") && rect.contains(r.x, r.y) =>
            {
                Some(([r.x, r.y, r.w, r.h], *color))
            }
            _ => None,
        });
        (icon.unwrap(), [rect.x, rect.y, rect.w, rect.h])
    };
    let idle = gear(&state);
    state.pointer_focus(Target::SettingsMenu);
    state.hover = Some(Target::SettingsMenu);
    assert_eq!(gear(&state), idle);
    assert_eq!(state.page, Page::Home);
    state.hover = None;
    assert_eq!(gear(&state), idle);
}

#[test]
fn settings_app_cards_draw_shadows_faces_then_logos_like_the_drawer() {
    use crate::renderer::Draw;
    let mut state = ready();
    state.open(2);
    state.section = crate::state::APPS_SECTION;
    state.focus = Target::Sidebar(crate::state::APPS_SECTION);
    let draws = scene(&state).draw;
    let clip = draws
        .iter()
        .position(|draw| matches!(draw, Draw::Clip(Some(_))))
        .unwrap();
    let end = clip
        + draws[clip..]
            .iter()
            .position(|draw| matches!(draw, Draw::Clip(None)))
            .unwrap();
    let cards = &draws[clip..end];
    let last_shadow = cards
        .iter()
        .rposition(|draw| matches!(draw, Draw::Shadow(..)))
        .unwrap();
    let first_logo = cards
        .iter()
        .position(|draw| matches!(draw, Draw::Image(path, ..) | Draw::TintedImage(path, ..) if path.ends_with(".lvec")))
        .unwrap();
    let last_face = cards
        .iter()
        .rposition(|draw| {
            matches!(draw, Draw::AppImage(..))
                || matches!(draw, Draw::Image(path, ..) if !path.ends_with(".lvec"))
        })
        .unwrap();
    assert!(
        cards
            .iter()
            .filter(|draw| matches!(draw, Draw::Shadow(..)))
            .count()
            > 3
    );
    assert!(last_shadow < last_face && last_face < first_logo);
}

fn tmdb_movie_results(count: usize) -> crate::tmdb::TmdbItems {
    crate::tmdb::TmdbItems::Movies(crate::tmdb::TmdbResponse {
        page: 1,
        results: (0..count)
            .map(|index| crate::tmdb::TmdbMovie {
                id: index as u32,
                title: format!("Filme {index}"),
                original_title: format!("Movie {index}"),
                overview: String::new(),
                poster_path: Some(format!("/poster{index}.jpg")),
                backdrop_path: None,
                release_date: "2024-05-01".into(),
                vote_average: 7.5,
                genre_ids: Vec::new(),
                adult: false,
            })
            .collect(),
        total_pages: 1,
        total_results: count as u32,
    })
}

#[test]
fn tmdb_rail_shows_a_rotating_window_of_posters_and_ok_searches_the_visible_title() {
    let mut state = State::new(Preferences::default());
    state.media = crate::model::MediaTab::Movies;
    let section = crate::tmdb::TmdbSection::TrendingMovies;
    state.tmdb_sections[section.index()] =
        crate::state::TmdbSectionState::Loaded(tmdb_movie_results(8));
    let titles = |state: &State| -> Vec<String> {
        state
            .tmdb_cards(section)
            .into_iter()
            .map(|card| card.title)
            .collect()
    };
    assert_eq!(titles(&state), ["Filme 0", "Filme 1", "Filme 2", "Filme 3"]);
    // After the initial boot window (rotation == 0), rotation >= 1 shuffles across the pool.
    state.tmdb_rotation = 1;
    let rotated = titles(&state);
    assert_eq!(rotated.len(), 4);
    assert_ne!(rotated, ["Filme 0", "Filme 1", "Filme 2", "Filme 3"]);

    let keys = state.tmdb_poster_keys(true);
    assert_eq!(keys.len(), 4);
    let expected_first = state.tmdb_cards(section)[0].poster.clone().unwrap();
    assert_eq!(keys[0], expected_first);
    assert!(state.tmdb_poster_keys(false).is_empty());

    let rail_targets: Vec<Target> = controls(&state)
        .into_iter()
        .map(|control| control.target)
        .filter(|target| matches!(target, Target::TmdbCard(0, _)))
        .collect();
    assert_eq!(
        rail_targets,
        (0..4)
            .map(|slot| Target::TmdbCard(0, slot))
            .collect::<Vec<_>>()
    );

    // OK on the second card opens its detail banner for the title it shows now, not the search.
    state.focus = Target::TmdbCard(0, 1);
    state.activate();
    assert!(!state.iptv_search.open);
    assert_eq!(state.focus, Target::TmdbMoviePlay);
    assert_eq!(
        state
            .tmdb_movie_card
            .as_ref()
            .map(|card| card.title.as_str()),
        Some(rotated[1].as_str())
    );
    // Play, on that banner, searches the title and opens the search for it.
    state.activate();
    assert!(state.iptv_search.open);
    assert_eq!(state.iptv_search.query, rotated[1]);
    assert_eq!(state.focus, Target::UniversalSearch);
    assert!(state.iptv_search.focus_first);
}

#[test]
fn tmdb_cards_receive_pointer_hits_on_home() {
    use crate::model::MediaTab;
    use crate::tmdb::TmdbSection;
    // Every content tab is checked: Anime is the default tab on the TV.
    for (media, section) in [
        (MediaTab::Anime, TmdbSection::TrendingAnime),
        (MediaTab::Movies, TmdbSection::TrendingMovies),
        (MediaTab::Series, TmdbSection::TrendingSeries),
    ] {
        let mut state = State::new(Preferences::default());
        state.media = media;
        state.tmdb_sections[section.index()] =
            crate::state::TmdbSectionState::Loaded(tmdb_movie_results(8));
        let all = controls(&state);
        let target = Target::TmdbCard(section.index(), 1);
        let card = all
            .iter()
            .find(|control| control.target == target)
            .unwrap_or_else(|| panic!("{media:?}: the second TMDB card is on screen"));
        let x = card.rect.x + card.rect.w / 2.;
        let y = card.rect.y + card.rect.h / 2.;
        assert_eq!(
            state.hit_test(&all, x, y),
            Some(target),
            "{media:?}: a click on the card centre must reach the card, not a control drawn over it"
        );
    }
}

#[test]
fn dock_app_up_reaches_the_tmdb_rail_above_it_on_home() {
    use crate::model::MediaTab;
    use crate::tmdb::TmdbSection;
    let mut state = ready();
    state.preferences.trending_movies.enabled = true;
    state.media = MediaTab::Movies;
    state.tmdb_sections[TmdbSection::TrendingMovies.index()] =
        crate::state::TmdbSectionState::Loaded(tmdb_movie_results(8));
    let all = controls(&state);
    assert!(
        all.iter()
            .any(|control| matches!(control.target, Target::TmdbCard(..))),
        "the Movies rail is on Home"
    );
    // Home's dock tiles are App targets in the strip below the widget grid.
    let dock = all
        .iter()
        .find(|control| matches!(control.target, Target::App(_)) && control.rect.y > 700.)
        .expect("a dock app is on Home")
        .target
        .clone();
    state.focus = dock.clone();
    state.direction(Direction::Up, &all);
    assert!(
        matches!(state.focus, Target::TmdbCard(..)),
        "Up from {dock:?} must reach a rail card, reached {:?}",
        state.focus
    );
}

#[test]
fn dock_app_down_reaches_the_pills_under_it_on_home() {
    // The pills sit under the dock: Down from a dock app must reach the pill beneath it.
    let mut state = ready();
    // Only the dock apps stay installed, so the app drawer is empty as it is on the TV.
    let dock_ids: Vec<String> = state.dock_apps().iter().map(|app| app.id.clone()).collect();
    state
        .inventory
        .apps
        .retain(|app| dock_ids.contains(&app.id));
    let all = controls(&state);
    let dock = all
        .iter()
        .find(|control| matches!(control.target, Target::App(_)) && control.rect.y > 700.)
        .expect("a dock app is on Home")
        .target
        .clone();
    state.focus = dock.clone();
    state.direction(Direction::Down, &all);
    assert!(
        matches!(
            state.focus,
            Target::Setting(crate::state::ENERGY_SAVING_SETTING)
                | Target::Setting(crate::state::SCREEN_OFF_SETTING)
        ),
        "Down from {dock:?} must reach a pill, reached {:?}",
        state.focus
    );
}

#[test]
fn energy_saving_pill_follows_the_tv_when_its_menu_changed_the_setting() {
    let mut state = State::new(Preferences::default());
    assert_eq!(state.preferences.energy_saving_restore_mode, None);
    // The TV's own menu turned Energy Saving on: the pill shows it and the change is saved.
    assert_eq!(state.energy_saving_read(Ok(true)), vec![Effect::Save]);
    assert_eq!(
        state.preferences.energy_saving_restore_mode.as_deref(),
        Some("max")
    );
    // The same answer again changes nothing.
    assert!(state.energy_saving_read(Ok(true)).is_empty());
    // Turned off again in the TV's menu.
    assert_eq!(state.energy_saving_read(Ok(false)), vec![Effect::Save]);
    assert_eq!(state.preferences.energy_saving_restore_mode, None);
    // A failed read keeps what the pill shows.
    assert!(
        state
            .energy_saving_read(Err("timed out".to_owned()))
            .is_empty()
    );
    assert_eq!(state.preferences.energy_saving_restore_mode, None);
    // A read that lands while Luma is changing the setting is ignored.
    state.energy_saving_busy = true;
    assert!(state.energy_saving_read(Ok(true)).is_empty());
    assert_eq!(state.preferences.energy_saving_restore_mode, None);
}

#[test]
fn energy_saving_and_screen_off_timer_sit_beside_the_dock_on_home() {
    use crate::state::{ENERGY_SAVING_SETTING, SCREEN_OFF_SETTING};
    let mut state = ready();
    let row = [
        Target::HomeApps,
        Target::Setting(ENERGY_SAVING_SETTING),
        Target::HomeRecents,
        Target::HomeFavorites,
        Target::Setting(SCREEN_OFF_SETTING),
    ];
    let last_app = Target::App(state.dock_apps().last().unwrap().id.clone());
    state.focus = row[0].clone();
    for target in &row[1..] {
        state.direction(Direction::Right, &controls(&state));
        assert_eq!(&state.focus, target);
    }
    for target in row[..4].iter().rev() {
        state.direction(Direction::Left, &controls(&state));
        assert_eq!(&state.focus, target);
    }
    // Left from the Apps button returns to the dock.
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, last_app);
    // Up reaches the content tabs when no rail is above.
    state.focus = Target::Setting(SCREEN_OFF_SETTING);
    state.direction(Direction::Up, &controls(&state));
    assert!(matches!(state.focus, Target::Nav(_)));
    // Down from a quick action opens the app drawer.
    state.focus = Target::Setting(SCREEN_OFF_SETTING);
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.page, crate::state::Page::Apps);
}

#[test]
fn home_arrows_connect_header_rails_and_dock() {
    use crate::model::MediaTab;
    use crate::tmdb::TmdbSection;
    let mut state = ready();
    state.preferences.trending_movies.enabled = true;
    state.media = MediaTab::Movies;
    state.tmdb_sections[TmdbSection::TrendingMovies.index()] =
        crate::state::TmdbSectionState::Loaded(tmdb_movie_results(8));
    let all = controls(&state);

    // Down from the content tab lands on a rail card.
    state.focus = Target::Nav(MediaTab::Movies.index());
    state.direction(Direction::Down, &all);
    assert!(
        matches!(state.focus, Target::TmdbCard(..)),
        "Down from the Movies tab reaches a rail card, reached {:?}",
        state.focus
    );

    // Down from a card reaches the dock, and Up from the dock returns to a card.
    state.direction(Direction::Down, &all);
    let app = state.focus.clone();
    assert!(
        matches!(app, Target::App(_)),
        "Down from a card reaches a dock app, reached {app:?}"
    );
    state.direction(Direction::Up, &all);
    assert!(
        matches!(state.focus, Target::TmdbCard(..)),
        "Up from the dock returns to a rail card, reached {:?}",
        state.focus
    );
}

#[test]
fn screen_off_timer_is_blank_until_armed_then_counts_down_and_switches_off() {
    use crate::state::{Effect, ScreenOffTimer};
    use std::time::{Duration, Instant};
    let mut state = State::new(Preferences::default());
    assert_eq!(
        state.screen_off_value(),
        None,
        "no value is shown while no timer is armed"
    );
    state.focus = Target::Setting(crate::state::SCREEN_OFF_SETTING);
    assert!(matches!(
        state.activate().as_slice(),
        [Effect::ScreenOffTimer(Some(10))]
    ));
    assert!(state.screen_off_busy);
    // Still blank until the TV confirms the delay.
    assert_eq!(state.screen_off_value(), None);
    state.screen_off_response(Some(10), Ok(10));
    assert_eq!(state.screen_off_value().as_deref(), Some("10 min"));
    // OK steps to the next delay and restarts the countdown on confirmation.
    assert!(matches!(
        state.activate().as_slice(),
        [Effect::ScreenOffTimer(Some(20))]
    ));
    state.screen_off_response(Some(20), Ok(20));
    assert_eq!(state.screen_off_value().as_deref(), Some("20 min"));
    // Two and a half minutes into a ten-minute timer, 7.5 minutes remain, shown rounded up.
    state.screen_off_timer = Some(ScreenOffTimer {
        minutes: 10,
        started: Instant::now() - Duration::from_secs(150),
    });
    assert_eq!(state.screen_off_value().as_deref(), Some("8 min"));
    // Once the time has run out, nothing is shown.
    state.screen_off_timer = Some(ScreenOffTimer {
        minutes: 10,
        started: Instant::now() - Duration::from_secs(601),
    });
    assert_eq!(state.screen_off_value(), None);
    // After the last step, OK asks the TV for zero, which switches the timer off.
    state.screen_off_timer = Some(ScreenOffTimer {
        minutes: 240,
        started: Instant::now(),
    });
    assert!(matches!(
        state.activate().as_slice(),
        [Effect::ScreenOffTimer(Some(0))]
    ));
    state.screen_off_response(Some(0), Ok(0));
    assert_eq!(state.screen_off_value(), None);
}

#[test]
fn tmdb_rails_hold_still_while_a_card_has_focus_and_rotate_after_one_minute() {
    let mut state = State::new(Preferences::default());
    let start = Instant::now();
    let due = Duration::from_secs(60);
    assert!(!state.rotate_tmdb_rails(start, true));

    // Due, but a card has focus: nothing moves, and the timer restarts.
    state.focus = Target::TmdbCard(0, 0);
    assert!(!state.rotate_tmdb_rails(start + due, true));
    assert_eq!(state.tmdb_rotation, 0);
    state.focus = Target::Nav(0);
    assert!(!state.rotate_tmdb_rails(start + due + Duration::from_secs(59), true));
    assert!(state.rotate_tmdb_rails(start + due + due, true));
    assert_eq!(state.tmdb_rotation, 1);

    // Off Home, the rails hold still too.
    assert!(!state.rotate_tmdb_rails(start + Duration::from_secs(600), false));
    assert_eq!(state.tmdb_rotation, 1);
}

#[test]
fn only_posters_already_on_the_gpu_are_drawn_and_the_rest_are_queued_for_download() {
    let mut state = State::new(Preferences::default());
    state.media = crate::model::MediaTab::Movies;
    state.tmdb_sections[crate::tmdb::TmdbSection::TrendingMovies.index()] =
        crate::state::TmdbSectionState::Loaded(tmdb_movie_results(3));
    let keys = state.tmdb_poster_keys(true);
    assert_eq!(keys.len(), 3);
    let first = keys[0].clone();
    assert!(state.tmdb_posters.sync(&keys, |key| key == first));
    let requested = state.tmdb_posters.take_requests();
    assert_eq!(requested, keys[1..].to_vec());

    // Fading the Home widgets turns each image into a tinted one; posters are drawn covering
    // their card, so every form counts.
    let drawn: Vec<String> = scene(&state)
        .draw
        .into_iter()
        .filter_map(|draw| match draw {
            crate::renderer::Draw::Image(path, ..)
            | crate::renderer::Draw::TintedImage(path, ..)
            | crate::renderer::Draw::CoverImage(path, ..)
                if path.starts_with("tmdb-poster:") =>
            {
                Some(path)
            }
            _ => None,
        })
        .collect();
    assert_eq!(drawn, [first]);
}

#[test]
fn quick_actions_never_overlap_the_dock_and_take_pointer_hits() {
    use crate::state::{ENERGY_SAVING_SETTING, SCREEN_OFF_SETTING};
    for theme in ["", "geada", "mare", "estacao"] {
        for language in crate::i18n::Language::ALL {
            let mut state = ready();
            state.preferences.home_theme = theme.into();
            state.preferences.language = language;
            let all = controls(&state);
            // The strip itself: its viewport spans the whole height only to scroll and clip.
            let mut dock = state.favorites_viewport();
            (dock.y, dock.h) = (state.dock_y(), 122.);
            let row: Vec<_> = [
                Target::HomeApps,
                Target::Setting(ENERGY_SAVING_SETTING),
                Target::HomeRecents,
                Target::HomeFavorites,
                Target::Setting(SCREEN_OFF_SETTING),
            ]
            .into_iter()
            .map(|target| {
                let rect = all
                    .iter()
                    .find(|control| control.target == target)
                    .unwrap_or_else(|| panic!("{target:?} is on Home {theme:?}"))
                    .rect;
                (target, rect)
            })
            .collect();
            for (i, (target, rect)) in row.iter().enumerate() {
                let apart = |a: crate::state::Rect, b: crate::state::Rect| {
                    a.x + a.w <= b.x + 0.01
                        || b.x + b.w <= a.x + 0.01
                        || a.y + a.h <= b.y + 0.01
                        || b.y + b.h <= a.y + 0.01
                };
                assert!(apart(*rect, dock), "{target:?} {theme:?} {language:?}");
                assert!(rect.x + rect.w <= 1836.1 && rect.y + rect.h <= 1080.);
                for (_, next) in &row[i + 1..] {
                    assert!(apart(*rect, *next), "{target:?} {theme:?} {language:?}");
                }
                let (x, y) = rect.center();
                assert_eq!(state.hit_test(&all, x, y), Some(target.clone()));
            }
        }
    }
}

#[test]
fn tmdb_detail_keeps_seasons_and_episodes_visible_and_arrows_move_between_them() {
    let mut state = State::new(Preferences::default());
    state.media = crate::model::MediaTab::Movies;
    let section = crate::tmdb::TmdbSection::TrendingMovies;
    state.tmdb_sections[section.index()] =
        crate::state::TmdbSectionState::Loaded(tmdb_movie_results(8));
    state.tmdb_detail_card = Some((section.index(), 0));
    state.tmdb_detail_seasons = (1..=12)
        .map(|n| crate::tmdb::TmdbSeason {
            id: n,
            season_number: n,
            name: format!("Season {n}"),
            overview: String::new(),
            poster_path: None,
            air_date: String::new(),
            episode_count: 3,
        })
        .collect();
    state.focus = Target::TmdbDetail {
        section: section.index(),
        slot: 0,
    };
    // Down from the detail's entry point lands on the first season, then the arrows walk the list.
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::TmdbSeason(0));
    for _ in 0..11 {
        state.direction(Direction::Down, &controls(&state));
    }
    assert_eq!(state.focus, Target::TmdbSeason(11));
    // The season list follows the focus: the last season is drawn, inside the modal.
    let rendered = scene(&state);
    let last = rendered
        .controls
        .iter()
        .find(|control| control.target == Target::TmdbSeason(11))
        .expect("the focused season is drawn");
    assert!(last.rect.y + last.rect.h <= 972.);

    // Right enters the episodes of the open season; Left returns to it.
    state.tmdb_detail_season = Some(11);
    state.tmdb_detail_episodes = (1..=4)
        .map(|n| crate::tmdb::TmdbEpisode {
            id: n,
            episode_number: n,
            season_number: 12,
            name: format!("Episode {n}"),
            overview: String::new(),
            still_path: None,
            air_date: String::new(),
            vote_average: 0.,
            runtime: None,
        })
        .collect();
    state.direction(Direction::Right, &controls(&state));
    assert_eq!(state.focus, Target::TmdbEpisode(0));
    state.direction(Direction::Down, &controls(&state));
    assert_eq!(state.focus, Target::TmdbEpisode(1));
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::TmdbSeason(11));
    // The edge of the list keeps the focus inside the detail view.
    state.direction(Direction::Left, &controls(&state));
    assert_eq!(state.focus, Target::TmdbSeason(11));
}

#[test]
fn tmdb_episode_click_does_not_open_the_iptv_catalog_search() {
    let mut state = State::new(Preferences::default());
    state.media = crate::model::MediaTab::Movies;
    let section = crate::tmdb::TmdbSection::TrendingMovies;
    state.tmdb_sections[section.index()] =
        crate::state::TmdbSectionState::Loaded(tmdb_movie_results(8));
    state.tmdb_detail_card = Some((section.index(), 0));
    state.tmdb_detail_episodes = vec![crate::tmdb::TmdbEpisode {
        id: 9,
        episode_number: 2,
        season_number: 3,
        name: "Episode 2".into(),
        overview: String::new(),
        still_path: None,
        air_date: String::new(),
        vote_average: 0.,
        runtime: None,
    }];
    state.focus = Target::TmdbEpisode(0);
    // No IPTV profile is configured, so the click reports that instead of searching the title.
    assert!(state.activate().is_empty());
    assert!(
        !state.iptv_search.open,
        "an episode must not open the catalog search"
    );
    assert!(state.iptv_search.query.is_empty());
    assert_eq!(
        state.notice.as_ref().map(|(text, _)| text.as_str()),
        Some("Configure your LG-IPTV Xtream profile first")
    );
}

#[test]
fn a_resolved_tmdb_episode_launches_lg_iptv_on_its_episode_id() {
    let mut state = State::new(Preferences::default());
    state.iptv_episode_reply(Ok(crate::iptv_search::ResolvedEpisode {
        series_id: "77".into(),
        series_title: "Show".into(),
        episode_id: "501".into(),
        extension: Some("mkv".into()),
        season: 3,
        episode: 2,
    }));
    let launches = state.take_iptv_launches();
    let Some(crate::state::Effect::LaunchWithParams { id, params }) = launches
        .into_iter()
        .find(|effect| matches!(effect, crate::state::Effect::LaunchWithParams { .. }))
    else {
        panic!("the resolved episode is launched");
    };
    assert_eq!(id, "com.sharktie.iptv");
    assert_eq!(params["action"], "play_episode");
    assert_eq!(params["episode_id"], "501");
    assert_eq!(params["series_id"], "77");
    // LG-IPTV needs the series name and the episode number to draw the player and the card.
    assert_eq!(params["series_name"], "Show");
    assert_eq!(params["title"], "Episódio 2");
    assert_eq!(params["season"], 3);
    assert_eq!(params["episode_num"], 2);
    assert_eq!(params["ext"], "mkv");
    assert!(
        params.get("icon").is_none(),
        "no cover is sent when none is known"
    );
    let mut with_cover = recent_episode("501");
    with_cover.icon = Some("http://img.example/cover.jpg".into());
    assert_eq!(
        with_cover.play_params()["icon"],
        "http://img.example/cover.jpg"
    );
    assert!(
        state.take_iptv_launches().is_empty(),
        "the launch is taken once"
    );
}

#[test]
fn a_tmdb_episode_missing_from_the_account_says_so_without_launching() {
    let mut state = State::new(Preferences::default());
    state.iptv_episode_reply(Err(crate::iptv_search::EpisodeMiss::NotFound));
    assert!(state.take_iptv_launches().is_empty());
    assert_eq!(
        state.notice.as_ref().map(|(text, _)| text.as_str()),
        Some(state.preferences.language.t("iptvNoResults"))
    );
}

fn recent_episode(id: &str) -> crate::iptv_search::IptvRecent {
    crate::iptv_search::IptvRecent {
        title: "Show".into(),
        id: id.into(),
        extension: Some("mkv".into()),
        icon: None,
        episode: Some(crate::iptv_search::RecentEpisode {
            series_id: "77".into(),
            season: 3,
            number: 2,
        }),
    }
}

#[test]
fn the_blue_button_lists_recent_episodes_with_continue_and_next() {
    let mut state = State::new(Preferences::default());
    state.preferences.iptv_recents = vec![recent_episode("501")];
    state.open_iptv_recents();
    assert!(state.iptv_search.open && state.iptv_search.recents);
    assert_eq!(
        state.iptv_recent_rows().len(),
        1,
        "one row per series; the episode row also offers the next-episode icon"
    );
    assert_eq!(state.focus, Target::IptvResult(0));
    // Continue resumes the stored episode with LG-IPTV's deep link and saves the recents.
    let effects = state.activate();
    assert!(!state.iptv_search.open);
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, crate::state::Effect::Save))
    );
    let Some(crate::state::Effect::LaunchWithParams { params, .. }) = effects
        .into_iter()
        .find(|effect| matches!(effect, crate::state::Effect::LaunchWithParams { .. }))
    else {
        panic!("continue launches the stored episode");
    };
    assert_eq!(params["action"], "play_episode");
    assert_eq!(params["episode_id"], "501");
    assert_eq!(params["ext"], "mkv");
}

#[test]
fn next_episode_from_the_blue_button_needs_an_iptv_profile() {
    let mut state = State::new(Preferences::default());
    state.preferences.iptv_recents = vec![recent_episode("501")];
    state.open_iptv_recents();
    state.focus = Target::IptvNext(0);
    // Without a profile the next episode cannot be looked up: say so, and do not launch anything.
    assert!(state.activate().is_empty());
    assert_eq!(
        state.notice.as_ref().map(|(text, _)| text.as_str()),
        Some("Configure your LG-IPTV Xtream profile first")
    );
}

#[test]
fn replaying_a_title_moves_it_to_the_front_and_the_list_is_capped() {
    let mut state = State::new(Preferences::default());
    for id in ["1", "2", "1"] {
        state.remember_iptv(recent_episode(id));
    }
    let ids: Vec<&str> = state
        .preferences
        .iptv_recents
        .iter()
        .map(|recent| recent.id.as_str())
        .collect();
    assert_eq!(ids, vec!["1", "2"]);
    for n in 0..30 {
        state.remember_iptv(recent_episode(&format!("e{n}")));
    }
    assert_eq!(
        state.preferences.iptv_recents.len(),
        crate::iptv_search::MAX_RECENTS
    );
}

#[test]
fn cinema_brightness_tracks_local_time_and_restores_daylight() {
    let mut s = State::new(Preferences::default());
    s.focus = Target::Setting(crate::state::ENERGY_SAVING_SETTING);
    assert!(s.cinema_brightness_tick(15).is_empty());
    s.activate();
    assert!(s.preferences.cinema_brightness);
    assert_eq!(s.dimmer_level_label(), "Cinema");
    for (hour, level) in [(18, 0), (19, 1), (22, 1), (23, 2), (0, 2), (5, 2), (6, 0)] {
        let actions = s.cinema_brightness_tick(hour);
        if level == s.preferences.dimmer_level {
            assert!(actions.is_empty());
        } else {
            assert!(
                matches!(actions.as_slice(), [Effect::EnergySaving { level: v, .. }] if *v == level)
            );
            assert!(s.cinema_brightness_tick(hour).is_empty());
            s.energy_saving_response(level, Ok(None));
        }
        assert_eq!(s.preferences.dimmer_level, level);
    }
    s.restore_dimmer();
    assert!(!s.preferences.cinema_brightness);
    assert!(s.cinema_brightness_tick(23).is_empty());
}

#[test]
fn cinema_brightness_failed_activation_keeps_manual_mode() {
    let mut s = State::new(Preferences::default());
    s.focus = Target::Setting(crate::state::ENERGY_SAVING_SETTING);
    s.cinema_brightness_tick(23);
    s.activate();
    assert!(s.energy_saving_busy);
    s.energy_saving_response(2, Err("fixture".into()));
    assert!(!s.preferences.cinema_brightness);
    assert_eq!(s.preferences.dimmer_level, 0);
}

#[test]
fn launcher_search_remote_across_themes() {
    use crate::iptv_search::{IptvKind, IptvSearchItem};
    for (theme, _) in crate::model::THEMES {
        let mut state = ready();
        state.preferences.home_theme = theme.into();
        state.preferences.iptv_server_url.clear();
        state.focus = Target::UniversalSearch;
        state.activate();
        assert_eq!(state.focus, Target::Key(0));
        state.activate();
        state.direction(Direction::Right, &[]);
        state.activate();
        for _ in 0..4 {
            state.direction(Direction::Down, &[]);
        }
        assert_eq!(state.focus, Target::Key(39));
        state.activate();
        assert_eq!(state.iptv_search.query, "AB");
        assert!(state.iptv_search.focus_first);
        assert!(state.iptv_search.error.is_some());
        state.activate();
        assert_eq!(state.editing_text(), "AB");
        state.back();
        state.iptv_search.error = None;
        state.iptv_search.results = vec![
            IptvSearchItem {
                id: "12".into(),
                title: "AB".into(),
                image: None,
                kind: IptvKind::Series,
                extension: None
            };
            2
        ];
        state.focus_search_reply();
        assert_eq!(state.focus, Target::IptvResult(0));
        state.direction(Direction::Down, &[]);
        assert_eq!(state.focus, Target::IptvResult(1));
        state.direction(Direction::Up, &[]);
        assert_eq!(state.focus, Target::IptvResult(0));
        assert!(state.activate().iter().any(|e|matches!(e,Effect::LaunchWithParams{params,..} if params["action"]=="play_series" && params["series_id"]=="12")));
    }
}

#[test]
fn live_search_keeps_keyboard_and_opens_visible_result() {
    use crate::iptv_search::{IptvKind, IptvSearchItem};
    let mut s = ready();
    s.preferences.iptv_server_url.clear();
    s.focus = Target::UniversalSearch;
    s.activate();
    s.text("A");
    s.iptv_search_tick();
    assert_eq!(s.iptv_search.query, "A");
    assert!(s.text_input_active());
    s.iptv_search.results = vec![IptvSearchItem {
        id: "1".into(),
        title: "A".into(),
        image: None,
        kind: IptvKind::Movie,
        extension: None,
    }];
    s.text("B");
    s.iptv_search_tick();
    assert_eq!(s.iptv_search.query, "AB");
    assert!(s.iptv_search.results.is_empty());
    s.iptv_search.loading = false;
    s.iptv_search.results = (0..12)
        .map(|i| IptvSearchItem {
            id: i.to_string(),
            title: format!("AB {i}"),
            image: Some(format!("/movie-{i}.jpg")),
            kind: IptvKind::Movie,
            extension: None,
        })
        .collect();
    s.direction(Direction::Left, &controls(&s));
    assert_eq!(s.focus, Target::IptvResult(0));
    s.direction(Direction::Left, &controls(&s));
    assert_eq!(s.focus, Target::Key(0));
    s.direction(Direction::Left, &controls(&s));
    for _ in 0..11 {
        s.direction(Direction::Down, &controls(&s));
    }
    assert_eq!(s.focus, Target::IptvResult(11));
    assert!(controls(&s).iter().any(|c| c.target == s.focus));
    assert!(
        s.tmdb_poster_keys(true)
            .iter()
            .any(|k| k.contains("movie-11"))
    );
    assert!(
        s.activate()
            .iter()
            .any(|e| matches!(e,Effect::LaunchWithParams{params,..} if params["movie_id"]=="11"))
    );
    assert!(!s.iptv_search.open && !s.text_input_active());
    assert_eq!(s.focus, Target::UniversalSearch);
}

#[test]
fn horizonte_ends_its_dock_with_the_inputs() {
    let mut s = ready();
    s.preferences.home_theme = "horizonte".into();
    s.open(0);
    assert!(controls(&s).iter().all(|c| c.target != Target::HomeApps));
    for _ in 0..12 {
        s.direction(Direction::Right, &controls(&s));
    }
    assert_eq!(s.focus, Target::HomeInputs);
    assert_eq!(s.activate(), vec![Effect::Inputs]);
    s.resume_home();
    assert_eq!(s.focus, Target::HomeInputs, "back from the list");
    s.direction(Direction::Down, &controls(&s));
    assert_eq!(s.page, Page::Apps);
}

#[test]
fn the_inputs_button_becomes_the_named_device_that_is_on() {
    let mut s = ready();
    s.preferences.home_theme = "horizonte".into();
    s.open(0);
    let input = |n: u8, title: &str, signal| crate::model::Input {
        id: format!("com.webos.app.hdmi{n}"),
        title: title.into(),
        port: format!("HDMI {n}"),
        connected: Some(true),
        signal,
    };
    let shown = |s: &State| {
        scene(s)
            .draw
            .iter()
            .filter_map(|d| match d {
                crate::renderer::Draw::Text(t, ..) => Some(t.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    s.focus = Target::HomeInputs;
    // Power on the cable alone, or a picture from something without a name: the list.
    s.set_inputs(vec![
        input(1, "HDMI 1", Some(true)),
        input(2, "Console", None),
    ]);
    assert_eq!(s.activate(), vec![Effect::Inputs]);
    assert!(shown(&s).iter().any(|t| t == "HDMI"));
    s.set_inputs(vec![
        input(1, "HDMI 1", None),
        input(2, "Console", Some(true)),
    ]);
    assert_eq!(s.focus, Target::HomeInputs);
    assert!(shown(&s).iter().any(|t| t == "Console"));
    assert_eq!(
        s.activate(),
        vec![Effect::Launch("com.webos.app.hdmi2".into())]
    );
}

#[test]
fn the_driver_tells_a_picture_from_power_alone() {
    use crate::platform::driver_picture;
    let on = "link_hdmi_5v:1\nphy_lock_status:1\ntiming_active_w:2560\n";
    assert!(driver_picture(on));
    assert!(!driver_picture(&on.replace("status:1", "status:0")));
    // Not opened since the TV started.
    assert!(driver_picture(
        "link_hdmi_5v:0\nphy_lock_status:1\ntiming_active_w:0\n"
    ));
    assert!(!driver_picture(""));
}
