//! Início, Ao vivo, Filmes, Séries, Minha lista, Busca e Ajustes.
use super::*;
use crate::catalog::{Cat, Chan, Info, Item, Kind, Live, arrange};
use crate::dl::SCREEN;
use crate::epg::{self, Guide};
use crate::images::Size;
use crate::library as lib;
use crate::search::{self, Index};
use crate::setup;
use crate::util::{J, hm, now, now_ms};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub const NAMES: [&str; 7] = ["Início", "Ao vivo", "Filmes", "Séries", "Minha lista", "Buscar", "Ajustes"];
const COUNT: usize = 7;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub sub: bool,
    pub cat: bool,
    pub star: bool,
    /// posição na lista de categorias
    pub ix: usize,
}
#[derive(Clone, Debug)]
pub struct Drawer {
    pub cur: usize,
    /// 0 nome, 1 estrela
    pub x: usize,
    opener: usize,
}
#[derive(Default)]
pub struct Home {
    pub tab: usize,
    pub x: usize,
    pub y: usize,
    pub cw: Vec<Value>,
    cwi: Vec<Item>,
    pub wl: Vec<Item>,
    // filmes e séries
    pub cats: Vec<Cat>,
    pub cat: usize,
    pub items: Arc<Vec<Item>>,
    pub status: String,
    load_at: Option<f64>,
    req: u64,
    pub drawer: Option<Drawer>,
    pub menu: Vec<Row>,
    // ao vivo
    pub live: Option<Arc<Live>>,
    pub chans: Vec<usize>,
    pub chan: usize,
    pub mode: String,
    epg_at: f64,
    // busca
    pub query: String,
    pub index: Option<Arc<Index>>,
    releases: Option<Vec<Value>>,
    find: u64,
    pub login: Option<String>,
    qr: Option<(String, usize, Vec<bool>)>,
    pub update: Option<crate::update::Release>,
    pub update_msg: Option<String>,
    pub update_busy: bool,
}

/// Programação por canal, pedida só quando o foco para nele.
#[derive(Default)]
pub struct Epg {
    map: HashMap<String, (f64, Guide)>,
    asked: HashSet<String>,
    pub xml: Option<Arc<epg::Xmltv>>,
    xml_asked: bool,
}

pub fn title(e: &Value) -> String {
    let n = [e.s("series_name"), e.s("name"), e.s("title")].into_iter().find(|x| !x.is_empty()).unwrap_or("Sem título".into());
    let n = n.split(" · ").next().unwrap_or("").to_string();
    // "Nome S01E02 ..." vira "Nome"
    let b: Vec<char> = n.chars().collect();
    for i in 0..b.len() {
        if matches!(b[i], 'S' | 's') && (i == 0 || !b[i - 1].is_alphanumeric()) {
            let d = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
            let rest: String = b[i + 1 + d..].iter().filter(|c| **c != ' ').take(2).collect::<String>().to_uppercase();
            if (1..=3).contains(&d) && rest.starts_with('E') && rest[1..].starts_with(|c: char| c.is_ascii_digit()) && i > 0 {
                return b[..i].iter().collect::<String>().trim().into();
            }
        }
    }
    n.trim().into()
}
fn cw_item(e: &Value) -> Item {
    let s = e.s("series_id");
    let show = !s.is_empty();
    let mut i = Item::new(if show { Kind::Series } else { Kind::Movie }, if show { &s } else { "" }, &title(e), &e.s("icon"));
    if !show {
        i.id = e.s("id");
        i.ext = e.s("ext")
    }
    i
}
pub fn what(e: &Value) -> String {
    if e.n("episode") > 0.0 && e.n("season") > 0.0 {
        format!("T{} · E{}", e.n("season"), e.n("episode"))
    } else if !e.s("series_id").is_empty() {
        "Série".into()
    } else if e.s("type") == "episode" {
        "Episódio".into()
    } else {
        "Filme".into()
    }
}
fn left(e: &Value) -> String {
    if e.n("dur") > 0.0 {
        format!("{} min restantes", ((e.n("dur") - e.n("pos")).max(0.0) / 60.0).ceil())
    } else if e.on("upNext") {
        "Próximo episódio".into()
    } else {
        String::new()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Main,
    Info,
    List,
    Vod,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Art {
    /// panorâmica do programa ou da série
    Wide,
    /// logotipo oficial da emissora
    Official,
    /// imagem que veio na lista
    #[default]
    Icon,
}
/// Linhas de títulos à vista na busca.
const FOUND: usize = 3;
impl App {
    pub fn fix_home_focus(&mut self) {
        let h = &mut self.home;
        h.cwi = h.cw.iter().map(cw_item).collect();
        if h.tab == 0 {
            if self.home_cols(self.home.y) == 0 {
                (self.home.y, self.home.x) = (1, 0)
            }
            let n = self.home_cols(self.home.y).max(1);
            self.home.x = self.home.x.min(n - 1)
        } else if h.tab == 4 && h.y > 0 {
            let n = h.wl.len();
            if n == 0 {
                (h.y, h.x) = (0, 4)
            } else {
                let i = ((h.y - 1) * 4 + h.x).min(n - 1);
                (h.y, h.x) = (1 + i / 4, i % 4)
            }
        }
    }
    fn acts(&self) -> Vec<(Act, String, Option<&'static str>)> {
        let h = &self.home;
        let mut v = vec![];
        if let Some(e) = h.cw.first() {
            v.push((Act::Main, if e.on("upNext") { "Próximo episódio" } else { "Continuar" }.to_string(), Some("play")));
            let show = !e.s("series_id").is_empty();
            if show || e.s("type") != "episode" {
                v.push((Act::Info, if show { "Episódios" } else { "Detalhes" }.into(), Some("list")));
                v.push((Act::List, String::new(), Some(if lib::in_list(&self.st, &h.cwi[0].key()) { "check" } else { "plus" })))
            }
        } else if let Some(i) = h.wl.first() {
            v.push((Act::Main, if i.kind == Kind::Series { "Episódios" } else { "Ver filme" }.into(), Some("play")));
            v.push((Act::List, String::new(), Some(if lib::in_list(&self.st, &i.key()) { "check" } else { "plus" })))
        } else {
            v.push((Act::Main, if self.ctx.is_some() { "Assistir ao vivo" } else { "Configurar" }.into(), Some("play")));
            if self.vod() {
                v.push((Act::Vod, "Filmes e séries".into(), Some("list")))
            }
        }
        v
    }
    fn shortcuts(&self) -> &'static [usize] {
        if self.vod() {
            &[1, 2, 3, 5]
        } else if self.ctx.is_some() {
            &[1, 6]
        } else {
            &[6]
        }
    }
    /// Prateleiras do Início: (é continuar assistindo, quantidade).
    fn rails(&self) -> Vec<(bool, usize)> {
        let h = &self.home;
        [(true, h.cw.len()), (false, h.wl.len())].into_iter().filter(|x| x.1 > 0).collect()
    }
    fn first(&self) -> usize {
        match self.home.tab {
            5 => 1 + BLOCK_ROWS,
            4 => 1,
            _ => 2,
        }
    }
    /// Títulos por linha: na busca o teclado ocupa a esquerda.
    fn grid_w(&self) -> usize {
        if self.home.tab == 5 { 3 } else { 4 }
    }
    fn grid_n(&self) -> usize {
        if self.home.tab == 4 { self.home.wl.len() } else { self.home.items.len() }
    }
    /// Quantas colunas tem a linha; 0 se ela não existe.
    pub fn home_cols(&self, y: usize) -> usize {
        let h = &self.home;
        if y == 0 {
            return 7;
        }
        match h.tab {
            0 => match y {
                1 => self.acts().len(),
                _ => {
                    let r = self.rails();
                    if r.is_empty() && y == 2 { self.shortcuts().len() } else { r.get(y - 2).map_or(0, |x| x.1) }
                }
            },
            1 => match y {
                9 => 1,
                8 => 2 + !h.chans.is_empty() as usize,
                1..=7 => 2 * (y <= h.chans.len()) as usize,
                _ => 0,
            },
            6 => (y <= 3 + crate::update::AUTO_UPDATE_ENABLED as usize) as usize,
            t => {
                let f = self.first();
                if t == 5 && y < f {
                    block_cols(y - 1)
                } else if t != 4 && t != 5 && y == 1 {
                    4
                } else {
                    self.grid_n().saturating_sub((y - f) * self.grid_w()).min(self.grid_w())
                }
            }
        }
    }
    fn live_row(&self) -> usize {
        self.home.chan - window(self.home.chan, self.home.chans.len(), COUNT, 3) + 1
    }
    pub fn home_point(&mut self, r: usize, c: usize) -> bool {
        let start = window(self.home.chan, self.home.chans.len(), COUNT, 3);
        let h = &mut self.home;
        if let Some(d) = &mut h.drawer {
            if r < 100 {
                return false;
            }
            let n = (r - 100, c);
            let m = (d.cur, d.x) != n;
            (d.cur, d.x) = n;
            return m;
        }
        if r >= 100 {
            return false;
        }
        let m = (h.y, h.x) != (r, c);
        if h.tab == 1 && (1..8).contains(&r) && c == 0 {
            h.chan = start + r - 1;
            h.x = 0;
            // A linha acompanha o canal: a janela da lista se move com ele.
            h.y = h.chan - window(h.chan, h.chans.len(), COUNT, 3) + 1;
            self.home.epg_at = self.t + 0.35;
            return m;
        }
        (h.y, h.x) = (r, c);
        m
    }

    // ---- abrir seções ----
    pub fn open_tab(&mut self, i: usize) {
        self.dirty = true;
        if self.ctx.is_none() && i != 0 && i != 6 {
            self.say("Configure sua lista em Ajustes.");
            return;
        }
        if !self.vod() && matches!(i, 2 | 3 | 5) {
            self.say("Filmes e séries precisam de uma fonte Xtream. Veja em Ajustes.");
            return;
        }
        self.setup = None;
        let (cw, wl, cwi) = (std::mem::take(&mut self.home.cw), std::mem::take(&mut self.home.wl), std::mem::take(&mut self.home.cwi));
        let req = self.home.req + 1;
        self.home = Home { tab: i, x: matches!(i, 2 | 3) as usize, y: 1, cw, wl, cwi, req, mode: "all".into(), ..Default::default() };
        let era = self.era;
        match i {
            1 => {
                self.home.status = "Carregando canais…".into();
                let c = self.ctx.clone().unwrap();
                self.jobs.run(move || c.live(), move |a, r| {
                    if a.era != era || a.home.req != req {
                        return;
                    }
                    match r {
                        Ok(l) => a.got_live(l),
                        Err(e) => a.home.status = format!("Não foi possível carregar os canais. {e}"),
                    }
                })
            }
            2 | 3 => {
                self.home.status = "Carregando categorias…".into();
                let (c, k) = (self.ctx.clone().unwrap(), self.tab_kind());
                self.jobs.run(move || c.cats(k), move |a, r| {
                    if a.era != era || a.home.req != req {
                        return;
                    }
                    match r {
                        Ok(l) => {
                            a.home.cats = arrange(&a.st, k, &l);
                            if a.home.cats.is_empty() {
                                a.home.status = "Nenhuma categoria visível.".into()
                            } else {
                                a.load_cat(0.0)
                            }
                        }
                        Err(e) => a.home.status = format!("Não foi possível carregar. {e}"),
                    }
                })
            }
            4 => self.refresh(),
            5 => {
                self.home.status = "Carregando novidades…".into();
                let c = self.ctx.clone().unwrap();
                let c2 = c.clone();
                self.jobs.run(
                    move || {
                        let c3 = c2.clone();
                        let s = std::thread::spawn(move || c3.all(Kind::Series));
                        let m = c2.all(Kind::Movie);
                        let s = s.join().ok().and_then(|x| x.ok());
                        (m.is_ok() || s.is_some()).then(|| Arc::new(Index::new(m.unwrap_or_default(), s.unwrap_or_default())))
                    },
                    move |a, ix| {
                        if a.era == era && a.home.req == req {
                            if ix.is_none() {
                                a.home.status = "Não foi possível carregar os títulos.".into()
                            }
                            a.home.index = ix;
                            a.search()
                        }
                    },
                );
                let ext = self.ext.clone();
                self.jobs.run(
                    move || {
                        let ep = ext.as_ref().map_or("https://apis.justwatch.com/graphql".into(), |b| format!("{b}/graphql"));
                        let shared = std::path::Path::new("/media/developer/com.monsluma/streaming_novidades_cache.json");
                        search::releases(&c.st, &c.net, &ep, ext.is_none().then_some(shared))
                    },
                    move |a, l| {
                        if a.era == era && a.home.req == req {
                            a.home.releases = Some(l);
                            if a.home.query.is_empty() {
                                a.search()
                            }
                        }
                    },
                )
            }
            6 => self.open_setup(),
            _ => {}
        }
    }
    fn tab_kind(&self) -> Kind {
        if self.home.tab == 3 { Kind::Series } else { Kind::Movie }
    }
    fn load_cat(&mut self, wait: f64) {
        self.home.items = Default::default();
        self.home.status = "Carregando títulos…".into();
        self.home.req += 1;
        self.home.load_at = Some(self.t + wait)
    }
    fn got_live(&mut self, l: Live) {
        self.home.live = Some(Arc::new(l));
        self.home.status.clear();
        self.live_menu();
        let favs = self.home.live.as_ref().is_some_and(|l| !lib::fav_channels(&self.st, &l.chans).is_empty());
        self.set_live(if favs { "favs" } else { "all" }, false)
    }
    pub fn live_menu(&mut self) {
        let Some(l) = self.home.live.clone() else { return };
        let vis = arrange_plain(&self.st, &l.cats);
        let row = |id: String, name: &str| Row { id, name: name.into(), ..Default::default() };
        let mut m = vec![Row { star: true, ..row("favs".into(), "Favoritos") }];
        m.extend(lib::groups(&self.st).iter().map(|g| Row { sub: true, ..row(format!("group:{}", g.id), &g.name) }));
        for id in lib::fav_cats(&self.st, Kind::Live) {
            if let Some(c) = vis.iter().find(|c| c.id == id) {
                m.push(Row { sub: true, star: true, ..row(format!("star:{id}"), &c.name) })
            }
        }
        m.push(row("all".into(), "Todos os canais"));
        m.extend(vis.iter().map(|c| Row { cat: true, ..row(format!("cat:{}", c.id), &c.name) }));
        self.home.menu = m
    }
    pub fn channels(&self, mode: &str) -> Vec<usize> {
        let Some(l) = &self.home.live else { return vec![] };
        let hid: HashSet<String> = self.st.get("iptv_hidden_cats_live").iter().filter_map(|v| v.as_array()).flatten().map(crate::util::text).collect();
        match mode.split_once(':') {
            None if mode == "favs" => lib::fav_channels(&self.st, &l.chans),
            Some(("group", g)) => lib::group_channels(&self.st, g, &l.chans),
            Some((_, c)) => (0..l.chans.len()).filter(|i| l.chans[*i].cat == c).collect(),
            _ => (0..l.chans.len()).filter(|i| !hid.contains(&l.chans[*i].cat)).collect(),
        }
    }
    pub fn set_live(&mut self, mode: &str, keep: bool) {
        let v = self.channels(mode);
        let h = &mut self.home;
        h.mode = mode.into();
        h.drawer = None;
        h.chan = if keep { h.chan.min(v.len().saturating_sub(1)) } else { 0 };
        h.status = if !v.is_empty() {
            ""
        } else if mode == "favs" {
            "Sem favoritos. Use o menu para escolher Todos os canais."
        } else {
            "Nenhum canal disponível."
        }
        .into();
        let none = v.is_empty();
        h.chans = v;
        h.epg_at = self.t + 0.35;
        if !keep || none {
            (self.home.y, self.home.x) = (if none { 9 } else { 1 }, 0)
        } else if (1..8).contains(&self.home.y) {
            self.home.y = self.live_row()
        }
    }
    pub fn cur_chan(&self) -> Option<&Chan> {
        self.home.live.as_ref()?.chans.get(*self.home.chans.get(self.home.chan)?)
    }
    fn search(&mut self) {
        self.home.find += 1;
        let Some(ix) = self.home.index.clone() else { return };
        let (id, era, q) = (self.home.find, self.era, self.home.query.clone());
        let rel = if q.is_empty() {
            match &self.home.releases {
                Some(r) => r.clone(),
                None => {
                    self.home.items = Default::default();
                    self.home.status = "Carregando novidades…".into();
                    return;
                }
            }
        } else {
            vec![]
        };
        self.jobs.run(
            move || if q.is_empty() { search::weekly_match(&ix, &rel) } else { ix.find(&q, 120) },
            move |a, l| {
                // Uma busca mais nova já foi feita: esta resposta não vale mais.
                if a.era != era || a.home.find != id || a.home.tab != 5 {
                    return;
                }
                a.home.status = if !l.is_empty() {
                    ""
                } else if a.home.query.is_empty() {
                    "Novidades indisponíveis. Digite um título para buscar."
                } else {
                    "Nenhum título encontrado."
                }
                .into();
                a.home.items = Arc::new(l);
                if a.home.y >= a.first() {
                    match a.home_cols(a.home.y) {
                        0 => (a.home.y, a.home.x) = (1, 0),
                        n => a.home.x = a.home.x.min(n - 1),
                    }
                }
            },
        )
    }
    pub fn home_tick(&mut self) {
        let t = self.t;
        if self.home.load_at.is_some_and(|x| t >= x) && self.player.is_none() {
            self.home.load_at = None;
            let (Some(c), Some(cat)) = (self.ctx.clone(), self.home.cats.get(self.home.cat).map(|c| c.id.clone())) else { return };
            let (k, req, era) = (self.tab_kind(), self.home.req, self.era);
            self.jobs.run(move || c.content(k, &cat), move |a, r| {
                if a.era != era || a.home.req != req {
                    return;
                }
                match r {
                    Ok(l) => {
                        a.home.status = if l.is_empty() { "Categoria vazia. Escolha outra acima.".into() } else { String::new() };
                        a.home.items = Arc::new(l);
                        if a.home.y >= 2 && a.home_cols(a.home.y) == 0 && a.home.drawer.is_none() {
                            (a.home.y, a.home.x) = (1, 1)
                        }
                    }
                    Err(e) => {
                        a.home.status = format!("Não foi possível carregar. {e}");
                        (a.home.y, a.home.x) = (1, 1)
                    }
                }
            })
        }
        if self.home.tab == 1 && self.pages.is_empty() && self.player.is_none() && self.home.epg_at > 0.0 && t >= self.home.epg_at {
            self.home.epg_at = 0.0;
            if let Some(c) = self.cur_chan().cloned() {
                self.ask_epg(&c, false)
            }
        }
        if self.home.tab == 1 && self.home.epg_at == 0.0 && self.pages.is_empty() && self.player.is_none() {
            self.ask_banner()
        }
        // O servidor do celular só existe com a tela de Ajustes aberta.
        if self.home.tab == 6 && self.setup.is_none() && !self.hidden && self.pages.is_empty() && self.player.is_none() {
            self.open_setup()
        }
    }

    /// Nomes a procurar para o canal em foco: o programa no ar e, marcada, a série do canal.
    fn banner_names(&self) -> Vec<(String, bool)> {
        let Some(c) = self.cur_chan() else { return vec![] };
        let g = self.epg_of(&c.id);
        let on = g.as_ref().and_then(|g| epg::now_next(g, now()).0).map(|p| p.title.clone()).filter(|n| !n.is_empty());
        let cat = self.home.live.as_ref().and_then(|l| l.cats.iter().find(|x| x.id == c.cat)).map_or("", |x| x.name.as_str());
        on.into_iter().map(|n| (n, false)).chain(crate::banner::show_names(&c.name, cat).into_iter().map(|n| (n, true))).collect()
    }
    fn banner_key(n: &[(String, bool)]) -> String {
        n.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join("|")
    }
    fn ask_banner(&mut self) {
        let n = self.banner_names();
        let k = Self::banner_key(&n);
        let Some(c) = self.ctx.clone().filter(|_| !n.is_empty() && !self.banners.contains_key(&k)) else { return };
        if self.banners.len() > 300 {
            self.banners.clear()
        }
        self.banners.insert(k.clone(), None);
        let (era, ep) = (self.era, self.ext.as_ref().map_or("https://apis.justwatch.com/graphql".into(), |b| format!("{b}/graphql")));
        self.jobs.run(move || crate::banner::find(&c, &ep, &n), move |a, u| {
            if a.era == era {
                a.banners.insert(k, Some(u));
                a.dirty = true
            }
        })
    }
    /// Imagem do painel. Endereço vazio enquanto procura.
    fn live_art(&self) -> (String, Art) {
        let logo = || {
            let Some(c) = self.cur_chan() else { return Default::default() };
            let u = crate::banner::official(&c.name);
            if !u.is_empty() && !self.imgs.failed(&u, Size::Banner) {
                return (u, Art::Official);
            }
            (self.ctx.as_ref().map_or(String::new(), |x| x.cfg.abs(&c.icon)), Art::Icon)
        };
        let n = self.banner_names();
        if n.is_empty() {
            return logo();
        }
        match self.banners.get(&Self::banner_key(&n)) {
            Some(Some(u)) if u.is_empty() || self.imgs.failed(u, Size::Wide) => logo(),
            Some(Some(u)) => (u.clone(), Art::Wide),
            _ => Default::default(),
        }
    }

    // ---- programação ----
    pub fn epg_of(&self, id: &str) -> Option<Guide> {
        self.epg.map.get(id).map(|x| x.1.clone())
    }
    pub fn ask_epg(&mut self, c: &Chan, full: bool) {
        let Some(ctx) = self.ctx.clone() else { return };
        let era = self.era;
        let xml = if !ctx.cfg.epg_url.is_empty() { ctx.cfg.epg_url.clone() } else { self.home.live.as_ref().map(|l| l.epg_url.clone()).unwrap_or_default() };
        if ctx.cfg.m3u || !xml.is_empty() {
            if let Some(x) = &self.epg.xml {
                if let Some(g) = x.of(c, ctx.cfg.epg_match != "name") {
                    self.epg.map.insert(c.id.clone(), (self.t, g));
                    self.dirty = true;
                    return;
                }
            } else if !xml.is_empty() && !self.epg.xml_asked {
                self.epg.xml_asked = true;
                let (ctx, c) = (ctx.clone(), c.clone());
                self.jobs.run(move || epg::load(&ctx, &xml), move |a, r| {
                    if let (Ok(x), true) = (r, a.era == era) {
                        a.epg.xml = Some(Arc::new(x));
                        a.ask_epg(&c, full)
                    }
                })
            }
            if ctx.cfg.m3u {
                return;
            }
        }
        let key = format!("{}{}", if full { "*" } else { "" }, c.id);
        // Vale por 10 minutos.
        if self.epg.map.get(&key).is_some_and(|x| self.t - x.0 < 600.0) || !self.epg.asked.insert(key.clone()) {
            return;
        }
        let id = c.id.clone();
        self.jobs.run(move || if full { epg::table(&ctx, &id) } else { epg::short(&ctx, &id) }, move |a, r| {
            if a.era == era {
                a.epg.asked.remove(&key);
                a.epg.map.insert(key, (a.t, Arc::new(r.unwrap_or_default())));
            }
        })
    }

    // ---- ajustes ----
    fn open_setup(&mut self) {
        if self.home.y == 0 && self.home.x != 6 {
            self.home.y = 1
        }
        self.home.x = 0;
        self.home.y = self.home.y.max(1);
        let post = self.jobs.poster();
        let r = setup::Server::start(self.st.clone(), self.net.clone(), move || {
            post(Box::new(|a: &mut App| {
                let (y, qr) = (a.home.y, a.home.qr.take());
                a.reload();
                a.home.tab = 6;
                (a.home.y, a.home.x, a.home.qr) = (y, 0, qr);
                a.check_login();
                a.say("Configuração recebida do celular.")
            }))
        });
        self.home.qr = r.as_ref().ok().and_then(|s| setup::qr(&s.url).map(|(n, m)| (s.url.clone(), n, m)));
        self.setup = Some(r);
        self.check_login();
        if crate::update::AUTO_UPDATE_ENABLED && self.ext.is_none() && self.home.update.is_none() && !self.home.update_busy {
            self.check_update();
        }
    }
    fn check_update(&mut self) {
        if !crate::update::AUTO_UPDATE_ENABLED || self.home.update_busy {
            return;
        }
        self.home.update_busy = true;
        self.home.update_msg = Some("Verificando…".into());
        let net = self.net.clone();
        let ver = self.version;
        self.jobs.run(
            move || crate::update::check(&net, crate::update::FEED, ver),
            move |a, res| {
                a.home.update_busy = false;
                match res {
                    Ok(Some(rel)) => {
                        a.home.update_msg = None;
                        a.home.update = Some(rel);
                    }
                    Ok(None) => {
                        a.home.update = None;
                        a.home.update_msg = Some("Atualizado".into());
                    }
                    Err(e) => a.home.update_msg = Some(e),
                }
            },
        );
    }
    fn install_update(&mut self, rel: crate::update::Release) {
        if !crate::update::AUTO_UPDATE_ENABLED || self.home.update_busy {
            return;
        }
        self.home.update_busy = true;
        self.home.update_msg = Some(format!("Baixando {}…", rel.version));
        let net = self.net.clone();
        self.jobs.run(
            move || crate::update::install(&net, &rel),
            move |a, res| {
                a.home.update_busy = false;
                match res {
                    Ok(msg) => {
                        a.home.update_msg = Some(msg.clone());
                        a.say(&msg);
                    }
                    Err(e) => {
                        a.home.update_msg = Some(e.clone());
                        a.say(&e);
                    }
                }
            },
        );
    }
    /// Situação da lista atual, em uma linha.
    fn check_login(&mut self) {
        self.home.login = None;
        let Some(c) = self.ctx.clone().filter(|c| !c.cfg.m3u) else { return };
        let era = self.era;
        self.jobs.run(
            move || match crate::config::login(&c.net, &c.cfg) {
                Ok((_, v)) => {
                    let u = v.get("user_info").cloned().unwrap_or_default();
                    let e = u.n("exp_date") as i64;
                    let t = crate::util::local(e);
                    format!("Conectada{}", if e > 0 { format!(" · válida até {:02}/{:02}/{}", t.d, t.mo, t.y) } else { String::new() })
                }
                Err(e) => e,
            },
            move |a, s| {
                if a.era == era {
                    a.home.login = Some(s)
                }
            },
        )
    }

    // ---- teclas ----
    pub fn home_key(&mut self, k: Key) {
        if self.home.drawer.is_some() {
            return self.drawer_key(k);
        }
        let (tab, y, x) = (self.home.tab, self.home.y, self.home.x);
        match k {
            Key::Back => {
                if tab > 0 {
                    self.setup = None;
                    self.home.tab = 0;
                    self.home.drawer = None;
                    self.home.req += 1;
                    self.home.load_at = None;
                    (self.home.y, self.home.x) = (1, 0);
                    self.refresh()
                } else if y != 1 {
                    (self.home.y, self.home.x) = (1, 0)
                } else {
                    self.exit()
                }
            }
            Key::Ok | Key::Play | Key::Toggle => self.home_ok(),
            Key::Left | Key::Right if tab == 6 && y == 3 => self.next_format(if k == Key::Left { 2 } else { 1 }),
            Key::Left if tab == 1 && (1..8).contains(&y) && x == 0 => self.open_drawer(),
            Key::Left if tab == 5 && y >= self.first() && x == 0 => {
                // Volta à tecla que está na altura do título.
                let seen = (y - self.first()).min(FOUND - 1);
                (self.home.y, self.home.x) = (2 + 2 * seen, 5)
            }
            Key::Right if tab == 5 && (1..self.first()).contains(&y) && x + 1 == self.home_cols(y) => {
                let n = self.grid_n();
                if n > 0 {
                    let row = ((y - 1) * FOUND / BLOCK_ROWS).min((n - 1) / self.grid_w());
                    (self.home.y, self.home.x) = (self.first() + row, 0)
                }
            }
            Key::Left => self.home.x = x.saturating_sub(1),
            Key::Right => self.home.x = (x + 1).min(self.home_cols(y).max(1) - 1),
            Key::Up | Key::Down => self.vertical(k == Key::Down),
            Key::ChUp | Key::ChDown if tab == 1 && !self.home.chans.is_empty() => {
                let n = self.home.chans.len();
                let c = self.home.chan;
                self.home.chan = if k == Key::ChUp { c.saturating_sub(COUNT) } else { (c + COUNT).min(n - 1) };
                (self.home.y, self.home.x) = (self.live_row(), 0);
                self.home.epg_at = self.t + 0.35
            }
            Key::Digit(n) if tab == 5 => {
                self.home.query.push((b'0' + n) as char);
                self.search()
            }
            Key::Red if tab == 1 => self.toggle_chan_fav(),
            Key::Blue if tab == 1 => self.open_multi(),
            Key::Yellow => self.play_random_fav(),
            _ => {}
        }
    }
    fn vertical(&mut self, down: bool) {
        let (tab, y, x) = (self.home.tab, self.home.y, self.home.x);
        let set = |a: &mut App, y, x| (a.home.y, a.home.x) = (y, x);
        if tab == 1 {
            let n = self.home.chans.len();
            match (y, down) {
                (0, true) => set(self, 9, 0),
                (0, false) => {}
                (9, false) => set(self, 0, 1),
                (9, true) => {
                    if n > 0 {
                        let r = self.live_row();
                        set(self, r, 0)
                    } else {
                        set(self, 8, 0)
                    }
                }
                (8, false) => {
                    let r = if n > 0 { self.live_row() } else { 9 };
                    set(self, r, 0)
                }
                (8, true) => {}
                (_, true) if x == 1 || self.home.chan + 1 >= n => set(self, 8, 0),
                (_, false) if self.home.chan == 0 => set(self, 9, 0),
                _ => {
                    if down { self.home.chan += 1 } else { self.home.chan -= 1 }
                    self.home.y = self.live_row();
                    self.home.epg_at = self.t + 0.35
                }
            }
            return;
        }
        if y == 0 && !down {
            return;
        }
        // Na busca, teclado e títulos ficam lado a lado: de um não se desce para o outro.
        if tab == 5 && y == BLOCK_ROWS && down {
            return;
        }
        let next = if down {
            y + 1
        } else if tab == 5 && y == self.first() {
            0
        } else {
            y - 1
        };
        let n = self.home_cols(next);
        if n == 0 {
            return;
        }
        let x = if tab == 0 {
            0
        } else if next == 0 {
            tab
        } else if matches!(tab, 2 | 3) {
            if y == 0 {
                1
            } else if y == 1 && down {
                0
            } else {
                x
            }
        } else if y == 0 {
            0
        } else if tab == 5 && next == BLOCK_ROWS {
            x / 2
        } else if tab == 5 && y == BLOCK_ROWS {
            x * 2
        } else {
            x
        };
        set(self, next, x.min(n - 1))
    }
    fn home_ok(&mut self) {
        let (tab, y, x) = (self.home.tab, self.home.y, self.home.x);
        if y == 0 {
            return self.open_tab(x);
        }
        match tab {
            0 if y == 1 => match self.acts().get(x).map(|a| a.0) {
                Some(Act::Main) => {
                    if let Some(e) = self.home.cw.first().cloned() {
                        self.resume_entry(&e)
                    } else if let Some(i) = self.home.wl.first().cloned() {
                        self.open_detail(i, None)
                    } else {
                        self.open_tab(if self.ctx.is_some() { 1 } else { 6 })
                    }
                }
                Some(Act::Info) => self.open_entry(0),
                Some(Act::List) => {
                    if let Some(i) = self.home.cwi.first().or(self.home.wl.first()).cloned() {
                        self.toggle_list(&i)
                    }
                }
                Some(Act::Vod) => self.open_tab(2),
                None => {}
            },
            0 => match self.rails().get(y - 2) {
                Some((true, _)) => {
                    if let Some(e) = self.home.cw.get(x).cloned() {
                        self.resume_entry(&e)
                    }
                }
                Some(_) => {
                    if let Some(i) = self.home.wl.get(x).cloned() {
                        self.open_detail(i, None)
                    }
                }
                None => {
                    if let Some(i) = self.shortcuts().get(x) {
                        self.open_tab(*i)
                    }
                }
            },
            1 => match (y, x) {
                (9, _) => self.open_drawer(),
                (8, 0) => self.open_guide(),
                (8, 1) => self.open_replay(),
                (8, _) => self.toggle_chan_fav(),
                _ => {
                    if let Some(l) = self.home.live.clone() {
                        let list: Vec<Chan> = self.home.chans.iter().map(|i| l.chans[*i].clone()).collect();
                        self.play_live(list, self.home.chan)
                    }
                }
            },
            6 => match y {
                1 => crate::skip::set_pref(&self.st, "autoNext", !crate::skip::pref(&self.st, "autoNext")),
                2 => self.st.set("session_pt", json!(!self.st.get("session_pt").is_some_and(|v| *v == json!(true)))),
                3 => self.next_format(1),
                4 if crate::update::AUTO_UPDATE_ENABLED => {
                    if let Some(rel) = self.home.update.clone() {
                        self.install_update(rel);
                    } else {
                        self.check_update();
                    }
                }
                _ => {}
            },
            2 | 3 if y == 1 => match x {
                0 => self.shift_cat(false),
                2 => self.shift_cat(true),
                _ => self.open_drawer(),
            },
            5 if y < self.first() => {
                block_type(&mut self.home.query, y - 1, x);
                self.search()
            }
            _ => {
                let i = (y - self.first()) * self.grid_w() + x;
                let it = if tab == 4 { self.home.wl.get(i) } else { self.home.items.get(i) }.cloned();
                if let Some(it) = it {
                    self.open_detail(it, None)
                }
            }
        }
    }
    fn next_format(&mut self, d: usize) {
        let i = (setup::format(&self.st) + d) % setup::FORMATS.len();
        self.st.set("iptv_default_player", json!(setup::FORMATS[i].0))
    }
    fn shift_cat(&mut self, fwd: bool) {
        let n = self.home.cats.len();
        if n > 0 {
            self.home.cat = (self.home.cat + if fwd { 1 } else { n - 1 }) % n;
            self.load_cat(0.12)
        }
    }
    pub fn toggle_list(&mut self, i: &Item) {
        let on = lib::toggle_list(&self.st, i);
        self.sync.record_list(&self.st, i, on);
        self.next_sync_soon();
        self.refresh();
        self.say(if on { "Adicionado à Minha lista" } else { "Removido da Minha lista" })
    }
    fn toggle_chan_fav(&mut self) {
        let Some(id) = self.cur_chan().map(|c| c.id.clone()) else { return };
        let on = lib::toggle_fav(&self.st, &id);
        self.live_menu();
        let m = self.home.mode.clone();
        self.set_live(&m, true);
        self.say(if on { "Canal adicionado aos favoritos" } else { "Canal removido dos favoritos" })
    }
    /// Abre os detalhes de um item de Continuar assistindo já no episódio.
    fn open_entry(&mut self, i: usize) {
        if let (Some(e), Some(it)) = (self.home.cw.get(i), self.home.cwi.get(i).cloned()) {
            let at = (e.n("season") > 0.0).then_some((e.n("season") as i64, e.n("episode") as i64));
            self.open_detail(it, at)
        }
    }

    // ---- painel lateral ----
    fn open_drawer(&mut self) {
        let opener = self.home.x;
        let cur = if self.home.tab == 1 {
            if self.home.live.is_none() {
                return self.say("Aguarde o carregamento dos canais.");
            }
            self.live_menu();
            self.home.menu.iter().position(|m| m.id == self.home.mode).unwrap_or(0)
        } else {
            if self.home.cats.is_empty() {
                let s = self.home.status.clone();
                return self.say(if s.is_empty() { "Nenhuma categoria disponível.".into() } else { s });
            }
            let fav = lib::fav_cats(&self.st, self.tab_kind());
            let mut m: Vec<Row> = self.home.cats.iter().enumerate().map(|(ix, c)| Row { id: c.id.clone(), name: c.name.clone(), star: fav.contains(&c.id), ix, ..Default::default() }).collect();
            m.sort_by_key(|r| (!r.star, r.ix));
            self.home.menu = m;
            self.home.menu.iter().position(|m| m.ix == self.home.cat).unwrap_or(0)
        };
        self.home.drawer = Some(Drawer { cur, x: 0, opener })
    }
    fn drawer_key(&mut self, k: Key) {
        let live = self.home.tab == 1;
        let n = self.home.menu.len();
        let Some(d) = &mut self.home.drawer else { return };
        match k {
            Key::Up => d.cur = d.cur.saturating_sub(1),
            Key::Down => d.cur = (d.cur + 1).min(n.max(1) - 1),
            Key::ChUp => d.cur = d.cur.saturating_sub(9),
            Key::ChDown => d.cur = (d.cur + 9).min(n.max(1) - 1),
            Key::Left if !live => d.x = 0,
            Key::Right if !live => d.x = 1,
            Key::Right | Key::Back => self.close_drawer(),
            Key::Red if live => {
                // Botão vermelho marca a categoria inteira como favorita.
                let m = self.home.menu[d.cur].clone();
                if let Some((_, id)) = m.id.split_once(':').filter(|x| x.0 != "group") {
                    let on = lib::toggle_fav_cat(&self.st, Kind::Live, id);
                    self.live_menu();
                    let i = self.home.menu.iter().position(|r| r.id.ends_with(&format!(":{id}"))).unwrap_or(0);
                    if let Some(d) = &mut self.home.drawer {
                        d.cur = i
                    }
                    self.say(if on { "Categoria favoritada" } else { "Categoria removida dos favoritos" })
                }
            }
            Key::Ok => {
                let (m, star) = (self.home.menu[d.cur].clone(), d.x == 1);
                if live {
                    self.set_live(&m.id, false)
                } else if star {
                    self.home.menu[d.cur].star = lib::toggle_fav_cat(&self.st, if self.home.tab == 3 { Kind::Series } else { Kind::Movie }, &m.id)
                } else {
                    self.home.drawer = None;
                    self.home.cat = m.ix;
                    (self.home.y, self.home.x) = (2, 0);
                    self.load_cat(0.0)
                }
            }
            _ => {}
        }
    }
    fn close_drawer(&mut self) {
        let Some(d) = self.home.drawer.take() else { return };
        if self.home.tab == 1 {
            self.home.x = 0;
            self.home.y = if self.home.chans.is_empty() { 9 } else { self.live_row() }
        } else {
            (self.home.y, self.home.x) = (1, d.opener)
        }
    }

    // ---- desenho ----
    pub fn draw_home(&mut self, d: &mut Dl) {
        d.rect(SCREEN, 0.0, BG);
        match self.home.tab {
            0 => self.draw_start(d),
            _ => self.draw_panel(d),
        }
        self.draw_header(d);
        if self.home.drawer.is_some() {
            self.draw_drawer(d)
        }
    }
    fn draw_header(&mut self, d: &mut Dl) {
        let h = &self.home;
        let browse = h.y == 0 && h.drawer.is_none();
        d.icon("logo", 101.0, 55.0, 45.0, PINK);
        d.icon("logoin", 101.0, 55.0, 45.0, WHITE);
        let w = d.styled("LG", 130.0, 55.0, 36.0, W::B, WHITE, A::L, 200.0, -1.6, 0.0);
        d.styled("IPTV", 130.0 + w, 55.0, 36.0, W::B, PINK, A::L, 200.0, -1.6, 0.0);
        let mut x = 321.0;
        for (i, n) in NAMES.iter().enumerate() {
            let on = browse && h.x == i;
            let c = if on || !browse && i == h.tab {
                WHITE
            } else if browse {
                0xacb4c6ff
            } else {
                0xd9dde5ff
            };
            let b = if i < 5 {
                let w = d.text(n, x, 55.0, 21.0, W::M, c, A::L, 300.0);
                let b = r(x, 29.0, w, 52.0);
                x += w + 34.0;
                b
            } else {
                let b = r(if i == 5 { 1306.0 } else { 1386.0 }, 29.0, 46.0, 52.0);
                d.icon(if i == 5 { "search" } else { "gear" }, b.x + 23.0, 55.0, 26.0, c);
                b
            };
            if on {
                d.rect(r(b.x, b.bottom() - 5.0, b.w, 5.0), 2.5, PINK)
            } else if !browse && i == h.tab {
                d.rect(r(b.x + b.w / 2.0 - 14.0, b.bottom() - 4.0, 28.0, 4.0), 2.0, PINK)
            }
            if h.drawer.is_none() {
                d.hit(b.grow(8.0), 0, i)
            }
        }
        d.text(&hm(now()), 1524.0, 55.0, 22.0, W::M, WHITE, A::R, 120.0);
    }
    fn draw_start(&mut self, d: &mut Dl) {
        let e = self.home.cw.first().cloned();
        let f = self.home.cwi.first().or(self.home.wl.first()).cloned();
        let mut scene = f.as_ref().and_then(|i| self.scenes.get(&i.key()).cloned());
        if let Some(i) = &f {
            let old = scene.as_ref().is_none_or(|s| now_ms() - s.ts > if s.wide.is_empty() { 900_000 } else { 86_400_000 });
            if old && self.vod() && (i.kind == Kind::Series || e.as_ref().is_none_or(|e| e.s("type") != "episode")) {
                self.ask_info(i)
            }
            // Enquanto a imagem panorâmica é procurada, a capa vertical não aparece.
            if scene.is_none() && matches!(self.info.get(&i.key()), Some(None)) {
                scene = Some(crate::app::Scene { poster: i.icon.clone(), ..Default::default() })
            }
        }
        let mut art = false;
        if let Some(s) = &scene {
            for u in [&s.wide, &s.poster] {
                match self.imgs.get(u, Size::Wide) {
                    Ok(t) if t.1 >= t.2 => {
                        d.cover(r(0.0, 0.0, 1600.0, 744.0), 0.0, t, 0.34, WHITE);
                        art = true;
                        break;
                    }
                    Ok(t) => {
                        let w = 744.0 * t.1 / t.2;
                        d.cover(r((1600.0 - w) * 0.85, 0.0, w, 744.0), 0.0, t, 0.0, WHITE);
                        art = true;
                        break;
                    }
                    Err(false) => break,
                    Err(true) => {}
                }
            }
        }
        if !art {
            d.hgrad(r(500.0, 0.0, 800.0, 744.0), BG, 0x1d2c3dff);
            d.hgrad(r(1300.0, 0.0, 300.0, 744.0), 0x1d2c3dff, 0x162130ff)
        }
        veil(d);
        // destaque
        let name = match (&e, &f) {
            (Some(e), _) => title(e),
            (_, Some(i)) => i.name.clone(),
            _ => if self.ctx.is_some() { "Ao vivo" } else { "LGIPTV" }.into(),
        };
        let mut kind = match &f {
            Some(i) if i.kind == Kind::Series => "Série".to_string(),
            Some(_) => "Filme".into(),
            _ => "Sessão".into(),
        };
        if let Some(e) = e.as_ref().filter(|e| e.n("season") > 0.0 && e.n("episode") > 0.0) {
            kind += &format!(" · Temporada {} · Episódio {}", e.n("season"), e.n("episode"))
        }
        let plot = match (&scene, &f) {
            (Some(s), _) => s.plot.clone(),
            (_, Some(_)) => String::new(),
            _ => if self.ctx.is_some() { "Escolha um canal e veja a programação de agora e a seguir." } else { "Configure sua fonte para acessar canais, filmes e séries." }.into(),
        };
        if let Some(g) = scene.as_ref().map(|s| s.genre.clone()).filter(|g| !g.is_empty()) {
            kind += &format!("  ·  {g}")
        }
        let pirate = name.eq_ignore_ascii_case("one piece");
        let size = if pirate {
            106.0
        } else if name.chars().count() > 20 {
            64.0
        } else {
            87.0
        };
        let lh = size * 1.04;
        let ls = -size * 0.026;
        let lines = if pirate { vec!["ONE PIECE".to_string()] } else { d.f.wrap(&name, size, W::B, ls, 760.0, 2) };
        let syn = d.f.wrap(&plot, 23.0, W::R, 0.0, 627.0, 2);
        let hh = 29.0 + 16.0 + lh * lines.len() as f32 + 20.0 + 33.4 * syn.len() as f32 + 26.0 + 64.0 + 45.0;
        let mut y = (555.0 - hh).min(150.0);
        d.text(&kind, 80.0, y + 14.0, 21.0, W::M, 0xedf0f7ff, A::L, 900.0);
        y += 45.0;
        for l in &lines {
            d.styled(l, 80.0 - size * 0.04, y + lh / 2.0, size, W::B, WHITE, A::L, 780.0, if pirate { -4.0 } else { ls }, if pirate { 0.2 } else { 0.0 });
            y += lh
        }
        y += 20.0;
        for l in &syn {
            d.text(l, 80.0, y + 16.7, 23.0, W::R, 0xe1e5ecff, A::L, 700.0);
            y += 33.4
        }
        y += 26.0;
        let mut x = 80.0;
        for (i, (_, label, ic)) in self.acts().into_iter().enumerate() {
            let on = self.home.y == 1 && self.home.x == i;
            let a = if label.is_empty() { r(x, y, 64.0, 64.0) } else { r(x, y, btn_w(d, &label, true), 64.0) };
            if label.is_empty() { circle(d, a, ic.unwrap_or("plus"), on) } else { btn(d, a, &label, ic, on, if i == 0 { Look::Main } else { Look::Plain }) }
            d.hit(a, 1, i);
            x += a.w + 18.0
        }
        if let Some(e) = &e {
            let mut x = 80.0;
            if e.n("dur") > 0.0 {
                meter(d, r(80.0, y + 95.0, 190.0, 5.0), e.n("pos") / e.n("dur"));
                x = 285.0
            }
            d.text(&left(e), x, y + 97.0, 19.0, W::R, 0xdae0ebff, A::L, 400.0);
        }
        // prateleiras
        let rails = self.rails();
        if rails.is_empty() {
            d.text("Acesso rápido", 80.0, 608.0, 30.0, W::B, WHITE, A::L, 600.0);
            for (j, i) in self.shortcuts().iter().enumerate() {
                let a = r(80.0 + 358.0 * j as f32, 648.0, 336.0, 188.0);
                let on = self.home.y == 2 && self.home.x == j;
                if on {
                    d.ring(a, 14.0, 4.0, 4.0)
                }
                d.vgrad(a, 14.0, 0x223249ff, 0x171f31ff);
                d.icon(match i { 1 => "signal", 6 => "gear", _ => "play" }, a.x + 49.0, a.y + 88.0, 42.0, 0xff668aff);
                d.text(NAMES[*i], a.x + 28.0, a.y + 143.0, 28.0, W::M, WHITE, A::L, 280.0);
                d.hit(a, 2, j)
            }
        }
        let shift = if self.home.y == 3 { 275.0 } else { 0.0 };
        for (n, (cw, len)) in rails.into_iter().enumerate() {
            let row = n + 2;
            if shift > 0.0 && n == 0 {
                continue;
            }
            let top = 590.0 + 275.0 * n as f32 - shift;
            let pos = if self.home.y == row { self.home.x } else { 0 };
            d.text(if cw { "Continuar assistindo" } else { "Minha lista" }, 80.0, top + 18.0, 30.0, W::B, WHITE, A::L, 700.0);
            d.text(&format!("{} / {len}", pos + 1), 1520.0, top + 18.0, 19.0, W::R, 0xadb5c4ff, A::R, 200.0);
            let off = pos.saturating_sub(3);
            // Cartões vizinhos ficam prontos antes de aparecer.
            for j in off.saturating_sub(1)..(off + 6).min(len) {
                let it = if cw { self.home.cwi[j].clone() } else { self.home.wl[j].clone() };
                let t = self.cover_of(&it, true);
                if j < off || j > off + 4 {
                    continue;
                }
                let a = r(80.0 + 358.0 * (j - off) as f32, top + 58.0, 336.0, 188.0);
                let on = self.home.y == row && self.home.x == j;
                let e = cw.then(|| &self.home.cw[j]);
                let sub = match e {
                    Some(e) => [what(e), left(e)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
                    None => if it.kind == Kind::Series { "Série" } else { "Filme" }.into(),
                };
                tile(d, a, &it.name, &sub, t, on);
                if let Some(e) = e {
                    d.bordered(r(a.x + 15.0, a.y + 15.0, 38.0, 38.0), 19.0, 0x10141ce0, 1.0, 0x6d7075ff);
                    d.icon("play", a.x + 35.0, a.y + 34.0, 17.0, WHITE);
                    if e.n("dur") > 0.0 {
                        meter(d, r(a.x + 16.0, a.bottom() - 5.0, 304.0, 5.0), e.n("pos") / e.n("dur"))
                    }
                }
                d.hit(a, row, j)
            }
        }
    }
    fn draw_panel(&mut self, d: &mut Dl) {
        let tab = self.home.tab;
        // No Ao vivo, a imagem do canal aparece bem fraca atrás da página.
        if tab == 1 {
            let (u, art) = self.live_art();
            // Logotipo oficial ampliado para a tela toda viraria uma mancha de cor.
            if art != Art::Official
                && let Ok(t) = self.imgs.get(&u, if art == Art::Wide { Size::Wide } else { Size::Banner })
            {
                d.cover(r(0.0, 0.0, 1600.0, 744.0), 0.0, t, 0.34, 0xffffff1c);
                veil(d)
            }
        }
        if tab != 5 {
            d.text(NAMES[tab], 78.0, 164.0, 56.0, W::B, WHITE, A::L, 700.0);
        }
        let status = self.home.status.clone();
        match tab {
            1 => self.draw_live(d),
            6 => self.draw_settings(d),
            _ => {
                let first = self.first();
                if tab == 5 {
                    return self.draw_search(d);
                } else if tab != 4 {
                    self.draw_picker(d)
                }
                let n = self.grid_n();
                let off = (self.home.y + 1).saturating_sub(first + 3) * 4;
                // Uma linha a mais para baixo já começa a carregar.
                for j in off..(off + 16).min(n) {
                    let it = if tab == 4 { self.home.wl[j].clone() } else { self.home.items[j].clone() };
                    let t = self.cover_of(&it, tab == 4);
                    let k = j - off;
                    if k >= 12 {
                        continue;
                    }
                    let a = r(80.0 + 360.0 * (k % 4) as f32, 223.0 + 218.0 * (k / 4) as f32, 336.0, 188.0);
                    let on = self.home.drawer.is_none() && self.home.y == first + j / 4 && self.home.x == j % 4;
                    tile(d, a, &it.name, &kind_year(&it), t, on);
                    d.hit(a, first + j / 4, j % 4)
                }
                if tab == 4 && n == 0 {
                    d.text("Abra um título e selecione + para salvá-lo.", 80.0, 262.0, 22.0, W::R, DIM, A::L, 1200.0);
                }
                if !status.is_empty() {
                    d.text(&status, 80.0, 395.0, 22.0, W::R, DIM, A::L, 1440.0);
                }
            }
        }
        if tab == 1 && !status.is_empty() {
            d.text(&status, 80.0, 395.0, 22.0, W::R, DIM, A::L, 1440.0);
        }
    }
    /// Busca: o que foi digitado em cima, teclado à esquerda e títulos à direita, com a mesma altura.
    fn draw_search(&mut self, d: &mut Dl) {
        let (y, x, first, w) = (self.home.y, self.home.x, self.first(), self.grid_w());
        let q = self.home.query.clone();
        d.icon("search", 98.0, 166.0, 34.0, if q.is_empty() { DIM } else { WHITE });
        let (t, c) = if q.is_empty() { ("Qual título você quer assistir?", DIM) } else { (q.as_str(), WHITE) };
        let len = d.text(t, 136.0, 166.0, 42.0, W::M, c, A::L, 1360.0);
        if !q.is_empty() {
            d.rect(r(136.0 + len + 6.0, 145.0, 3.0, 42.0), 1.5, PINK)
        }
        d.rect(r(80.0, 206.0, 1440.0, 2.0), 0.0, 0xffffff2e);
        block_draw(d, 80.0, 235.0, 1, (1..first).contains(&y).then(|| (y - 1, x)));
        let n = self.grid_n();
        let head = if !self.home.status.is_empty() {
            self.home.status.clone()
        } else if n == 0 {
            String::new()
        } else if q.is_empty() {
            "Novidades da semana".into()
        } else {
            "Resultados".into()
        };
        d.text(&head, 600.0, 249.0, 24.0, W::B, WHITE, A::L, 920.0);
        let off = (y + 1).saturating_sub(first + FOUND) * w;
        for j in off..(off + w * (FOUND + 1)).min(n) {
            let it = self.home.items[j].clone();
            let t = self.cover_of(&it, false);
            let k = j - off;
            if k >= w * FOUND {
                continue;
            }
            let a = r(600.0 + 314.7 * (k % w) as f32, 279.0 + 186.7 * (k / w) as f32, 290.6, 162.6);
            tile(d, a, "", &kind_year(&it), t, y == first + j / w && x == j % w);
            // O ano já está na linha de baixo; nome comprido usa duas linhas.
            let name = it.name.strip_suffix(&format!(" ({})", it.year)).unwrap_or(&it.name);
            let two = d.tw(name, 24.0, W::B) > a.w - 36.0;
            d.para(name, a.x + 18.0, a.bottom() - if two { 88.0 } else { 60.0 }, 24.0, W::B, WHITE, a.w - 36.0, 2, 28.0);
            d.hit(a, first + j / w, j % w)
        }
    }
    fn draw_picker(&mut self, d: &mut Dl) {
        let name = self.home.cats.get(self.home.cat).map_or("Categorias".to_string(), |c| c.name.clone());
        let all = btn_w(d, "Todas as categorias", false);
        let mut x = 1520.0 - all - 12.0 - 14.0 * 3.0 - 65.0 * 2.0 - 465.0;
        for (i, (w, l, ic)) in [(65.0, "", Some("left")), (465.0, name.as_str(), None), (65.0, "", Some("right")), (all, "Todas as categorias", None)].into_iter().enumerate() {
            if i == 3 {
                x += 12.0
            }
            let a = r(x, 136.0, w, 64.0);
            btn(d, a, l, ic, self.home.drawer.is_none() && self.home.y == 1 && self.home.x == i, Look::Plain);
            d.hit(a, 1, i);
            x += w + 14.0
        }
    }
    fn draw_live(&mut self, d: &mut Dl) {
        let h = &self.home;
        let foc = |y: usize, x: usize| h.drawer.is_none() && h.y == y && h.x == x;
        let m = h.menu.iter().find(|m| m.id == h.mode);
        let label = m.map_or("Canais".to_string(), |m| m.name.clone());
        let w = btn_w(d, &label, true).min(850.0);
        let a = r(1520.0 - w, 138.0, w, 64.0);
        btn(d, a, &label, Some("left"), foc(9, 0), Look::Pink);
        d.hit(a, 9, 0);
        let start = window(h.chan, h.chans.len(), COUNT, 3);
        let live = h.live.clone();
        for j in 0..COUNT.min(h.chans.len()) {
            let i = start + j;
            let Some(c) = live.as_ref().and_then(|l| l.chans.get(h.chans[i])) else { continue };
            let a = r(80.0, 230.0 + 73.0 * j as f32, 420.0, 65.0);
            let on = foc(j + 1, 0);
            let col = line(d, a, on, i == h.chan);
            let nw = d.text(&format!("{:02}", i + 1), a.x + 19.0, a.mid(), 22.0, W::R, if on && i != h.chan { DARK } else { 0xcbd0dbff }, A::L, 80.0);
            let nx = a.x + 19.0 + nw.max(30.0) + 13.0;
            d.text(&c.name, nx, a.mid(), 22.0, W::B, col, A::L, a.right() - nx - 14.0);
            d.hit(a, j + 1, 0)
        }
        let n = h.chans.len();
        if let Some(c) = self.cur_chan().cloned() {
            let (u, art) = self.live_art();
            let b = r(550.0, 224.0, 970.0, 530.0);
            d.rect(b, 16.0, 0x151d2aff);
            // Panorâmica preenche o painel. Logotipo, como na referência: a imagem inteira ocupa o painel, sem limite de ampliação.
            if art == Art::Wide {
                if let Ok(t) = self.imgs.get(&u, Size::Wide) {
                    d.cover(b, 16.0, t, 0.25, WHITE);
                    // Fotos claras não podem apagar o texto.
                    d.rect(b, 16.0, 0x06090f4d)
                }
            } else if art == Art::Icon && let Ok(t) = self.imgs.get(&u, Size::Banner) {
                let k = (b.w / t.1).min(b.h / t.2);
                let (w, hh) = (t.1 * k, t.2 * k);
                d.contain(r(b.x + (b.w - w) / 2.0, b.y + (b.h - hh) / 2.0, w, hh), t, WHITE)
            }
            d.shade(b, 16.0, 0.0, 1.0, 0x06090f00, 0x06090ff5);
            // Logotipo oficial: perto do tamanho original, por cima do escurecimento e acima do texto.
            if art == Art::Official && let Ok(t) = self.imgs.get(&u, Size::Banner) {
                let q = r(b.x + 265.0, b.y + 36.0, 440.0, 180.0);
                let k = (q.w / t.1).min(q.h / t.2);
                let (w, hh) = (t.1 * k, t.2 * k);
                d.contain(r(q.x + (q.w - w) / 2.0, q.y + (q.h - hh) / 2.0, w, hh), t, WHITE)
            }
            let g = self.epg_of(&c.id);
            let t = now();
            let (cur, nx) = g.as_ref().map_or((None, None), |g| epg::now_next(g, t));
            let y = b.bottom() - 40.0;
            let f = self.home.drawer.is_none() && self.home.x == 1 && (1..8).contains(&self.home.y);
            let w = btn_w(d, "Assistir ao vivo", true);
            let a = r(590.0, y - 64.0, w, 64.0);
            btn(d, a, "Assistir ao vivo", Some("play"), f, Look::Main);
            d.hit(a, self.live_row(), 1);
            let next = match (nx, cur) {
                (Some(n), _) => format!("Em seguida · {} · {}", hm(n.start), n.title),
                (_, Some(_)) => String::new(),
                _ => "Programação indisponível".into(),
            };
            d.text(&next, 590.0, y - 102.0, 22.0, W::R, WHITE, A::L, 830.0);
            meter(d, r(590.0, y - 139.0, 890.0, 5.0), cur.map_or(0.0, |p| (t - p.start) as f64 / (p.stop - p.start).max(1) as f64));
            d.text(&cur.map_or(c.name.clone(), |p| p.title.clone()), 588.0, y - 202.0, 56.0, W::B, WHITE, A::L, 890.0);
            d.icon("dot", 595.0, y - 260.0, 18.0, 0xff527bff);
            d.styled(&if cur.is_some() { format!("AO VIVO  ·  {}", c.name.to_uppercase()) } else { "AO VIVO".into() }, 610.0, y - 260.0, 18.0, W::B, 0xff527bff, A::L, 860.0, 1.6, 0.0);
        }
        let mut x = 80.0;
        let fav = self.cur_chan().map(|c| lib::fav_ids(&self.st).contains(&c.id));
        let l = [("Guia completo", None), ("Replay", None), (if fav == Some(true) { "Remover dos favoritos" } else { "Adicionar aos favoritos" }, Some(if fav == Some(true) { "starfill" } else { "star" }))];
        for (i, (t, ic)) in l.into_iter().enumerate().take(2 + fav.is_some() as usize) {
            let a = r(x, 775.0, btn_w(d, t, ic.is_some()), 64.0);
            let on = self.home.drawer.is_none() && self.home.y == 8 && self.home.x == i;
            btn(d, a, t, ic, on, Look::Plain);
            d.hit(a, 8, i);
            x += a.w + 24.0
        }
        if n > 0 {
            d.text(&format!("{} / {n}", self.home.chan + 1), 1520.0, 807.0, 22.0, W::R, 0xd4d9e1ff, A::R, 300.0);
        }
    }
    fn draw_settings(&mut self, d: &mut Dl) {
        let on = |b: bool| if b { "Ativado" } else { "Desativado" }.to_string();
        let mut l = vec![
            ("Reproduzir o próximo episódio", on(crate::skip::pref(&self.st, "autoNext"))),
            ("Legendas em português", on(self.st.get("session_pt").is_some_and(|v| *v == json!(true)))),
            ("Formato da mídia", setup::FORMATS[setup::format(&self.st)].1.to_string()),
        ];
        if crate::update::AUTO_UPDATE_ENABLED {
            let upd = if self.home.update_busy {
                self.home.update_msg.clone().unwrap_or("Aguarde…".into())
            } else if let Some(rel) = &self.home.update {
                format!("Instalar {}", rel.version)
            } else {
                self.home.update_msg.clone().unwrap_or("Verificar agora".into())
            };
            l.push(("Atualização do app", upd));
        }
        let step = if l.len() > 3 { 84.0 } else { 90.0 };
        for (i, (t, v)) in l.iter().enumerate() {
            let a = r(80.0, 224.0 + step * i as f32, 760.0, 72.0);
            let f = self.home.y == i + 1;
            let c = line(d, a, f, false);
            d.text(t, a.x + 24.0, a.mid(), 22.0, W::M, c, A::L, 440.0);
            let vx = a.right() - 24.0 - if i == 2 { 34.0 } else { 0.0 };
            d.text(v, vx, a.mid(), 22.0, W::R, if f { DARK } else { 0xacb4c6ff }, A::R, 300.0);
            if i == 2 {
                d.icon("right", a.right() - 34.0, a.mid(), 22.0, if f { DARK } else { 0xacb4c6ff })
            }
            d.hit(a, i + 1, 0)
        }
        let info_y = 224.0 + step * l.len() as f32 + 12.0;
        d.para("Deixe o formato em Automático. Troque para MPEG-TS ou HLS só se os canais ao vivo não abrirem.", 104.0, info_y, 19.0, W::R, 0xacb4c6ff, 700.0, 2, 26.0);
        // lista atual e MonsServer
        let list_y = (info_y + 72.0).max(626.0);
        d.text("Sua lista", 80.0, list_y, 28.0, W::B, WHITE, A::L, 600.0);
        let (name, st) = match &self.ctx {
            None => ("Nenhuma lista configurada".to_string(), "Use o QR Code ao lado para adicionar a sua.".to_string()),
            Some(c) => {
                let n = crate::config::active(&self.st).map(|p| p.s("name")).filter(|n| !n.is_empty()).unwrap_or("Minha lista IPTV".into());
                (n, if c.cfg.m3u { "Lista M3U · canais ao vivo".into() } else { self.home.login.clone().unwrap_or("Verificando…".into()) })
            }
        };
        d.text(&name, 80.0, list_y + 42.0, 23.0, W::M, WHITE, A::L, 740.0);
        d.para(&st, 80.0, list_y + 74.0, 19.0, W::R, DIM, 740.0, 2, 26.0);
        d.text(&format!("MonsServer: {}", crate::sync::status(&self.st)), 80.0, 796.0, 19.0, W::R, 0xacb4c6ff, A::L, 740.0);
        d.text(&format!("Versão {}", self.version), 80.0, 836.0, 18.0, W::R, 0x7f899bff, A::L, 400.0);
        // celular
        let b = r(900.0, 135.0, 620.0, 700.0);
        d.bordered(b, 18.0, 0x101622ff, 1.0, 0x263244ff);
        let cx = b.x + b.w / 2.0;
        d.text("Configurar pelo celular", cx, 186.0, 32.0, W::B, WHITE, A::C, 560.0);
        d.text("Aponte a câmera e preencha sua lista IPTV", cx, 230.0, 21.0, W::R, DIM, A::C, 580.0);
        d.text("e o formato da mídia na página que abrir.", cx, 260.0, 21.0, W::R, DIM, A::C, 580.0);
        match (&self.setup, &self.home.qr) {
            (Some(Ok(s)), Some((_, n, m))) => {
                let q = r(cx - 190.0, 296.0, 380.0, 380.0);
                d.rect(q, 16.0, WHITE);
                // Módulos em pixels inteiros: a câmera lê melhor.
                let u = ((332.0 * d.scale) / *n as f32).floor() / d.scale;
                let o = (q.x + (380.0 - u * *n as f32) / 2.0, q.y + (380.0 - u * *n as f32) / 2.0);
                for y in 0..*n {
                    let mut x = 0;
                    while x < *n {
                        let s = x;
                        while x < *n && m[y * n + x] {
                            x += 1
                        }
                        if x > s {
                            d.rect(r(o.0 + u * s as f32, o.1 + u * y as f32, u * (x - s) as f32, u), 0.0, 0x000000ff)
                        }
                        x += 1
                    }
                }
                let url = s.url.trim_start_matches("http://").to_string();
                d.text("Ou digite no navegador:", cx, 706.0, 18.0, W::R, 0xacb4c6ff, A::C, 560.0);
                d.text(&url, cx, 736.0, 23.0, W::M, WHITE, A::C, 580.0);
                d.text("O celular precisa estar na mesma rede Wi-Fi da TV.", cx, 776.0, 18.0, W::R, 0xacb4c6ff, A::C, 580.0);
                d.text("A página fecha quando você sai desta tela.", cx, 802.0, 18.0, W::R, 0xacb4c6ff, A::C, 580.0);
            }
            (Some(Err(e)), _) => {
                d.para(e, b.x + 50.0, 440.0, 22.0, W::R, DIM, 520.0, 3, 32.0);
            }
            _ => {}
        }
    }
    fn draw_drawer(&mut self, d: &mut Dl) {
        let h = &self.home;
        let Some(w) = &h.drawer else { return };
        let live = h.tab == 1;
        let pw = if live { 560.0 } else { 690.0 };
        d.hits.clear();
        d.rect(r(pw, 0.0, 1600.0 - pw, 900.0), 0.0, 0x00040ab3);
        d.rect(r(0.0, 0.0, pw, 900.0), 0.0, 0x0c111cff);
        d.text(&if live { "Ao vivo".to_string() } else { format!("{} · Todas as categorias", NAMES[h.tab]) }, 42.0, 64.0, 30.0, W::B, WHITE, A::L, pw - 84.0);
        let n = h.menu.len();
        let start = window(w.cur, n, 9, 4);
        for j in 0..9.min(n) {
            let i = start + j;
            let m = &h.menu[i];
            let a = r(42.0, 113.0 + 79.0 * j as f32, pw - 84.0 - if live { 0.0 } else { 83.0 }, 67.0);
            let chosen = if live { m.id == h.mode } else { m.ix == h.cat };
            let on = i == w.cur;
            let c = line(d, a, on && w.x == 0, chosen);
            let mut x = a.x + if m.sub { 42.0 } else { 19.0 };
            if live && m.star {
                d.icon("starfill", x + 11.0, a.mid(), 22.0, c);
                x += 34.0
            }
            if m.cat {
                x += 13.0 + d.text("Categoria", x, a.mid(), 16.0, W::R, if on && !chosen { 0x972544ff } else { 0xff7194ff }, A::L, 100.0)
            }
            d.text(&m.name, x, a.mid(), if m.sub { 20.0 } else { 22.0 }, W::B, c, A::L, a.right() - x - 16.0);
            d.hit(a, 100 + i, 0);
            if !live {
                let s = r(a.right() + 18.0, a.y, 65.0, 67.0);
                let f = on && w.x == 1;
                line(d, s, f, false);
                d.icon(if m.star { "starfill" } else { "star" }, s.x + 32.5, s.mid(), 30.0, if f { if m.star { 0xc0164bff } else { DARK } } else if m.star { 0xff7194ff } else { WHITE });
                d.hit(s, 100 + i, 1)
            }
        }
        let foot = if live { "Vermelho: favoritar categoria  ·  Voltar para fechar" } else { "OK para escolher  ·  Voltar para fechar" };
        d.text(&format!("{} / {n}  ·  {foot}", w.cur + 1), 42.0, 855.0, 18.0, W::R, 0xd5dbe6ff, A::L, pw - 84.0);
    }
}

/// Categorias visíveis ao vivo, na ordem do servidor.
fn arrange_plain(st: &crate::store::Store, cats: &[Cat]) -> Vec<Cat> {
    let hid: HashSet<String> = st.get("iptv_hidden_cats_live").iter().filter_map(|v| v.as_array()).flatten().map(crate::util::text).collect();
    cats.iter().filter(|c| !hid.contains(&c.id)).cloned().collect()
}
pub fn veil(d: &mut Dl) {
    d.vgrad(r(0.0, 0.0, 1600.0, 207.0), 0.0, 0x05080ecc, 0x05080e00);
    d.hgrad(r(0.0, 0.0, 288.0, 900.0), 0x080b12ff, 0x080b12d9);
    d.hgrad(r(288.0, 0.0, 336.0, 900.0), 0x080b12d9, 0x080b12a6);
    d.hgrad(r(624.0, 0.0, 448.0, 900.0), 0x080b12a6, 0x080b1200);
    d.vgrad(r(0.0, 351.0, 1600.0, 279.0), 0.0, 0x080b1200, 0x080b12e3);
    d.vgrad(r(0.0, 630.0, 1600.0, 135.0), 0.0, 0x080b12e3, 0x080b12ff);
    d.rect(r(0.0, 765.0, 1600.0, 135.0), 0.0, BG)
}
fn kind_year(it: &Item) -> String {
    format!("{}{}", if it.kind == Kind::Series { "Série" } else { "Filme" }, if it.year > 0 { format!(" · {}", it.year) } else { String::new() })
}
pub fn tile(d: &mut Dl, a: R, name: &str, sub: &str, t: Option<(u32, f32, f32)>, focus: bool) {
    if focus {
        d.ring(a, 14.0, 4.0, 4.0)
    }
    d.rect(a, 14.0, 0x1e2738ff);
    if let Some(t) = t {
        d.cover(a, 14.0, t, 0.3, WHITE)
    }
    d.shade(a, 14.0, 0.27, 0.59, 0x00030a00, 0x00030a87);
    d.shade(a, 14.0, 0.59, 1.0, 0x00030a87, 0x03050dfa);
    d.text(sub, a.x + 18.0, a.bottom() - 29.0, 18.0, W::R, 0xd5dbe6ff, A::L, a.w - 36.0);
    d.text(name, a.x + 18.0, a.bottom() - 60.0, 24.0, W::B, WHITE, A::L, a.w - 36.0);
}
pub fn year_or(i: &Info, it: &Item) -> String {
    if !i.year.is_empty() { i.year.clone() } else if it.year > 0 { it.year.to_string() } else { String::new() }
}
