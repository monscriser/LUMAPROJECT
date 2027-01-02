//! Estado do aplicativo. Tudo aqui roda na thread de desenho e nunca espera rede ou disco.
use crate::catalog::{Ctx, Info, Item, Kind};
use crate::config;
use crate::dl::Dl;
use crate::images::{Images, Size};
use crate::library as lib;
use crate::media::Backend;
use crate::net::Net;
use crate::store::Store;
use crate::sync::Sync;
use crate::ui;
use crate::util::{J, now_ms};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Exit,
    Red,
    Green,
    Yellow,
    Blue,
    ChUp,
    ChDown,
    Play,
    Pause,
    Toggle,
    Stop,
    Rew,
    Fwd,
    Info,
    Digit(u8),
}
pub type Done = Box<dyn FnOnce(&mut App) + Send>;
type Job = Box<dyn FnOnce() -> Done + Send>;
pub type Wake = Arc<dyn Fn() + Send + std::marker::Sync>;

/// Poucas threads fixas; o resultado volta como uma função executada na thread de desenho.
pub struct Jobs {
    tx: Sender<Job>,
    rx: Receiver<Done>,
    out: Sender<Done>,
    pub wake: Wake,
}
impl Jobs {
    fn new(wake: Wake) -> Jobs {
        let (tx, jr) = channel::<Job>();
        let (out, rx) = channel();
        let jr = Arc::new(Mutex::new(jr));
        for i in 0..5 {
            let (jr, out, wake) = (jr.clone(), out.clone(), wake.clone());
            let _ = std::thread::Builder::new().name(format!("dados{i}")).spawn(move || {
                // Ler listas grandes cede a vez ao desenho, ainda mais com a TV recém-ligada.
                unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 5) };
                loop {
                    let j = jr.lock().unwrap().recv();
                    let Ok(j) = j else { return };
                    // Um erro inesperado numa tarefa não pode derrubar a thread.
                    if let Ok(d) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(j)) {
                        if out.send(d).is_err() {
                            return;
                        }
                        wake()
                    }
                }
            });
        }
        Jobs { tx, rx, out, wake }
    }
    pub fn run<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut App, T) + Send + 'static) {
        let _ = self.tx.send(Box::new(move || {
            let t = work();
            Box::new(move |a: &mut App| done(a, t))
        }));
    }
    /// Para chamar de outra thread (servidor do celular).
    pub fn poster(&self) -> impl Fn(Done) + Send + std::marker::Sync + 'static + use<> {
        let (out, wake) = (Mutex::new(self.out.clone()), self.wake.clone());
        move |d| {
            let _ = out.lock().unwrap().send(d);
            wake()
        }
    }
}

/// Imagem panorâmica e sinopse do destaque, por título.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub ts: i64,
    pub wide: String,
    pub poster: String,
    pub plot: String,
    pub genre: String,
}

pub struct App {
    pub st: Store,
    pub net: Net,
    pub jobs: Jobs,
    pub imgs: Images,
    pub media: Box<dyn Backend>,
    pub ctx: Option<Ctx>,
    /// muda a cada troca de perfil: respostas do perfil anterior são descartadas
    pub era: u64,
    pub sync: Arc<Sync>,
    /// None usa os serviços públicos; Some redireciona (testes) ou desliga
    pub ext: Option<String>,
    pub home: ui::home::Home,
    pub pages: Vec<ui::Page>,
    pub player: Option<ui::player::Player>,
    pub epg: ui::home::Epg,
    pub covers: HashMap<String, String>,
    covers_dirty: bool,
    pub scenes: HashMap<String, Scene>,
    /// imagens do Ao vivo por nome procurado (None = procurando)
    pub banners: HashMap<String, Option<String>>,
    pub info: HashMap<String, Option<Info>>,
    asked: HashSet<String>,
    toast: Option<(String, f64)>,
    pub t: f64,
    pub dirty: bool,
    pub quit: bool,
    last_link: (String, i64),
    /// De onde veio o canal que está tocando: decide para onde Voltar leva.
    pub from: Origin,
    next_sync: f64,
    minute: i64,
    pub hidden: bool,
    pub setup: Option<Result<crate::setup::Server, String>>,
    pub version: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// Escolhido na lista de canais: o foco acompanha o canal.
    List,
    /// Botão amarelo aqui dentro: volta para o mesmo lugar, com o mesmo item.
    Yellow,
    /// Pedido pelo MonsLuma: volta para ele.
    Luma,
}
/// O pedido de abertura é só para ficar pronto, sem aparecer. Vem direto ou dentro de "parameters".
pub fn waits(raw: &str) -> bool {
    serde_json::from_str::<Value>(raw).is_ok_and(|p| p["fundo"] == true || p["parameters"]["fundo"] == true)
}
impl App {
    pub fn new(st: Store, media: Box<dyn Backend>, wake: Wake, ext: Option<String>) -> App {
        let net = Net::new();
        let mut a = App {
            imgs: Images::new(net.clone(), &st, wake.clone()),
            jobs: Jobs::new(wake),
            st,
            net,
            media,
            ctx: None,
            era: 0,
            sync: Default::default(),
            ext,
            home: Default::default(),
            pages: vec![],
            player: None,
            epg: Default::default(),
            covers: HashMap::new(),
            covers_dirty: false,
            scenes: HashMap::new(),
            banners: HashMap::new(),
            info: HashMap::new(),
            asked: HashSet::new(),
            toast: None,
            t: 0.0,
            dirty: true,
            quit: false,
            last_link: Default::default(),
            from: Origin::List,
            next_sync: 0.5,
            minute: 0,
            hidden: false,
            setup: None,
            version: env!("CARGO_PKG_VERSION"),
        };
        a.reload();
        a
    }
    /// Relê o perfil ativo. Chamado ao abrir e quando a lista muda.
    pub fn reload(&mut self) {
        self.save_covers();
        self.era += 1;
        self.ctx = config::resolve(&self.st).map(|c| Ctx { st: self.st.clone(), net: self.net.clone(), cfg: Arc::new(c) });
        let sc = self.scope();
        self.covers = self.st.get(&format!("vod_covers_v1_{sc}")).and_then(|v| v.as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), crate::util::text(v))).collect())).unwrap_or_default();
        self.scenes = self
            .st
            .get(&format!("session_scene_{sc}"))
            .and_then(|v| v.as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), Scene { ts: v.n("ts") as i64, wide: v.s("wide"), poster: v.s("poster"), plot: v.s("plot"), genre: v.s("genre") })).collect()))
            .unwrap_or_default();
        self.info.clear();
        self.epg = Default::default();
        self.asked.clear();
        let tab = self.home.tab;
        self.home = Default::default();
        self.home.tab = tab;
        if tab == 0 || tab == 6 {
            self.home.y = 1
        }
        self.refresh();
        // Encontra o endereço que responde quando o perfil tem mais de um.
        if let Some(c) = self.ctx.clone().filter(|c| !c.cfg.m3u && c.cfg.servers.len() > 1 && self.st.text("iptv_active_resolved_url").is_empty()) {
            let era = self.era;
            self.jobs.run(
                move || config::login(&c.net, &c.cfg),
                move |a, r| {
                    if let (Ok((u, _)), true) = (r, a.era == era) {
                        a.st.set("iptv_active_resolved_url", json!(u));
                        if a.ctx.as_ref().is_some_and(|c| c.cfg.server != u) {
                            a.reload()
                        }
                    }
                },
            )
        }
        self.dirty = true
    }
    pub fn scope(&self) -> String {
        self.ctx.as_ref().map_or("none".into(), |c| c.cfg.scope())
    }
    pub fn vod(&self) -> bool {
        self.ctx.as_ref().is_some_and(|c| !c.cfg.m3u)
    }
    /// Atualiza Continuar assistindo e Minha lista sem mexer no foco.
    pub fn refresh(&mut self) {
        self.home.cw = if self.vod() { lib::continue_watching(&self.st) } else { vec![] };
        self.home.wl = if self.vod() { lib::watchlist(&self.st) } else { vec![] };
        self.fix_home_focus();
        self.dirty = true
    }
    pub fn say(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), self.t + 2.7));
        self.dirty = true
    }

    // ---- laço ----
    /// `t`: segundos desde a abertura. Devolve em quanto tempo precisa ser chamado de novo.
    pub fn tick(&mut self, t: f64) -> f64 {
        let dt = (t - self.t).clamp(0.0, 5.0);
        self.t = t;
        while let Ok(d) = self.jobs.rx.try_recv() {
            d(self);
            self.dirty = true
        }
        if self.imgs.pump() {
            self.dirty = true
        }
        if self.toast.as_ref().is_some_and(|x| t >= x.1) {
            self.toast = None;
            self.dirty = true
        }
        let m = now_ms() / 60_000;
        if m != self.minute {
            self.minute = m;
            self.dirty = true
        }
        if t >= self.next_sync && !self.hidden {
            self.next_sync = t + 45.0;
            self.sync_now(false)
        }
        self.home_tick();
        self.pages_tick();
        self.media_tick(dt);
        if self.player.is_some() || self.live_video() { 0.1 } else { 0.5 }
    }
    pub fn sync_now(&mut self, force: bool) {
        if !crate::sync::ready(&self.st) {
            return;
        }
        let (s, st, n) = (self.sync.clone(), self.st.clone(), self.net.clone());
        self.jobs.run(move || s.run(&st, &n, force), |a, changed| {
            if changed {
                a.refresh()
            }
        })
    }
    pub fn next_sync_soon(&mut self) {
        self.next_sync = self.next_sync.min(self.t + 1.5)
    }
    pub fn key(&mut self, k: Key, repeat: bool) {
        self.dirty = true;
        if k == Key::Exit {
            return self.exit();
        }
        // Segurar OK ou Voltar não repete a ação.
        if repeat && matches!(k, Key::Ok | Key::Back | Key::Toggle) {
            return;
        }
        if self.player.is_some() {
            self.player_key(k)
        } else if self.pages.last().is_some() {
            self.page_key(k)
        } else {
            self.home_key(k)
        }
    }
    /// Ponteiro do Magic Remote, em 1600×900.
    pub fn pointer(&mut self, d: &Dl, x: f32, y: f32, click: bool) {
        if self.player.as_ref().is_some_and(|p| !p.osd_on(self.t)) && !click {
            // Mexer o ponteiro mostra os controles, como numa página.
            return self.key(Key::Info, false);
        }
        let Some((_, r, c)) = d.hits.iter().rev().find(|h| x >= h.0.x && x < h.0.right() && y >= h.0.y && y < h.0.bottom()).copied() else {
            if click && self.player.is_some() {
                self.key(Key::Info, false)
            }
            return;
        };
        let (r, c) = (r as usize, c as usize);
        let moved = if let Some(p) = &mut self.player {
            p.point(r, c)
        } else if let Some(p) = self.pages.last_mut() {
            p.point(r, c)
        } else {
            self.home_point(r, c)
        };
        self.dirty |= moved;
        if click {
            self.key(Key::Ok, false)
        }
    }
    pub fn exit(&mut self) {
        self.save_position(true);
        self.close_player();
        self.save_covers();
        self.st.flush();
        self.quit = true
    }
    /// Última chance de mandar a posição aos outros aparelhos. Espera pouco; o que faltar vai na próxima abertura.
    pub fn last_sync(&self) {
        if !crate::sync::pending(&self.st) {
            return;
        }
        let (s, st, n) = (self.sync.clone(), self.st.clone(), self.net.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // Outra sincronização pode estar no meio do caminho.
            for _ in 0..20 {
                s.run(&st, &n, true);
                if !crate::sync::pending(&st) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(200))
            }
            let _ = tx.send(());
        });
        let _ = rx.recv_timeout(std::time::Duration::from_secs(4));
        self.st.flush();
    }
    /// Suspensão: guarda a posição e solta o decodificador. A volta reabre no mesmo ponto.
    pub fn suspend(&mut self) {
        if self.hidden {
            return;
        }
        self.hidden = true;
        self.save_position(true);
        self.player_suspend();
        self.pages_suspend(true);
        self.save_covers();
        self.sync_now(true);
        self.st.flush();
        self.imgs.trim();
        self.setup = None
    }
    pub fn resume(&mut self) {
        if !self.hidden {
            return;
        }
        self.hidden = false;
        self.next_sync = self.t;
        self.player_resume();
        self.pages_suspend(false);
        self.refresh()
    }
    pub fn draw(&mut self, d: &mut Dl) {
        self.imgs.begin();
        if self.player.is_some() {
            self.draw_player(d)
        } else if self.pages.last().is_some() {
            self.draw_page(d)
        } else {
            self.draw_home(d)
        }
        if let Some((s, _)) = self.toast.clone() {
            let w = d.tw(&s, 22.0, crate::font::W::M).min(1200.0);
            let b = crate::dl::r(800.0 - w / 2.0 - 28.0, 795.0, w + 56.0, 62.0);
            d.rect(b, 12.0, 0xffffffff);
            d.text(&s, 800.0, b.mid(), 22.0, crate::font::W::M, 0x07101bff, crate::dl::A::C, 1201.0);
        }
        self.dirty = false;
        if self.covers_dirty {
            self.save_covers()
        }
    }

    // ---- imagens e detalhes ----
    /// Capa de um cartão. `own`: título do usuário, com busca extra quando a capa falha.
    pub fn cover_of(&mut self, i: &Item, own: bool) -> Option<(u32, f32, f32)> {
        let k = format!("{}:{}", if i.kind == Kind::Series { "s" } else { "m" }, i.id);
        let saved = self.covers.get(&k).cloned().unwrap_or_default();
        let abs = |u: &str| self.ctx.as_ref().map_or(u.to_string(), |c| c.cfg.abs(u));
        let mut l = vec![abs(&i.icon), saved.clone(), abs(&i.backdrop)];
        if own && let Some(Some(x)) = self.info.get(&i.key()) {
            l.extend([abs(&x.cover), abs(&x.backdrop)])
        }
        for u in l.iter().filter(|u| !u.is_empty()) {
            match self.imgs.get(u, Size::Tile) {
                Ok(t) => {
                    if own && saved != *u {
                        if self.covers.len() > 100
                            && let Some(x) = self.covers.keys().next().cloned()
                        {
                            self.covers.remove(&x);
                        }
                        self.covers.insert(k, u.clone());
                        self.covers_dirty = true
                    }
                    return Some(t);
                }
                Err(false) => return None,
                Err(true) => {}
            }
        }
        if own {
            self.ask_info(i)
        }
        None
    }
    fn save_covers(&mut self) {
        if std::mem::take(&mut self.covers_dirty) {
            self.st.set(&format!("vod_covers_v1_{}", self.scope()), json!(self.covers))
        }
    }
    /// Busca detalhes uma vez por título e por sessão.
    pub fn ask_info(&mut self, i: &Item) {
        let Some(c) = self.ctx.clone().filter(|c| !c.cfg.m3u) else { return };
        if i.id.is_empty() || !self.asked.insert(i.key()) {
            return;
        }
        let (era, i) = (self.era, i.clone());
        self.jobs.run(
            move || {
                let r = if i.kind == Kind::Series { c.series(&i.id).map(|s| s.info) } else { c.movie(&i.id).map(|m| m.info) };
                (i, r.ok())
            },
            move |a, (i, r)| {
                if a.era == era {
                    a.got_info(&i, r)
                }
            },
        )
    }
    pub fn got_info(&mut self, i: &Item, r: Option<Info>) {
        if let Some(x) = &r {
            let abs = |u: &str| self.ctx.as_ref().map_or(u.to_string(), |c| c.cfg.abs(u));
            let old = self.scenes.get(&i.key()).cloned().unwrap_or_default();
            let wide = abs(&x.backdrop);
            let s = Scene {
                ts: now_ms(),
                wide: if wide.is_empty() { old.wide } else { wide },
                poster: abs(if x.cover.is_empty() { &i.icon } else { &x.cover }),
                plot: x.plot.chars().take(400).collect(),
                genre: x.genre.split([',', '/']).next().unwrap_or("").trim().chars().take(30).collect(),
            };
            self.scenes.insert(i.key(), s);
            while self.scenes.len() > 10 {
                let k = self.scenes.iter().min_by_key(|x| x.1.ts).map(|x| x.0.clone()).unwrap();
                self.scenes.remove(&k);
            }
            let v: serde_json::Map<String, Value> = self.scenes.iter().map(|(k, s)| (k.clone(), json!({"ts": s.ts, "wide": s.wide, "poster": s.poster, "plot": s.plot, "genre": s.genre}))).collect();
            self.st.set(&format!("session_scene_{}", self.scope()), Value::Object(v))
        }
        self.info.insert(i.key(), r);
        self.dirty = true
    }

    // ---- atalhos do MonsLuma ----
    /// Parâmetros de abertura (JSON). Mesmo formato aceito pela versão web.
    pub fn link(&mut self, raw: &str) {
        self.dirty = true;
        let Ok(mut p) = serde_json::from_str::<Value>(raw) else { return };
        // Na partida, a TV entrega o pedido dentro de "parameters"; na reabertura, direto.
        if let Some(x) = p.get_mut("parameters").filter(|x| x.is_object()) {
            p = x.take()
        }
        let Some(o) = p.as_object() else { return };
        let (act, mode) = (p.s("action"), p.s("mode"));
        let blank = o.keys().all(|k| matches!(k.as_str(), "lastInput" | "reason" | "@system_native_app" | "fundo"));
        let or = |ks: &[&str]| ks.iter().map(|k| p.s(k)).find(|s| !s.trim().is_empty()).unwrap_or_default().trim().to_string();
        if act == "open_live" {
            self.leave_player();
            self.go_home();
            self.open_tab(1);
            return;
        }
        if act == "open_movies" {
            self.leave_player();
            self.go_home();
            self.open_tab(2);
            return;
        }
        if act == "open_fav" {
            self.toggle_live_fav();
            return;
        }
        if act == "open_search" {
            self.leave_player();
            self.go_home();
            self.open_tab(5);
            return;
        }
        if act == "open_guide" {
            self.leave_player();
            self.go_home();
            self.open_guide();
            return;
        }
        if act == "open_subs" {
            self.open_subs_menu();
            return;
        }
        if act == "open_episodes" {
            self.open_episodes_list();
            return;
        }
        if act == "home" || mode == "normal" {
            self.go_home();
            return;
        }
        if blank || act == "resume" || mode == "resume" {
            self.player_unpause();
            return;
        }
        // O mesmo pedido entregue duas vezes seguidas conta uma vez só.
        let stamp = format!("{act}:{}:{}", or(&["requestId", "timestamp"]), or(&["episode_id", "channel_id", "stream_id", "movie_id", "series_id", "id"]));
        let now = now_ms();
        if self.last_link.0 == stamp && now - self.last_link.1 < 1500 {
            return;
        }
        self.last_link = (stamp, now);
        let ext = Some(p.s("ext").trim_start_matches('.').to_string()).filter(|e| !e.is_empty());
        let url = or(&["url", "stream_url"]);
        let season = p.n("season") as i64;
        let ep = if p.n("episode_num") > 0.0 { p.n("episode_num") } else { p.n("episode") } as i64;
        let sid = or(&["series_id"]);
        match act.as_str() {
            "play_live" | "play_channel" => {
                let id = or(&["channel_id", "stream_id", "id"]);
                if !id.is_empty() {
                    self.leave_player();
                    let name = Some(or(&["title", "name"])).filter(|n| !n.is_empty()).unwrap_or("Canal ao vivo".into());
                    self.play_channel(&id, &name, &url);
                    self.from = Origin::Luma
                }
            }
            "play_movie" => {
                let id = or(&["stream_id", "movie_id", "id"]);
                if !id.is_empty() {
                    let mut m = lib::Meta { kind: "movie".into(), ext: ext.unwrap_or("mp4".into()), name: or(&["title", "name"]), icon: p.s("icon"), id, ..Default::default() };
                    if m.name.is_empty() {
                        m.name = "Filme".into()
                    }
                    self.leave_player();
                    let at = lib::progress(&self.st, &m.key()).map_or(0.0, |e| e.n("pos"));
                    self.play(m, at, url)
                }
            }
            "play_series" => {
                let id = or(&["series_id", "id"]);
                if !id.is_empty() {
                    self.leave_player();
                    self.go_home();
                    self.open_detail(Item::new(Kind::Series, &id, &p.s("title"), &p.s("icon")), None)
                }
            }
            "play_episode" => {
                let mut id = or(&["episode_id"]);
                if id.is_empty() && sid.is_empty() {
                    id = or(&["id"])
                }
                let prog = self.st.get("vod_progress");
                let mine = || prog.iter().filter_map(|v| v.as_object()).flat_map(|m| m.values()).filter(|e| !sid.is_empty() && e.s("series_id") == sid);
                let hit = if id.is_empty() { mine().find(|e| ep > 0 && e.n("episode") as i64 == ep && (season == 0 || e.n("season") as i64 == season)).or_else(|| if ep > 0 { None } else { mine().max_by(|a, b| a.n("ts").total_cmp(&b.n("ts"))) }).cloned() } else { lib::progress(&self.st, &format!("e:{id}")) };
                if id.is_empty() {
                    id = hit.as_ref().map(|e| e.s("id")).unwrap_or_default()
                }
                self.leave_player();
                if id.is_empty() || self.ctx.is_none() {
                    if !sid.is_empty() && self.ctx.is_some() {
                        // Sem o id do episódio: abre a série já na temporada pedida.
                        self.go_home();
                        self.open_detail(Item::new(Kind::Series, &sid, &p.s("series_name"), &p.s("icon")), (season > 0 || ep > 0).then_some((season.max(1), ep.max(1))))
                    }
                    return;
                }
                let h = hit.unwrap_or_default();
                let nz = |a: i64, b: f64| if a > 0 { a } else { (b as i64).max(1) };
                let pick = |a: String, k: &str| if a.is_empty() { h.s(k) } else { a };
                let sn = pick(p.s("series_name"), "series_name");
                let (season, ep) = (nz(season, h.n("season")), nz(ep, h.n("episode")));
                let mut title = Some(p.s("title")).filter(|t| !t.is_empty()).unwrap_or(format!("Episódio {ep}"));
                if !sn.is_empty() && !title.contains(&sn) {
                    title = format!("{sn} · {title}")
                }
                let m = lib::Meta { kind: "episode".into(), ext: ext.unwrap_or(pick(String::new(), "ext")), name: title, series_name: sn, icon: pick(p.s("icon"), "icon"), series_id: pick(sid, "series_id"), season, episode: ep, tmdb: p.s("tmdb_id"), imdb: p.s("imdb_id"), id };
                let at = if p.n("resume") > 0.0 { p.n("resume") } else { h.n("pos") };
                self.play(m, at, url)
            }
            _ => {}
        }
    }
    pub fn go_home(&mut self) {
        self.leave_player();
        self.close_pages();
        self.home.tab = 0;
        (self.home.x, self.home.y) = (0, 1);
        self.home.drawer = None;
        self.setup = None;
        self.refresh()
    }
}

#[cfg(test)]
mod waiting {
    #[test]
    fn only_a_request_to_get_ready_waits() {
        for yes in [r#"{"fundo":true}"#, r#"{"parameters":{"fundo":true}}"#] {
            assert!(super::waits(yes))
        }
        for no in ["", "{}", "[1]", r#"{"fundo":false}"#, r#"{"parameters":{"action":"open_live"}}"#] {
            assert!(!super::waits(no))
        }
    }
}
