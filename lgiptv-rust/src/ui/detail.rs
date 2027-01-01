//! Detalhes de filme e, para séries, temporadas e episódios em duas colunas independentes.
use super::home::{veil, year_or};
use super::*;
use crate::catalog::{Item, Kind, Movie, Series};
use crate::dl::SCREEN;
use crate::images::Size;
use crate::library as lib;
use crate::util::{J, clock};
use crate::episodes::{self, Extra};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zone {
    /// 0 título (voltar), 1 Minha lista, 2 fechar
    Top(usize),
    Season,
    Ep,
    /// filme: 0 assistir, 1 Minha lista
    Movie(usize),
}
pub struct Detail {
    pub item: Item,
    pub series: Option<Arc<Series>>,
    movie: Option<Movie>,
    pub zone: Zone,
    pub si: usize,
    pub ei: usize,
    pub status: String,
    want: Option<(i64, i64)>,
    /// por temporada aberta: o que vale do provedor, depois completado pelo TMDB
    extra: HashMap<usize, HashMap<i64, Extra>>,
}
const SEASONS: usize = 8;
const EPS: usize = 4;

impl App {
    pub fn open_detail(&mut self, item: Item, want: Option<(i64, i64)>) {
        let Some(c) = self.ctx.clone().filter(|c| !c.cfg.m3u) else { return };
        let show = item.kind == Kind::Series;
        let (era, it, key) = (self.era, item.clone(), item.key());
        // Sem episódio pedido, volta ao último visto da série.
        let want = want.or_else(|| {
            let e = lib::series_progress(&self.st, &item.id).filter(|_| show)?;
            Some((e.n("season") as i64, e.n("episode") as i64))
        });
        self.pages.push(Page::Detail(Box::new(Detail { item, series: None, movie: None, zone: if show { Zone::Season } else { Zone::Movie(0) }, si: 0, ei: 0, status: if show { "Carregando episódios…".into() } else { String::new() }, want, extra: HashMap::new() })));
        let put = move |a: &mut App, f: Box<dyn FnOnce(&mut Detail)>| {
            if a.era == era
                && let Some(d) = a.pages.iter_mut().find_map(|p| if let Page::Detail(d) = p { (d.item.key() == key).then_some(d) } else { None })
            {
                f(d)
            }
        };
        if show {
            self.jobs.run(move || c.series_sure(&it.id), move |a, r| {
                if let Ok(s) = &r {
                    a.got_info(&Item { ..it_of(s, a) }, Some(s.info.clone()))
                }
                put(a, Box::new(move |d| d.got(r.ok())))
            })
        } else {
            self.jobs.run(move || c.movie(&it.id), move |a, r| {
                let r = r.ok();
                put(a, Box::new(move |d| d.movie = r))
            })
        }
    }
    /// Continua de onde parou, já com a lista de episódios para anterior e próximo.
    pub fn resume_entry(&mut self, e: &serde_json::Value) {
        let m = lib::Meta::from_progress(e);
        if m.id.is_empty() {
            return;
        }
        self.play(m, e.n("pos"), String::new())
    }
}
impl App {
    /// Miniaturas e sinopses da temporada aberta, uma vez cada.
    fn fill_season(&mut self, d: &mut Detail) {
        let Some(s) = d.series.clone().filter(|_| !d.extra.contains_key(&d.si)) else { return };
        let si = d.si;
        d.extra.insert(si, episodes::own(&s, si));
        let t = episodes::Tmdb { st: self.st.clone(), net: self.net.clone(), ext: self.ext.clone() };
        let (era, key, name, n) = (self.era, d.item.key(), if d.item.name.is_empty() { s.info.name.clone() } else { d.item.name.clone() }, s.seasons[si].0);
        self.jobs.run(move || t.season(&s, &name, n), move |a, l| {
            if a.era != era {
                return;
            }
            let Some(d) = a.pages.iter_mut().find_map(|p| if let Page::Detail(d) = p { (d.item.key() == key).then_some(d) } else { None }) else { return };
            let Some(m) = d.extra.get_mut(&si) else { return };
            for (n, x) in l {
                let e = m.entry(n).or_default();
                if !x.image.is_empty() {
                    e.image = x.image
                }
                if !x.plot.is_empty() {
                    e.plot = x.plot
                }
            }
            a.dirty = true
        })
    }
}
fn it_of(s: &Series, a: &App) -> Item {
    let old = a.pages.iter().find_map(|p| if let Page::Detail(d) = p { (d.item.id == s.id && d.item.kind == Kind::Series).then(|| d.item.clone()) } else { None });
    old.unwrap_or_else(|| Item::new(Kind::Series, &s.id, &s.info.name, &s.info.cover))
}
impl Detail {
    fn got(&mut self, s: Option<Series>) {
        let Some(s) = s else {
            self.status = "Não foi possível carregar os episódios. Pressione OK para tentar de novo.".into();
            return;
        };
        if s.seasons.is_empty() {
            self.status = "Nenhum episódio disponível.".into();
            self.zone = Zone::Top(0);
            return;
        }
        self.status.clear();
        if self.item.name.is_empty() {
            self.item.name = s.info.name.clone()
        }
        if self.item.icon.is_empty() {
            self.item.icon = s.info.cover.clone()
        }
        if let Some((sn, ep)) = self.want {
            if let Some((a, b)) = s.at(sn, ep) {
                (self.si, self.ei, self.zone) = (a, b, Zone::Ep)
            } else if let Some(a) = s.seasons.iter().position(|x| x.0 == sn) {
                self.si = a
            }
        }
        self.series = Some(Arc::new(s))
    }
    fn counts(&self) -> (usize, usize) {
        self.series.as_ref().map_or((0, 0), |s| (s.seasons.len(), s.seasons.get(self.si).map_or(0, |x| x.1.len())))
    }
    pub fn point(&mut self, y: usize, x: usize) -> bool {
        let z = match y {
            0 => Zone::Top(x),
            1 => Zone::Movie(x),
            2 => {
                if self.si != x {
                    self.ei = 0
                }
                self.si = x;
                Zone::Season
            }
            _ => {
                self.ei = x;
                Zone::Ep
            }
        };
        let m = z != self.zone;
        self.zone = z;
        m || y > 1
    }
    pub fn key(&mut self, a: &mut App, k: Key) -> bool {
        let show = self.item.kind == Kind::Series;
        let (ns, ne) = self.counts();
        match (k, self.zone) {
            (Key::Back, _) => return false,
            (Key::Ok | Key::Play | Key::Toggle, z) => match z {
                Zone::Top(0 | 2) => return false,
                Zone::Top(_) | Zone::Movie(1) => a.toggle_list(&self.item),
                Zone::Movie(_) => self.play_movie(a),
                Zone::Season if self.series.is_none() => {
                    // Falhou antes: tenta de novo.
                    if !self.status.starts_with("Carregando") {
                        a.open_detail(self.item.clone(), self.want);
                        return false;
                    }
                }
                Zone::Season => {
                    if ne > 0 {
                        self.zone = Zone::Ep
                    }
                }
                Zone::Ep => {
                    if let Some(s) = self.series.clone() {
                        a.play_ep(s, self.item.clone(), self.si, self.ei, true)
                    }
                }
            },
            (Key::Left, Zone::Top(i)) => self.zone = Zone::Top(i.saturating_sub(1)),
            (Key::Right, Zone::Top(i)) => self.zone = Zone::Top((i + 1).min(2)),
            (Key::Down, Zone::Top(i)) => {
                self.zone = if !show {
                    Zone::Movie(0)
                } else if i > 0 && ne > 0 {
                    Zone::Ep
                } else {
                    Zone::Season
                }
            }
            (Key::Left, Zone::Movie(_)) => self.zone = Zone::Movie(0),
            (Key::Right, Zone::Movie(_)) => self.zone = Zone::Movie(1),
            (Key::Up, Zone::Movie(_)) => self.zone = Zone::Top(0),
            (Key::Up, Zone::Season) => {
                if self.si == 0 {
                    self.zone = Zone::Top(0)
                } else {
                    self.si -= 1;
                    self.ei = 0
                }
            }
            (Key::Down, Zone::Season) if self.si + 1 < ns => {
                self.si += 1;
                self.ei = 0
            }
            (Key::Right, Zone::Season) if ne > 0 => self.zone = Zone::Ep,
            (Key::Left, Zone::Ep) => self.zone = Zone::Season,
            (Key::Up, Zone::Ep) => {
                if self.ei == 0 { self.zone = Zone::Top(1) } else { self.ei -= 1 }
            }
            (Key::Down, Zone::Ep) => self.ei = (self.ei + 1).min(ne.max(1) - 1),
            (Key::ChUp, Zone::Ep) => self.ei = self.ei.saturating_sub(EPS),
            (Key::ChDown, Zone::Ep) => self.ei = (self.ei + EPS).min(ne.max(1) - 1),
            _ => {}
        }
        true
    }
    fn play_movie(&self, a: &mut App) {
        let i = &self.item;
        let x = self.movie.clone().unwrap_or_default();
        let nz = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { a.to_string() };
        let m = lib::Meta { kind: "movie".into(), id: i.id.clone(), ext: nz(&x.ext, &i.ext), name: i.name.clone(), icon: nz(&i.icon, &x.info.cover), tmdb: nz(&x.info.tmdb, &i.tmdb), imdb: nz(&x.info.imdb, &i.imdb), ..Default::default() };
        let at = lib::progress(&a.st, &m.key()).map_or(0.0, |e| e.n("pos"));
        a.play(m, if at > 5.0 { at } else { 0.0 }, String::new());
        if let Some(p) = &mut a.player {
            p.year = year_or(&x.info, i);
            p.add_subs(&x.subs)
        }
    }
    pub fn draw(&mut self, a: &mut App, d: &mut Dl) {
        d.rect(SCREEN, 0.0, BG);
        let show = self.item.kind == Kind::Series;
        let info = self.series.as_ref().map(|s| s.info.clone()).or(self.movie.as_ref().map(|m| m.info.clone())).unwrap_or_default();
        let abs = |u: &str| a.ctx.as_ref().map_or(String::new(), |c| c.cfg.abs(u));
        // A capa só vira fundo quando se sabe que não há imagem panorâmica.
        let known = self.series.is_some() || self.movie.is_some() || self.status.starts_with("Não");
        let mut l = vec![abs(&info.backdrop), abs(&self.item.backdrop), a.scenes.get(&self.item.key()).map(|s| s.wide.clone()).unwrap_or_default()];
        if known {
            l.extend([abs(&info.cover), abs(&self.item.icon)])
        }
        for u in l.iter().filter(|u| !u.is_empty()) {
            match a.imgs.get(u, Size::Wide) {
                Ok(t) => {
                    d.cover(SCREEN, 0.0, t, 0.25, WHITE);
                    break;
                }
                Err(false) => break,
                Err(true) => {}
            }
        }
        if show { self.draw_series(a, d) } else { self.draw_movie(a, d, &info) }
    }
    fn top(&self, a: &App, d: &mut Dl, title: &str) {
        let w = (d.tw(title, 22.0, W::B) + 39.0 + 50.0).min(864.0);
        let f = self.zone == Zone::Top(0);
        let b = r(87.0, 58.0, w, 64.0);
        btn(d, b, title, Some("back"), f, Look::Plain);
        d.hit(b, 0, 0);
        let on = lib::in_list(&a.st, &self.item.key());
        let l = if on { "Na minha lista" } else { "Minha lista" };
        let w = btn_w(d, l, true);
        let b = r(1418.0 - w, 58.0, w, 64.0);
        btn(d, b, l, Some(if on { "check" } else { "plus" }), self.zone == Zone::Top(1), Look::Plain);
        d.hit(b, 0, 1);
        let b = r(1436.0, 58.0, 64.0, 64.0);
        circle(d, b, "close", self.zone == Zone::Top(2));
        d.hit(b, 0, 2)
    }
    fn draw_series(&mut self, a: &mut App, d: &mut Dl) {
        d.vgrad(r(0.0, 0.0, 1600.0, 333.0), 0.0, 0x080b1242, 0x080b12ba);
        d.vgrad(r(0.0, 333.0, 1600.0, 477.0), 0.0, 0x080b12ba, BG);
        d.rect(r(0.0, 810.0, 1600.0, 90.0), 0.0, BG);
        d.hgrad(SCREEN, 0x080b12ff, 0x080b1200);
        self.top(a, d, &self.item.name);
        if !self.status.is_empty() {
            d.text(&self.status, 100.0, 262.0, 22.0, W::R, DIM, A::L, 1300.0);
        }
        let Some(s) = self.series.clone() else { return };
        d.text("Temporadas", 100.0, 202.0, 30.0, W::B, WHITE, A::L, 380.0);
        let start = window(self.si, s.seasons.len(), SEASONS, 4);
        for j in 0..SEASONS.min(s.seasons.len()) {
            let i = start + j;
            let b = r(100.0, 245.0 + 77.0 * j as f32, 317.0, 65.0);
            let f = self.zone == Zone::Season && i == self.si;
            let ch = i == self.si;
            if f {
                d.ring(b, 12.0, 2.0, 3.0)
            }
            d.bordered(b, 12.0, if ch { 0x361829ff } else { 0x192131ff }, 1.0, if ch { 0x4a2838ff } else { 0x2c3547ff });
            let n = s.seasons[i].0;
            d.text(&if n == 0 { "Especiais".into() } else { format!("Temporada {n}") }, b.x + 22.0, b.mid(), 21.5, W::M, if ch { 0xff7496ff } else { WHITE }, A::L, 280.0);
            d.hit(b, 2, i)
        }
        let (sn, eps) = &s.seasons[self.si];
        d.text(&if *sn == 0 { "Especiais".into() } else { format!("Temporada {sn}") }, 488.0, 202.0, 30.0, W::B, WHITE, A::L, 700.0);
        d.text(&format!("{} / {}", self.ei + 1, eps.len()), 1500.0, 202.0, 19.0, W::R, 0xadb5c4ff, A::R, 200.0);
        let start = window(self.ei, eps.len(), EPS, 1);
        a.fill_season(self);
        let extra = self.extra.get(&self.si);
        let prog = lib::history(&a.st, &s.id);
        // Voltou a um episódio antigo? O mais adiante continua à vista.
        let at = |e: &serde_json::Value| (e.n("season") as i64, e.n("episode") as i64);
        let far = prog.values().max_by_key(|e| at(e));
        let last = lib::series_progress(&a.st, &s.id);
        if let Some((e, (sn, n))) = far.map(|e| (e, at(e))).filter(|x| last.as_ref().is_some_and(|l| x.1 > at(l))) {
            let how = if e.on("seen") { "visto inteiro".into() } else { format!("parou em {}", clock(e.n("pos"))) };
            d.text(&format!("Mais adiante: temporada {sn}, episódio {n}, {how}"), 1380.0, 202.0, 19.0, W::M, 0xff7496ff, A::R, 640.0);
        }
        for j in 0..(EPS + 1).min(eps.len() - start) {
            let i = start + j;
            let e = &eps[i];
            let x = extra.and_then(|x| x.get(&e.num)).cloned().unwrap_or_default();
            let cover = if s.info.cover.is_empty() { &self.item.icon } else { &s.info.cover };
            // Endereço que não abre mais dá lugar ao próximo; a capa da série é o último.
            let mut t = Err(true);
            for u in [&x.image, cover].into_iter().filter(|u| !u.is_empty()) {
                let u = a.ctx.as_ref().map_or(String::new(), |c| c.cfg.abs(u));
                t = a.imgs.get(&u, Size::Tile);
                if t != Err(true) {
                    break;
                }
            }
            if j == EPS {
                continue;
            }
            let b = r(490.0, 245.0 + 154.0 * j as f32, 1010.0, 140.0);
            let f = self.zone == Zone::Ep && i == self.ei;
            if f {
                d.ring(b, 12.0, 2.0, 3.0);
                d.rect(b, 12.0, WHITE)
            } else {
                d.bordered(b, 12.0, 0x131a27e3, 1.0, 0x263044e3)
            }
            let c = if f { 0x0a101cff } else { WHITE };
            let q = r(b.x + 20.0, b.y + 16.0, 192.0, 108.0);
            d.rect(q, 8.0, 0x1e2738ff);
            if let Ok(t) = t {
                d.cover(q, 8.0, t, 0.3, WHITE)
            }
            d.text(&e.num.to_string(), b.x + 262.0, b.mid(), 21.5, W::M, if f { c } else { 0xc1c9d8ff }, A::C, 90.0);
            let p = prog.get(&e.id);
            let mut line = format!("Temporada {} · Episódio {}", sn, e.num);
            if let Some(p) = p {
                line += &if p.n("pos") > 5.0 { format!(" · Parou em {}", clock(p.n("pos"))) } else { String::new() };
                line += if p.on("seen") { " · Assistido" } else { "" }
            }
            let (y1, y2) = if x.plot.is_empty() { (52.0, 87.0) } else { (28.0, 57.0) };
            d.text(&e.title, b.x + 312.0, b.y + y1, 22.5, W::B, c, A::L, 520.0);
            let soft = if f { 0x3c4354ff } else { 0xc3c8d2ff };
            d.text(&line, b.x + 312.0, b.y + y2, 18.0, W::R, if p.is_some() && !f { 0xff7496ff } else { soft }, A::L, 520.0);
            if !x.plot.is_empty() {
                d.para(&x.plot, b.x + 312.0, b.y + 87.0, 18.0, W::R, soft, 540.0, 2, 24.0);
            }
            if e.secs >= 60.0 {
                d.text(&format!("{} min", (e.secs / 60.0).round()), b.right() - 62.0, b.mid(), 20.0, W::R, c, A::R, 120.0);
            }
            d.icon("play", b.right() - 32.0, b.mid(), 17.0, if f { c } else { PINK });
            if let Some(p) = p.filter(|p| p.on("seen") || p.n("dur") > 0.0 && p.n("pos") > 0.0) {
                let k = if p.n("pos") > 5.0 && p.n("dur") > 0.0 { (p.n("pos") / p.n("dur")).min(1.0) as f32 } else { 1.0 };
                d.rect(r(b.x + 12.0, b.bottom() - 5.0, (b.w - 24.0) * k, 5.0), 2.5, PINK)
            }
            d.hit(b, 3, i)
        }
    }
    fn draw_movie(&mut self, a: &mut App, d: &mut Dl, x: &crate::catalog::Info) {
        d.rect(SCREEN, 0.0, 0x080b1266);
        veil(d);
        self.top(a, d, "Voltar");
        let u = a.ctx.as_ref().map_or(String::new(), |c| c.cfg.abs(if self.item.icon.is_empty() { &x.cover } else { &self.item.icon }));
        let p = r(88.0, 200.0, 360.0, 540.0);
        d.rect(p, 16.0, 0x1e2738ff);
        if let Ok(t) = a.imgs.get(&u, Size::Wide) {
            d.cover(p, 16.0, t, 0.5, WHITE)
        }
        let (lx, mut y) = (508.0, 200.0);
        let size = if self.item.name.chars().count() > 26 { 48.0 } else { 62.0 };
        for l in d.f.wrap(&self.item.name, size, W::B, -size * 0.026, 960.0, 2) {
            d.text(&l, lx - 2.0, y + size * 0.52, size, W::B, WHITE, A::L, 970.0);
            y += size * 1.08
        }
        y += 34.0;
        let mut bx = lx;
        let dur = if x.secs >= 60.0 { format!("{} min", (x.secs / 60.0).round()) } else { String::new() };
        let rate = x.rating.parse::<f64>().ok().filter(|r| *r > 0.0).map_or(String::new(), |r| format!("{r:.1}"));
        for (i, t) in [year_or(x, &self.item), rate, x.genre.clone(), dur].iter().enumerate().filter(|t| !t.1.is_empty()) {
            let star = if i == 1 { 26.0 } else { 0.0 };
            let w = d.tw(t, 18.0, W::M).min(420.0) + 28.0 + star;
            let b = r(bx, y - 18.0, w, 38.0);
            d.rect(b, 8.0, 0xffffff1c);
            if i == 1 {
                d.icon("starfill", b.x + 24.0, b.mid(), 18.0, 0xffc94dff)
            }
            d.text(t, b.x + 14.0 + star, b.mid(), 18.0, W::M, if i == 1 { 0xffc94dff } else { WHITE }, A::L, 421.0);
            bx += w + 12.0
        }
        y += 58.0;
        let n = d.para(&x.plot, lx, y, 22.0, W::R, 0xe1e5ecff, 900.0, 5, 33.0);
        y += 33.0 * n as f32 + 12.0;
        if !x.cast.is_empty() {
            d.text("Elenco", lx, y, 18.0, W::M, 0xacb4c6ff, A::L, 90.0);
            d.text(&x.cast, lx + 84.0, y, 18.0, W::R, WHITE, A::L, 820.0);
            y += 34.0
        }
        y += 28.0;
        let e = lib::progress(&a.st, &self.item.key()).filter(|e| e.n("pos") > 5.0);
        let l = if e.is_some() { "Continuar" } else { "Assistir" };
        let b = r(lx, y, btn_w(d, l, true), 64.0);
        btn(d, b, l, Some("play"), self.zone == Zone::Movie(0), Look::Main);
        d.hit(b, 1, 0);
        let on = lib::in_list(&a.st, &self.item.key());
        let l = if on { "Na minha lista" } else { "Minha lista" };
        let b2 = r(b.right() + 18.0, y, btn_w(d, l, true), 64.0);
        btn(d, b2, l, Some(if on { "check" } else { "plus" }), self.zone == Zone::Movie(1), Look::Plain);
        d.hit(b2, 1, 1);
        if let Some(e) = e.filter(|e| e.n("dur") > 0.0) {
            meter(d, r(lx, y + 95.0, 190.0, 5.0), e.n("pos") / e.n("dur"));
            d.text(&format!("{} min restantes", ((e.n("dur") - e.n("pos")) / 60.0).ceil()), lx + 206.0, y + 97.0, 19.0, W::R, 0xdae0ebff, A::L, 300.0);
        }
    }
}
