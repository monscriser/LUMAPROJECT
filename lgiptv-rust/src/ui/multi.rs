//! Multiview: até quatro canais, um só com som. Os vídeos entram um de cada vez.
use super::*;
use crate::catalog::Chan;
use crate::dl::SCREEN;
use crate::media::Open;

pub struct Multi {
    list: Vec<Chan>,
    pub tiles: Vec<Tile>,
    pub cur: usize,
    pub zoom: bool,
    /// só a janela selecionada tem vídeo
    single: bool,
    osd: f64,
    next_start: f64,
    num: (String, f64),
}
pub struct Tile {
    pub ch: usize,
    state: St,
    since: f64,
}
#[derive(PartialEq, Clone, Debug)]
enum St {
    Wait,
    Loading,
    On,
    Err,
}
impl App {
    pub fn open_multi(&mut self) {
        let Some(l) = self.home.live.clone() else { return };
        let list: Vec<Chan> = self.home.chans.iter().map(|i| l.chans[*i].clone()).collect();
        if list.is_empty() {
            return;
        }
        let forced = self.st.text("iptv_multiview_tiles").parse::<usize>().ok().filter(|n| (2..=4).contains(n));
        let single = self.media.at_once() < 2;
        let n = forced.unwrap_or(if single { 2 } else { 4 }).min(self.media.max()).min(list.len());
        if n < 2 {
            return self.say(if self.media.max() < 2 { "Esta TV só reproduz um canal por vez." } else { "É preciso pelo menos dois canais na lista." });
        }
        (0..4).for_each(|i| self.media.close(i));
        let tiles = (0..n).map(|i| Tile { ch: (self.home.chan + i) % list.len(), state: St::Wait, since: 0.0 }).collect();
        self.pages.push(Page::Multi(Box::new(Multi { list, tiles, cur: 0, zoom: false, single, osd: self.t + 4.0, next_start: 0.0, num: Default::default() })))
    }
}
impl Multi {
    fn rect(&self, i: usize) -> R {
        if self.zoom {
            return if i == self.cur { SCREEN } else { r(-10.0, -10.0, 1.0, 1.0) };
        }
        match (self.tiles.len(), i) {
            (2, i) => r(4.0 + 798.0 * i as f32, 226.0, 794.0, 447.0),
            (3, 0) => r(4.0, 226.0, 794.0, 447.0),
            (3, i) => r(802.0, 4.0 + 448.0 * (i - 1) as f32, 794.0, 444.0),
            (_, i) => r(4.0 + 798.0 * (i % 2) as f32, 4.0 + 448.0 * (i / 2) as f32, 794.0, 444.0),
        }
    }
    fn place(&self, a: &mut App) {
        for i in 0..self.tiles.len() {
            a.media.place(i, self.rect(i));
            a.media.mute(i, i != self.cur)
        }
    }
    fn tune(&mut self, a: &mut App, i: usize, ch: usize) {
        a.media.close(i);
        self.tiles[i] = Tile { ch, state: St::Wait, since: a.t };
        self.osd = a.t + 4.0
    }
    pub fn point(&mut self, _: usize, i: usize) -> bool {
        let m = !self.zoom && self.cur != i;
        if m {
            self.cur = i
        }
        m
    }
    pub fn suspend(&mut self, a: &mut App, on: bool) {
        for i in 0..self.tiles.len() {
            if on {
                a.media.close(i)
            }
            self.tiles[i].state = St::Wait
        }
        self.next_start = if on { f64::MAX } else { a.t }
    }
    pub fn event(&mut self, a: &mut App, i: usize, e: Ev) {
        let Some(t) = self.tiles.get_mut(i) else { return };
        match e {
            Ev::Loaded { .. } | Ev::Playing | Ev::Time(_) if t.state != St::On => {
                t.state = St::On;
                self.next_start = self.next_start.min(a.t + 0.6);
                a.media.mute(i, i != self.cur)
            }
            // Transmissão que caiu depois de tocar: reabre.
            Ev::Ended if t.state == St::On => {
                a.media.close(i);
                t.state = St::Wait;
                self.next_start = self.next_start.min(a.t + 0.6)
            }
            Ev::Error(_) | Ev::Ended => {
                a.media.close(i);
                t.state = St::Err;
                self.next_start = self.next_start.min(a.t + 0.6)
            }
            _ => return,
        }
        a.dirty = true
    }
    pub fn tick(&mut self, a: &mut App) {
        if self.single {
            // O vídeo acompanha a seleção.
            for i in (0..self.tiles.len()).filter(|i| *i != self.cur) {
                if self.tiles[i].state != St::Wait {
                    a.media.close(i);
                    self.tiles[i].state = St::Wait;
                    self.next_start = self.next_start.min(a.t + 0.3);
                    a.dirty = true
                }
            }
        }
        if self.osd > 0.0 && a.t >= self.osd {
            self.osd = 0.0;
            a.dirty = true
        }
        if a.t >= self.next_start
            && let Some(i) = self.tiles.iter().enumerate().position(|(i, t)| t.state == St::Wait && (!self.single || i == self.cur))
        {
            let c = &self.list[self.tiles[i].ch];
            if let Some(u) = a.live_urls(c).first() {
                a.media.open(i, &Open { url: u.clone(), start: 0.0, live: true, muted: i != self.cur });
                a.media.place(i, self.rect(i))
            }
            self.tiles[i].state = St::Loading;
            self.tiles[i].since = a.t;
            // Abrir todos juntos esgota o decodificador: espera este começar ou 3,5 s.
            self.next_start = a.t + 3.5;
            a.dirty = true
        }
        for i in 0..self.tiles.len() {
            if self.tiles[i].state == St::Loading && a.t - self.tiles[i].since > 25.0 {
                a.media.close(i);
                self.tiles[i].state = St::Err;
                a.dirty = true
            }
        }
        if !self.num.0.is_empty() && a.t >= self.num.1 {
            self.commit(a)
        }
    }
    fn commit(&mut self, a: &mut App) {
        let n: usize = std::mem::take(&mut self.num.0).parse().unwrap_or(0);
        if n >= 1 && n <= self.list.len() { self.tune(a, self.cur, n - 1) } else { a.say(format!("Não há canal {n}. A lista tem {}.", self.list.len())) }
        a.dirty = true
    }
    pub fn key(&mut self, a: &mut App, k: Key) -> bool {
        self.osd = a.t + 4.0;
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
        // Vizinhos por posição: 0 1 / 2 3; com três, o da esquerda ocupa a altura toda.
        let n = self.tiles.len();
        let go = match (k, n, self.cur) {
            (Key::Left, 3, 1 | 2) => Some(0),
            (Key::Right, 3, 0) => Some(1),
            (Key::Up, 3, 2) => Some(1),
            (Key::Down, 3, 1) => Some(2),
            (_, 3, _) => None,
            (Key::Left, _, c) if c % 2 == 1 => Some(c - 1),
            (Key::Right, _, c) if c % 2 == 0 && c + 1 < n => Some(c + 1),
            (Key::Up, _, c) if c >= 2 => Some(c - 2),
            (Key::Down, _, c) if c + 2 < n => Some(c + 2),
            _ => None,
        };
        match k {
            Key::Left | Key::Right | Key::Up | Key::Down => {
                if let Some(i) = go.filter(|_| !self.zoom) {
                    self.cur = i;
                    self.place(a)
                }
            }
            Key::Ok => {
                self.zoom = !self.zoom;
                self.place(a)
            }
            Key::ChUp | Key::ChDown => {
                let len = self.list.len();
                let d = if k == Key::ChUp { len - 1 } else { 1 };
                let mut c = self.tiles[self.cur].ch;
                // Pula o que já está em outra janela.
                for _ in 0..len {
                    c = (c + d) % len;
                    if self.tiles.iter().all(|t| t.ch != c) {
                        self.tune(a, self.cur, c);
                        return true;
                    }
                }
                a.say("Todos os canais desta lista já estão na tela.")
            }
            Key::Digit(n) if self.num.0.len() < 4 && (n > 0 || !self.num.0.is_empty()) => {
                self.num.0.push((b'0' + n) as char);
                self.num.1 = a.t + 2.0
            }
            Key::Back if self.zoom => {
                self.zoom = false;
                self.place(a)
            }
            Key::Back | Key::Blue | Key::Stop => {
                // O canal com som fica selecionado na lista.
                let id = &self.list[self.tiles[self.cur].ch].id;
                if let Some(l) = a.home.live.clone()
                    && let Some(i) = a.home.chans.iter().position(|c| l.chans[*c].id == *id)
                {
                    a.home.chan = i;
                    let m = a.home.mode.clone();
                    a.set_live(&m, true)
                }
                return false;
            }
            _ => {}
        }
        true
    }
    pub fn draw(&mut self, _: &mut App, d: &mut Dl) {
        d.rect(SCREEN, 0.0, 0x000000ff);
        for (i, t) in self.tiles.iter().enumerate() {
            if self.zoom && i != self.cur {
                continue;
            }
            let b = self.rect(i);
            if i == self.cur && !self.zoom {
                d.rect(b.grow(4.0), 0.0, WHITE)
            }
            d.rect(b, 0.0, 0x0c111cff);
            let c = &self.list[t.ch];
            match t.state {
                St::On => d.hole(b, 0.0),
                St::Err => {
                    d.text("Sem imagem", b.x + b.w / 2.0, b.mid() - 18.0, 26.0, W::B, WHITE, A::C, b.w - 40.0);
                    d.text("Use CH+ ou CH− para trocar de canal", b.x + b.w / 2.0, b.mid() + 20.0, 19.0, W::R, DIM, A::C, b.w - 40.0);
                }
                _ => {
                    d.text(if self.single && i != self.cur { "Selecione para assistir aqui" } else if t.state == St::Wait { "Aguardando…" } else { "Carregando…" }, b.x + b.w / 2.0, b.mid(), 22.0, W::R, DIM, A::C, b.w - 40.0);
                }
            }
            if i == self.cur && self.osd > 0.0 || t.state != St::On {
                let w = d.tw(&c.name, 22.0, W::M).min(b.w - 100.0) + 36.0;
                let l = r(b.x + 20.0, b.y + 20.0, w, 46.0);
                d.rect(l, 10.0, 0x080b12d9);
                d.text(&c.name, l.x + 18.0, l.mid(), 22.0, W::M, WHITE, A::L, w);
            }
            d.hit(b, 0, i)
        }
        if self.osd > 0.0 {
            let s = "Setas: trocar janela   ·   OK: ampliar   ·   CH+/−: trocar canal   ·   Voltar: sair";
            let w = d.tw(s, 19.0, W::R) + 50.0;
            let b = r(800.0 - w / 2.0, 832.0, w, 50.0);
            d.rect(b, 12.0, 0x080b12e6);
            d.text(s, 800.0, b.mid(), 19.0, W::R, WHITE, A::C, w);
        }
        if !self.num.0.is_empty() {
            let n = self.num.0.parse::<usize>().unwrap_or(0);
            number(d, &self.num.0, self.list.get(n.wrapping_sub(1)).map_or("", |c| &c.name))
        }
    }
}
/// Número digitado no controle.
pub fn number(d: &mut Dl, n: &str, name: &str) {
    let w = d.tw(name, 24.0, W::M).min(600.0) + d.tw(n, 52.0, W::B) + 90.0;
    let b = r(1540.0 - w, 50.0, w, 96.0);
    d.rect(b, 14.0, 0x080b12e6);
    let nw = d.text(n, b.x + 30.0, b.mid(), 52.0, W::B, WHITE, A::L, 300.0);
    d.text(name, b.x + 54.0 + nw, b.mid(), 24.0, W::M, DIM, A::L, 600.0);
}
