//! Guia completo: prévia do canal, linha do tempo, busca de canais, grupos e categorias.
use super::multi::number;
use super::*;
use crate::catalog::{Chan, Kind, toggle_hidden};
use crate::dl::SCREEN;
use crate::epg::now_next;
use crate::images::Size;
use crate::library as lib;
use crate::media::Open;
use crate::util::{fold, hm, now};

const ROWS: usize = 6;
const SPAN: i64 = 3 * 3600;
const BAR: [(&str, &str); 6] = [("Canais", "left"), ("Buscar canal", "search"), ("Opções do canal", "star"), ("Multiview", "grid"), ("Agora", "clock"), ("Tela cheia", "pip")];

#[derive(Clone, PartialEq, Debug)]
enum Do {
    Mode(String),
    Fav,
    Move(isize),
    Group(String),
    NewGroup,
    Rename(String),
    Delete(String),
    FavCat(String),
    HideCat(String),
}
struct Panel {
    title: String,
    rows: Vec<(String, bool, Do)>,
    cur: usize,
}
enum Ask {
    Search,
    New,
    Rename(String),
}
pub(super) struct Kbd {
    ask: Ask,
    pub(super) text: String,
    pub(super) y: usize,
    pub(super) x: usize,
}
pub struct Guide {
    list: Vec<Chan>,
    pub cur: usize,
    /// 0 barra de ações, 1 lista
    pub y: usize,
    pub x: usize,
    off: i64,
    pub query: String,
    pub on: Option<Chan>,
    open: bool,
    state: String,
    tries: usize,
    epg_at: f64,
    panel: Option<Panel>,
    pub(super) kbd: Option<Kbd>,
    num: (String, f64),
}
const PREVIEW: R = r(80.0, 56.0, 480.0, 270.0);

impl App {
    pub fn open_guide(&mut self) {
        if self.home.live.is_none() {
            return self.say("Aguarde o carregamento dos canais.");
        }
        let mut g = Guide { list: vec![], cur: self.home.chan, y: 1, x: 0, off: 0, query: String::new(), on: None, open: false, state: String::new(), tries: 0, epg_at: self.t + 0.25, panel: None, kbd: None, num: Default::default() };
        g.fill(self);
        g.on = g.list.get(g.cur).cloned();
        self.pages.push(Page::Guide(Box::new(g)))
    }
    /// Endereços de um canal, na ordem de tentativa pelo formato escolhido em Ajustes.
    pub fn live_urls(&self, c: &Chan) -> Vec<String> {
        let Some(x) = &self.ctx else { return vec![] };
        let (h, t) = if c.url.is_empty() {
            (x.cfg.stream("live", &c.id, "m3u8"), x.cfg.stream("live", &c.id, "ts"))
        } else {
            // Lista M3U: a maioria dos painéis entrega o mesmo canal trocando a extensão.
            let (p, q) = c.url.split_once('?').map_or((c.url.as_str(), String::new()), |(p, q)| (p, format!("?{q}")));
            match p.strip_suffix(".m3u8") {
                Some(b) => (c.url.clone(), format!("{b}.ts{q}")),
                None => return vec![c.url.clone()],
            }
        };
        let ts = match crate::setup::format(&self.st) {
            0 => self.media.ts_first(),
            f => f == 2,
        };
        if ts { vec![t, h] } else { vec![h, t] }
    }
}
impl Guide {
    fn fill(&mut self, a: &App) {
        let Some(l) = &a.home.live else { return };
        let q = fold(self.query.trim());
        let keep = self.list.get(self.cur).map(|c| c.id.clone());
        self.list = a.home.chans.iter().map(|i| &l.chans[*i]).filter(|c| q.is_empty() || fold(&c.name).contains(&q)).cloned().collect();
        self.cur = keep.and_then(|k| self.list.iter().position(|c| c.id == k)).unwrap_or(self.cur.min(self.list.len().max(1) - 1));
        if self.list.is_empty() {
            self.y = 0
        }
        self.epg_at = a.t + 0.25
    }
    pub fn point(&mut self, y: usize, x: usize) -> bool {
        if let Some(k) = &mut self.kbd {
            let m = (k.y, k.x) != (y, x);
            (k.y, k.x) = (y, x);
            return m;
        }
        if let Some(p) = &mut self.panel {
            let m = p.cur != x;
            p.cur = x;
            return m;
        }
        let m;
        if y == 0 {
            m = (self.y, self.x) != (0, x);
            (self.y, self.x) = (0, x)
        } else {
            m = self.y == 0 || self.cur != x;
            (self.y, self.cur) = (1, x)
        }
        m
    }
    pub fn suspend(&mut self, a: &mut App, on: bool) {
        if on {
            a.media.close(0)
        }
        self.open = on
    }
    /// Volta da tela cheia: o vídeo continua no mesmo decodificador.
    pub fn returned(&mut self, a: &mut App, c: Chan, alive: bool) {
        if let Some(i) = self.list.iter().position(|x| x.id == c.id) {
            self.cur = i
        }
        self.on = Some(c);
        self.open = alive;
        self.y = 1;
        if alive {
            a.media.place(0, PREVIEW)
        }
    }
    pub fn event(&mut self, a: &mut App, e: Ev) {
        match e {
            Ev::Loaded { .. } | Ev::Playing => self.state = "on".into(),
            Ev::Buffering(b) => self.state = if b { "Carregando…" } else { "on" }.into(),
            // Transmissão que caiu depois de tocar: reabre no mesmo formato.
            Ev::Ended if self.state == "on" => {
                a.media.close(0);
                self.state = "Carregando…".into();
                self.open = false
            }
            Ev::Error(_) | Ev::Ended => {
                a.media.close(0);
                self.tries += 1;
                self.open = false;
                if self.on.as_ref().is_none_or(|c| self.tries >= a.live_urls(c).len()) {
                    self.open = true;
                    self.state = "Sem imagem neste canal.".into()
                }
            }
            _ => return,
        }
        a.dirty = true
    }
    pub fn tick(&mut self, a: &mut App) {
        if !self.open
            && let Some(c) = &self.on
        {
            self.open = true;
            if let Some(u) = a.live_urls(c).get(self.tries) {
                self.state = "Carregando…".into();
                a.media.open(0, &Open { url: u.clone(), start: 0.0, live: true, muted: false });
                a.media.place(0, PREVIEW);
                a.dirty = true
            }
        }
        if self.epg_at > 0.0 && a.t >= self.epg_at {
            self.epg_at = 0.0;
            let s = self.start();
            for c in self.list.iter().skip(s).take(ROWS + 1) {
                a.ask_epg(c, false)
            }
        }
        if !self.num.0.is_empty() && a.t >= self.num.1 {
            self.commit(a)
        }
    }
    fn commit(&mut self, a: &mut App) {
        let n: usize = std::mem::take(&mut self.num.0).parse().unwrap_or(0);
        if n >= 1 && n <= self.list.len() {
            (self.cur, self.y) = (n - 1, 1);
            self.tune(a)
        } else {
            a.say(format!("Não há canal {n}. A lista tem {}.", self.list.len()))
        }
        self.epg_at = a.t + 0.25;
        a.dirty = true
    }
    fn tune(&mut self, a: &mut App) {
        let Some(c) = self.list.get(self.cur).cloned() else { return };
        a.media.close(0);
        self.on = Some(c);
        (self.open, self.tries) = (false, 0);
        self.state = "Carregando…".into()
    }
    fn full(&mut self, a: &mut App) {
        let Some(c) = &self.on else { return };
        let i = self.list.iter().position(|x| x.id == c.id);
        let (list, i) = i.map_or((vec![c.clone()], 0), |i| (self.list.clone(), i));
        // Quem abre a tela cheia adota o vídeo que já está tocando.
        a.adopt_live(list, i, self.state == "on")
    }
    fn start(&self) -> usize {
        window(self.cur, self.list.len(), ROWS, 2)
    }
    fn go(&mut self, a: &mut App, n: usize) {
        self.cur = n.min(self.list.len().max(1) - 1);
        self.epg_at = a.t + 0.25
    }
    pub fn key(&mut self, a: &mut App, k: Key) -> bool {
        if self.kbd.is_some() {
            self.kbd_key(a, k);
            return true;
        }
        if self.panel.is_some() {
            self.panel_key(a, k);
            return true;
        }
        if !self.num.0.is_empty() {
            match k {
                Key::Ok => {
                    self.commit(a);
                    return true;
                }
                Key::Back => {
                    self.num.0.clear();
                    return true;
                }
                Key::Digit(_) => {}
                _ => self.num.0.clear(),
            }
        }
        match (k, self.y) {
            (Key::Back, _) if !self.query.is_empty() => {
                self.query.clear();
                self.fill(a)
            }
            (Key::Back | Key::Stop, _) => {
                if let (Some(c), Some(l)) = (self.list.get(self.cur), a.home.live.clone())
                    && let Some(i) = a.home.chans.iter().position(|x| l.chans[*x].id == c.id)
                {
                    a.home.chan = i;
                    let m = a.home.mode.clone();
                    a.set_live(&m, true)
                }
                return false;
            }
            (Key::Up, 0) => {}
            (Key::Up, _) if self.cur == 0 => self.y = 0,
            (Key::Up, _) => self.go(a, self.cur - 1),
            (Key::Down, 0) if !self.list.is_empty() => self.y = 1,
            (Key::Down, 0) => {}
            (Key::Down, _) => self.go(a, self.cur + 1),
            (Key::ChUp, _) => self.go(a, self.cur.saturating_sub(ROWS)),
            (Key::ChDown, _) => self.go(a, self.cur + ROWS),
            (Key::Left, 0) => self.x = self.x.saturating_sub(1),
            (Key::Right, 0) => self.x = (self.x + 1).min(BAR.len() - 1),
            // Na lista, as setas laterais andam na linha do tempo.
            (Key::Left, _) if self.off > -6 * 3600 => self.off -= 3600,
            (Key::Right, _) if self.off < 24 * 3600 => self.off += 3600,
            (Key::Red, _) => self.act(a, Do::Fav),
            (Key::Green, _) => self.options(a),
            (Key::Yellow, _) => self.off = 0,
            (Key::Blue, _) => self.bar(a, 3),
            (Key::Digit(n), _) if self.num.0.len() < 4 && (n > 0 || !self.num.0.is_empty()) => {
                self.num.0.push((b'0' + n) as char);
                self.num.1 = a.t + 2.0
            }
            (Key::Ok, 0) => self.bar(a, self.x),
            (Key::Ok | Key::Play, _) => {
                let same = self.on.as_ref().map(|c| &c.id) == self.list.get(self.cur).map(|c| &c.id);
                if same && self.state == "on" { self.full(a) } else { self.tune(a) }
            }
            _ => {}
        }
        true
    }
    fn bar(&mut self, a: &mut App, i: usize) {
        match i {
            0 => {
                a.live_menu();
                let rows: Vec<_> = a.home.menu.iter().map(|m| (m.name.clone(), m.id == a.home.mode, Do::Mode(m.id.clone()))).collect();
                let cur = rows.iter().position(|r| r.1).unwrap_or(0);
                self.panel = Some(Panel { title: "Canais".into(), rows, cur })
            }
            1 => self.kbd = Some(Kbd { ask: Ask::Search, text: self.query.clone(), y: 0, x: 0 }),
            2 => self.options(a),
            3 => {
                a.media.close(0);
                self.open = false;
                a.home.chan = self.cur.min(a.home.chans.len().max(1) - 1);
                a.open_multi()
            }
            4 => self.off = 0,
            _ => self.full(a),
        }
    }
    fn options(&mut self, a: &App) {
        let Some(c) = self.list.get(self.cur) else { return };
        let favs = lib::fav_ids(&a.st);
        let fav = favs.contains(&c.id);
        let mut rows = vec![(if fav { "Remover dos favoritos" } else { "Adicionar aos favoritos" }.to_string(), fav, Do::Fav)];
        if fav && favs.len() > 1 {
            rows.push(("Subir nos favoritos".into(), false, Do::Move(-1)));
            rows.push(("Descer nos favoritos".into(), false, Do::Move(1)))
        }
        for g in lib::groups(&a.st) {
            rows.push((format!("Grupo: {}", g.name), g.chans.contains(&c.id), Do::Group(g.id)))
        }
        rows.push(("Novo grupo…".into(), false, Do::NewGroup));
        if let Some(g) = a.home.mode.strip_prefix("group:") {
            rows.push(("Renomear este grupo…".into(), false, Do::Rename(g.into())));
            rows.push(("Excluir este grupo".into(), false, Do::Delete(g.into())))
        }
        if let Some(k) = a.home.live.as_ref().and_then(|l| l.cats.iter().find(|k| k.id == c.cat)) {
            let on = lib::fav_cats(&a.st, Kind::Live).contains(&k.id);
            rows.push((format!("{} categoria {}", if on { "Desfavoritar" } else { "Favoritar" }, k.name), on, Do::FavCat(k.id.clone())));
            rows.push((format!("Ocultar categoria {}", k.name), false, Do::HideCat(k.id.clone())))
        }
        let cur = self.panel.as_ref().map_or(0, |p| p.cur.min(rows.len() - 1));
        self.panel = Some(Panel { title: c.name.clone(), rows, cur })
    }
    fn act(&mut self, a: &mut App, x: Do) {
        let id = self.list.get(self.cur).map(|c| c.id.clone()).unwrap_or_default();
        let mut stay = true;
        match x {
            Do::Mode(m) => {
                a.set_live(&m, false);
                self.query.clear();
                self.cur = 0;
                stay = false
            }
            Do::Fav => {
                let on = lib::toggle_fav(&a.st, &id);
                a.say(if on { "Canal adicionado aos favoritos" } else { "Canal removido dos favoritos" })
            }
            Do::Move(d) => {
                lib::move_fav(&a.st, &id, d);
            }
            Do::Group(g) => {
                lib::toggle_in_group(&a.st, &g, &id);
            }
            Do::NewGroup => {
                self.kbd = Some(Kbd { ask: Ask::New, text: String::new(), y: 0, x: 0 });
                stay = false
            }
            Do::Rename(g) => {
                let n = lib::groups(&a.st).into_iter().find(|x| x.id == g).map_or(String::new(), |g| g.name.to_uppercase());
                self.kbd = Some(Kbd { ask: Ask::Rename(g), text: n, y: 0, x: 0 });
                stay = false
            }
            Do::Delete(g) => {
                lib::delete_group(&a.st, &g);
                a.set_live("all", false);
                a.say("Grupo excluído. Os canais continuam na lista.");
                stay = false
            }
            Do::FavCat(c) => {
                lib::toggle_fav_cat(&a.st, Kind::Live, &c);
            }
            Do::HideCat(c) => {
                toggle_hidden(&a.st, Kind::Live, &c);
                a.say("Categoria ocultada.");
                stay = false
            }
        }
        a.live_menu();
        let m = a.home.mode.clone();
        a.set_live(&m, true);
        self.fill(a);
        let had = self.panel.is_some();
        if stay && had && !self.list.is_empty() { self.options(a) } else { self.panel = None }
    }
    fn panel_key(&mut self, a: &mut App, k: Key) {
        let Some(p) = &mut self.panel else { return };
        match k {
            Key::Up => p.cur = p.cur.saturating_sub(1),
            Key::Down => p.cur = (p.cur + 1).min(p.rows.len().max(1) - 1),
            Key::ChUp => p.cur = p.cur.saturating_sub(9),
            Key::ChDown => p.cur = (p.cur + 9).min(p.rows.len().max(1) - 1),
            Key::Back | Key::Right | Key::Green => self.panel = None,
            Key::Ok => {
                let x = p.rows[p.cur].2.clone();
                self.act(a, x)
            }
            _ => {}
        }
    }
    fn kbd_key(&mut self, a: &mut App, k: Key) {
        let Some(b) = &mut self.kbd else { return };
        match k {
            Key::Digit(d) => b.text.push((b'0' + d) as char),
            Key::Back => {
                self.kbd = None
            }
            Key::Ok if b.y < BLOCK_ROWS => block_type(&mut b.text, b.y, b.x),
            Key::Ok => {
                let b = self.kbd.take().unwrap();
                if b.x == 0 {
                    self.finish(a, b)
                }
            }
            _ => ask_move(k, &mut b.y, &mut b.x),
        }
    }
    fn finish(&mut self, a: &mut App, b: Kbd) {
        let name = {
            // Nomes de grupo ficam com inicial maiúscula.
            let mut up = true;
            b.text.trim().to_lowercase().chars().map(|c| { let r = if up { c.to_uppercase().collect::<String>() } else { c.to_string() }; up = c == ' '; r }).collect::<String>()
        };
        match b.ask {
            Ask::Search => {
                self.query = b.text;
                self.cur = 0;
                self.fill(a);
                self.y = !self.list.is_empty() as usize
            }
            _ if name.is_empty() => {}
            Ask::New => {
                let g = lib::new_group(&a.st, &name);
                if let Some(c) = self.list.get(self.cur) {
                    lib::toggle_in_group(&a.st, &g, &c.id);
                }
                a.live_menu();
                a.say(format!("Grupo {name} criado com este canal"))
            }
            Ask::Rename(g) => {
                lib::rename_group(&a.st, &g, &name);
                a.live_menu()
            }
        }
    }
    pub fn draw(&mut self, a: &mut App, d: &mut Dl) {
        d.rect(SCREEN, 0.0, BG);
        let t = now();
        // prévia
        d.rect(PREVIEW.grow(3.0), 14.0, 0x263244ff);
        d.rect(PREVIEW, 12.0, 0x0c111cff);
        if self.state == "on" {
            d.hole(PREVIEW, 12.0)
        } else {
            d.text(&self.state, PREVIEW.x + 240.0, PREVIEW.mid(), 21.0, W::R, DIM, A::C, 440.0);
        }
        let on = self.on.clone();
        let sel = self.list.get(self.cur).cloned().or(on.clone());
        if let Some(c) = &sel {
            let g = a.epg_of(&c.id);
            let (cur, nx) = g.as_ref().map_or((None, None), |g| now_next(g, t));
            d.text(&c.name, 600.0, 76.0, 22.0, W::M, 0xff7194ff, A::L, 700.0);
            d.text(&cur.map_or("Programação indisponível".into(), |p| p.title.clone()), 599.0, 120.0, 38.0, W::B, WHITE, A::L, 910.0);
            if let Some(p) = cur {
                d.text(&format!("{} – {}", hm(p.start), hm(p.stop)), 600.0, 160.0, 19.0, W::R, DIM, A::L, 200.0);
                meter(d, r(740.0, 158.0, 300.0, 5.0), (t - p.start) as f64 / (p.stop - p.start).max(1) as f64);
                d.para(&p.desc, 600.0, 194.0, 19.0, W::R, DIM, 910.0, 2, 27.0);
            }
            if let Some(n) = nx {
                d.text(&format!("Em seguida · {} · {}", hm(n.start), n.title), 600.0, 246.0, 19.0, W::R, 0xacb4c6ff, A::L, 910.0);
            }
        }
        d.text(&hm(t), 1520.0, 76.0, 22.0, W::M, WHITE, A::R, 100.0);
        let mut x = 600.0;
        for (i, (l, ic)) in BAR.iter().enumerate() {
            let f = self.y == 0 && self.x == i && self.panel.is_none();
            // Só o botão em foco mostra o nome: cabe tudo em uma linha.
            let l = if f || i < 2 { *l } else { "" };
            let b = r(x, 270.0, if l.is_empty() { 64.0 } else { btn_w(d, l, true) }, 56.0);
            btn(d, b, l, Some(ic), f, Look::Plain);
            d.hit(b, 0, i);
            x += b.w + 14.0
        }
        // linha do tempo
        let t0 = (t / 1800) * 1800 + self.off;
        let (sx, sw) = (440.0, 1080.0);
        let px = |s: i64| sx + sw * (s - t0) as f32 / SPAN as f32;
        for i in 0..6 {
            d.text(&hm(t0 + 1800 * i), px(t0 + 1800 * i) + 14.0, 358.0, 18.0, W::M, 0xacb4c6ff, A::L, 170.0);
        }
        let label = if self.query.is_empty() { a.home.menu.iter().find(|m| m.id == a.home.mode).map_or("Canais".into(), |m| m.name.clone()) } else { format!("Busca: {}", self.query) };
        d.text(&label, 80.0, 358.0, 20.0, W::B, WHITE, A::L, 340.0);
        let start = self.start();
        // Agora: marca na régua. Uma linha até embaixo cortaria os nomes dos programas.
        if t >= t0 && t < t0 + SPAN {
            d.rect(r(px(t) - 6.0, 371.0, 12.0, 5.0), 2.5, PINK)
        }
        for j in 0..ROWS.min(self.list.len()) {
            let i = start + j;
            let c = self.list[i].clone();
            let y = 382.0 + 80.0 * j as f32;
            let f = self.y == 1 && i == self.cur && self.panel.is_none();
            let b = r(80.0, y, 346.0, 72.0);
            let col = line(d, b, f, on.as_ref().is_some_and(|o| o.id == c.id));
            d.text(&(i + 1).to_string(), b.x + 26.0, b.mid(), 16.0, W::R, col, A::C, 46.0);
            let u = a.ctx.as_ref().map_or(String::new(), |x| x.cfg.abs(&c.icon));
            let mut nx = b.x + 54.0;
            if let Ok(t) = a.imgs.get(&u, Size::Logo) {
                d.contain(r(b.x + 52.0, b.y + 12.0, 64.0, 48.0), t, WHITE);
                nx += 74.0
            }
            d.text(&c.name, nx, b.mid(), 20.0, W::M, col, A::L, b.right() - nx - 12.0);
            d.hit(b, 1, i);
            let g = a.epg_of(&c.id);
            d.clip(Some(r(sx, y, sw, 72.0)));
            // O fundo vai sempre de ponta a ponta: falha na programação não vira buraco.
            d.rect(r(sx, y, sw, 72.0), 10.0, 0x111824ff);
            match g.as_ref().filter(|g| !g.is_empty()) {
                None => {
                    d.text(if g.is_some() { "Sem programação" } else { "Carregando…" }, sx + 14.0, y + 36.0, 18.0, W::R, 0x7f899bff, A::L, 400.0);
                }
                Some(g) => {
                    for p in g.iter().filter(|p| p.stop > t0 && p.start < t0 + SPAN) {
                        let (x0, x1) = (px(p.start.max(t0)), px(p.stop.min(t0 + SPAN)));
                        let gap = if p.stop >= t0 + SPAN { 0.0 } else { 4.0 };
                        let q = r(x0, y, (x1 - x0 - gap).max(2.0), 72.0);
                        let live = p.start <= t && p.stop > t;
                        d.rect(q, 10.0, if live { 0x391627ff } else if p.stop <= t { 0x0f1520ff } else { 0x182030ff });
                        if live {
                            d.rect(r(q.x + 6.0, q.bottom() - 4.0, (q.w - 12.0) * ((t - p.start.max(t0)) as f32 / (p.stop.min(t0 + SPAN) - p.start.max(t0)).max(1) as f32), 4.0), 2.0, PINK)
                        }
                        let tc = if p.stop <= t { 0x7f899bff } else { WHITE };
                        d.text(&p.title, q.x + 14.0, y + 27.0, 18.0, W::M, tc, A::L, q.w - 24.0);
                        d.text(&format!("{} – {}", hm(p.start), hm(p.stop)), q.x + 14.0, y + 50.0, 15.0, W::R, 0xacb4c6ff, A::L, q.w - 24.0);
                    }
                }
            }
            d.clip(None)
        }
        if self.list.is_empty() {
            d.text(if self.query.is_empty() { "Nenhum canal nesta lista. Abra Canais para escolher outra." } else { "Nenhum canal encontrado. Voltar limpa a busca." }, 80.0, 420.0, 22.0, W::R, DIM, A::L, 1200.0);
        }
        d.text(&format!("{} / {}", (self.cur + 1).min(self.list.len()), self.list.len()), 1520.0, 878.0, 16.0, W::R, 0xacb4c6ff, A::R, 200.0);
        d.text("OK: ver canal · OK de novo: tela cheia · Laterais: horário · Vermelho: favorito · Verde: opções · Azul: multiview", 80.0, 878.0, 16.0, W::R, 0x8c96a8ff, A::L, 1200.0);
        if let Some(p) = &self.panel {
            d.hits.clear();
            d.rect(SCREEN, 0.0, 0x00040ab3);
            d.rect(r(0.0, 0.0, 690.0, 900.0), 0.0, 0x0c111cff);
            d.text(&p.title, 42.0, 64.0, 30.0, W::B, WHITE, A::L, 600.0);
            let s = window(p.cur, p.rows.len(), 9, 4);
            for (j, (n, on, _)) in p.rows.iter().enumerate().skip(s).take(9) {
                let b = r(42.0, 113.0 + 79.0 * (j - s) as f32, 606.0, 67.0);
                let c = line(d, b, j == p.cur, *on);
                d.text(n, b.x + 22.0, b.mid(), 22.0, W::M, c, A::L, 520.0);
                if *on {
                    d.icon("check", b.right() - 34.0, b.mid(), 22.0, c)
                }
                d.hit(b, 2, j)
            }
            d.text(&format!("{} / {}  ·  OK para escolher  ·  Voltar para fechar", p.cur + 1, p.rows.len()), 42.0, 855.0, 18.0, W::R, 0xd5dbe6ff, A::L, 600.0);
        }
        if let Some(k) = &self.kbd {
            ask_draw(d, match k.ask { Ask::Search => "Buscar canal", Ask::New => "Novo grupo", _ => "Renomear grupo" }, &k.text, k.y, k.x)
        }
        if !self.num.0.is_empty() {
            let n = self.num.0.parse::<usize>().unwrap_or(0);
            number(d, &self.num.0, self.list.get(n.wrapping_sub(1)).map_or("", |c| &c.name))
        }
    }
}
/// Caixa de texto com teclado, por cima da tela atual.
pub fn ask_draw(d: &mut Dl, title: &str, text: &str, y: usize, x: usize) {
    d.hits.clear();
    d.rect(SCREEN, 0.0, 0x00040acc);
    let b = r(250.0, 120.0, 1100.0, 660.0);
    d.bordered(b, 18.0, 0x101622ff, 1.0, 0x263244ff);
    block_draw(d, 290.0, 160.0, 0, (y < BLOCK_ROWS).then_some((y, x)));
    d.text(title, 810.0, 180.0, 34.0, W::B, WHITE, A::L, 500.0);
    // Texto comprido mostra o fim, que é onde a pessoa está digitando.
    let mut t = text;
    while d.tw(t, 34.0, W::M) > 490.0 {
        t = &t[t.chars().next().map_or(0, char::len_utf8)..]
    }
    if text.is_empty() {
        d.text("Digite o nome", 810.0, 262.0, 34.0, W::M, DIM, A::L, 500.0);
    } else {
        let w = d.text(t, 810.0, 262.0, 34.0, W::M, WHITE, A::L, 500.0);
        d.rect(r(810.0 + w + 5.0, 244.0, 3.0, 36.0), 1.5, PINK)
    }
    d.rect(r(810.0, 296.0, 500.0, 2.0), 0.0, 0xffffff2e);
    for (i, l) in ["Concluir", "Cancelar"].iter().enumerate() {
        let q = r(810.0 + 254.0 * i as f32, 664.0, 246.0, 76.0);
        btn(d, q, l, None, y == BLOCK_ROWS && x == i, if i == 0 { Look::Main } else { Look::Plain });
        d.hit(q, BLOCK_ROWS, i)
    }
}
