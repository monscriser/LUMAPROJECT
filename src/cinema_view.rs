fn cinema_home(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    use crate::model::MediaTab;
    let theme = state.preferences.home_theme.as_str();
    let movies = state.movie_theme();
    let coral = theme == "coral";
    let brasa = theme == "brasa";
    let florada = theme == "florada";
    let pulso = theme == "pulso" || movies;
    let lang = state.preferences.language;
    let pt = lang == crate::i18n::Language::Pt;
    let ink = c(0x0d1523, 1.);
    let feature = if pulso { state.weekly.current() } else { None };
    let image = state
        .cinema_image()
        .filter(|k| state.tmdb_posters.is_ready(k));
    let banner = if coral {
        Rect::new(200., 146., 1640., 404.)
    } else {
        Rect::new(0., 0., 1920., if pulso { 560. } else { 1080. })
    };
    // The ordinary Home viewport clips at 64px. Keep the sidebar and card focus rings inside a full-screen clip.
    out.draw.push(Draw::Clip(None));
    if pulso {
        out.shape(
            Rect::new(0., 0., 1920., 1080.),
            0.,
            c(
                match theme {
                    "florada" => 0x0b141b,
                    "coral" => 0x101b27,
                    "brasa" => 0x0a101a,
                    _ => 0x111218,
                },
                1.,
            ),
        );
    }
    let loaded = image.is_some();
    if let Some(path) = image {
        out.cover_image(path, banner, if coral { 24. } else { 0. });
    } else if pulso {
        out.image(
            assets.path(format!("{theme}-hero.jpg")),
            banner,
            if coral { 24. } else { 0. },
            false,
        );
    }
    out.image(
        assets.path(if pulso {
            "pulso-shade.png"
        } else {
            "horizonte-shade.png"
        }),
        banner,
        if coral { 24. } else { 0. },
        false,
    );
    if pulso && let Some(item) = feature {
        if !coral
            && !loaded
            && let Some(key) = item
                .release
                .poster_key
                .as_ref()
                .filter(|k| state.tmdb_posters.is_ready(k))
        {
            out.shape(banner, 0., c(0x090e1b, 0.65));
            out.cover_image(key.clone(), Rect::new(1280., 44., 302., 452.), 18.);
        }
        let n = state.weekly.len().min(5);
        for i in 0..n {
            out.shape(
                Rect::new(935. + i as f32 * 26., 506., 13., 13.),
                7.,
                c(0xffffff, if i == state.weekly.index % n { 1. } else { 0.4 }),
            );
        }
    }
    if !pulso && state.cinema_browse {
        out.shape(banner, 0., c(0x040b17, 0.73));
    }
    let clock = lang.clock(
        now,
        state.preferences.hour_24,
        state.preferences.show_seconds,
    );
    let config = state.preferences.weather_settings(HomeWidget::Weather);
    let weather = state.widget_weather(HomeWidget::Weather);
    let temperature = config
        .location
        .as_ref()
        .filter(|_| state.preferences.weather_visible())
        .and_then(|p| weather.reading(p));
    let right = if pulso { 1844. } else { 1755. };
    let clock_w = assets.width(&clock, text(28., 550, -0.02)).ceil() + 12.;
    let temp_w = if temperature.is_some() { 120. } else { 0. };
    let x = right - clock_w - temp_w - 32.;
    out.shape(Rect::new(x, 54., right - x, 62.), 31., c(0x09101d, 0.54));
    if let Some(t) = temperature {
        paint_weather_icon(
            out,
            assets,
            config.visible_icon_style(),
            weather::condition(t).icon,
            Rect::new(x + 16., 69., 32., 32.),
        );
        out.text(
            weather::format_temperature(t.temperature, config.unit),
            Rect::new(x + 53., 69., 74., 38.),
            text(25., 500, -0.02),
            WHITE,
            false,
        );
    }
    out.text(
        clock,
        Rect::new(right - clock_w - 16., 67., clock_w, 40.),
        text(28., 550, -0.02),
        WHITE,
        true,
    );
    let labels = if pt {
        ["Animes", "Doramas", "Séries", "Filmes", "Novidades"]
    } else {
        ["Anime", "K-Dramas", "Series", "Movies", "New"]
    };
    let side = [
        (Target::UniversalSearch, "search", lang.t("search")),
        (Target::HomeRecents, "clock", lang.t("tabRecents")),
        (Target::HomeFavorites, "heart", lang.t("tmdbFavoritesTitle")),
        (
            Target::Setting(ENERGY_SAVING_SETTING),
            "weather-sun",
            state.dimmer_title(),
        ),
        (
            Target::Setting(SCREEN_OFF_SETTING),
            "power",
            lang.t("screenOffTimer"),
        ),
        (Target::SettingsMenu, "settings", lang.t("settings")),
    ];
    if movies {
        if !coral {
            movie_controls(out, state, assets, &labels, &side);
        }
    } else if pulso {
        out.shape(Rect::new(0., 0., 142., 1080.), 0., c(0x101118, 0.83));
        let home = Rect::new(36., 48., 72., 72.);
        out.shape(home, 36., WHITE);
        out.icon(assets, "tv", home.inset(18.), ink);
        if state.focus == Target::CinemaHome {
            out.ring(home, 36.);
        }
        out.control(Target::CinemaHome, home, false);
        for (i, label) in labels.iter().enumerate() {
            let r = Rect::new(170. + i as f32 * 338., 556., 310., 116.);
            let target = Target::Nav(i);
            let (a, b) = [
                (0x9857df, 0x5841c8),
                (0xce456d, 0x942859),
                (0x306fe1, 0x284aa7),
                (0x078c89, 0x055763),
                (0xcb6632, 0xa4392b),
            ][i];
            out.draw
                .push(Draw::RoundedGradient(r, 22., c(a, 1.), c(b, 1.)));
            // Draw outside the rounded tile with a clear gap on all four edges.
            if state.focus == target {
                out.border(r.inset(-10.), 32., 5., WHITE);
            } else if i == state.media.index() {
                out.border(r.inset(-5.), 27., 2.5, c(0xffffff, 0.77));
            }
            let width = assets.width(label, text(28., 600, -0.025));
            let x = r.center().0 - (width + 59.) / 2.;
            out.icon(
                assets,
                ["sparkles", "heart", "tv", "play", "grid"][i],
                Rect::new(x, r.y + 38., 40., 40.),
                WHITE,
            );
            out.text(
                *label,
                Rect::new(x + 57., r.y + 40., width + 8., 41.),
                text(28., 600, -0.025),
                WHITE,
                false,
            );
            out.control(target, r, false);
        }
    } else {
        let nav = Rect::new(444., 48., 1012., 76.);
        out.shape(nav, 38., c(0x132138, 0.8));
        out.border(nav, 38., 1.5, c(0xffffff, 0.38));
        for i in 0..6 {
            let label = if i == 0 {
                if pt { "Início" } else { "Home" }
            } else {
                labels[i - 1]
            };
            let target = if i == 0 {
                Target::CinemaHome
            } else {
                Target::Nav(i - 1)
            };
            let r = Rect::new(nav.x + 8. + 166. * i as f32, 56., 166., 60.);
            let selected = if state.cinema_browse {
                i == state.media.index() + 1
            } else {
                i == 0
            };
            let focused = state.focus == target;
            if selected || focused {
                out.shape(r, 30., if focused { WHITE } else { c(0xffffff, 0.24) });
            }
            out.text(
                label,
                Rect::new(r.x, r.y + 14., r.w, 38.),
                text(24., 550, -0.02),
                if focused { ink } else { WHITE },
                true,
            );
            out.control(target, r, false);
        }
    }
    if pulso || !state.cinema_browse {
        let recent = state.last_series();
        let (eyebrow, title, desc, cta) = if pulso {
            if let Some(item) = feature {
                let card = &item.release;
                let kind = match card.media_type {
                    crate::streaming_novidades::ReleaseMediaType::Movie => {
                        if pt {
                            "Filme"
                        } else {
                            "Movie"
                        }
                    }
                    _ => {
                        if pt {
                            "Série"
                        } else {
                            "Series"
                        }
                    }
                };
                let detail = if let Some(season) = card.season_number {
                    format!("{kind}   ·   T{season}")
                } else if let Some(year) = card.year {
                    format!("{kind}   ·   {year}")
                } else {
                    kind.into()
                };
                (
                    lang.t("tabNovidades"),
                    card.title.clone(),
                    detail,
                    if pt { "Abrir no LGIPTV" } else { "Open LGIPTV" },
                )
            } else {
                (
                    if pt { "Em destaque" } else { "Featured" },
                    if movies {
                        lang.t("tabNovidades").to_string()
                    } else if pt {
                        "Ó R B I T A".into()
                    } else {
                        "O R B I T".into()
                    },
                    if movies {
                        String::new()
                    } else {
                        lang.t("tabNovidades").into()
                    },
                    if pt { "Ver novidades" } else { "Explore" },
                )
            }
        } else if let Some(r) = recent
            && let Some(e) = r.episode
        {
            (
                if pt {
                    "Continuar assistindo"
                } else {
                    "Continue watching"
                },
                r.title,
                if pt {
                    format!("Temporada {}   ·   Episódio {}", e.season, e.number)
                } else {
                    format!("Season {}   ·   Episode {}", e.season, e.number)
                },
                if pt { "Continuar" } else { "Resume" },
            )
        } else {
            (
                "LG-IPTV",
                lang.t("tabRecents").into(),
                String::new(),
                if pt { "Abrir recentes" } else { "Open recent" },
            )
        };
        let (x, y, size, w) = if coral {
            (272., 195., 76., 920.)
        } else if florada {
            (110., 155., 86., 930.)
        } else if brasa {
            (98., 116., 92., 1000.)
        } else if pulso {
            (190., 128., 100., 880.)
        } else {
            (104., 314., 126., 930.)
        };
        out.text(
            eyebrow,
            Rect::new(x, y, w, 40.),
            text(26., 550, 0.),
            if pulso { c(0xffc3a7, 1.) } else { WHITE },
            false,
        );
        let (name, style) = assets.fit_line(&title, text(size, 650, -0.046), w, 54.);
        let h = style.size * style.line_height;
        text_shadowed(
            out,
            &name,
            Rect::new(x - 4., y + 42., w, h),
            style,
            WHITE,
            false,
        );
        out.text(
            desc,
            Rect::new(x, y + h + 55., w, 46.),
            text(28., 500, -0.015),
            WHITE,
            false,
        );
        let btn = Rect::new(x, y + h + 130., if pulso { 322. } else { 278. }, 74.);
        let on = state.focus == Target::CinemaHero;
        out.shape(
            btn,
            37.,
            if on || !pulso {
                WHITE
            } else {
                c(0xffffff, 0.21)
            },
        );
        if on {
            out.border(btn.inset(-9.), 46., 4., WHITE);
        }
        let fg = if on || !pulso { ink } else { WHITE };
        out.icon(
            assets,
            "play",
            Rect::new(x + 28., btn.y + 23., 28., 28.),
            fg,
        );
        out.text(
            cta,
            Rect::new(x + 62., btn.y + 21., btn.w - 80., 38.),
            text(24., 600, -0.02),
            fg,
            true,
        );
        out.control(Target::CinemaHero, btn, false);
    }
    if movies {
        movie_shelf(out, state, assets);
        // Keep focused sidebar labels above the shelf, including the last Settings row.
        if coral {
            out.draw.push(Draw::Clip(None));
            movie_controls(out, state, assets, &labels, &side);
        }
        return;
    }
    if pulso || state.cinema_browse {
        let cell = if pulso {
            Rect::new(785., 727., 1068., 262.)
        } else {
            Rect::new(90., 307., 1740., 371.)
        };
        if state.media == MediaTab::Novidades {
            novidades_panel(out, state, assets, cell);
        } else if let Some(s) = state.cinema_rail() {
            tmdb_widget(out, state, assets, s.widget(), cell);
        }
    }
    let apps = state.dock_apps();
    let start = state.cinema_offset.min(apps.len().saturating_sub(2));
    let (left, y) = if pulso { (170., 790.) } else { (120., 808.) };
    if pulso {
        out.text(
            if pt { "Meus apps" } else { "My apps" },
            Rect::new(left, 727., 520., 46.),
            text(30., 600, -0.02),
            WHITE,
            false,
        );
    } else {
        let tray = Rect::new(88., 778., 1744., 182.);
        out.draw.push(Draw::RoundedGradient(
            tray,
            48.,
            c(0x7296bc, 0.42),
            c(0x293751, 0.64),
        ));
        out.border(tray, 48., 2., c(0xffffff, 0.26));
    }
    for (i, app) in apps.iter().skip(start).take(2).enumerate() {
        let rect = Rect::new(left + i as f32 * 244., y, 218., 122.);
        if tile(
            out,
            state,
            assets,
            app,
            rect,
            Some(state.content_viewport()),
        ) && !pulso
        {
            let (name, style) = assets.fit_line(&app.title, text(24., 600, 0.), 234., 16.);
            out.text(
                name,
                Rect::new(rect.x - 8., 978., 234., 42.),
                style,
                WHITE,
                true,
            );
        }
    }
    let grid = if pulso {
        Rect::new(659., y, 98., 122.)
    } else {
        Rect::new(left + 6. * 244., y, 218., 122.)
    };
    for (i, (target, icon, label)) in side.iter().enumerate() {
        let big = !pulso && i > 0 && i < 5;
        let rect = if pulso {
            Rect::new(35., [155., 273., 391., 509., 627., 934.][i], 74., 74.)
        } else if big {
            Rect::new(left + (i + 1) as f32 * 244., y, 218., 122.)
        } else {
            Rect::new(if i == 0 { 86. } else { 1770. }, 50., 72., 72.)
        };
        let on = state.focus == *target;
        if on || !pulso {
            out.shape(
                rect,
                if big { 22. } else { 37. },
                if on { WHITE } else { c(0xffffff, 0.15) },
            );
        }
        let fg = if on { ink } else { WHITE };
        out.icon(
            assets,
            icon,
            if big {
                Rect::new(rect.x + 87., y + 18., 44., 44.)
            } else {
                rect.inset(19.)
            },
            fg,
        );
        let mut title = label.to_string();
        if i == 4
            && let Some(v) = state.screen_off_value()
        {
            title = format!("{title} {v}");
        }
        if i == 3 && on {
            title = state.dimmer_level_label().to_owned();
        }
        if big {
            let (name, style) = assets.fit_line(&title, text(23., 550, -0.02), 192., 16.);
            out.text(
                name,
                Rect::new(rect.x + 10., y + 75., 198., 36.),
                style,
                fg,
                true,
            );
        } else if pulso && on {
            out.shape(Rect::new(129., rect.y, 254., 70.), 23., ink);
            out.text(
                title,
                Rect::new(135., rect.y + 19., 242., 38.),
                text(23., 550, 0.),
                WHITE,
                true,
            );
        }
        out.control(target.clone(), rect, false);
    }
    let on = state.focus == Target::HomeApps;
    out.shape(grid, 22., if on { WHITE } else { c(0xffffff, 0.15) });
    let fg = if on { ink } else { WHITE };
    out.icon(
        assets,
        "grid",
        Rect::new(
            grid.center().0 - 21.,
            y + if pulso { 40. } else { 19. },
            42.,
            42.,
        ),
        fg,
    );
    if !pulso {
        out.text(
            "Apps",
            Rect::new(grid.x, y + 75., grid.w, 36.),
            text(23., 550, -0.02),
            fg,
            true,
        );
    }
    out.control(Target::HomeApps, grid, false);
}

fn movie_controls(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    labels: &[&str],
    side: &[(Target, &str, &str)],
) {
    use Target::*;
    let theme = state.preferences.home_theme.as_str();
    let pt = state.preferences.language == crate::i18n::Language::Pt;
    let coral = theme == "coral";
    let brasa = theme == "brasa";
    let ink = c(0x101a26, 1.);
    if coral {
        out.shape(Rect::new(0., 0., 126., 1080.), 0., c(0x080f19, 1.));
    } else if brasa {
        out.shape(Rect::new(0., 522., 1920., 125.), 0., c(0x1b293b, 1.));
        out.shape(Rect::new(88., 553., 62., 62.), 31., c(0x965533, 1.));
        out.text(
            "M",
            Rect::new(88., 567., 62., 40.),
            text(29., 600, 0.),
            WHITE,
            true,
        );
    } else {
        out.text(
            if pt { "Meus apps" } else { "My apps" },
            Rect::new(102., 532., 420., 46.),
            text(31., 600, -0.02),
            WHITE,
            false,
        );
    }
    let apps = state.dock_apps();
    for (y, row) in state.movie_rows().iter().enumerate() {
        for (i, t) in row.iter().enumerate() {
            if *t == CinemaHero {
                continue;
            }
            let j = i as f32;
            let r = match (theme, y) {
                ("coral", 0) => Rect::new(192. + j * 188., 38., 174., 66.),
                ("coral", 3) => Rect::new(24., [48., 245., 353., 461., 569., 917.][i], 76., 76.),
                ("coral", _) => match t {
                    App(_) => Rect::new(200. + j * 161., 588., 142., 80.),
                    Nav(k) => Rect::new(525. + *k as f32 * 266., 588., 246., 80.),
                    _ => continue,
                },
                ("brasa", 1) => match t {
                    App(_) => Rect::new(1340. + (j - 7.) * 159., 544., 142., 80.),
                    HomeApps => Rect::new(1665., 547., 74., 74.),
                    SettingsMenu => Rect::new(1755., 547., 74., 74.),
                    UniversalSearch => Rect::new(175., 548., 72., 72.),
                    _ => Rect::new(255. + (j - 1.) * 173., 550., 164., 68.),
                },
                ("brasa", _) => Rect::new(80. + j * 217., 660., 207., 62.),
                (_, 0) => match t {
                    UniversalSearch => Rect::new(70., 39., 72., 72.),
                    SettingsMenu => Rect::new(1434., 39., 72., 72.),
                    _ => Rect::new(176. + (j - 1.) * 162., 42., 158., 66.),
                },
                _ => match t {
                    HomeApps => Rect::new(102., 612., 84., 84.),
                    App(_) => Rect::new(230. + (j - 1.) * 248., 592., 222., 124.),
                    _ => Rect::new(726. + (j - (row.len() - 4) as f32) * 248., 592., 222., 124.),
                },
            };
            if let App(id) = t {
                if let Some(app) = apps.iter().find(|a| &a.id == id) {
                    tile(out, state, assets, app, r, Some(state.content_viewport()));
                }
                continue;
            }
            let (icon, label) = match t {
                Nav(k) => ("", labels[*k]),
                CinemaHome => (
                    "",
                    match (coral, pt) {
                        (true, true) => "Para você",
                        (true, false) => "For you",
                        (false, true) => "Início",
                        _ => "Home",
                    },
                ),
                CinemaLive => ("", if pt { "Ao vivo" } else { "Live TV" }),
                HomeApps if coral => ("", "Apps"),
                HomeApps => ("grid", ""),
                _ => side
                    .iter()
                    .find(|a| a.0 == *t)
                    .map(|a| (a.1, a.2))
                    .unwrap_or(("", "")),
            };
            let on = state.focus == *t;
            let active = matches!(t,Nav(k) if *k==state.media.index());
            let card = y == 2 && !brasa;
            let radius = if r.w == r.h { r.w / 2. } else { 16. };
            if on {
                out.shape(r, radius, WHITE);
                out.border(r.inset(-7.), radius + 7., 3., WHITE);
            } else if card {
                out.shape(
                    r,
                    radius,
                    if *t == HomeApps {
                        c(0x106370, 1.)
                    } else {
                        c(0x223344, 1.)
                    },
                );
            }
            if active && !on {
                out.shape(
                    Rect::new(r.x + 23., r.y + r.h - 6., r.w - 46., 4.),
                    2.,
                    if brasa { c(0xf4b563, 1.) } else { WHITE },
                );
            }
            let fg = if on { ink } else { WHITE };
            let mut title = label.to_owned();
            if *t == Setting(ENERGY_SAVING_SETTING) && on {
                title = state.dimmer_level_label().to_owned();
            }
            if *t == Setting(SCREEN_OFF_SETTING)
                && let Some(v) = state.screen_off_value()
            {
                title = format!("{title} {v}");
            }
            let pair = !icon.is_empty() && r.w > 100.;
            if !icon.is_empty() {
                let size = if pair { 31. } else { 36. };
                out.icon(
                    assets,
                    icon,
                    Rect::new(
                        if pair {
                            r.x + 17.
                        } else {
                            r.center().0 - size / 2.
                        },
                        r.center().1 - size / 2.,
                        size,
                        size,
                    ),
                    fg,
                );
            }
            if icon.is_empty() || pair {
                let pad = if pair { 54. } else { 0. };
                let (name, style) = assets.fit_line(
                    &title,
                    text(if pair { 24. } else { 27. }, 550, -0.02),
                    r.w - pad - 10.,
                    17.,
                );
                out.text(
                    name,
                    Rect::new(r.x + pad, r.center().1 - style.size * 0.6, r.w - pad, 42.),
                    style,
                    fg,
                    true,
                );
            } else if on && !title.is_empty() {
                let x = if r.x > 1300. {
                    r.x - 235.
                } else {
                    r.x + r.w + 14.
                };
                out.shape(Rect::new(x, r.y + 4., 220., 64.), 16., ink);
                let (name, style) = assets.fit_line(&title, text(24., 550, 0.), 208., 16.);
                out.text(name, Rect::new(x, r.y + 20., 220., 40.), style, WHITE, true);
            }
            out.control(t.clone(), r, false);
        }
    }
}
fn movie_shelf(out: &mut Scene, state: &State, assets: &Assets) {
    let theme = state.preferences.home_theme.as_str();
    if theme == "brasa" && !state.cinema_browse {
        let rows = state.iptv_recent_rows();
        if !rows.is_empty() {
            out.text(
                if state.preferences.language == crate::i18n::Language::Pt {
                    "Continue assistindo"
                } else {
                    "Continue watching"
                },
                Rect::new(96., 748., 650., 44.),
                text(32., 600, -0.02),
                WHITE,
                false,
            );
            for (i, item) in rows.iter().take(5).enumerate() {
                let r = Rect::new(96. + i as f32 * 350., 808., 325., 166.);
                if let Some(key) = state.recent_art[i]
                    .key
                    .clone()
                    .filter(|k| state.tmdb_posters.is_ready(k))
                    .or_else(|| {
                        state
                            .matched_movie(item)
                            .and_then(|m| m.poster_key.clone())
                            .filter(|k| state.tmdb_posters.is_ready(k))
                    })
                    .or_else(|| {
                        item.icon
                            .as_deref()
                            .and_then(crate::tmdb_images::key)
                            .filter(|k| state.tmdb_posters.is_ready(k))
                    })
                {
                    out.cover_image(key, r, 15.);
                } else {
                    out.draw.push(Draw::RoundedGradient(
                        r,
                        15.,
                        c(0x623c37, 1.),
                        c(0x203247, 1.),
                    ));
                    out.icon(
                        assets,
                        "play",
                        Rect::new(r.x + 141., r.y + 61., 44., 44.),
                        WHITE,
                    );
                }
                if let Some(p) = state.recent_fraction(item) {
                    out.shape(
                        Rect::new(r.x + 6., r.y + 158., 313. * p, 6.),
                        3.,
                        c(0xffb45b, 1.),
                    );
                }
                let t = Target::CinemaRecent(i);
                if state.focus == t {
                    out.ring(r, 15.);
                }
                let (name, style) = assets.fit_line(&item.title, text(24., 550, 0.), r.w, 18.);
                out.text(name, Rect::new(r.x, 994., r.w, 43.), style, WHITE, false);
                out.control(t, r, false);
            }
            return;
        }
    }
    let cell = match theme {
        "coral" => Rect::new(192., 710., 1656., 321.),
        "brasa" => Rect::new(84., 744., 1752., 282.),
        _ => Rect::new(90., 756., 1740., 280.),
    };
    if state.media == crate::model::MediaTab::Novidades {
        novidades_panel(out, state, assets, cell);
    } else if let Some(s) = state.cinema_rail() {
        tmdb_widget(out, state, assets, s.widget(), cell);
    }
}
