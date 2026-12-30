// The three independent panels share geometry, not focus or navigation.
fn library_label<'a>(state: &State, pt: &'a str, es: &'a str, en: &'a str) -> &'a str {
    match state.preferences.language {
        Language::Pt => pt,
        Language::Es => es,
        _ => en,
    }
}
fn panel_line(out: &mut Scene, a: &Assets, label: &str, r: Rect, size: f32, color: Color) {
    let (line, font) = a.fit_line(label, text(size, 600, -0.025), r.w, (size * 0.7).max(17.));
    out.text(line, r, font, color, false);
}
fn panel_base(
    out: &mut Scene,
    s: &State,
    a: &Assets,
    icon: &str,
    title: &str,
    art: Option<String>,
) {
    out.controls.clear();
    let panel = Rect::new(240., 120., 1440., 780.);
    out.modal = Some(panel);
    out.shape(Rect::new(0., 0., 1920., 1080.), 0., c(0x030710, 0.57));
    out.shadow(panel, 30., 48., 18., 0.48);
    out.shape(panel, 30., c(0x0d121b, 1.));
    let hero = Rect::new(700., 120., 980., 475.);
    if let Some(key) = art.filter(|k| s.tmdb_posters.is_ready(k)) {
        out.cover_image(key, hero, 30.);
        out.draw.push(Draw::RoundedGradient(
            hero,
            30.,
            c(0x0d121b, 0.12),
            c(0x0d121b, 0.18),
        ));
        out.draw.push(Draw::RoundedGradient(
            Rect::new(700., 383., 980., 212.),
            0.,
            c(0x0d121b, 0.),
            c(0x0d121b, 1.),
        ));
        // Fade into the solid text column without a separate full-screen texture.
        for i in 0..64 {
            let t = i as f32 / 64.;
            out.shape(
                Rect::new(700. + i as f32 * 8., 120., 8., 475.),
                0.,
                c(0x0d121b, 1. - t * t * (3. - 2. * t)),
            );
        }
    } else {
        out.draw.push(Draw::RoundedGradient(
            panel,
            30.,
            c(0x1b3046, 0.81),
            c(0x0d121b, 0.),
        ));
    }
    out.border(panel, 30., 1.5, c(0xffffff, 0.22));
    out.icon(
        a,
        icon,
        Rect::new(290., 156., 32., 32.),
        c(if icon == "heart" { 0x5ee1aa } else { 0x70baff }, 1.),
    );
    panel_line(out, a, title, Rect::new(338., 151., 590., 44.), 32., WHITE);
    let close = Rect::new(1580., 146., 50., 50.);
    let target = if matches!(s.overlay, Some(Overlay::Keyboard)) {
        Target::CloseDialog
    } else if icon == "heart" {
        Target::LibraryClose
    } else {
        Target::IptvSearchClose
    };
    out.shape(close, 25., c(0x070c14, 0.76));
    out.icon(a, "close", close.inset(12.), WHITE);
    if s.focus == target {
        out.ring(close, 25.)
    }
    out.control(target, close, false);
    out.shape(Rect::new(290., 828., 1340., 1.), 0., c(0xffffff, 0.17));
    let muted = c(0xd6dfed, 0.9);
    out.icon(a, "left", Rect::new(290., 854., 19., 19.), muted);
    out.icon(a, "right", Rect::new(309., 854., 19., 19.), muted);
    panel_line(
        out,
        a,
        library_label(s, "Navegar", "Navegar", "Navigate"),
        Rect::new(340., 851., 260., 30.),
        21.,
        muted,
    );
    panel_line(
        out,
        a,
        library_label(s, "OK   Selecionar", "OK   Seleccionar", "OK   Select"),
        Rect::new(1280., 851., 182., 30.),
        21.,
        muted,
    );
    panel_line(
        out,
        a,
        library_label(s, "Back   Voltar", "Back   Volver", "Back   Return"),
        Rect::new(1488., 851., 142., 30.),
        21.,
        muted,
    );
}
fn panel_button(out: &mut Scene, s: &State, target: Target, label: &str, r: Rect, active: bool) {
    let on = s.focus == target;
    out.shape(
        r,
        r.h * 0.27,
        if on {
            WHITE
        } else {
            c(0xffffff, if active { 0.27 } else { 0.12 })
        },
    );
    let size = if r.h < 50. { 21. } else { 23. };
    out.text(
        label,
        Rect::new(
            r.x + 6.,
            r.y + (r.h - size * 1.25) / 2.,
            r.w - 12.,
            size * 1.32,
        ),
        text(size, 600, -0.02),
        if on { c(0x0b1019, 1.) } else { WHITE },
        true,
    );
    out.control(target, r, false);
}
fn panel_count(out: &mut Scene, s: &State, i: usize, n: usize, y: f32) {
    let sep = library_label(s, "de", "de", "of");
    out.text(
        format!("{} {sep} {n}", i + 1),
        Rect::new(1495., y, 135., 29.),
        text(21., 500, 0.),
        WHITE,
        true,
    );
}
fn panel_bar(out: &mut Scene, r: Rect, v: f32) {
    out.shape(r, r.h / 2., c(0xffffff, 0.34));
    if v > 0. {
        out.shape(
            Rect::new(r.x, r.y, (r.w * v).max(r.h), r.h),
            r.h / 2.,
            c(0x68b8ff, 1.),
        );
    }
}
fn panel_cover(
    out: &mut Scene,
    s: &State,
    a: &Assets,
    key: Option<String>,
    r: Rect,
    target: Target,
) {
    if let Some(k) = key.filter(|k| s.tmdb_posters.is_ready(k)) {
        out.cover_image(k, r, 13.);
    } else {
        out.draw.push(Draw::RoundedGradient(
            r,
            13.,
            c(0x31455f, 1.),
            c(0x192534, 1.),
        ));
        out.icon(
            a,
            "play",
            Rect::new(r.x + r.w / 2. - 19., r.y + r.h / 2. - 19., 38., 38.),
            c(0xffffff, 0.62),
        );
    }
    if s.focus == target {
        out.border(r.inset(-7.), 19., 4., WHITE);
    }
    out.control(target, r, false);
}
fn iptv_recents_view(out: &mut Scene, s: &State, a: &Assets) {
    let rows = s.iptv_recent_rows();
    let i = s.history_index.min(rows.len().saturating_sub(1));
    let image = |j: usize| {
        rows.get(j)
            .and_then(|r| s.recent_keys(j, r).find(|k| s.tmdb_posters.is_ready(k)))
    };
    panel_base(
        out,
        s,
        a,
        "clock",
        s.preferences.language.t("tabRecents"),
        image(i),
    );
    let Some(item) = rows.get(i) else {
        panel_line(
            out,
            a,
            library_label(
                s,
                "Nenhum título recente",
                "Sin títulos recientes",
                "No recent titles",
            ),
            Rect::new(290., 347., 1100., 56.),
            34.,
            WHITE,
        );
        return;
    };
    let episode = |r: &crate::iptv_search::IptvRecent| {
        r.episode
            .as_ref()
            .map(|e| format!("T{} · E{}", e.season, e.number))
            .unwrap_or_else(|| library_label(s, "Filme", "Película", "Movie").into())
    };
    let remaining = |r: &crate::iptv_search::IptvRecent| {
        s.iptv_search
            .store
            .watched
            .iter()
            .find(|w| w.id == r.id && w.duration > 0.)
            .map(|w| ((w.duration - w.position).max(0.) / 60.).ceil() as u32)
    };
    panel_line(
        out,
        a,
        &item.title,
        Rect::new(290., 235., 730., 86.),
        65.,
        WHITE,
    );
    let meta = item
        .episode
        .as_ref()
        .map(|e| {
            format!(
                "{} {}   ·   {} {}",
                library_label(s, "Temporada", "Temporada", "Season"),
                e.season,
                library_label(s, "Episódio", "Episodio", "Episode"),
                e.number
            )
        })
        .unwrap_or_else(|| episode(item));
    panel_line(
        out,
        a,
        &meta,
        Rect::new(290., 322., 640., 36.),
        25.,
        c(0xe2e9f4, 1.),
    );
    if let Some(f) = s.recent_fraction(item) {
        panel_bar(out, Rect::new(290., 385., 310., 7.), f);
        if let Some(m) = remaining(item) {
            panel_line(
                out,
                a,
                &format!(
                    "{m} {}",
                    library_label(s, "min restantes", "min restantes", "min left")
                ),
                Rect::new(622., 375., 294., 30.),
                21.,
                WHITE,
            );
        }
    }
    panel_button(
        out,
        s,
        Target::HistoryPlay,
        library_label(s, "Continuar", "Continuar", "Resume"),
        Rect::new(290., 431., 198., 58.),
        false,
    );
    out.icon(
        a,
        "play",
        Rect::new(302., 448., 23., 23.),
        if s.focus == Target::HistoryPlay {
            c(0x101520, 1.)
        } else {
            WHITE
        },
    );
    if item.episode.is_some() {
        panel_button(
            out,
            s,
            Target::IptvNext(i),
            library_label(s, "Próximo episódio", "Siguiente episodio", "Next episode"),
            Rect::new(504., 431., 270., 58.),
            false,
        );
    }
    panel_line(
        out,
        a,
        library_label(
            s,
            "Continuar assistindo",
            "Seguir viendo",
            "Continue watching",
        ),
        Rect::new(290., 534., 700., 41.),
        29.,
        WHITE,
    );
    panel_count(out, s, i, rows.len(), 543.);
    let start = s.history_start();
    for (x, (j, r)) in rows.iter().enumerate().skip(start).take(5).enumerate() {
        let rect = Rect::new(290. + 273. * x as f32, 592., 248., 139.);
        panel_cover(out, s, a, image(j), rect, Target::IptvResult(j));
        if let Some(f) = s.recent_fraction(r) {
            panel_bar(out, Rect::new(rect.x + 12., 715., 224., 6.), f);
        }
        panel_line(
            out,
            a,
            &r.title,
            Rect::new(rect.x, 746., 248., 29.),
            22.,
            WHITE,
        );
        let mut label = episode(r);
        if let Some(m) = remaining(r) {
            label.push_str(&format!("  ·  {m} min"));
        }
        panel_line(
            out,
            a,
            &label,
            Rect::new(rect.x, 779., 248., 25.),
            18.,
            c(0xc0cadd, 1.),
        );
    }
}
fn tmdb_favorites_view(out: &mut Scene, s: &State, a: &Assets) {
    use Target::*;
    let items = s.library_items();
    let i = s.library_index.min(items.len().saturating_sub(1));
    let current = items.get(i).map(|p| &p.1);
    let hero = current.and_then(|card| {
        card.backdrop_path
            .as_deref()
            .and_then(crate::tmdb_images::backdrop_key)
            .filter(|k| s.tmdb_posters.is_ready(k))
            .or_else(|| card.poster.clone())
    });
    panel_base(
        out,
        s,
        a,
        "heart",
        s.preferences.language.t("tmdbFavoritesTitle"),
        hero,
    );
    let labels = match s.preferences.language {
        Language::Pt => ["Todos", "Animes", "Doramas", "Séries", "Filmes"],
        Language::Es => ["Todos", "Animes", "Doramas", "Series", "Películas"],
        _ => ["All", "Anime", "Dramas", "Series", "Movies"],
    };
    for (k, label) in labels.iter().enumerate() {
        panel_button(
            out,
            s,
            LibraryFilter(k),
            label,
            Rect::new(290. + 152. * k as f32, 469., 140., 45.),
            s.library_filter == k,
        );
    }
    let Some(card) = current else {
        panel_line(
            out,
            a,
            s.preferences.language.t("tmdbFavoritesEmpty"),
            Rect::new(290., 592., 1220., 54.),
            29.,
            WHITE,
        );
        return;
    };
    panel_line(
        out,
        a,
        &card.title,
        Rect::new(290., 228., 742., 82.),
        65.,
        WHITE,
    );
    let kind = crate::state::FAVORITE_KINDS
        .iter()
        .position(|k| *k == card.media_type)
        .unwrap_or(0);
    let mut info = labels[kind + 1].to_owned();
    if !card.year.is_empty() {
        info.push_str(&format!("   ·   {}", card.year));
    }
    if card.rating > 0. {
        info.push_str(&format!("   ·   {:.1}/10", card.rating));
    }
    panel_line(out, a, &info, Rect::new(290., 314., 720., 38.), 24., WHITE);
    panel_button(
        out,
        s,
        LibraryDetails,
        library_label(s, "Ver detalhes", "Ver detalles", "Details"),
        Rect::new(290., 372., 204., 58.),
        false,
    );
    panel_button(
        out,
        s,
        LibraryRemove,
        library_label(s, "Remover", "Quitar", "Remove"),
        Rect::new(510., 372., 172., 58.),
        false,
    );
    panel_count(out, s, i, items.len(), 478.);
    for (x, (target, card)) in items.iter().skip(i / 7 * 7).take(7).enumerate() {
        let rect = Rect::new(290. + 195. * x as f32, 540., 170., 220.);
        panel_cover(out, s, a, card.poster.clone(), rect, target.clone());
        out.shape(
            Rect::new(rect.x + 125., 550., 35., 35.),
            18.,
            c(0x050910, 0.77),
        );
        out.icon(a, "heart", Rect::new(rect.x + 132., 557., 21., 21.), WHITE);
        panel_line(
            out,
            a,
            &card.title,
            Rect::new(rect.x, 775., 170., 29.),
            22.,
            WHITE,
        );
    }
}
fn iptv_search_view(out: &mut Scene, s: &State, a: &Assets) {
    if s.iptv_search.recents {
        return iptv_recents_view(out, s, a);
    }
    use Target::*;
    let search = &s.iptv_search;
    let lang = s.preferences.language;
    panel_base(
        out,
        s,
        a,
        "search",
        library_label(s, "Buscar", "Buscar", "Find a title"),
        None,
    );
    let query = Rect::new(290., 236., 1112., 72.);
    out.shape(query, 16., c(0xffffff, 0.11));
    if s.focus == UniversalSearch {
        out.border(query, 16., 3., WHITE);
    }
    out.icon(a, "search", Rect::new(316., 257., 30., 30.), WHITE);
    panel_line(
        out,
        a,
        if search.query.is_empty() {
            lang.t("iptvSearchPrompt")
        } else {
            &search.query
        },
        Rect::new(368., 255., 1004., 40.),
        27.,
        WHITE,
    );
    out.control(UniversalSearch, query, false);
    panel_button(
        out,
        s,
        IptvProfile,
        lang.t("iptvProfile"),
        Rect::new(1424., 236., 206., 72.),
        false,
    );
    let msg = if search.loading {
        lang.t("iptvSearching")
    } else if let Some(e) = &search.error {
        e.as_str()
    } else if !search.query.is_empty() && search.results.is_empty() {
        lang.t("iptvNoResults")
    } else if search.results.is_empty() {
        library_label(
            s,
            "Digite um título para buscar no LGIPTV.",
            "Escribe un título para buscar en LGIPTV.",
            "Enter a title to search LGIPTV.",
        )
    } else {
        library_label(s, "Resultados", "Resultados", "Results")
    };
    panel_line(out, a, msg, Rect::new(290., 342., 1300., 40.), 27., WHITE);
    let selected = if let IptvResult(i) = s.focus { i } else { 0 };
    let start = selected / 5 * 5;
    for (x, (j, item)) in search
        .results
        .iter()
        .enumerate()
        .skip(start)
        .take(5)
        .enumerate()
    {
        let r = Rect::new(290., 402. + 80. * x as f32, 928., 68.);
        let on = s.focus == IptvResult(j);
        out.shape(r, 14., if on { WHITE } else { c(0xffffff, 0.075) });
        let fg = if on { c(0x101621, 1.) } else { WHITE };
        let kind = if item.kind == crate::iptv_search::IptvKind::Movie {
            library_label(s, "Filme", "Película", "Movie")
        } else {
            library_label(s, "Série", "Serie", "Series")
        };
        panel_line(
            out,
            a,
            kind,
            Rect::new(r.x + 22., r.y + 21., 108., 28.),
            20.,
            if on { fg } else { c(0x89caff, 1.) },
        );
        panel_line(
            out,
            a,
            &item.title,
            Rect::new(r.x + 135., r.y + 18., 746., 36.),
            25.,
            fg,
        );
        out.icon(a, "right", Rect::new(r.x + 882., r.y + 22., 24., 24.), fg);
        out.control(IptvResult(j), r, false);
        if j == selected {
            let poster = Rect::new(1296., 402., 268., 388.);
            if let Some(key) = item
                .image
                .as_deref()
                .and_then(State::search_cover)
                .filter(|k| s.tmdb_posters.is_ready(k))
            {
                out.cover_image(key, poster, 16.);
            } else {
                out.shape(poster, 16., c(0xffffff, 0.06));
                out.icon(a, "search", poster.inset(99.), c(0xffffff, 0.35));
            }
        }
    }
}

fn library_keyboard(out: &mut Scene, s: &State, a: &Assets) {
    let lang = s.preferences.language;
    panel_base(
        out,
        s,
        a,
        "search",
        library_label(s, "Buscar", "Buscar", "Find a title"),
        None,
    );
    let field = Rect::new(290., 237., 1340., 80.);
    out.shape(field, 17., c(0xffffff, 0.11));
    out.icon(
        a,
        "search",
        Rect::new(318., 261., 32., 32.),
        c(0x83c4ff, 1.),
    );
    let value = s.editing_text();
    let entry = if value.is_empty() {
        lang.t("iptvSearchPrompt").to_string()
    } else {
        format!("{value}|")
    };
    panel_line(
        out,
        a,
        &entry,
        Rect::new(376., 257., 1224., 46.),
        31.,
        WHITE,
    );
    for (i, key) in KEYS.iter().enumerate() {
        let r = Rect::new(
            290. + 78. * (i % 10) as f32,
            370. + 109. * (i / 10) as f32,
            69.,
            91.,
        );
        let target = Target::Key(i);
        let on = s.focus == target;
        if *key == "Done" {
            out.shape(r, 20., if on { WHITE } else { c(0x306699, 1.) });
            out.icon(
                a,
                "search",
                Rect::new(r.x + 17., r.y + 27., 36., 36.),
                if on { c(0x101621, 1.) } else { WHITE },
            );
            out.control(target, r, false);
        } else {
            let label = match *key {
                "Space" => lang.t("space"),
                "Delete" => lang.t("delete"),
                "Clear" => lang.t("clear"),
                _ => key,
            };
            let color = if on { c(0x101621, 1.) } else { WHITE };
            out.shape(r, 16., if on { WHITE } else { c(0xffffff, 0.12) });
            let style = a.fit_text(label, text(26., 600, 0.), r.w - 7.);
            out.text(
                label,
                Rect::new(
                    r.x,
                    r.y + (r.h - style.size * 1.25) * 0.5,
                    r.w,
                    style.size * 1.35,
                ),
                style,
                color,
                true,
            );
            out.control(target, r, false);
        }
    }

    let search = &s.iptv_search;
    let x = 1094.;
    let title = if search.loading {
        lang.t("iptvSearching")
    } else if let Some(error) = &search.error {
        error.as_str()
    } else if search.query.is_empty() {
        library_label(
            s,
            "Digite para ver os títulos",
            "Escribe para ver títulos",
            "Type to find titles",
        )
    } else if search.results.is_empty() {
        lang.t("iptvNoResults")
    } else {
        library_label(s, "Resultados", "Resultados", "Results")
    };
    panel_line(
        out,
        a,
        title,
        Rect::new(x, 335., 522., 33.),
        23.,
        c(0xc6d8ee, 1.),
    );
    if !search.results.is_empty() {
        let at = if let Target::IptvResult(i) = s.focus {
            i
        } else {
            0
        };
        panel_count(out, s, at, search.results.len(), 335.);
    }
    for (row, (idx, item)) in search
        .results
        .iter()
        .enumerate()
        .skip(s.search_window())
        .take(5)
        .enumerate()
    {
        let r = Rect::new(x, 373. + 88. * row as f32, 536., 81.);
        let target = Target::IptvResult(idx);
        let on = s.focus == target;
        out.shape(r, 12., if on { WHITE } else { c(0xffffff, 0.085) });
        let poster = Rect::new(x + 6., r.y + 4., 52., 73.);
        if let Some(key) = item
            .image
            .as_deref()
            .and_then(State::search_cover)
            .filter(|k| s.tmdb_posters.is_ready(k))
        {
            out.cover_image(key, poster, 7.);
        } else {
            out.shape(poster, 7., c(0x243245, 1.));
            out.icon(a, "play", Rect::new(x + 19., r.y + 28., 25., 25.), WHITE);
        }
        let kind = if item.kind == crate::iptv_search::IptvKind::Movie {
            library_label(s, "Filme", "Película", "Movie")
        } else {
            library_label(s, "Série", "Serie", "Series")
        };
        panel_line(
            out,
            a,
            &item.title,
            Rect::new(x + 74., r.y + 12., 442., 33.),
            23.,
            if on { c(0x0d1521, 1.) } else { WHITE },
        );
        panel_line(
            out,
            a,
            kind,
            Rect::new(x + 74., r.y + 47., 318., 27.),
            18.,
            if on { c(0x325170, 1.) } else { c(0xabcbe8, 1.) },
        );
        out.control(target, r, false);
    }
}
