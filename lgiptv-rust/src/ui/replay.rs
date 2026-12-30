//! Replay: programas já exibidos, por canal e dia, com horários fixados em Continuar assistindo.
use super::guide::ask_draw;
use super::*;
use crate::catalog::{Chan, arrange, Kind};
use crate::dl::SCREEN;
use crate::epg::{Guide, Prog};
use crate::images::Size;
use crate::library::Meta;
use crate::util::{DAY, J, fold, hm, local, now, text};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug)]
enum Side {
    Pins,
    Head(String, String, usize),
    Ch(usize),
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Z {
    Search,
    /// true = estrela
    Side(bool),
    Pins(bool),
    Days,
    Progs(bool),
}
pub struct Replay {
    chans: Vec<Chan>,
    cats: Vec<(String, String)>,
    rows: Vec<Side>,
    open: HashSet<String>,
    query: String,
    kbd: Option<(String, usize, usize)>,
    z: Z,
    si: usize,
    pub cur: Option<usize>,
    days: Vec<(i64, Vec<Prog>)>,
    di: usize,
    pi: usize,
    status: String,
    tables: HashMap<String, Guide>,
    pin: usize,
    jump: bool,
}
const ROWS: usize = 9;

fn ids(a: &App) -> Vec<String> {
    a.st.get("catchup_favs").and_then(|v| v.as_array().map(|l| l.iter().map(text).collect())).unwrap_or_default()
}
fn pins(a: &App) -> Vec<Value> {
    a.st.get("catchup_pins").and_then(|v| v.as_array().cloned()).unwrap_or_default()
}
fn day_of(ts: i64) -> i64 {
    (ts + local(ts).off) / DAY
}
fn day_name(day: i64) -> String {
    let today = day_of(now());
    let (_, m, d) = crate::util::civil(day);
    match today - day {
        0 => "Hoje".into(),
        1 => "Ontem".into(),
        _ => format!("{}, {d:02}/{m:02}", ["Dom", "Seg", "Ter", "Qua", "Qui", "Sex", "Sáb"][((day + 4).rem_euclid(7)) as usize]),
    }
}
/// Exibição mais recente no horário fixado (até 45 min de diferença, 14 dias).
fn airing(l: &[Prog], h: i64, m: i64) -> Option<Prog> {
    let t = now();
    l.iter()
        .filter(|p| p.stop <= t && p.start >= t - 14 * DAY)
        .filter(|p| {
            let x = local(p.start);
            let d = ((x.h * 60 + x.mi) - (h * 60 + m)).abs();
            d.min(1440 - d) <= 45
        })
        .max_by_key(|p| p.start)
        .cloned()
}
impl App {
    pub fn open_replay(&mut self) {
        if !self.vod() {
            return self.say("O Replay precisa de uma lista Xtream.");
        }
        let Some(l) = self.home.live.clone() else { return self.say("Aguarde o carregamento dos canais.") };
        let chans: Vec<Chan> = l.chans.iter().filter(|c| c.archive_days > 0).cloned().collect();
        let mut cats: Vec<(String, String)> = arrange(&self.st, Kind::Live, &l.cats).into_iter().filter(|c| chans.iter().any(|x| x.cat == c.id)).map(|c| (c.id, c.name)).collect();
        if chans.iter().any(|c| l.cats.iter().all(|k| k.id != c.cat)) {
            cats.push(("?".into(), "Outros".into()))
        }
        let mut p = Replay { chans, cats, rows: vec![], open: HashSet::from(["favs".to_string()]), query: String::new(), kbd: None, z: Z::Side(false), si: 0, cur: None, days: vec![], di: 0, pi: 0, status: String::new(), tables: HashMap::new(), pin: 0, jump: false };
        p.status = if p.chans.is_empty() { "Seu provedor não oferece Replay em nenhum canal.".into() } else { "Escolha um canal para ver os programas dos últimos dias.".into() };
        p.build(self);
        // Com uma só seção, já abre para poupar um clique.
        if p.rows.len() == 1
            && let Some(Side::Head(id, ..)) = p.rows.first().cloned()
        {
            p.open.insert(id);
            p.build(self)
        }
        for x in pins(self) {
            self.table(&x.s("stream_id"))
        }
        self.pages.push(Page::Replay(Box::new(p)))
    }
    fn table(&mut self, id: &str) {
        let Some(c) = self.ctx.clone() else { return };
        let (id, era) = (id.to_string(), self.era);
        let k = id.clone();
        self.jobs.run(move || crate::epg::table(&c, &id), move |a, r| {
            if a.era != era {
                return;
            }
            if let Some(Page::Replay(p)) = a.pages.iter_mut().find(|p| matches!(p, Page::Replay(_))) {
                p.got(k, r.ok())
            }
        })
    }
}
impl Replay {
    fn build(&mut self, a: &App) {
        self.rows.clear();
        let q = fold(self.query.trim());
        if !q.is_empty() {
            self.rows = (0..self.chans.len()).filter(|i| fold(&self.chans[*i].name).contains(&q)).map(Side::Ch).collect();
            return;
        }
        if !pins(a).is_empty() {
            self.rows.push(Side::Pins)
        }
        let f = ids(a);
        let fav: Vec<usize> = (0..self.chans.len()).filter(|i| f.contains(&self.chans[*i].id)).collect();
        let known: HashSet<&String> = self.cats.iter().map(|c| &c.0).collect();
        let mut secs = vec![("favs".to_string(), "Favoritos".to_string(), fav)];
        for (id, n) in &self.cats {
            secs.push((id.clone(), n.clone(), (0..self.chans.len()).filter(|i| self.chans[*i].cat == *id || id == "?" && !known.contains(&self.chans[*i].cat)).collect()))
        }
        for (id, n, l) in secs.into_iter().filter(|s| !s.2.is_empty()) {
            let o = self.open.contains(&id);
            self.rows.push(Side::Head(id, n, l.len()));
            if o {
                self.rows.extend(l.into_iter().map(Side::Ch))
            }
        }
        self.si = self.si.min(self.rows.len().max(1) - 1)
    }
    fn got(&mut self, id: String, l: Option<Vec<Prog>>) {
        let ok = l.is_some();
        self.tables.insert(id.clone(), Arc::new(l.unwrap_or_default()));
        if self.cur.is_some_and(|c| self.chans[c].id == id) {
            self.fill(ok)
        }
    }
    fn fill(&mut self, ok: bool) {
        let Some(c) = self.cur.map(|i| &self.chans[i]) else { return };
        let t = now();
        let mut m: HashMap<i64, Vec<Prog>> = HashMap::new();
        for p in self.tables.get(&c.id).iter().flat_map(|g| g.iter()).filter(|p| p.stop <= t && p.start >= t - c.archive_days * DAY) {
            m.entry(day_of(p.start)).or_default().push(p.clone())
        }
        self.days = m.into_iter().collect();
        self.days.sort_by_key(|d| -d.0);
        self.days.iter_mut().for_each(|d| d.1.sort_by_key(|p| p.start));
        (self.di, self.pi) = (0, 0);
        self.status = if !self.days.is_empty() {
            ""
        } else if ok {
            "Nenhuma gravação disponível neste canal."
        } else {
            "Não foi possível carregar as gravações deste canal."
        }
        .into();
        if std::mem::take(&mut self.jump) && !self.days.is_empty() {
            self.z = Z::Progs(false);
            self.pi = self.days[0].1.len() - 1
        }
    }
    fn select(&mut self, a: &mut App, i: usize) {
        self.cur = Some(i);
        self.jump = true;
        self.days.clear();
        if self.tables.get(&self.chans[i].id).is_some_and(|g| !g.is_empty()) {
            return self.fill(true);
        }
        self.status = "Carregando gravações…".into();
        a.table(&self.chans[i].id.clone())
    }
    pub fn point(&mut self, y: usize, x: usize) -> bool {
        if let Some(k) = &mut self.kbd {
            let m = (k.1, k.2) != (y, x);
            (k.1, k.2) = (y, x);
            return m;
        }
        let z = match y {
            0 => Z::Search,
            1 | 2 => {
                self.si = x;
                Z::Side(y == 2)
            }
            3 | 4 => {
                self.pin = x;
                Z::Pins(y == 4)
            }
            5 => {
                self.di = x;
                self.pi = 0;
                Z::Days
            }
            _ => {
                self.pi = x;
                Z::Progs(y == 7)
            }
        };
        self.z = z;
        true
    }
    fn play(&self, a: &mut App, id: &str, ch: &str, icon: &str, p: &Prog) {
        let Some(c) = &a.ctx else { return };
        let mut urls = c.cfg.timeshift(id, p.start, ((p.stop - p.start) as f64 / 60.0).round() as i64).to_vec();
        if a.media.ts_first() {
            urls.reverse()
        }
        a.play_catchup(Meta { kind: "catchup".into(), id: id.into(), name: format!("{ch} · {}", p.title), icon: icon.into(), ..Default::default() }, urls)
    }
    fn pin(&mut self, a: &mut App) {
        let (Some(c), Some(p)) = (self.cur.map(|i| self.chans[i].clone()), self.days.get(self.di).and_then(|d| d.1.get(self.pi))) else { return };
        let t = local(p.start);
        let id = format!("{}@{:02}:{:02}", c.id, t.h, t.mi);
        let mut l = pins(a);
        let had = l.len();
        l.retain(|x| x.s("id") != id);
        let add = l.len() == had;
        if add {
            l.push(json!({"id": id, "stream_id": c.id, "channel_name": c.name, "channel_icon": c.icon, "hour": t.h, "minute": t.mi, "label": p.title}))
        }
        a.st.set("catchup_pins", json!(l));
        a.say(if add { "Horário fixado em Continuar assistindo" } else { "Horário removido" });
        let keep = self.rows.get(self.si).cloned();
        self.build(a);
        self.si = keep.and_then(|k| self.rows.iter().position(|r| *r == k)).unwrap_or(0)
    }
    pub fn key(&mut self, a: &mut App, k: Key) -> bool {
        if let Some((q, y, x)) = &mut self.kbd {
            match k {
                Key::Up => *y = y.saturating_sub(1),
                Key::Down => *y = (*y + 1).min(3),
                Key::Left => *x = x.saturating_sub(1),
                Key::Right => *x += 1,
                Key::Digit(d) => q.push((b'0' + d) as char),
                Key::Ok if *y < 3 => kb_type(q, *y, *x),
                Key::Ok | Key::Back => {
                    let (q, _, x) = self.kbd.take().unwrap();
                    if k == Key::Ok && x == 0 {
                        self.query = q;
                        self.si = 0;
                        self.build(a);
                        self.z = Z::Side(false)
                    }
                    return true;
                }
                _ => {}
            }
            *x = (*x).min(if *y < 3 { 12 } else { 1 });
            return true;
        }
        let side = self.rows.get(self.si).cloned();
        let np = self.days.get(self.di).map_or(0, |d| d.1.len());
        let enter = |me: &mut Self, a: &App| {
            if me.cur.is_none() && !pins(a).is_empty() {
                me.z = Z::Pins(false)
            } else if !me.days.is_empty() {
                me.z = Z::Progs(false)
            }
        };
        match (k, self.z) {
            (Key::Back | Key::Stop, Z::Side(_) | Z::Search) => {
                if self.query.is_empty() {
                    return false;
                }
                self.query.clear();
                self.si = 0;
                self.build(a)
            }
            (Key::Back | Key::Stop, _) => self.z = Z::Side(false),
            (Key::Down, Z::Search) => self.z = Z::Side(false),
            (Key::Ok, Z::Search) => self.kbd = Some((self.query.clone(), 0, 0)),
            (Key::Right, Z::Search) => enter(self, a),
            (Key::Up, Z::Side(_)) => {
                self.z = Z::Side(false);
                if self.si == 0 { self.z = Z::Search } else { self.si -= 1 }
            }
            (Key::Down, Z::Side(_)) => {
                self.z = Z::Side(false);
                self.si = (self.si + 1).min(self.rows.len().max(1) - 1)
            }
            (Key::Right, Z::Side(false)) if matches!(side, Some(Side::Ch(_))) => self.z = Z::Side(true),
            (Key::Right, Z::Side(_)) => enter(self, a),
            (Key::Left, Z::Side(_)) => self.z = Z::Side(false),
            (Key::Ok, Z::Side(star)) => match side {
                Some(Side::Pins) => {
                    self.cur = None;
                    self.z = Z::Pins(false)
                }
                Some(Side::Head(id, ..)) => {
                    if !self.open.remove(&id) {
                        self.open.insert(id);
                    }
                    self.build(a)
                }
                Some(Side::Ch(i)) if star => {
                    let id = self.chans[i].id.clone();
                    let mut l = ids(a);
                    if l.contains(&id) { l.retain(|x| *x != id) } else { l.push(id) }
                    a.st.set("catchup_favs", json!(l));
                    self.build(a);
                    self.si = self.rows.iter().position(|r| *r == Side::Ch(i)).unwrap_or(0)
                }
                Some(Side::Ch(i)) => self.select(a, i),
                None => {}
            },
            (Key::Up, Z::Pins(_)) => self.pin = self.pin.saturating_sub(1),
            (Key::Down, Z::Pins(_)) => self.pin = (self.pin + 1).min(pins(a).len().max(1) - 1),
            (Key::Right, Z::Pins(_)) => self.z = Z::Pins(true),
            (Key::Left, Z::Pins(u)) => self.z = if u { Z::Pins(false) } else { Z::Side(false) },
            (Key::Ok, Z::Pins(unpin)) => {
                let mut l = pins(a);
                if self.pin < l.len() {
                    if unpin {
                        l.remove(self.pin);
                        self.pin = self.pin.min(l.len().max(1) - 1);
                        self.z = if l.is_empty() { Z::Side(false) } else { self.z };
                        a.st.set("catchup_pins", json!(l));
                        self.build(a)
                    } else {
                        let p = &l[self.pin];
                        let id = p.s("stream_id");
                        match self.tables.get(&id).and_then(|g| airing(g, p.n("hour") as i64, p.n("minute") as i64)) {
                            Some(x) => self.play(a, &id, &p.s("channel_name"), &p.s("channel_icon"), &x),
                            None => a.say("Nenhuma exibição recente neste horário."),
                        }
                    }
                }
            }
            (Key::Left, Z::Days) => {
                if self.di == 0 {
                    self.z = Z::Side(false)
                } else {
                    self.di -= 1;
                    self.pi = 0
                }
            }
            (Key::Right, Z::Days) => {
                self.di = (self.di + 1).min(self.days.len().max(1) - 1);
                self.pi = 0
            }
            (Key::Down | Key::Ok, Z::Days) if np > 0 => self.z = Z::Progs(false),
            (Key::Up, Z::Progs(_)) => {
                if self.pi == 0 { self.z = Z::Days } else { self.pi -= 1 }
            }
            (Key::Down, Z::Progs(_)) => self.pi = (self.pi + 1).min(np.max(1) - 1),
            (Key::ChUp, Z::Progs(_)) => self.pi = self.pi.saturating_sub(7),
            (Key::ChDown, Z::Progs(_)) => self.pi = (self.pi + 7).min(np.max(1) - 1),
            (Key::Left, Z::Progs(p)) => self.z = if p { Z::Progs(false) } else { Z::Side(false) },
            (Key::Right, Z::Progs(_)) => self.z = Z::Progs(true),
            (Key::Ok, Z::Progs(true)) => self.pin(a),
            (Key::Ok | Key::Play, Z::Progs(_)) => {
                if let (Some(i), Some(p)) = (self.cur, self.days.get(self.di).and_then(|d| d.1.get(self.pi)).cloned()) {
                    let c = self.chans[i].clone();
                    self.play(a, &c.id, &c.name, &c.icon, &p)
                }
            }
            _ => {}
        }
        true
    }
    pub fn draw(&mut self, a: &mut App, d: &mut Dl) {
        d.rect(SCREEN, 0.0, BG);
        d.text("Replay", 78.0, 86.0, 56.0, W::B, WHITE, A::L, 400.0);
        d.text(&hm(now()), 1520.0, 76.0, 22.0, W::M, WHITE, A::R, 100.0);
        let b = r(80.0, 134.0, 440.0, 60.0);
        btn(d, b, if self.query.is_empty() { "Buscar canal" } else { &self.query }, Some("search"), self.z == Z::Search, Look::Plain);
        d.hit(b, 0, 0);
        let favs = ids(a);
        let s = window(self.si, self.rows.len(), ROWS, 4);
        for j in 0..ROWS.min(self.rows.len()) {
            let i = s + j;
            let b = r(80.0, 210.0 + 72.0 * j as f32, 440.0, 62.0);
            let at = i == self.si;
            match self.rows[i].clone() {
                Side::Pins => {
                    let c = line(d, b, at && self.z == Z::Side(false), self.cur.is_none());
                    d.icon("play", b.x + 28.0, b.mid(), 18.0, c);
                    d.text("Continuar assistindo", b.x + 50.0, b.mid(), 20.0, W::M, c, A::L, 330.0);
                }
                Side::Head(id, n, k) => {
                    let c = line(d, b, at && self.z == Z::Side(false), false);
                    d.icon(if self.open.contains(&id) { "down" } else { "right" }, b.x + 28.0, b.mid(), 18.0, c);
                    d.text(&n, b.x + 50.0, b.mid(), 20.0, W::B, c, A::L, 310.0);
                    d.text(&k.to_string(), b.right() - 18.0, b.mid(), 17.0, W::R, c, A::R, 60.0);
                }
                Side::Ch(x) => {
                    let ch = &self.chans[x];
                    let b = r(b.x + 22.0, b.y, b.w - 22.0 - 66.0, b.h);
                    let c = line(d, b, at && self.z == Z::Side(false), self.cur == Some(x));
                    d.text(&ch.name, b.x + 18.0, b.mid(), 20.0, W::M, c, A::L, b.w - 80.0);
                    d.text(&format!("{}d", ch.archive_days), b.right() - 14.0, b.mid(), 16.0, W::R, c, A::R, 50.0);
                    let q = r(b.right() + 8.0, b.y, 58.0, b.h);
                    let f = at && self.z == Z::Side(true);
                    let c = line(d, q, f, false);
                    let on = favs.contains(&ch.id);
                    d.icon(if on { "starfill" } else { "star" }, q.x + 29.0, q.mid(), 24.0, if on && !f { 0xff7194ff } else { c });
                    d.hit(q, 2, i)
                }
            }
            d.hit(b, 1, i)
        }
        let x0 = 570.0;
        if self.cur.is_none() && !pins(a).is_empty() {
            d.text("Continuar assistindo", x0, 164.0, 30.0, W::B, WHITE, A::L, 900.0);
            let l = pins(a);
            let s = window(self.pin, l.len(), 5, 2);
            for (i, p) in l.iter().enumerate().skip(s).take(5) {
                let b = r(x0, 210.0 + 128.0 * (i - s) as f32, 850.0, 114.0);
                let f = i == self.pin && self.z == Z::Pins(false);
                let c = line(d, b, f, false);
                let g = self.tables.get(&p.s("stream_id"));
                let x = g.and_then(|g| airing(g, p.n("hour") as i64, p.n("minute") as i64));
                let u = a.ctx.as_ref().map_or(String::new(), |c| c.cfg.abs(&p.s("channel_icon")));
                if let Ok(t) = a.imgs.get(&u, Size::Logo) {
                    d.contain(r(b.x + 18.0, b.y + 20.0, 110.0, 74.0), t, WHITE)
                }
                let tx = b.x + 150.0;
                d.text(&x.as_ref().map_or(p.s("label"), |x| x.title.clone()), tx, b.y + 30.0, 23.0, W::B, c, A::L, 660.0);
                d.text(&format!("{} · {:02}:{:02}", p.s("channel_name"), p.n("hour"), p.n("minute")), tx, b.y + 60.0, 18.0, W::R, c, A::L, 660.0);
                let w = match (&x, g) {
                    (Some(x), _) => format!("{} · {}", day_name(day_of(x.start)), hm(x.start)),
                    (_, None) => "Carregando…".into(),
                    _ => "Nenhuma exibição recente".into(),
                };
                d.text(&w, tx, b.y + 87.0, 17.0, W::R, if f { DARK } else { 0xacb4c6ff }, A::L, 660.0);
                d.hit(b, 3, i);
                let q = r(b.right() + 14.0, b.y, 86.0, b.h);
                let f = i == self.pin && self.z == Z::Pins(true);
                let c = line(d, q, f, false);
                d.icon("starfill", q.x + 43.0, q.mid(), 28.0, if f { c } else { 0xff7194ff });
                d.hit(q, 4, i)
            }
            return self.over(d);
        }
        if let Some(c) = self.cur.map(|i| &self.chans[i]) {
            d.text(&c.name, x0, 90.0, 34.0, W::B, WHITE, A::L, 820.0);
        }
        // dias
        let s = window(self.di, self.days.len(), 6, 3);
        for (i, (day, _)) in self.days.iter().enumerate().skip(s).take(6) {
            let b = r(x0 + 160.0 * (i - s) as f32, 134.0, 148.0, 60.0);
            btn(d, b, &day_name(*day), None, self.z == Z::Days && i == self.di, if i == self.di { Look::Pink } else { Look::Plain });
            d.hit(b, 5, i)
        }
        if !self.status.is_empty() {
            d.para(&self.status, x0, 250.0, 22.0, W::R, DIM, 900.0, 3, 32.0);
        }
        let pinned: HashSet<String> = pins(a).iter().map(|p| p.s("id")).collect();
        if let (Some((_, l)), Some(ci)) = (self.days.get(self.di), self.cur) {
            let s = window(self.pi, l.len(), ROWS, 4);
            for (i, p) in l.iter().enumerate().skip(s).take(ROWS) {
                let b = r(x0, 210.0 + 72.0 * (i - s) as f32, 870.0, 62.0);
                let at = i == self.pi;
                let c = line(d, b, at && self.z == Z::Progs(false), false);
                d.text(&format!("{} – {}", hm(p.start), hm(p.stop)), b.x + 20.0, b.mid(), 18.0, W::R, c, A::L, 160.0);
                d.text(&p.title, b.x + 180.0, b.mid(), 21.0, W::M, c, A::L, 630.0);
                d.icon("play", b.right() - 28.0, b.mid(), 16.0, if at && self.z == Z::Progs(false) { c } else { PINK });
                d.hit(b, 6, i);
                let q = r(b.right() + 12.0, b.y, 66.0, b.h);
                let f = at && self.z == Z::Progs(true);
                let c = line(d, q, f, false);
                let t = local(p.start);
                let on = pinned.contains(&format!("{}@{:02}:{:02}", self.chans[ci].id, t.h, t.mi));
                d.icon(if on { "starfill" } else { "star" }, q.x + 33.0, q.mid(), 24.0, if on && !f { 0xff7194ff } else { c });
                d.hit(q, 7, i)
            }
        }
        self.over(d)
    }
    fn over(&self, d: &mut Dl) {
        d.text("OK: assistir   ·   Direita e OK na estrela: fixar o horário   ·   Voltar: sair", 80.0, 878.0, 16.0, W::R, 0x8c96a8ff, A::L, 1200.0);
        if let Some((q, y, x)) = &self.kbd {
            ask_draw(d, "Buscar canal", q, *y, *x)
        }
    }
}
#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn horario_fixado() {
        let t = now();
        let l: Vec<Prog> = (1..4).map(|i| Prog { title: i.to_string(), start: t - i * DAY - 3600, stop: t - i * DAY, ..Default::default() }).collect();
        let x = local(l[0].start);
        assert_eq!(airing(&l, x.h, x.mi).unwrap().title, "1");
        assert!(airing(&l, (x.h + 3) % 24, x.mi).is_none());
        assert_eq!(day_name(day_of(t)), "Hoje");
    }
}
