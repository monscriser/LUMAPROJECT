impl State {
    pub fn history_start(&self) -> usize {
        if self.history_open() {
            self.history_index / 5 * 5
        } else {
            0
        }
    }
    pub fn history_open(&self) -> bool {
        self.iptv_search.open && self.iptv_search.recents
    }
    pub fn search_cover(path: &str) -> Option<String> {
        crate::tmdb_images::key(path).or_else(|| crate::tmdb_images::cover_key(path))
    }
    // Keep each card's original (kind, slot) address even in the mixed "All" rail.
    pub fn library_items(&self) -> Vec<(Target, TmdbCard)> {
        let mut slots = [0; FAVORITE_KINDS.len()];
        self.preferences
            .tmdb_favorites
            .iter()
            .filter_map(|f| {
                let k = FAVORITE_KINDS.iter().position(|&kind| kind == f.media)?;
                let slot = slots[k];
                slots[k] += 1;
                (self.library_filter == 0 || self.library_filter == k + 1)
                    .then(|| (Target::FavoriteCard(k, slot), favorite_card(f)))
            })
            .collect()
    }
    pub fn library_selection(&self) -> Option<(Target, TmdbCard)> {
        self.library_items().into_iter().nth(self.library_index)
    }
    fn select_library(&mut self, n: usize) {
        let items = self.library_items();
        self.library_index = n.min(items.len().saturating_sub(1));
        self.focus = items
            .get(self.library_index)
            .map(|(t, _)| t.clone())
            .unwrap_or(Target::LibraryFilter(self.library_filter));
        self.dirty = true;
    }
    fn select_history(&mut self, n: usize) {
        let len = self.iptv_recent_rows().len();
        self.history_index = n.min(len.saturating_sub(1));
        self.focus = if len == 0 {
            Target::IptvSearchClose
        } else {
            Target::IptvResult(self.history_index)
        };
        self.dirty = true;
    }
    fn track_library(&mut self, t: &Target) {
        match t {
            Target::FavoriteCard(..) => {
                if let Some(i) = self
                    .library_items()
                    .iter()
                    .position(|(target, _)| target == t)
                {
                    self.library_index = i
                }
            }
            Target::IptvResult(i) if self.history_open() => self.history_index = *i,
            _ => {}
        }
    }
    pub fn open_favorites(&mut self) -> Vec<Effect> {
        if matches!(self.overlay, Some(Overlay::TmdbFavorites { .. })) {
            return self.back();
        }
        if self.overlay.is_some() {
            return vec![];
        }
        if self.iptv_search.open {
            self.back();
        }
        self.reclassify_series_favorites();
        self.favorite_return = None;
        self.overlay = Some(Overlay::TmdbFavorites {
            restore: self.focus.clone(),
        });
        self.library_filter = 0;
        self.select_library(0);
        self.pressed = None;
        vec![]
    }
    fn library_direction(&mut self, d: Direction) -> bool {
        use Direction::*;
        use Target::*;
        if matches!(self.overlay, Some(Overlay::TmdbFavorites { .. })) {
            let i = self.library_index;
            let sel = LibraryFilter(self.library_filter);
            self.focus = match (&self.focus, d) {
                (FavoriteCard(..), Left) => {
                    self.select_library(i.saturating_sub(1));
                    return true;
                }
                (FavoriteCard(..), Right) => {
                    self.select_library(i + 1);
                    return true;
                }
                (FavoriteCard(..), Up) => sel,
                (LibraryFilter(k), Left) => LibraryFilter(k.saturating_sub(1)),
                (LibraryFilter(k), Right) => LibraryFilter((k + 1).min(FAVORITE_KINDS.len())),
                (LibraryFilter(_), Down) => {
                    self.select_library(i);
                    return true;
                }
                (LibraryFilter(_), Up) | (LibraryClose, Down) => {
                    if self.library_selection().is_some() {
                        LibraryDetails
                    } else if self.focus == LibraryClose {
                        sel
                    } else {
                        LibraryClose
                    }
                }
                (LibraryDetails, Right) => LibraryRemove,
                (LibraryRemove, Left) => LibraryDetails,
                (LibraryDetails | LibraryRemove, Down) => sel,
                (LibraryDetails | LibraryRemove, Up) => LibraryClose,
                _ => self.focus.clone(),
            };
        } else if self.history_open() && self.overlay.is_none() {
            let i = self.history_index;
            self.focus = match (&self.focus, d) {
                (IptvResult(_), Left) => {
                    self.select_history(i.saturating_sub(1));
                    return true;
                }
                (IptvResult(_), Right) => {
                    self.select_history(i + 1);
                    return true;
                }
                (IptvResult(_), Up) => HistoryPlay,
                (HistoryPlay, Right)
                    if self
                        .iptv_recent_rows()
                        .get(i)
                        .is_some_and(|r| r.episode.is_some()) =>
                {
                    IptvNext(i)
                }
                (IptvNext(_), Left) => HistoryPlay,
                (HistoryPlay | IptvNext(_), Down) => IptvResult(i),
                (HistoryPlay | IptvNext(_), Up) => IptvSearchClose,
                (IptvSearchClose, Down) if !self.iptv_recent_rows().is_empty() => HistoryPlay,
                _ => self.focus.clone(),
            };
        } else {
            return false;
        }
        self.dirty = true;
        true
    }
}
