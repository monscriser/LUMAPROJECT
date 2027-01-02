//! Player em tela cheia: filmes, episódios, Replay e canais ao vivo. Um só vídeo ativo por vez.
//!
//! Posição: `pos` só recebe tempos confirmados pelo player. Durante um avanço (ou a retomada inicial)
//! os tempos antigos que ainda chegam são ignorados, para nunca salvar um ponto errado.
use super::*;
use crate::app::Origin;
use crate::catalog::{Chan, Item, Live, Kind, Series, Sub};
use crate::dl::SCREEN;
use crate::epg::now_next;
use crate::library::{self as lib, Meta};
use crate::media::{Open, Track};
use crate::skip::{self, Seg};
use crate::subs::{self, Cue, Found};
use crate::util::{J, clock, hm, now};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const OSD: f64 = 4.0;
const COUNT: f64 = 8.0;
const SPEEDS: [f64; 7] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
const POS: [&str; 5] = ["Padrão", "Elevada", "Mais alta", "Superior", "Meio"];
const SIZES: [(&str, &str); 3] = [("md", "Normal"), ("lg", "Grande"), ("xl", "Maior")];
const STYLES: [(&str, &str); 3] = [("shadow", "Sombra"), ("box", "Caixa"), ("plain", "Simples")];
const COLOURS: [(&str, &str); 3] = [("white", "Branca"), ("yellow", "Amarela"), ("cyan", "Ciano")];
const AUTO: [&str; 4] = ["autoIntro", "autoRecap", "autoOutro", "autoCredits"];
const BAR: R = r(161.0, 757.0, 1278.0, 9.0);
/// colunas clicáveis da barra de tempo
const CELLS: usize = 128;
static GEN: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum F {
    Back,
    Bar,
    Rw,
    Prev,
    Play,
    Next,
    Ff,
    Skip,
    Audio,
    Subs,
    Speed,
    Skips,
    Fav,
}
const ALL: [F; 13] = [F::Back, F::Bar, F::Rw, F::Prev, F::Play, F::Next, F::Ff, F::Skip, F::Audio, F::Subs, F::Speed, F::Skips, F::Fav];

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Loading,
    Playing,
    Paused,
    Ended,
    Failed(String),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Menu {
    Audio,
    Subs,
    Online,
    Speed,
    Skips,
}
#[derive(Clone, PartialEq, Debug)]
enum Do {
    Note,
    Audio(usize),
    Off,
    File(usize),
    Inner(usize),
    Search,
    Found(usize),
    Delay,
    Place,
    Size,
    Style,
    Colour,
    Speed(f64),
    Pref(&'static str),
    Mark(usize, &'static str),
    Clear(usize),
}
struct Row {
    label: String,
    value: String,
    on: bool,
    act: Do,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum SubSel {
    Off,
    File(usize),
    Inner(usize),
    Online,
}
struct Seek {
    to: f64,
    /// quando enviar ao player (aperta-se várias vezes, pula-se uma)
    send: f64,
    sent: Option<f64>,
    again: bool,
}
pub struct Player {
    id: u64,
    pub m: Meta,
    pub year: String,
    live: Option<(Vec<Chan>, usize)>,
    urls: Vec<String>,
    ui: usize,
    tries: usize,
    retry: f64,
    series: Option<(Arc<Series>, Item, usize, usize)>,
    pub pos: f64,
    pub dur: f64,
    pub state: State,
    buffering: bool,
    /// avanço em andamento
    seek: Option<Seek>,
    osd: f64,
    pub focus: F,
    /// rolagem na barra de tempo: destino ainda não confirmado
    pub scrub: Option<f64>,
    run: (i8, u32, f64),
    pub menu: Option<Menu>,
    cur: usize,
    files: Vec<Sub>,
    audio: Vec<Track>,
    inner: Vec<Track>,
    ai: usize,
    sub: SubSel,
    cues: Vec<Cue>,
    found: Option<Result<Vec<Found>, String>>,
    prefs_done: bool,
    pub segs: Vec<Seg>,
    /// o pulo que está na tela
    offer: Option<usize>,
    fetched: Vec<Seg>,
    /// achados na legenda
    heard: Vec<Seg>,
    /// avanço manual sobre a abertura: (de, até, quando terminou)
    learn: Option<(f64, f64, Option<f64>)>,
    auto_done: [bool; 4],
    intro_skipped: bool,
    next_at: f64,
    card: f64,
    ci: usize,
    saved: f64,
    beat: f64,
    /// quando o vídeo abriu (0 = ainda não)
    loaded: f64,
    num: (String, f64),
    look: SubLook,
    sig: (i64, usize, String, i64),
}
#[derive(Clone, Default)]
struct SubLook {
    delay: f64,
    pos: usize,
    size: usize,
    style: usize,
    colour: usize,
}
fn pick(st: &crate::store::Store, k: &str, l: &[(&str, &str)]) -> usize {
    let v = st.text(k);
    l.iter().position(|x| x.0 == v).unwrap_or(0)
}
fn delay_text(s: f64) -> String {
    if s == 0.0 { "0,00 s".into() } else { format!("{}{:.2} s", if s > 0.0 { "+" } else { "−" }, s.abs()).replace('.', ",") }
}
fn full_name(series: &str, title: &str) -> String {
    if series.is_empty() || title.contains(series) { title.into() } else { format!("{series} · {title}") }
}

impl Player {
    fn new(st: &crate::store::Store, m: Meta, urls: Vec<String>, t: f64) -> Player {
        let look = SubLook { delay: st.text("vod_sub_delay").parse().unwrap_or(0.0), pos: st.text("vod_sub_pos").parse().unwrap_or(0).min(4), size: pick(st, "vod_subs_size", &SIZES), style: pick(st, "vod_sub_style", &STYLES), colour: pick(st, "vod_sub_colour", &COLOURS) };
        Player {
            id: GEN.fetch_add(1, Ordering::Relaxed),
            m,
            year: String::new(),
            live: None,
            urls,
            ui: 0,
            tries: 0,
            retry: 0.0,
            series: None,
            pos: 0.0,
            dur: 0.0,
            state: State::Loading,
            buffering: false,
            seek: None,
            osd: t + OSD,
            focus: F::Play,
            scrub: None,
            run: (0, 0, 0.0),
            menu: None,
            cur: 0,
            files: vec![],
            audio: vec![],
            inner: vec![],
            ai: 0,
            sub: SubSel::Off,
            cues: vec![],
            found: None,
            prefs_done: false,
            segs: vec![],
            offer: None,
            fetched: vec![],
            heard: vec![],
            learn: None,
            auto_done: [false; 4],
            intro_skipped: false,
            next_at: 0.0,
            card: 0.0,
            ci: 0,
            saved: 0.0,
            beat: t,
            loaded: 0.0,
            num: Default::default(),
            look,
            sig: (-1, 0, String::new(), -1),
        }
    }
    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }
    pub fn channel(&self) -> Option<&Chan> {
        self.live.as_ref().and_then(|l| l.0.get(l.1))
    }
    /// Posição a mostrar: o destino enquanto o avanço não termina.
    pub fn shown(&self) -> f64 {
        self.seek.as_ref().map_or(self.pos, |s| s.to)
    }
    pub fn osd_on(&self, t: f64) -> bool {
        t < self.osd || self.scrub.is_some() || matches!(self.state, State::Failed(_))
    }
    fn near(&self, d: isize) -> Option<(usize, usize)> {
        let (s, _, si, ei) = self.series.as_ref()?;
        let n = s.seasons.iter().take(*si).map(|x| x.1.len()).sum::<usize>() + ei;
        let mut n = n.checked_add_signed(d)?;
        for (i, x) in s.seasons.iter().enumerate() {
            if n < x.1.len() {
                return Some((i, n));
            }
            n -= x.1.len()
        }
        None
    }
    fn next_meta(&self) -> Option<Meta> {
        let (a, b) = self.near(1)?;
        let (s, i, ..) = self.series.as_ref()?;
        Some(ep_meta(s, i, a, b))
    }
    pub fn add_subs(&mut self, l: &[Sub]) {
        for s in l {
            if self.files.iter().all(|x| x.url != s.url) {
                self.files.push(s.clone())
            }
        }
    }
    fn ctls(&self, t: f64) -> Vec<F> {
        if self.is_live() {
            return vec![F::Play, F::Fav];
        }
        let ep = self.m.is_ep();
        let mut v = vec![F::Rw];
        if ep {
            v.push(F::Prev)
        }
        v.push(F::Play);
        if ep {
            v.push(F::Next)
        }
        v.push(F::Ff);
        if self.pill(t).is_some() {
            v.push(F::Skip)
        }
        v
    }
    /// Pulo disponível agora: (tipo, vira "próximo episódio").
    fn pill(&self, t: f64) -> Option<(usize, bool)> {
        if self.seek.is_some() || !matches!(self.state, State::Playing | State::Paused) {
            return None;
        }
        let osd = t < self.osd;
        let s = self.segs.iter().filter(|s| !(s.t == 0 && self.intro_skipped)).cloned().collect::<Vec<_>>();
        let s = skip::active(&s, self.pos, osd)?;
        Some((s.t, s.t >= 2 && self.near(1).is_some()))
    }
    fn can_learn(&self, st: &crate::store::Store) -> bool {
        self.m.is_ep() && self.loaded > 0.0 && !self.intro_skipped && !self.fetched.iter().any(|s| s.t == 0) && skip::fix(st, &self.m, 0) == (None, None) && skip::learned(st, &self.m, 0).is_none()
    }
    pub fn point(&mut self, y: usize, x: usize) -> bool {
        match y {
            0 => {
                let f = ALL[x.min(ALL.len() - 1)];
                self.scrub = None;
                std::mem::replace(&mut self.focus, f) != f
            }
            1 => {
                self.focus = F::Bar;
                self.scrub = Some(self.dur * (x as f64 + 0.5) / CELLS as f64);
                true
            }
            2 => std::mem::replace(&mut self.cur, x) != x,
            3 => std::mem::replace(&mut self.ci, x) != x,
            _ => {
                self.focus = F::Skip;
                true
            }
        }
    }
}
fn ep_meta(s: &Series, i: &Item, si: usize, ei: usize) -> Meta {
    let e = &s.seasons[si].1[ei];
    let nz = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { a.to_string() };
    let sn = nz(&i.name, &s.info.name);
    Meta { kind: "episode".into(), id: e.id.clone(), ext: e.ext.clone(), name: full_name(&sn, &e.title), series_name: sn, icon: nz(&i.icon, &s.info.cover), series_id: s.id.clone(), season: s.seasons[si].0, episode: e.num, tmdb: nz(&s.info.tmdb, &i.tmdb), imdb: nz(&s.info.imdb, &i.imdb) }
}

// ---- abrir e fechar ----
impl App {
    fn start_player(&mut self, mut p: Player, at: f64) {
        // Um player por vez: o vídeo da prévia ou do multiview sai antes.
        (0..4).for_each(|i| self.media.close(i));
        if at > 0.0 {
            p.pos = at;
            p.seek = Some(Seek { to: at, send: 0.0, sent: Some(self.t), again: false })
        }
        self.player = Some(p);
        self.open_stream(at);
        self.dirty = true
    }
    fn open_stream(&mut self, at: f64) {
        let Some(p) = &mut self.player else { return };
        p.state = State::Loading;
        p.buffering = false;
        p.beat = self.t;
        p.retry = 0.0;
        let Some(u) = p.urls.get(p.ui) else {
            p.state = State::Failed("Não há endereço para este título.".into());
            return;
        };
        self.media.close(0);
        self.media.open(0, &Open { url: u.clone(), start: at, live: p.live.is_some(), muted: false });
        self.media.place(0, SCREEN)
    }
    pub fn play(&mut self, m: Meta, at: f64, url: String) {
        let Some(c) = self.ctx.clone() else { return self.say("Configure sua lista em Ajustes.") };
        let mut urls = vec![];
        if !url.is_empty() {
            urls.push(url)
        }
        let own = c.cfg.stream(if m.is_ep() { "series" } else { "movie" }, &m.id, &m.ext);
        if !urls.contains(&own) {
            urls.push(own)
        }
        let mut p = Player::new(&self.st, m, urls, self.t);
        p.saved = self.t;
        self.start_player(p, at);
    }
    /// Legendas em arquivo e lista de episódios. Só depois que o vídeo abriu: antes disso
    /// disputariam a conexão com ele (muitos provedores aceitam uma por vez).
    fn player_extras(&mut self) {
        let Some(p) = &self.player else { return };
        if p.is_live() || p.m.kind == "catchup" {
            return;
        }
        let (Some(c), Some(own)) = (self.ctx.clone(), p.urls.last().cloned()) else { return };
        let (id, m, known) = (p.id, p.m.clone(), p.series.is_some());
        let net = self.net.clone();
        self.jobs.run(move || subs::probe(&net, &own), move |a, l| a.with_player(id, |p, _| p.add_subs(&l)));
        // Abriu direto por um atalho ou por Continuar assistindo: busca os vizinhos em segundo plano.
        if !known && m.is_ep() && !m.series_id.is_empty() {
            self.jobs.run(move || c.series(&m.series_id), move |a, r| {
                a.with_player(id, |p, _| {
                    let Ok(s) = r else { return };
                    if p.series.is_none()
                        && let Some((si, ei)) = s.find(&p.m.id)
                    {
                        let mut i = Item::new(Kind::Series, &s.id, if p.m.series_name.is_empty() { &s.info.name } else { &p.m.series_name }, if p.m.icon.is_empty() { &s.info.cover } else { &p.m.icon });
                        (i.tmdb, i.imdb) = (s.info.tmdb.clone(), s.info.imdb.clone());
                        if p.m.series_name.is_empty() {
                            p.m.series_name = i.name.clone()
                        }
                        if p.m.imdb.is_empty() {
                            p.m.imdb = i.imdb.clone()
                        }
                        if p.m.tmdb.is_empty() {
                            p.m.tmdb = i.tmdb.clone()
                        }
                        let l = s.seasons[si].1[ei].subs.clone();
                        p.add_subs(&l);
                        p.series = Some((Arc::new(s), i, si, ei))
                    }
                })
            })
        }
    }
    pub fn play_ep(&mut self, s: Arc<Series>, i: Item, si: usize, ei: usize, resume: bool) {
        let Some(c) = &self.ctx else { return };
        let Some(e) = s.seasons.get(si).and_then(|x| x.1.get(ei)) else { return };
        let m = ep_meta(&s, &i, si, ei);
        let at = lib::progress(&self.st, &m.key()).filter(|e| resume && !lib::done(e)).map_or(0.0, |e| e.n("pos"));
        let url = c.cfg.stream("series", &m.id, &m.ext);
        let mut p = Player::new(&self.st, m, vec![url], self.t);
        p.add_subs(&e.subs);
        p.saved = self.t;
        p.series = Some((s, i, si, ei));
        self.start_player(p, if at > 5.0 { at } else { 0.0 })
    }
    pub fn play_catchup(&mut self, m: Meta, urls: Vec<String>) {
        let p = Player::new(&self.st, m, urls, self.t);
        self.start_player(p, 0.0)
    }
    pub fn play_live(&mut self, list: Vec<Chan>, i: usize) {
        let Some(c) = list.get(i).cloned() else { return };
        let mut p = Player::new(&self.st, chan_meta(&c), self.live_urls(&c), self.t);
        p.live = Some((list, i));
        self.ask_epg(&c, false);
        self.start_player(p, 0.0)
    }
    /// Recebe o canal que o guia já está tocando, sem reabrir o vídeo.
    pub fn adopt_live(&mut self, list: Vec<Chan>, i: usize, on: bool) {
        if !on {
            return self.play_live(list, i);
        }
        let Some(c) = list.get(i).cloned() else { return };
        let mut p = Player::new(&self.st, chan_meta(&c), self.live_urls(&c), self.t);
        p.live = Some((list, i));
        p.state = State::Playing;
        self.player = Some(p);
        self.media.place(0, SCREEN);
        self.dirty = true
    }
    pub fn play_channel(&mut self, id: &str, name: &str, url: &str) {
        let all = self.home.live.as_ref().map(|l| l.chans.clone()).unwrap_or_default();
        match all.iter().position(|c| c.id == id) {
            Some(i) => self.play_live(all, i),
            None => self.play_live(vec![Chan { id: id.into(), name: name.into(), url: url.into(), ..Default::default() }], 0),
        }
    }
    pub fn play_random_fav(&mut self) {
        if let Some(l) = self.home.live.clone() {
            return self.play_fav_of(&l);
        }
        // Só a aba Ao vivo guarda a lista de canais: nas outras ela é buscada agora.
        let Some(c) = self.ctx.clone() else { return self.say("Configure sua lista em Ajustes.") };
        self.say("Procurando um canal favorito…");
        let (era, tab) = (self.era, self.home.tab);
        self.jobs.run(
            move || c.live(),
            move |a, r| {
                // A pessoa já foi para outro lugar.
                if a.era != era || a.home.tab != tab || a.player.is_some() || !a.pages.is_empty() {
                    return;
                }
                match r {
                    Ok(l) => a.play_fav_of(&l),
                    Err(e) => a.say(&format!("Não foi possível carregar os canais. {e}")),
                }
            },
        )
    }
    fn play_fav_of(&mut self, l: &Live) {
        let v = lib::fav_channels(&self.st, &l.chans);
        if v.is_empty() {
            return self.say("Sem canais favoritos.");
        }
        let now = self.cur_chan().map(|c| c.id.clone());
        let mut i = crate::util::now_ms() as usize % v.len();
        if v.len() > 1 && Some(&l.chans[v[i]].id) == now.as_ref() {
            i = (i + 1) % v.len()
        }
        self.play_live(v.iter().map(|x| l.chans[*x].clone()).collect(), i);
        self.from = Origin::Yellow
    }
    fn with_player(&mut self, id: u64, f: impl FnOnce(&mut Player, &crate::store::Store)) {
        if let Some(p) = self.player.as_mut().filter(|p| p.id == id) {
            f(p, &self.st);
            self.dirty = true
        }
    }
    /// Guarda o ponto atual. `now_`: envia já à sincronização (saída, pausa, suspensão).
    pub fn save_position(&mut self, now_: bool) {
        self.save(now_, false)
    }
    fn save(&mut self, now_: bool, over: bool) {
        let Some(p) = &mut self.player else { return };
        p.saved = self.t;
        if !matches!(p.m.kind.as_str(), "movie" | "episode") || p.state == State::Ended && !over {
            return;
        }
        let (m, pos, dur, next) = (p.m.clone(), p.shown(), p.dur, p.next_meta());
        if lib::save_progress(&self.st, &m, pos, dur, over, next.as_ref()) {
            self.sync.record(&self.st, &m, pos, dur, over, now_, next.as_ref());
            if now_ {
                self.next_sync_soon()
            }
        }
    }
    pub fn close_player(&mut self) {
        let Some(p) = self.player.take() else { return };
        let from = std::mem::replace(&mut self.from, Origin::List);
        self.dirty = true;
        let Some((list, i)) = &p.live else {
            self.media.close(0);
            // Volta com o foco no episódio que estava passando.
            if let (Some((s, _, si, ei)), Some(Page::Detail(d))) = (&p.series, self.pages.last_mut())
                && d.series.as_ref().is_some_and(|x| x.id == s.id)
            {
                (d.si, d.ei) = (*si, *ei)
            }
            return self.refresh();
        };
        let c = list[*i].clone();
        if from == Origin::List
            && let Some(l) = self.home.live.clone()
            && let Some(x) = self.home.chans.iter().position(|x| l.chans[*x].id == c.id)
        {
            self.home.chan = x
        }
        if matches!(self.pages.last(), Some(Page::Guide(_))) {
            let alive = p.state == State::Playing;
            if !alive {
                self.media.close(0)
            }
            self.with_page(|a, g| {
                if let Page::Guide(g) = g {
                    g.returned(a, c, alive)
                }
                true
            })
        } else {
            self.media.close(0);
            // Só a tela Ao vivo tem lista de canais. Nas outras, mexer no foco o levaria a uma linha
            // que não existe, e as setas e o OK deixariam de responder.
            if self.home.tab == 1 {
                let m = self.home.mode.clone();
                self.set_live(&m, true)
            } else {
                self.refresh()
            }
        }
    }
    /// Sai do player guardando a posição.
    pub fn leave_player(&mut self) {
        if self.player.is_some() {
            self.save(true, false);
            self.close_player()
        }
    }
    /// Voltar pedido pela pessoa: um canal aberto pelo MonsLuma devolve a tela a ele.
    fn back_out(&mut self) {
        let luma = self.from == Origin::Luma;
        self.leave_player();
        if luma {
            self.exit()
        }
    }
    pub fn player_suspend(&mut self) {
        if let Some(p) = &mut self.player {
            // Congela no último ponto confirmado; o que o player disser ao desmontar é ignorado.
            p.pos = p.shown();
            p.seek = None;
            p.scrub = None;
            p.state = State::Loading;
            p.next_at = 0.0;
            self.media.close(0)
        }
    }
    pub fn player_resume(&mut self) {
        let Some(p) = &mut self.player else { return };
        let at = if p.is_live() { 0.0 } else { p.pos };
        if at > 0.0 {
            p.seek = Some(Seek { to: at, send: 0.0, sent: Some(self.t), again: false })
        }
        p.osd = self.t + OSD;
        p.prefs_done = false;
        self.open_stream(at)
    }
    pub fn player_unpause(&mut self) {
        if let Some(p) = &mut self.player
            && p.state == State::Paused
        {
            p.state = State::Playing;
            self.media.pause(0, false)
        }
    }
    fn step_ep(&mut self, d: isize, over: bool) {
        let Some(p) = &self.player else { return };
        let Some((si, ei)) = p.near(d) else {
            return self.say(if p.series.is_none() { "Carregando a lista de episódios…" } else if d > 0 { "Este é o último episódio." } else { "Este é o primeiro episódio." });
        };
        let (s, i, ..) = p.series.clone().unwrap();
        if p.state != State::Ended {
            self.save(true, over)
        }
        self.play_ep(s, i, si, ei, d < 0)
    }
    fn zap(&mut self, to: usize) {
        let Some(p) = &mut self.player else { return };
        let Some((l, i)) = &mut p.live else { return };
        if to >= l.len() || to == *i {
            return;
        }
        *i = to;
        let c = l[to].clone();
        let list = std::mem::take(l);
        let mut q = Player::new(&self.st, chan_meta(&c), self.live_urls(&c), self.t);
        q.live = Some((list, to));
        self.player = Some(q);
        self.ask_epg(&c, false);
        self.open_stream(0.0)
    }
}
fn chan_meta(c: &Chan) -> Meta {
    Meta { kind: "live".into(), id: c.id.clone(), name: c.name.clone(), icon: c.icon.clone(), ..Default::default() }
}

// ---- eventos e relógio ----
impl App {
    pub fn player_event(&mut self, i: usize, e: Ev) {
        let Some(p) = self.player.as_mut().filter(|_| i == 0) else { return };
        let t = self.t;
        match e {
            Ev::Loaded { dur, audio, subs } => {
                p.dur = if dur.is_finite() { dur.max(0.0) } else { 0.0 };
                (p.audio, p.inner) = (audio, subs);
                p.beat = t;
                p.tries = 0;
                if !p.is_live() {
                    let v = self.st.text("vod_speed").parse::<f64>().unwrap_or(1.0);
                    if v != 1.0 && SPEEDS.contains(&v) {
                        self.media.rate(0, v)
                    }
                }
                // Retomada num arquivo mais curto que o previsto.
                if p.dur > 0.0
                    && let Some(s) = &mut p.seek
                {
                    s.to = s.to.min(p.dur - 2.0).max(0.0)
                }
                if p.m.is_ep() && p.dur >= 60.0 && p.fetched.is_empty() {
                    p.segs = skip::effective(&self.st, &p.m, &[], &p.heard, p.dur);
                    let db = skip::Db { st: self.st.clone(), net: self.net.clone(), ext: self.ext.clone() };
                    let (id, m, d) = (p.id, p.m.clone(), p.dur);
                    self.jobs.run(move || db.fetch(&m, d), move |a, l| {
                        a.with_player(id, |p, st| {
                            p.segs = skip::effective(st, &p.m, &l, &p.heard, p.dur);
                            p.fetched = l
                        })
                    })
                }
                let first = p.loaded == 0.0;
                p.loaded = t;
                if first {
                    self.player_extras()
                }
                self.restore_tracks()
            }
            Ev::Playing => {
                if !matches!(p.state, State::Ended) {
                    p.state = State::Playing
                }
                p.buffering = false;
                p.beat = t
            }
            Ev::Paused => {
                if p.state == State::Playing {
                    p.state = State::Paused
                }
            }
            Ev::Buffering(b) => p.buffering = b,
            Ev::Time(x) => {
                // Zero no encerramento, ou tempos velhos durante um avanço, não contam.
                if !x.is_finite() || x <= 0.0 || matches!(p.state, State::Ended | State::Failed(_)) {
                    return;
                }
                if p.state == State::Loading {
                    p.state = State::Playing
                }
                if x != p.pos {
                    p.beat = t
                }
                if let Some(s) = &mut p.seek {
                    let Some(at) = s.sent else { return };
                    let near = (x - s.to).abs() < 4.0 + (t - at);
                    if !near && t - at < 3.0 {
                        return;
                    }
                    if !near && !s.again {
                        // O player ignorou o pedido (comum na abertura): pede mais uma vez.
                        (s.again, s.sent) = (true, Some(t));
                        let to = s.to;
                        self.media.seek(0, to);
                        return;
                    }
                    p.seek = None
                }
                p.pos = x;
                p.buffering = false;
                return;
            }
            Ev::Ended => {
                if p.is_live() {
                    // Acabou sem mostrar nada: canal fora do ar. Reabrir sem parar esconderia o aviso.
                    if p.state == State::Loading {
                        return self.player_failed("O canal não enviou imagem.".into());
                    }
                    // Transmissão que se encerra: reabre.
                    p.retry = t + 1.0;
                    p.state = State::Loading;
                    return;
                }
                // Fim falso logo na abertura ou por queda de rede não marca como visto.
                if p.dur <= 0.0 || p.shown() < p.dur * 0.9 {
                    return self.player_failed("A transmissão terminou antes da hora.".into());
                }
                p.pos = p.dur;
                p.seek = None;
                let next = p.near(1).is_some();
                self.save(true, true);
                let p = self.player.as_mut().unwrap();
                p.state = State::Ended;
                p.osd = t + OSD;
                p.menu = None;
                p.scrub = None;
                if next && skip::pref(&self.st, "autoNext") {
                    p.next_at = t + COUNT
                } else if next {
                    (p.card, p.ci) = (t + 3.0, 0)
                }
            }
            Ev::Error(s) => self.player_failed(s),
        }
        self.dirty = true
    }
    fn player_failed(&mut self, msg: String) {
        let Some(p) = &mut self.player else { return };
        self.dirty = true;
        p.tries += 1;
        self.media.close(0);
        let at = p.shown();
        if at > 0.0 && !p.is_live() {
            p.pos = at;
            p.seek = Some(Seek { to: at, send: 0.0, sent: Some(self.t), again: false })
        }
        // Ao vivo troca de formato e volta ao primeiro; vídeo tenta cada endereço e repete uma vez.
        if p.tries < p.urls.len() + 1 {
            p.ui = (p.ui + 1) % p.urls.len();
            p.state = State::Loading;
            p.retry = self.t + if p.tries < p.urls.len() { 0.1 } else { 1.5 };
            return;
        }
        p.state = State::Failed(msg);
        (p.menu, p.scrub, p.focus) = (None, None, F::Play);
        // Confere no provedor de quem é a falha, para dizer a coisa certa na tela.
        let (id, live, net) = (p.id, p.is_live(), self.net.clone());
        let Some(u) = p.urls.iter().find(|u| u.contains(".m3u8")).or(p.urls.first()).cloned() else { return };
        self.jobs.run(
            move || provider_fault(&net, &u, live),
            move |a, r| {
                eprintln!("player: provedor {}", r.as_deref().unwrap_or("responde"));
                a.with_player(id, |p, _| {
                    if let (State::Failed(m), Some(r)) = (&mut p.state, r) {
                        *m = format!("O provedor não está entregando este {} agora ({r}).", if live { "canal" } else { "vídeo" })
                    }
                })
            },
        )
    }
    fn restore_tracks(&mut self) {
        let Some(p) = &mut self.player else { return };
        if p.is_live() || p.prefs_done {
            return;
        }
        p.prefs_done = true;
        let k = p.m.key();
        let want = subs::recall(&self.st, &k, "audio").to_lowercase();
        if !want.is_empty()
            && let Some(i) = p.audio.iter().position(|t| track_name(t).to_lowercase() == want)
        {
            p.ai = i;
            self.media.audio(0, i)
        }
        // Escolha deste título; sem ela, "legendas em português" de Ajustes; por fim a última usada.
        let own = self.st.get("vod_track_prefs").and_then(|v| v.get(&k).map(|r| r.s("sub"))).unwrap_or_default();
        let pt = own.is_empty() && self.st.get("session_pt").is_some_and(|v| *v == json!(true));
        let want = if own.is_empty() { subs::recall(&self.st, &k, "sub") } else { own }.to_lowercase();
        let hit = |l: &str, lang: &str| if pt { subs::is_pt(l) || subs::is_pt(lang) } else { l.to_lowercase() == want };
        if !pt && (want.is_empty() || want == "off") {
            return;
        }
        if let Some(i) = p.inner.iter().position(|s| hit(&track_name(s), &s.lang)) {
            p.sub = SubSel::Inner(i);
            self.media.sub(0, Some(i))
        } else if let Some(i) = p.files.iter().position(|s| hit(&s.label, &s.lang)) {
            self.load_file_sub(i, false)
        } else {
            // As legendas em arquivo podem chegar depois do vídeo.
            p.prefs_done = self.t - p.loaded > 10.0
        }
    }
    fn load_file_sub(&mut self, i: usize, tell: bool) {
        let Some(p) = &mut self.player else { return };
        let Some(s) = p.files.get(i).cloned() else { return };
        self.media.sub(0, None);
        p.sub = SubSel::File(i);
        p.cues.clear();
        let (id, net) = (p.id, self.net.clone());
        let url = self.ctx.as_ref().map_or(s.url.clone(), |c| c.cfg.abs(&s.url));
        self.jobs.run(move || subs::fetch(&net, &url), move |a, r| {
            let mut bad = None;
            a.with_player(id, |p, st| {
                if p.sub == SubSel::File(i) {
                    match r {
                        Ok(c) => {
                            if p.m.is_ep() && !p.fetched.iter().any(|s| s.t == 0) {
                                p.heard = skip::from_cues(&c, p.dur);
                                p.segs = skip::effective(st, &p.m, &p.fetched, &p.heard, p.dur)
                            }
                            p.cues = c
                        }
                        Err(e) => {
                            p.sub = SubSel::Off;
                            bad = Some(e)
                        }
                    }
                }
            });
            if let Some(e) = bad.filter(|_| tell) {
                a.say(e)
            }
        })
    }
    fn seek_to(&mut self, to: f64, wait: f64) {
        let Some(p) = &mut self.player else { return };
        if p.is_live() || p.dur <= 0.0 || matches!(p.state, State::Loading | State::Failed(_)) {
            return;
        }
        let to = to.clamp(0.0, (p.dur - 1.0).max(0.0));
        if p.state == State::Ended {
            p.state = State::Playing;
            (p.next_at, p.card) = (0.0, 0.0);
            self.media.pause(0, false)
        }
        // Voltar para antes da abertura permite pular de novo.
        if p.segs.iter().any(|s| s.t == 0 && to < s.start) {
            p.intro_skipped = false
        }
        // Pular a abertura na mão, nos 3 primeiros minutos, ensina onde ela termina.
        p.learn = match p.learn {
            _ if !p.can_learn(&self.st) => None,
            Some((from, ..)) => Some((from, to, None)),
            None => (p.pos <= 180.0).then_some((p.pos, to, None)),
        };
        p.seek = Some(Seek { to, send: self.t + wait, sent: None, again: false });
        self.dirty = true
    }
    pub fn skip_now(&mut self, ty: usize, next: bool) {
        if next {
            return self.step_ep(1, true);
        }
        let Some(p) = &mut self.player else { return };
        let Some(s) = p.segs.iter().find(|s| s.t == ty).cloned() else { return };
        skip::confirm_learned(&self.st, &p.m, &s);
        p.auto_done[ty] = true;
        if ty == 0 {
            p.intro_skipped = true
        }
        if p.focus == F::Skip {
            p.focus = F::Play
        }
        self.seek_to(s.end, 0.0);
        if let Some(p) = &mut self.player {
            p.learn = None
        }
    }
    /// Depois de 12 s assistindo sem voltar, o trecho pulado vira a abertura da série.
    fn learn_tick(&mut self) {
        let t = self.t;
        let Some(p) = &mut self.player else { return };
        let Some((from, to, since)) = p.learn else { return };
        if p.seek.is_some() {
            return;
        }
        let Some(at) = since else {
            let ok = (30.0..=180.0).contains(&(to - from)) && to <= 210.0 && from <= 180.0;
            p.learn = ok.then_some((from, to, Some(t)));
            return;
        };
        if t - at < 12.0 {
            return;
        }
        p.learn = None;
        if p.state != State::Playing || !p.can_learn(&self.st) || (p.pos - to - 12.0).abs() > 15.0 {
            return;
        }
        if let Some((a, b)) = skip::record_learned(&self.st, &p.m, 0, if from <= 15.0 { 0.0 } else { from }, to, p.dur) {
            p.segs = skip::effective(&self.st, &p.m, &p.fetched, &p.heard, p.dur);
            self.say(format!("Abertura aprendida ({} → {}) para os próximos episódios", clock(a), clock(b)))
        }
    }
    pub fn player_tick(&mut self) {
        self.learn_tick();
        let t = self.t;
        let Some(p) = &mut self.player else { return };
        if let Some(s) = &mut p.seek
            && s.sent.is_none()
            && t >= s.send
        {
            s.sent = Some(t);
            let to = s.to;
            self.media.seek(0, to);
            p.beat = t
        }
        if p.retry > 0.0 && t >= p.retry {
            let at = if p.is_live() { 0.0 } else { p.shown() };
            if let Some(s) = &mut p.seek {
                s.sent = Some(t)
            }
            return self.open_stream(at);
        }
        let live = p.is_live();
        if live && matches!(p.state, State::Playing | State::Loading) && p.retry == 0.0 && t - p.beat > 15.0 {
            // Canal congelado: recomeça sozinho.
            return self.player_failed("O canal parou de responder.".into());
        }
        if !live && p.state == State::Loading && p.retry == 0.0 && t - p.beat > 40.0 {
            return self.player_failed("O servidor demorou demais para responder.".into());
        }
        if p.card > 0.0 && t >= p.card {
            p.card = 0.0;
            self.dirty = true
        }
        if p.next_at > 0.0 && t >= p.next_at {
            return self.step_ep(1, true);
        }
        // Rolagem abandonada volta ao ponto atual.
        if p.scrub.is_some() && t >= p.run.2 + 12.0 {
            p.scrub = None;
            self.dirty = true
        }
        if !p.num.0.is_empty() && t >= p.num.1 {
            return self.commit_num();
        }
        if p.state == State::Playing && p.seek.is_none() {
            let hit = p.segs.iter().find(|s| !s.manual_only && !p.auto_done[s.t] && p.pos >= s.start && p.pos < s.end - 0.5 && skip::pref(&self.st, AUTO[s.t])).map(|s| s.t);
            if let Some(ty) = hit {
                let next = ty >= 2 && p.near(1).is_some();
                self.say(format!("{} pulad{}", skip::name(ty), if ty < 2 { "a" } else if ty == 2 { "o" } else { "os" }));
                return self.skip_now(ty, next);
            }
            if t - p.saved >= 5.0 {
                self.save(false, false)
            }
        }
        if self.player.as_ref().is_some_and(|p| !p.prefs_done && p.dur > 0.0) {
            self.restore_tracks()
        }
        // Só redesenha quando algo visível mudou.
        let Some(p) = &mut self.player else { return };
        let osd = p.osd_on(t);
        let cue = subs::active(&p.cues, p.pos - p.look.delay).fold(0usize, |a, c| a * 31 + (c.start * 100.0) as usize + 1);
        // O pulo que aparece já fica pronto para o OK, a menos que se esteja em outro botão.
        let offer = p.pill(t).map(|x| x.0);
        if offer != p.offer {
            p.offer = offer;
            if offer.is_some() && p.focus == F::Play && p.state == State::Playing {
                p.focus = F::Skip;
                self.dirty = true
            } else if offer.is_none() && p.focus == F::Skip {
                p.focus = F::Play;
                self.dirty = true
            }
        }
        let sig = (if osd { p.shown() as i64 } else { -1 }, cue, p.pill(t).map_or(String::new(), |x| format!("{x:?}")), if p.next_at > 0.0 { (p.next_at - t).ceil() as i64 } else { -1 });
        if sig != p.sig {
            p.sig = sig;
            self.dirty = true
        }
    }
    fn commit_num(&mut self) {
        let Some(p) = &mut self.player else { return };
        let n: usize = std::mem::take(&mut p.num.0).parse().unwrap_or(0);
        let len = p.live.as_ref().map_or(0, |l| l.0.len());
        self.dirty = true;
        if n >= 1 && n <= len { self.zap(n - 1) } else { self.say(format!("Não há canal {n}. A lista tem {len}.")) }
    }
}
fn track_name(t: &Track) -> String {
    if !t.label.is_empty() { t.label.clone() } else if !t.lang.is_empty() { subs::lang_name(&t.lang) } else { format!("Faixa {}", t.id + 1) }
}

// ---- controle remoto ----
impl App {
    fn toggle_play(&mut self) {
        let Some(p) = &mut self.player else { return };
        match p.state.clone() {
            State::Playing => {
                p.state = State::Paused;
                self.media.pause(0, true);
                self.save(true, false)
            }
            State::Paused => {
                p.state = State::Playing;
                p.beat = self.t;
                self.media.pause(0, false)
            }
            State::Ended => self.seek_to(0.0, 0.0),
            State::Failed(_) => {
                p.tries = 0;
                p.ui = 0;
                let at = if p.is_live() { 0.0 } else { p.shown() };
                if let Some(s) = &mut p.seek {
                    s.sent = Some(self.t)
                }
                self.open_stream(at)
            }
            State::Loading => {}
        }
    }
    pub fn player_key(&mut self, k: Key) {
        let t = self.t;
        let Some(p) = &mut self.player else { return };
        if p.menu.is_some() {
            return self.menu_key(k);
        }
        if p.card > 0.0 {
            match k {
                Key::Left => p.ci = 0,
                Key::Right => p.ci = 1,
                Key::Ok => {
                    p.card = 0.0;
                    if p.ci == 0 {
                        return self.step_ep(1, true);
                    }
                    return self.pick_episode();
                }
                Key::Down | Key::Back => p.card = 0.0,
                _ => {}
            }
            return;
        }
        if p.next_at > 0.0 {
            p.next_at = 0.0;
            if k == Key::Ok {
                return self.step_ep(1, true);
            }
            if k == Key::Back {
                return;
            }
        }
        let shown = p.osd_on(t);
        if k == Key::Up && !p.is_live() && p.scrub.is_none() && !shown && p.near(1).is_some() && (p.state == State::Ended || p.dur > 0.0 && p.dur - p.pos <= 90.0) {
            (p.card, p.ci) = (t + 20.0, 0);
            return;
        }
        if p.is_live() && self.live_key(k) {
            return;
        }
        let Some(p) = &mut self.player else { return };
        // OK com o pulo na tela e os controles escondidos: pula direto.
        if k == Key::Ok
            && !shown
            && let Some((ty, next)) = p.pill(t)
        {
            return self.skip_now(ty, next);
        }
        let was = p.osd;
        p.osd = t + OSD;
        match k {
            Key::Back if p.scrub.is_some() => {
                p.scrub = None;
                p.run = (0, 0, t);
                return;
            }
            Key::Back if t < was && !matches!(p.state, State::Failed(_) | State::Ended) => {
                p.osd = 0.0;
                return;
            }
            Key::Back | Key::Stop => return self.back_out(),
            Key::Toggle => return self.toggle_play(),
            Key::Play => {
                if p.state != State::Playing {
                    self.toggle_play()
                }
                return;
            }
            Key::Pause => {
                if p.state == State::Playing {
                    self.toggle_play()
                }
                return;
            }
            Key::Fwd => return self.jump(30.0),
            Key::Rew => return self.jump(-10.0),
            Key::ChUp if p.m.is_ep() => return self.step_ep(-1, false),
            Key::ChDown if p.m.is_ep() => return self.step_ep(1, false),
            // Sem ícones na tela: áudio, legendas, velocidade e pulos ficam nas teclas coloridas.
            Key::Green => return self.press(F::Audio),
            Key::Yellow => return self.press(F::Subs),
            Key::Blue if p.m.is_ep() => return self.press(F::Skips),
            Key::Red if !p.is_live() => return self.press(F::Speed),
            Key::Digit(d) if !p.is_live() && p.dur > 0.0 && d <= 9 => {
                let to = (p.dur * (d as f64) / 10.0).clamp(0.0, (p.dur - 1.0).max(0.0));
                p.scrub = None;
                self.say(if d == 0 { "Início".into() } else { format!("{d}0%") });
                return self.seek_to(to, 0.0);
            }
            Key::Left | Key::Right | Key::Up | Key::Down | Key::Ok => {}
            _ => return,
        }
        if !shown {
            return;
        }
        let row = p.ctls(t);
        if !row.contains(&p.focus) && !matches!(p.focus, F::Back | F::Bar) {
            p.focus = F::Play
        }
        let bar = !p.is_live() && p.dur > 0.0;
        match (k, p.focus) {
            (Key::Left | Key::Right, F::Bar) => self.scroll(if k == Key::Right { 1 } else { -1 }),
            (Key::Ok, F::Bar) => match p.scrub.take() {
                Some(to) => {
                    p.run = (0, 0, t);
                    self.seek_to(to, 0.0)
                }
                None => self.toggle_play(),
            },
            (Key::Up, F::Bar) => (p.focus, p.scrub) = (F::Back, None),
            (Key::Down, F::Bar) => (p.focus, p.scrub) = (F::Play, None),
            (Key::Up, F::Back) => {}
            (Key::Up, _) => p.focus = if bar { F::Bar } else { F::Back },
            (Key::Down, F::Back) => p.focus = if bar { F::Bar } else { F::Play },
            (Key::Down, _) => p.focus = F::Play,
            (Key::Left | Key::Right, F::Back) => {}
            (Key::Left | Key::Right, f) => {
                let i = row.iter().position(|x| *x == f).unwrap_or(0);
                if k == Key::Right && p.m.is_ep() && i + 1 == row.len() {
                    return self.press(F::Skips);
                }
                p.focus = row[if k == Key::Left { i.saturating_sub(1) } else { (i + 1).min(row.len() - 1) }]
            }
            (_, f) => self.press(f),
        }
    }
    /// Rolagem na barra: cada toque anda 10 s; segurar acelera. OK confirma, Voltar desiste.
    fn scroll(&mut self, dir: i8) {
        let Some(p) = &mut self.player else { return };
        let n = if p.run.0 == dir && self.t - p.run.2 < 0.35 { p.run.1 + 1 } else { 0 };
        p.run = (dir, n, self.t);
        let step = match n {
            0..5 => 10.0,
            5..15 => 30.0,
            15..30 => 60.0,
            _ => 120.0,
        };
        let at = p.scrub.unwrap_or(p.shown());
        p.scrub = Some((at + step * dir as f64).clamp(0.0, (p.dur - 1.0).max(0.0)))
    }
    fn jump(&mut self, d: f64) {
        let Some(p) = &mut self.player else { return };
        p.scrub = None;
        let to = p.shown() + d;
        self.seek_to(to, 0.35)
    }
    fn press(&mut self, f: F) {
        let t = self.t;
        let Some(p) = &mut self.player else { return };
        let menu = |p: &mut Player, m| {
            p.menu = Some(m);
            p.cur = 0;
        };
        match f {
            F::Back => return self.back_out(),
            F::Bar => {}
            F::Rw => return self.jump(-10.0),
            F::Ff => return self.jump(30.0),
            F::Prev => return self.step_ep(-1, false),
            F::Next => return self.step_ep(1, false),
            F::Play => return self.toggle_play(),
            F::Skip => {
                if let Some((ty, n)) = p.pill(t) {
                    return self.skip_now(ty, n);
                }
            }
            F::Audio => menu(p, Menu::Audio),
            F::Subs => menu(p, Menu::Subs),
            F::Speed => menu(p, Menu::Speed),
            F::Skips => menu(p, Menu::Skips),
            F::Fav => {
                let id = p.m.id.clone();
                let on = lib::toggle_fav(&self.st, &id);
                self.live_menu();
                self.say(if on { "Canal adicionado aos favoritos" } else { "Canal removido dos favoritos" });
                return;
            }
        }
        // Abre na opção em uso.
        let rows = self.menu_rows();
        if let Some(p) = &mut self.player {
            p.cur = rows.iter().position(|r| r.on).or(rows.iter().position(|r| r.act != Do::Note)).unwrap_or(0)
        }
    }
    pub fn open_subs_menu(&mut self) {
        if self.player.is_some() {
            self.press(F::Subs);
        }
    }
    pub fn open_episodes_list(&mut self) {
        if self.player.as_ref().is_some_and(|p| p.m.is_ep()) {
            self.pick_episode();
        }
    }
    pub fn toggle_live_fav(&mut self) {
        if self.player.as_ref().is_some_and(|p| p.is_live()) {
            self.press(F::Fav);
        } else {
            self.leave_player();
            self.go_home();
            self.open_tab(4);
        }
    }
    fn pick_episode(&mut self) {
        let Some(p) = &self.player else { return };
        let (s, want) = (p.series.clone(), p.next_meta());
        self.leave_player();
        let Some((_, i, ..)) = s else { return };
        let want = want.map(|m| (m.season, m.episode));
        if matches!(self.pages.last(), Some(Page::Detail(_))) {
            self.pages.pop();
        }
        self.open_detail(i, want)
    }
    /// true = tecla tratada.
    fn live_key(&mut self, k: Key) -> bool {
        let t = self.t;
        let Some(p) = &mut self.player else { return true };
        let (i, n) = p.live.as_ref().map_or((0, 0), |l| (l.1, l.0.len()));
        if !p.num.0.is_empty() {
            match k {
                Key::Ok => {
                    self.commit_num();
                    return true;
                }
                Key::Back => {
                    p.num.0.clear();
                    return true;
                }
                Key::Digit(_) => {}
                _ => p.num.0.clear(),
            }
        }
        match k {
            Key::Up | Key::ChUp if n > 1 => self.zap((i + n - 1) % n),
            Key::Down | Key::ChDown if n > 1 => self.zap((i + 1) % n),
            Key::Up | Key::Down => p.osd = t + OSD,
            Key::Digit(d) if p.num.0.len() < 4 && (d > 0 || !p.num.0.is_empty()) => {
                p.num.0.push((b'0' + d) as char);
                p.num.1 = t + 2.0
            }
            Key::Red => self.press(F::Fav),
            Key::Back => self.back_out(),
            _ => return false,
        }
        true
    }
}

// ---- menus ----
impl App {
    fn menu_rows(&self) -> Vec<Row> {
        let Some(p) = &self.player else { return vec![] };
        let row = |l: &str, on: bool, act: Do| Row { label: l.into(), value: String::new(), on, act };
        let val = |l: &str, v: String, act: Do| Row { label: l.into(), value: v, on: false, act };
        let mut v = vec![];
        match p.menu {
            Some(Menu::Audio) => {
                v.extend(p.audio.iter().enumerate().map(|(i, t)| row(&track_name(t), i == p.ai, Do::Audio(i))));
                if v.is_empty() {
                    v.push(row("Este vídeo tem uma só faixa de áudio.", false, Do::Note))
                }
            }
            Some(Menu::Speed) => {
                let s = self.st.text("vod_speed").parse().unwrap_or(1.0);
                v.extend(SPEEDS.iter().map(|x| row(&if *x == 1.0 { "Normal".into() } else { format!("{x}×").replace('.', ",") }, *x == s, Do::Speed(*x))))
            }
            Some(Menu::Subs) => {
                v.push(row("Desligada", p.sub == SubSel::Off, Do::Off));
                v.extend(p.inner.iter().enumerate().map(|(i, t)| row(&track_name(t), p.sub == SubSel::Inner(i), Do::Inner(i))));
                v.extend(p.files.iter().enumerate().map(|(i, t)| row(&t.label, p.sub == SubSel::File(i), Do::File(i))));
                if p.sub == SubSel::Online {
                    v.push(row("Legenda baixada", true, Do::Search))
                }
                if !p.is_live() && subs::online_ready(&self.st) {
                    v.push(row("Buscar online…", false, Do::Search))
                }
                // Ajustes valem para as legendas que o app desenha; as embutidas são da TV.
                if matches!(p.sub, SubSel::File(_) | SubSel::Online) {
                    v.push(val("Sincronia", delay_text(p.look.delay), Do::Delay));
                    v.push(val("Posição", POS[p.look.pos].into(), Do::Place));
                    v.push(val("Tamanho", SIZES[p.look.size].1.into(), Do::Size));
                    v.push(val("Estilo", STYLES[p.look.style].1.into(), Do::Style));
                    v.push(val("Cor", COLOURS[p.look.colour].1.into(), Do::Colour))
                }
            }
            Some(Menu::Online) => match &p.found {
                None => v.push(row("Buscando legendas…", false, Do::Note)),
                Some(Err(e)) => v.push(row(e, false, Do::Note)),
                Some(Ok(l)) if l.is_empty() => v.push(row("Nenhuma legenda encontrada para este título.", false, Do::Note)),
                Some(Ok(l)) => v.extend(l.iter().enumerate().map(|(i, f)| val(&f.release, format!("{}{}", f.lang.to_uppercase(), if f.hi { " · CC" } else { "" }), Do::Found(i)))),
            },
            Some(Menu::Skips) => {
                let yes = |k| if skip::pref(&self.st, k) { "Sim".to_string() } else { "Não".into() };
                v.push(val("Próximo episódio automático", yes("autoNext"), Do::Pref("autoNext")));
                for t in 0..4 {
                    v.push(val(&format!("{} automaticamente", skip::label(t)), yes(AUTO[t]), Do::Pref(AUTO[t])))
                }
                for t in 0..4 {
                    let (a, b) = skip::fix(&self.st, &p.m, t);
                    let s = p.segs.iter().find(|s| s.t == t);
                    let show = |m: Option<f64>, d: Option<f64>| m.or(d).map_or("Marcar agora".into(), clock);
                    v.push(val(&format!("{}: início", skip::name(t)), show(a, s.map(|s| s.start)), Do::Mark(t, "start")));
                    v.push(val(&format!("{}: fim", skip::name(t)), show(b, s.map(|s| s.end)), Do::Mark(t, "end")));
                    if a.is_some() || b.is_some() || s.is_some_and(|s| s.src == "aprendida") {
                        v.push(row(&format!("{}: apagar marcação", skip::name(t)), false, Do::Clear(t)))
                    }
                }
            }
            None => {}
        }
        v
    }
    fn menu_key(&mut self, k: Key) {
        let rows = self.menu_rows();
        let t = self.t;
        let Some(p) = &mut self.player else { return };
        p.osd = t + OSD;
        p.cur = p.cur.min(rows.len().max(1) - 1);
        let act = rows.get(p.cur).map(|r| r.act.clone()).unwrap_or(Do::Note);
        match k {
            Key::Up => p.cur = p.cur.saturating_sub(1),
            Key::Down => p.cur = (p.cur + 1).min(rows.len().max(1) - 1),
            Key::Back if p.menu == Some(Menu::Online) => (p.menu, p.cur) = (Some(Menu::Subs), 0),
            Key::Back => p.menu = None,
            Key::Stop => self.back_out(),
            Key::Toggle | Key::Play | Key::Pause => self.toggle_play(),
            Key::Left => self.menu_do(act, -1),
            Key::Right => self.menu_do(act, 1),
            Key::Ok => self.menu_do(act, 0),
            _ => {}
        }
    }
    /// `d`: -1 e 1 ajustam valores; 0 é OK.
    fn menu_do(&mut self, act: Do, d: i32) {
        let Some(p) = &mut self.player else { return };
        let k = p.m.key();
        let turn = |i: usize, n: usize| if d == 0 { (i + 1) % n } else { i.saturating_add_signed(d as isize).min(n - 1) };
        match act {
            Do::Delay => {
                p.look.delay = if d == 0 { 0.0 } else { (p.look.delay + 0.25 * d as f64).clamp(-30.0, 30.0) };
                return self.st.set("vod_sub_delay", json!(p.look.delay));
            }
            Do::Place => {
                p.look.pos = turn(p.look.pos, 5);
                return self.st.set("vod_sub_pos", json!(p.look.pos));
            }
            Do::Size => {
                p.look.size = turn(p.look.size, 3);
                return self.st.set("vod_subs_size", json!(SIZES[p.look.size].0));
            }
            Do::Style => {
                p.look.style = turn(p.look.style, 3);
                return self.st.set("vod_sub_style", json!(STYLES[p.look.style].0));
            }
            Do::Colour => {
                p.look.colour = turn(p.look.colour, 3);
                return self.st.set("vod_sub_colour", json!(COLOURS[p.look.colour].0));
            }
            Do::Pref(x) => return skip::set_pref(&self.st, x, !skip::pref(&self.st, x)),
            _ if d != 0 => return,
            Do::Audio(i) => {
                p.ai = i;
                self.media.audio(0, i);
                subs::remember(&self.st, &k, "audio", &track_name(&p.audio[i]).to_lowercase())
            }
            Do::Off => {
                p.sub = SubSel::Off;
                p.cues.clear();
                self.media.sub(0, None);
                subs::remember(&self.st, &k, "sub", "off")
            }
            Do::Inner(i) => {
                p.sub = SubSel::Inner(i);
                p.cues.clear();
                self.media.sub(0, Some(i));
                subs::remember(&self.st, &k, "sub", &track_name(&p.inner[i]).to_lowercase())
            }
            Do::File(i) => {
                subs::remember(&self.st, &k, "sub", &p.files[i].label.to_lowercase());
                return self.load_file_sub(i, true);
            }
            Do::Search => {
                (p.menu, p.cur, p.found) = (Some(Menu::Online), 0, None);
                let title = if p.m.series_name.is_empty() { &p.m.name } else { &p.m.series_name };
                let q = subs::Query { title: title.clone(), year: p.year.clone(), season: p.m.season, episode: p.m.episode, imdb: p.m.imdb.clone(), tmdb: p.m.tmdb.clone() };
                let (id, st, net, os, asr) = self.sub_hosts();
                self.jobs.run(move || subs::search(&st, &net, &q, &os, &asr), move |a, r| a.with_player(id, |p, _| p.found = Some(r)))
            }
            Do::Found(i) => {
                let Some(Ok(l)) = &p.found else { return };
                let f = l[i].clone();
                let (id, st, net, os, asr) = self.sub_hosts();
                self.say("Baixando legenda…");
                self.jobs.run(move || subs::download(&st, &net, &f, &os, &asr), move |a, r| {
                    let msg = match &r {
                        Ok(_) => "Legenda carregada".to_string(),
                        Err(e) => e.clone(),
                    };
                    if let (Ok(c), true) = (r, a.player.as_ref().is_some_and(|p| p.id == id)) {
                        a.media.sub(0, None);
                        a.with_player(id, |p, _| (p.cues, p.sub, p.menu) = (c, SubSel::Online, None))
                    }
                    a.say(msg)
                })
            }
            Do::Speed(s) => {
                self.media.rate(0, s);
                self.st.set("vod_speed", json!(s))
            }
            Do::Mark(t, w) => {
                let ok = skip::set_fix(&self.st, &p.m, t, w, p.shown(), p.fetched.iter().any(|s| s.t == t));
                p.segs = skip::effective(&self.st, &p.m, &p.fetched, &p.heard, p.dur);
                p.auto_done[t] = true;
                let at = clock(p.shown());
                self.say(if ok { format!("{}: {} marcado em {at}", skip::name(t), if w == "start" { "início" } else { "fim" }) } else { "O fim precisa vir depois do início.".into() })
            }
            Do::Clear(t) => {
                skip::clear_fix(&self.st, &p.m, t);
                p.segs = skip::effective(&self.st, &p.m, &p.fetched, &p.heard, p.dur);
                self.say("Marcação apagada")
            }
            Do::Note => {}
        }
    }
    fn sub_hosts(&self) -> (u64, crate::store::Store, crate::net::Net, String, String) {
        let h = |d: &str, n: &str| self.ext.as_ref().map_or(d.to_string(), |e| format!("{e}/{n}"));
        (self.player.as_ref().map_or(0, |p| p.id), self.st.clone(), self.net.clone(), h(subs::OS, "os"), h(subs::ASSRT, "assrt"))
    }
}

// ---- desenho ----
impl App {
    pub fn draw_player(&mut self, d: &mut Dl) {
        let t = self.t;
        let rows = self.menu_rows();
        let Some(p) = &self.player else { return };
        if matches!(p.state, State::Loading | State::Failed(_)) {
            d.rect(SCREEN, 0.0, 0x000000ff)
        } else {
            d.hole(SCREEN, 0.0)
        }
        let osd = p.osd_on(t);
        draw_cues(p, d, osd);
        match &p.state {
            State::Loading => {
                d.text("Carregando…", 800.0, 450.0, 26.0, W::M, WHITE, A::C, 600.0);
            }
            State::Failed(e) => {
                d.text(if p.is_live() { "Não foi possível abrir este canal" } else { "Não foi possível reproduzir" }, 800.0, 400.0, 38.0, W::B, WHITE, A::C, 1200.0);
                d.text(e, 800.0, 455.0, 22.0, W::R, DIM, A::C, 1200.0);
                d.text("OK: tentar de novo   ·   Voltar: sair", 800.0, 500.0, 20.0, W::R, 0xacb4c6ff, A::C, 1200.0);
            }
            _ if p.buffering => {
                let b = r(690.0, 420.0, 220.0, 60.0);
                d.rect(b, 12.0, 0x080b12cc);
                d.text("Carregando…", 800.0, 450.0, 22.0, W::M, WHITE, A::C, 210.0);
            }
            _ => {}
        }
        if osd {
            self.draw_osd(d)
        }
        let Some(p) = &self.player else { return };
        let pill = if p.next_at > 0.0 { Some((format!("Próximo episódio em {} s  ·  OK para começar agora", (p.next_at - t).ceil().max(0.0) as i64), "next")) } else { p.pill(t).filter(|_| p.card == 0.0).map(|(ty, n)| (format!("{}  ·  OK", if n { "Próximo episódio" } else { skip::label(ty) }), if n { "next" } else { "skip" })) };
        if let Some((s, ic)) = pill.filter(|_| p.menu.is_none()) {
            let w = d.tw(&s, 23.0, W::B) + 96.0;
            let b = r(1538.0 - w, if osd { 560.0 } else { 780.0 }, w, 66.0);
            if !osd {
                d.ring(b, 14.0, 0.0, 3.0)
            }
            d.rect(b, 14.0, if osd { 0x101622f2 } else { WHITE });
            let c = if osd { WHITE } else { DARK };
            d.icon(ic, b.x + 38.0, b.mid(), 26.0, c);
            d.text(&s, b.x + 64.0, b.mid(), 23.0, W::B, c, A::L, w);
            d.hit(b, 4, 0)
        }
        if p.card > 0.0 {
            let b = r(940.0, 560.0, 596.0, 236.0);
            d.bordered(b, 18.0, 0x101622ff, 1.0, 0x263244ff);
            d.text("Próximo episódio", b.x + 34.0, b.y + 44.0, 19.0, W::M, 0xff7194ff, A::L, 520.0);
            let n = p.near(1).and_then(|(a, c)| p.series.as_ref().map(|s| &s.0.seasons[a].1[c])).map_or(String::new(), |e| if e.title == format!("Episódio {}", e.num) { e.title.clone() } else { format!("Episódio {} · {}", e.num, e.title) });
            d.text(&n, b.x + 34.0, b.y + 88.0, 27.0, W::B, WHITE, A::L, 528.0);
            let mut x = b.x + 34.0;
            for (i, l) in ["Assistir agora", "Escolher episódio"].iter().enumerate() {
                let q = r(x, b.y + 138.0, btn_w(d, l, false), 62.0);
                btn(d, q, l, None, p.ci == i, if i == 0 { Look::Main } else { Look::Plain });
                d.hit(q, 3, i);
                x += q.w + 16.0
            }
        }
        if let Some(m) = p.menu {
            d.hits.clear();
            d.rect(r(960.0, 0.0, 640.0, 900.0), 0.0, 0x101622f7);
            d.text(match m { Menu::Audio => "Áudio", Menu::Subs => "Legendas", Menu::Online => "Legendas online", Menu::Speed => "Velocidade", Menu::Skips => "Pulos" }, 1002.0, 70.0, 34.0, W::B, WHITE, A::L, 540.0);
            let cur = p.cur.min(rows.len().max(1) - 1);
            let s = window(cur, rows.len(), 9, 4);
            for (i, x) in rows.iter().enumerate().skip(s).take(9) {
                let b = r(1002.0, 118.0 + 78.0 * (i - s) as f32, 556.0, 66.0);
                if x.act == Do::Note {
                    d.para(&x.label, b.x, b.y + 24.0, 21.0, W::R, DIM, 550.0, 4, 30.0);
                    continue;
                }
                let c = line(d, b, i == cur, x.on);
                let vw = if x.value.is_empty() { 0.0 } else { d.text(&x.value, b.right() - 20.0, b.mid(), 19.0, W::M, if i == cur { c } else { 0xff7194ff }, A::R, 200.0) };
                d.text(&x.label, b.x + 20.0, b.mid(), 20.5, W::M, c, A::L, 500.0 - vw);
                if x.on {
                    d.icon("check", b.right() - 32.0, b.mid(), 22.0, c)
                }
                d.hit(b, 2, i)
            }
            d.text(if m == Menu::Skips || m == Menu::Subs { "OK: escolher   ·   Laterais: ajustar   ·   Voltar: fechar" } else { "OK: escolher   ·   Voltar: fechar" }, 1002.0, 858.0, 17.0, W::R, 0xacb4c6ff, A::L, 556.0);
        }
        if !p.num.0.is_empty() {
            let n = p.num.0.parse::<usize>().unwrap_or(0);
            super::multi::number(d, &p.num.0, p.live.as_ref().and_then(|l| l.0.get(n.wrapping_sub(1))).map_or("", |c| &c.name))
        }
    }
    fn draw_osd(&self, d: &mut Dl) {
        let t = self.t;
        let Some(p) = &self.player else { return };
        let hit = |f: F| ALL.iter().position(|x| *x == f).unwrap();
        d.vgrad(r(0.0, 0.0, 1600.0, 190.0), 0.0, 0x080b12d0, 0x080b1200);
        d.vgrad(r(0.0, 520.0, 1600.0, 380.0), 0.0, 0x080b1200, 0x080b12f2);
        let b = r(64.0, 36.0, 136.0, 64.0);
        btn(d, b, "Voltar", Some("back"), p.focus == F::Back, Look::Plain);
        d.hit(b, 0, hit(F::Back));
        d.text(&hm(now()), 1536.0, 68.0, 24.0, W::M, WHITE, A::R, 120.0);
        let on = p.state == State::Playing;
        if let Some((l, i)) = &p.live {
            let c = &l[*i];
            let g = self.epg_of(&c.id);
            let (cur, nx) = g.as_ref().map_or((None, None), |g| now_next(g, now()));
            d.text(&format!("{}  {}", i + 1, c.name), 64.0, 628.0, 22.0, W::M, 0xff7194ff, A::L, 1000.0);
            d.text(&cur.map_or(c.name.clone(), |x| x.title.clone()), 63.0, 674.0, 38.0, W::B, WHITE, A::L, 1300.0);
            if let Some(x) = cur {
                d.text(&hm(x.start), 64.0, 730.0, 19.0, W::R, DIM, A::L, 90.0);
                meter(d, r(140.0, 727.0, 500.0, 6.0), (now() - x.start) as f64 / (x.stop - x.start).max(1) as f64);
                d.text(&hm(x.stop), 656.0, 730.0, 19.0, W::R, DIM, A::L, 90.0);
            }
            if let Some(n) = nx {
                d.text(&format!("Em seguida · {} · {}", hm(n.start), n.title), 760.0, 730.0, 19.0, W::R, DIM, A::L, 770.0);
            }
        } else {
            if p.m.is_ep() && p.m.episode > 0 {
                d.text(&if p.m.season == 0 { format!("Especiais · Episódio {}", p.m.episode) } else { format!("Temporada {} · Episódio {}", p.m.season, p.m.episode) }, 64.0, 614.0, 20.0, W::M, 0xff7194ff, A::L, 900.0);
            }
            d.text(&p.m.name, 63.0, 661.0, 36.0, W::B, WHITE, A::L, 1160.0);
            let at = p.scrub.unwrap_or(p.shown());
            let bar = p.focus == F::Bar;
            d.text(&clock(at), 64.0, BAR.mid(), 23.0, W::B, if p.scrub.is_some() { 0xff7194ff } else { WHITE }, A::L, 96.0);
            d.text(&if p.dur > 0.0 { clock(p.dur) } else { "--:--".into() }, 1536.0, BAR.mid(), 23.0, W::B, WHITE, A::R, 96.0);
            let b = if bar { BAR.grow(3.0) } else { BAR };
            d.rect(b, b.h / 2.0, 0xffffff33);
            if p.dur > 0.0 {
                // Aberturas e créditos aparecem marcados na barra.
                for s in &p.segs {
                    let (a, z) = ((s.start / p.dur) as f32, (s.end / p.dur).min(1.0) as f32);
                    d.rect(r(BAR.x + BAR.w * a, b.y, BAR.w * (z - a), b.h), 0.0, 0xffffff40)
                }
                let k = |x: f64| BAR.x + BAR.w * (x / p.dur).clamp(0.0, 1.0) as f32;
                let (x, y) = (k(at), b.mid());
                d.rect(r(BAR.x, b.y, (x - BAR.x).max(b.h), b.h), b.h / 2.0, PINK);
                if p.scrub.is_some() {
                    let z = k(p.shown());
                    d.rect(r(z - 2.0, b.y - 5.0, 4.0, b.h + 10.0), 2.0, WHITE);
                    let dt = at - p.shown();
                    let q = r((x - 105.0).clamp(64.0, 1326.0), 672.0, 210.0, 66.0);
                    d.rect(q, 12.0, WHITE);
                    d.text(&clock(at), q.x + 105.0, q.y + 25.0, 26.0, W::B, DARK, A::C, 200.0);
                    d.text(&format!("{}{}  ·  OK", if dt < 0.0 { "−" } else { "+" }, clock(dt.abs())), q.x + 105.0, q.y + 50.0, 16.0, W::M, 0xed174dff, A::C, 200.0);
                }
                if bar {
                    let q = r(x - 14.0, y - 14.0, 28.0, 28.0);
                    d.ring(q, 14.0, 3.0, 3.0);
                    d.rect(q, 14.0, WHITE)
                }
                let w = BAR.w / CELLS as f32;
                for i in 0..CELLS {
                    d.hit(r(BAR.x + w * i as f32, BAR.y - 16.0, w, 41.0), 1, i)
                }
            }
        }
        let row = p.ctls(t);
        let fav = p.is_live() && lib::fav_ids(&self.st).contains(&p.m.id);
        let spec = |f: F| match f {
            F::Rw => ("", "back10"),
            F::Prev => ("Anterior", "prev"),
            F::Play => if on { ("Pausar", "pause") } else { ("Reproduzir", "play") },
            F::Next => ("Próximo", "next"),
            F::Ff => ("", "fwd30"),
            F::Skip => (p.pill(t).map_or("Pular", |x| if x.1 { "Próximo" } else { skip::label(x.0) }), "skip"),
            F::Fav => ("", if fav { "starfill" } else { "star" }),
            _ => ("", "back"),
        };
        let put = |d: &mut Dl, f: F, b: R| {
            let (l, i) = spec(f);
            btn(d, b, l, Some(i), p.focus == f, Look::Plain);
            d.hit(b, 0, hit(f))
        };
        let wide = |d: &mut Dl, f: F| match f {
            F::Play | F::Next | F::Prev => 185.0,
            F::Skip => btn_w(d, spec(f).0, true),
            _ => 81.0,
        };
        // Pausar fica no meio da tela, mesmo quando o botão de pular aparece; sem ele, o grupo é centrado.
        let before = row.iter().position(|f| *f == F::Play);
        let half: f32 = match before {
            Some(n) => row[..n].iter().map(|f| wide(d, *f) + 16.0).sum::<f32>() + wide(d, F::Play) / 2.0,
            None => (row.iter().map(|f| wide(d, *f) + 16.0).sum::<f32>() - 16.0) / 2.0,
        };
        let mut x = 800.0 - half;
        for f in &row {
            let w = wide(d, *f);
            put(d, *f, r(x, 799.0, w, 57.0));
            x += w + 16.0
        }
    }
}
fn draw_cues(p: &Player, d: &mut Dl, osd: bool) {
    let size = [40.0, 48.0, 58.0][p.look.size];
    let c = [WHITE, 0xffe14dff, 0x6fe8ffff][p.look.colour];
    let base: f32 = 846.0 - [0.0f32, 70.0, 150.0, 640.0, 380.0][p.look.pos];
    let base = if osd { base.min(580.0) } else { base };
    let (mut low, mut top) = (base, 60.0);
    let cues: Vec<&Cue> = subs::active(&p.cues, p.pos - p.look.delay).collect();
    for q in cues.iter().rev() {
        let mut lines = vec![];
        for l in q.text.lines() {
            lines.extend(d.f.wrap(l, size, W::M, 0.0, 1360.0, 3))
        }
        let lh = size * 1.28;
        let up = q.align >= 7;
        let mut y = if up { top } else { low - lh * lines.len() as f32 };
        if up {
            top += lh * lines.len() as f32
        } else {
            low = y - 6.0
        }
        for l in &lines {
            let (al, x) = match q.align % 3 {
                1 => (A::L, 120.0),
                0 => (A::R, 1480.0),
                _ => (A::C, 800.0),
            };
            let (m, sk) = (y + lh / 2.0, if q.italic { 0.2 } else { 0.0 });
            if p.look.style == 1 {
                let w = d.tw(l, size, W::M) + 32.0;
                let bx = match al { A::L => x - 16.0, A::R => x + 16.0 - w, A::C => x - w / 2.0 };
                d.rect(r(bx, y, w, lh), 6.0, 0x000000c8)
            }
            if p.look.style == 0 {
                for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0), (2.0, 4.0)] {
                    d.styled(l, x + dx, m + dy, size, W::M, 0x000000d0, al, 1400.0, 0.0, sk);
                }
            }
            d.styled(l, x, m, size, W::M, c, al, 1400.0, 0.0, sk);
            y += lh
        }
    }
}
/// Endereço de um item da lista HLS, relativo ao da própria lista.
fn hls_join(base: &str, x: &str) -> String {
    if x.contains("://") {
        return x.into();
    }
    let b = base.split('?').next().unwrap_or(base);
    let host = b.find("://").and_then(|i| b[i + 3..].find('/').map(|j| i + 3 + j)).unwrap_or(b.len());
    if x.starts_with("//") {
        format!("{}{x}", &b[..b.find("//").unwrap_or(0)])
    } else if x.starts_with('/') {
        format!("{}{x}", &b[..host])
    } else {
        format!("{}/{x}", &b[..b.rfind('/').filter(|i| *i >= host).unwrap_or(host)])
    }
}
/// O que o provedor entrega de errado; vazio se a lista e o primeiro pedaço respondem.
fn provider_fault(net: &crate::net::Net, url: &str, live: bool) -> Option<String> {
    use crate::net::Err::Status;
    let mut u = url.to_string();
    for step in 0..3 {
        let hls = u.contains(".m3u8");
        match net.bytes(&u, 8, 4_000_000) {
            Err(Status(n)) => return Some(format!("erro {n}")),
            Ok(b) if hls => {
                let t = String::from_utf8_lossy(&b);
                eprintln!("player: lista {step}: {} pedaços, codecs {:?}", t.matches("#EXTINF").count(), t.split("CODECS=\"").nth(1).and_then(|c| c.split('"').next()));
                let Some(l) = t.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with('#')) else {
                    return live.then(|| "sem transmissão".into());
                };
                u = hls_join(&u, l)
            }
            Ok(b) => {
                eprintln!("player: pedaço com {} bytes, mpeg-ts {}", b.len(), b.first() == Some(&0x47));
                return (live && b.is_empty()).then(|| "vídeo vazio".into());
            }
            Err(_) => return None,
        }
    }
    None
}
#[test]
fn junta_hls() {
    assert_eq!(hls_join("https://a.b/live/x/1.m3u8?t=/z", "s/2.ts"), "https://a.b/live/x/s/2.ts");
    assert_eq!(hls_join("https://a.b/live/1.m3u8", "/hls/2.ts?k"), "https://a.b/hls/2.ts?k");
    assert_eq!(hls_join("https://a.b/1.m3u8", "http://c/2.ts"), "http://c/2.ts");
}
