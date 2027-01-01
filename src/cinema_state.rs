impl State {
    pub fn cinema_home(&self) -> bool {
        self.page == Page::Home
            && matches!(
                self.preferences.home_theme.as_str(),
                "horizonte" | "pulso" | "brasa" | "florada" | "coral"
            )
    }
    pub fn last_series(&self) -> Option<crate::iptv_search::IptvRecent> {
        self.iptv_search
            .store
            .watched
            .iter()
            .filter(|w| w.episode.is_some() && !w.title.trim().is_empty())
            .max_by_key(|w| w.watched_at)
            .map(watched_recent)
            .or_else(|| {
                self.preferences
                    .iptv_recents
                    .iter()
                    .find(|w| w.episode.is_some() && !w.title.trim().is_empty())
                    .cloned()
            })
    }
    pub fn matched_movie(
        &self,
        recent: &crate::iptv_search::IptvRecent,
    ) -> Option<&crate::streaming_novidades::StreamingRelease> {
        if recent.episode.is_some() || recent.id.is_empty() {
            return None;
        }
        self.novidades_matched
            .iter()
            .find(|m| {
                m.iptv_id == recent.id
                    && m.release.media_type == crate::streaming_novidades::ReleaseMediaType::Movie
            })
            .map(|m| &m.release)
    }
    fn matched_recent(
        &self,
        recent: &crate::iptv_search::IptvRecent,
    ) -> Option<&crate::streaming_novidades::StreamingRelease> {
        let Some(ep) = &recent.episode else {
            return self.matched_movie(recent);
        };
        if ep.series_id.is_empty() {
            return None;
        }
        self.novidades_matched
            .iter()
            .find(|m| {
                m.iptv_id == ep.series_id
                    && m.release.media_type == crate::streaming_novidades::ReleaseMediaType::Series
            })
            .map(|m| &m.release)
    }

    // The renderer and the downloader must agree on every fallback, including
    // the IPTV cover when the weekly poster exists but cannot be downloaded.
    pub fn recent_keys(
        &self,
        i: usize,
        item: &crate::iptv_search::IptvRecent,
    ) -> impl Iterator<Item = String> {
        [
            i.checked_sub(self.recent_art_start)
                .and_then(|j| self.recent_art.get(j))
                .and_then(|a| a.key.clone()),
            item.icon.as_deref().and_then(crate::tmdb_images::key),
            self.matched_recent(item).and_then(|r| r.poster_key.clone()),
            item.icon
                .as_deref()
                .filter(|icon| crate::tmdb_images::key(icon).is_none())
                .and_then(crate::tmdb_images::cover_key),
        ]
        .into_iter()
        .flatten()
    }

    pub fn cinema_tick(&mut self, foreground: bool, webos: bool) {
        if self.movie_theme() || self.preferences.home_theme == "pulso" {
            let active = foreground
                && self.page == Page::Home
                && self.overlay.is_none()
                && !self.iptv_search.open
                && !self.recents_open();
            self.dirty |= self.weekly.tick(
                active,
                self.focus == Target::CinemaHero,
                &self.preferences.tmdb_language,
                if webos {
                    &self.preferences.tmdb_api_key
                } else {
                    ""
                },
                self.preferences.home_theme == "coral"
                    || (webos && !self.preferences.tmdb_api_key.trim().is_empty()),
            );
        }
        let active =
            foreground && self.page == Page::Home && self.preferences.home_theme == "horizonte";
        if self.cinema_art.wants_history(
            active
                || (foreground
                    && self.preferences.home_theme == "brasa"
                    && self.page == Page::Home),
        ) && webos
        {
            self.iptv_search.store_wanted = true;
        }
        if foreground
            && webos
            && self.page == Page::Home
            && ((self.preferences.home_theme == "brasa" && !self.cinema_browse)
                || self.history_open())
        {
            let start = self.history_start();
            if self.recent_art_start != start {
                self.recent_art_start = start;
                self.recent_art = Default::default();
            }
            for (i, r) in self
                .iptv_recent_rows()
                .iter()
                .skip(start)
                .take(5)
                .enumerate()
            {
                let kind = if r.episode.is_some() {
                    "episode-card"
                } else {
                    "movie-card"
                };
                let matched = self.matched_recent(r);
                let id = matched.and_then(|m| m.tmdb_id);
                let title = matched.map_or_else(|| r.title.clone(), |m| m.title.clone());
                self.dirty |= self.recent_art[i].resolve(
                    &title,
                    r.icon.as_deref().unwrap_or(""),
                    &self.preferences.tmdb_language,
                    &self.preferences.tmdb_api_key,
                    Some((kind, id)),
                );
            }
        }
        if !active {
            return;
        }
        let episode = self.last_series();
        let name = episode.as_ref().map_or("", |e| e.title.as_str());
        self.dirty |= self.cinema_art.update(
            name,
            episode
                .as_ref()
                .and_then(|r| r.icon.as_deref())
                .unwrap_or(""),
            &self.preferences.tmdb_language,
            if webos {
                &self.preferences.tmdb_api_key
            } else {
                ""
            },
            episode
                .as_ref()
                .and_then(|r| r.episode.as_ref())
                .map(|e| e.season),
        );
    }
    pub fn cinema_rail(&self) -> Option<crate::tmdb::TmdbSection> {
        crate::tmdb::TmdbSection::ALL
            .into_iter()
            .filter(|s| {
                s.widget().media() == Some(self.media) && self.preferences.has_widget(s.widget())
            })
            .max_by_key(|s| {
                (
                    !self.tmdb_cards(*s).is_empty(),
                    std::cmp::Reverse(s.index()),
                )
            })
    }
    pub fn cinema_image(&self) -> Option<String> {
        if !self.cinema_home() {
            return None;
        }
        if self.preferences.home_theme == "horizonte" {
            return self.cinema_art.key.clone();
        }
        self.weekly.art.key.clone()
    }
    fn cinema_move(&mut self, d: Direction, controls: &[Control]) -> bool {
        if !self.cinema_home() || self.iptv_search.open || self.overlay.is_some() {
            return false;
        }
        use Direction::*;
        use Target::*;
        let pulso = self.preferences.home_theme == "pulso";
        if (pulso || self.movie_theme())
            && self.focus == CinemaHero
            && (matches!(d, Right) || (matches!(d, Left) && self.weekly.index > 0))
            && self.weekly.len() > 1
        {
            if self.preferences.home_theme == "coral"
                || !self.preferences.tmdb_api_key.trim().is_empty()
            {
                self.weekly.queue_banner(matches!(d, Right), true);
            } else {
                self.weekly.advance(matches!(d, Right));
            }
            self.dirty = true;
            return true;
        }
        if self.movie_theme() {
            return self.movie_move(d, controls);
        }
        let nav = Nav(self.media.index());
        let apps = self.dock_apps();
        let mut row: Vec<Target> = apps.iter().map(|a| App(a.id.clone())).collect();
        let side = [
            CinemaHome,
            UniversalSearch,
            HomeRecents,
            HomeFavorites,
            Setting(ENERGY_SAVING_SETTING),
            Setting(SCREEN_OFF_SETTING),
            SettingsMenu,
        ];
        if !pulso {
            row.extend_from_slice(&side[2..6]);
        }
        row.push(if pulso { HomeApps } else { HomeInputs });
        let first = row[0].clone();
        let shelf = || {
            controls
                .iter()
                .find(|c| {
                    matches!(
                        c.target,
                        TmdbCard(..) | NovidadeCategory(_) | RefreshNovidades
                    )
                })
                .map(|c| c.target.clone())
        };
        let rail = || shelf().unwrap_or_else(|| first.clone());
        let mut tabs = vec![UniversalSearch, CinemaHome];
        tabs.extend((0..MediaTab::ALL.len()).map(Nav));
        tabs.push(SettingsMenu);
        let pos = |list: &[Target]| list.iter().position(|t| *t == self.focus);
        let step = |list: &[Target], i: usize, next: bool| {
            list[if next {
                (i + 1).min(list.len() - 1)
            } else {
                i.saturating_sub(1)
            }]
            .clone()
        };
        let hero = if self.cinema_browse && !pulso {
            rail()
        } else {
            CinemaHero
        };
        let next = if pulso && let Some(i) = pos(&side) {
            match d {
                Up => step(&side, i, false),
                Down => step(&side, i, true),
                Right => {
                    if i < 3 {
                        CinemaHero
                    } else if i < 6 {
                        nav
                    } else {
                        first
                    }
                }
                Left => self.focus.clone(),
            }
        } else if let Some(i) = pos(&row) {
            match d {
                Left if i == 0 && pulso => SettingsMenu,
                Left => step(&row, i, false),
                Right if pulso && i + 1 == row.len() => rail(),
                Right => step(&row, i, true),
                Up => {
                    if pulso {
                        nav
                    } else {
                        hero
                    }
                }
                Down => {
                    self.open_home_apps();
                    return true;
                }
            }
        } else if let Some(i) = pos(&tabs) {
            match d {
                Left if pulso && i <= 2 => HomeFavorites,
                Left => step(&tabs, i, false),
                Right if pulso && i == tabs.len() - 2 => self.focus.clone(),
                Right => step(&tabs, i, true),
                Up => {
                    if pulso {
                        CinemaHero
                    } else {
                        self.focus.clone()
                    }
                }
                Down => {
                    if pulso {
                        if i <= 3 { first.clone() } else { rail() }
                    } else {
                        hero
                    }
                }
            }
        } else {
            match (&self.focus, d) {
                (CinemaHero, Left) if pulso => UniversalSearch,
                (CinemaHero, Down) => {
                    if pulso {
                        nav
                    } else {
                        first
                    }
                }
                (CinemaHero, Up) => {
                    if pulso {
                        UniversalSearch
                    } else {
                        CinemaHome
                    }
                }
                (CinemaHero, _) => CinemaHero,
                (TmdbCard(_, 0) | NovidadeCategory(0) | RefreshNovidades, Left) if pulso => {
                    HomeApps
                }
                (TmdbCard(..) | NovidadeCategory(_) | RefreshNovidades, Up) => nav,
                (TmdbCard(..) | NovidadeCard(..), Down) => {
                    if pulso {
                        HomeApps
                    } else {
                        first
                    }
                }
                _ => return false,
            }
        };
        if let App(id) = &next
            && let Some(i) = apps.iter().position(|a| &a.id == id)
        {
            self.cinema_offset = self.cinema_offset.min(i).max(i.saturating_sub(1));
        }
        self.focus(next, controls);
        true
    }
}

impl State {
    pub fn movie_theme(&self) -> bool {
        matches!(
            self.preferences.home_theme.as_str(),
            "brasa" | "coral" | "florada"
        )
    }
    fn sync_banners(&mut self) {
        if self.movie_theme() {
            let films = self
                .novidades_matched
                .iter()
                .filter(|m| {
                    m.release.media_type == crate::streaming_novidades::ReleaseMediaType::Movie
                })
                .cloned()
                .collect::<Vec<_>>();
            self.weekly.reset(&films);
        } else {
            self.weekly.reset(&self.novidades_matched);
        }
    }
    pub fn cinema_active_tab(&self) -> Target {
        if matches!(self.preferences.home_theme.as_str(), "brasa" | "horizonte")
            && !self.cinema_browse
        {
            Target::CinemaHome
        } else {
            Target::Nav(self.media.index())
        }
    }

    pub fn movie_rows(&self) -> Vec<Vec<Target>> {
        use Target::*;
        let mut tabs = vec![UniversalSearch, CinemaHome];
        tabs.extend((0..MediaTab::ALL.len()).map(Nav));
        let tools = vec![
            HomeRecents,
            HomeFavorites,
            Setting(ENERGY_SAVING_SETTING),
            Setting(SCREEN_OFF_SETTING),
        ];
        let apps = self.dock_apps();
        let offset = self.cinema_offset.min(apps.len().saturating_sub(2));
        let mut deck: Vec<_> = apps
            .iter()
            .skip(offset)
            .take(2)
            .map(|a| App(a.id.clone()))
            .collect();
        match self.preferences.home_theme.as_str() {
            "coral" => {
                deck.extend((0..MediaTab::ALL.len()).map(Nav));
                let mut side = vec![UniversalSearch];
                side.extend(tools);
                side.push(SettingsMenu);
                vec![
                    vec![CinemaHome, CinemaLive, HomeApps],
                    vec![CinemaHero],
                    deck,
                    side,
                ]
            }
            "brasa" => {
                tabs.extend(deck);
                tabs.extend([HomeApps, SettingsMenu]);
                vec![vec![CinemaHero], tabs, tools]
            }
            _ => {
                tabs.push(SettingsMenu);
                deck.insert(0, HomeApps);
                deck.extend(tools);
                vec![tabs, vec![CinemaHero], deck]
            }
        }
    }
    fn movie_move(&mut self, d: Direction, controls: &[Control]) -> bool {
        use Direction::*;
        use Target::*;
        let rows = self.movie_rows();
        let coral = rows.len() == 4;
        let brasa = self.preferences.home_theme == "brasa";
        let shelf = controls
            .iter()
            .find(|c| {
                matches!(
                    c.target,
                    TmdbCard(..) | NovidadeCategory(_) | RefreshNovidades | CinemaRecent(_)
                )
            })
            .map(|c| c.target.clone());
        let next = if let Some((y, x)) = rows
            .iter()
            .enumerate()
            .find_map(|(i, r)| r.iter().position(|t| *t == self.focus).map(|j| (i, j)))
        {
            let r = &rows[y];
            if let App(id) = &self.focus {
                let apps = self.dock_apps();
                if let Some(i) = apps.iter().position(|a| &a.id == id) {
                    let k = match d {
                        Right if i + 1 < apps.len() => Some(i + 1),
                        Left if i > 0 => Some(i - 1),
                        _ => None,
                    };
                    if let Some(k) = k {
                        let target = App(apps[k].id.clone());
                        self.cinema_offset = self.cinema_offset.min(k).max(k.saturating_sub(1));
                        self.focus(target, controls);
                        return true;
                    }
                }
            }
            match d {
                Up if y == 3 => r[x.saturating_sub(1)].clone(),
                Down if y == 3 => r[(x + 1).min(r.len() - 1)].clone(),
                Right if y == 3 => rows[if x == 0 {
                    0
                } else if x < 3 {
                    1
                } else {
                    2
                }][0]
                    .clone(),
                Left if coral && y < 3 && x == 0 => rows[3][y].clone(),
                Left => r[x.saturating_sub(1)].clone(),
                Right => r[(x + 1).min(r.len() - 1)].clone(),
                Up if y == 0 => self.focus.clone(),
                Up if y == 1 && !brasa => CinemaHome,
                Up if y == 2 && brasa => self.cinema_active_tab(),
                Up => CinemaHero,
                Down if y == 2 => shelf.unwrap_or_else(|| self.focus.clone()),
                Down if y == 1 && brasa => rows[2][x.saturating_sub(1).min(3)].clone(),
                Down if y == 1 || brasa => rows[y + 1]
                    .iter()
                    .find(|t| matches!(t, App(_)))
                    .unwrap_or(&rows[y + 1][0])
                    .clone(),
                Down => CinemaHero,
            }
        } else {
            match (&self.focus, d) {
                (CinemaRecent(i), Left) => CinemaRecent(i.saturating_sub(1)),
                (CinemaRecent(i), Right)
                    if controls.iter().any(|c| c.target == CinemaRecent(i + 1)) =>
                {
                    CinemaRecent(i + 1)
                }
                (CinemaRecent(_), Right | Down) => self.focus.clone(),
                (CinemaRecent(_) | TmdbCard(..) | NovidadeCategory(_) | RefreshNovidades, Up) => {
                    rows[2][0].clone()
                }
                (TmdbCard(_, 0) | NovidadeCategory(0), Left) if coral => SettingsMenu,
                _ => return false,
            }
        };
        self.focus(next, controls);
        true
    }
}
