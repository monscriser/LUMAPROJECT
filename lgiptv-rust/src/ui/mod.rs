//! Telas. Cada uma desenha direto do estado; nada é reconstruído ao mover o foco.
pub mod detail;
pub mod guide;
pub mod home;
pub mod multi;
pub mod player;
pub mod replay;
#[cfg(test)]
mod tests;

use crate::app::{App, Key};
use crate::dl::{A, C, Dl, R, alpha, r};
use crate::font::W;
use crate::media::Ev;

pub const BG: C = 0x080b12ff;
pub const PINK: C = 0xff3866ff;
pub const WHITE: C = 0xffffffff;
pub const DARK: C = 0x090d16ff;
pub const DIM: C = 0xced8e5ff;

pub enum Page {
    /// lugar reservado enquanto a tela trata uma tecla
    Busy,
    Detail(Box<detail::Detail>),
    Guide(Box<guide::Guide>),
    Replay(Box<replay::Replay>),
    Multi(Box<multi::Multi>),
}
impl Page {
    pub fn point(&mut self, r: usize, c: usize) -> bool {
        match self {
            Page::Detail(p) => p.point(r, c),
            Page::Guide(p) => p.point(r, c),
            Page::Replay(p) => p.point(r, c),
            Page::Multi(p) => p.point(r, c),
            Page::Busy => false,
        }
    }
}

impl App {
    /// Empresta a tela do topo sem prender o aplicativo. `f` devolve se ela continua aberta.
    fn with_page(&mut self, f: impl FnOnce(&mut App, &mut Page) -> bool) {
        let Some(i) = self.pages.len().checked_sub(1) else { return };
        let mut p = std::mem::replace(&mut self.pages[i], Page::Busy);
        let keep = f(self, &mut p);
        let still = matches!(self.pages.get(i), Some(Page::Busy));
        if keep && still {
            self.pages[i] = p;
            return;
        }
        if still {
            self.pages.remove(i);
        }
        self.leave_page(p)
    }
    fn leave_page(&mut self, p: Page) {
        match p {
            // Sem outro vídeo aberto por cima, solta o decodificador.
            Page::Guide(_) | Page::Multi(_) if self.player.is_none() => (0..4).for_each(|i| self.media.close(i)),
            _ => {}
        }
        self.refresh()
    }
    pub fn page_key(&mut self, k: Key) {
        self.with_page(|a, p| match p {
            Page::Detail(p) => p.key(a, k),
            Page::Guide(p) => p.key(a, k),
            Page::Replay(p) => p.key(a, k),
            Page::Multi(p) => p.key(a, k),
            Page::Busy => false,
        })
    }
    pub fn draw_page(&mut self, d: &mut Dl) {
        self.with_page(|a, p| {
            match p {
                Page::Detail(p) => p.draw(a, d),
                Page::Guide(p) => p.draw(a, d),
                Page::Replay(p) => p.draw(a, d),
                Page::Multi(p) => p.draw(a, d),
                Page::Busy => {}
            }
            true
        })
    }
    pub fn pages_tick(&mut self) {
        if self.player.is_none() {
            self.with_page(|a, p| {
                match p {
                    Page::Guide(p) => p.tick(a),
                    Page::Multi(p) => p.tick(a),
                    _ => {}
                }
                true
            })
        }
    }
    pub fn close_pages(&mut self) {
        while let Some(p) = self.pages.pop() {
            self.leave_page(p)
        }
    }
    pub fn pages_suspend(&mut self, on: bool) {
        if self.player.is_none() {
            self.with_page(|a, p| {
                match p {
                    Page::Guide(p) => p.suspend(a, on),
                    Page::Multi(p) => p.suspend(a, on),
                    _ => {}
                }
                true
            })
        }
    }
    pub fn live_video(&self) -> bool {
        matches!(self.pages.last(), Some(Page::Guide(_) | Page::Multi(_)))
    }
    pub fn media_tick(&mut self, dt: f64) {
        let l = self.media.poll(dt);
        if self.player.is_some() {
            for (i, e) in l {
                self.player_event(i, e)
            }
            self.player_tick()
        } else {
            for (i, e) in l {
                self.page_event(i, e)
            }
        }
    }
    fn page_event(&mut self, i: usize, e: Ev) {
        self.with_page(|a, p| {
            match p {
                Page::Guide(p) => p.event(a, e),
                Page::Multi(p) => p.event(a, i, e),
                _ => {}
            }
            true
        })
    }
}

// ---- peças comuns ----
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    Main,
    Pink,
}
pub fn btn_w(d: &mut Dl, label: &str, icon: bool) -> f32 {
    let t = d.tw(label, 22.0, W::M);
    54.0 + t + if icon { 26.0 + if label.is_empty() { 0.0 } else { 13.0 } } else { 0.0 }
}
/// Botão da Sessão. Conteúdo centrado.
pub fn btn(d: &mut Dl, a: R, label: &str, icon: Option<&'static str>, focus: bool, look: Look) {
    let rad = 13.0;
    let (mut c, mut ic) = (WHITE, WHITE);
    if focus {
        d.ring(a, rad, 3.0, 3.0);
        d.rect(a, rad, WHITE);
        c = DARK;
        ic = if look == Look::Main { 0xed174dff } else { 0x11151cff }
    } else {
        match look {
            Look::Main => d.rect(a, rad, 0xf42b5cff),
            Look::Pink => {
                d.bordered(a, rad, 0x291625ff, 1.0, 0xf03c69ff);
                (c, ic) = (0xff84a3ff, 0xff84a3ff)
            }
            Look::Plain => d.bordered(a, rad, 0x28303fff, 1.0, 0x4a5160ff),
        }
    }
    let max = a.w - 28.0 - if icon.is_some() { 39.0 } else { 0.0 };
    let t = d.tw(label, 22.0, W::M).min(max);
    let w = t + if icon.is_some() { if label.is_empty() { 26.0 } else { 39.0 } } else { 0.0 };
    let mut x = a.x + (a.w - w) / 2.0;
    if let Some(i) = icon {
        d.icon(i, x + 13.0, a.mid(), 26.0, ic);
        x += 39.0
    }
    d.text(label, x, a.mid(), 22.0, W::M, c, A::L, max + 1.0);
}
pub fn circle(d: &mut Dl, a: R, icon: &'static str, focus: bool) {
    let rad = a.w / 2.0;
    if focus {
        d.ring(a, rad, 3.0, 3.0);
        d.rect(a, rad, WHITE)
    } else {
        d.bordered(a, rad, 0x28303fff, 2.0, 0xa9adb5ff)
    }
    d.icon(icon, a.x + rad, a.mid(), 26.0, if focus { DARK } else { WHITE })
}
/// Fundo de uma linha de lista. Devolve a cor do texto.
pub fn line(d: &mut Dl, a: R, focus: bool, chosen: bool) -> C {
    match (focus, chosen) {
        (true, true) => {
            d.ring(a, 10.0, 0.0, 4.0);
            d.rect(a, 10.0, 0x401a2bff);
            0xff86a6ff
        }
        (true, false) => {
            d.ring(a, 10.0, 3.0, 3.0);
            d.rect(a, 10.0, WHITE);
            DARK
        }
        (false, true) => {
            d.rect(a, 10.0, 0x271123ff);
            0xff7194ff
        }
        _ => {
            d.rect(a, 10.0, 0xffffff0c);
            WHITE
        }
    }
}
pub fn meter(d: &mut Dl, a: R, k: f64) {
    let rad = a.h / 2.0;
    d.rect(a, rad, 0xffffff40);
    if k > 0.0 {
        d.rect(r(a.x, a.y, (a.w * k.min(1.0) as f32).max(a.h), a.h), rad, PINK)
    }
}
/// Rolagem de lista: primeiro item visível, mantendo o cursor na quinta linha.
pub fn window(cur: usize, n: usize, rows: usize, lead: usize) -> usize {
    cur.saturating_sub(lead).min(n.saturating_sub(rows))
}
pub fn scrim(d: &mut Dl, c: C) {
    d.rect(crate::dl::SCREEN, 0.0, c)
}
pub fn fade(c: C, a: f32) -> C {
    alpha(c, a)
}

// ---- teclado na tela ----
pub const KB: [&str; 3] = ["ABCDEFGHIJKLM", "NOPQRSTUVWXYZ", "1234567890"];
pub fn kb_cols(row: usize) -> usize {
    let _ = row;
    13
}
pub fn kb_type(q: &mut String, row: usize, col: usize) {
    if row == 2 && col > 9 {
        match col {
            10 => q.push(' '),
            11 => {
                q.pop();
            }
            _ => q.clear(),
        }
    } else if let Some(c) = KB[row].chars().nth(col) {
        q.push(c)
    }
    if q.chars().count() > 44 {
        q.pop();
    }
}
/// Desenha a caixa de texto e as teclas; a linha n do teclado vira a linha `base + n` do foco.
pub fn kb_draw(d: &mut Dl, x: f32, y: f32, w: f32, q: &str, hint: &str, base: usize, focus: Option<(usize, usize)>) {
    let b = r(x, y, w, 76.0);
    d.bordered(b, 12.0, 0x151c28ff, 2.0, 0x4d525cff);
    d.text(if q.is_empty() { hint } else { q }, x + 22.0, b.mid(), 27.0, W::R, WHITE, A::L, w - 44.0);
    for (k, s) in KB.iter().enumerate() {
        let mut kx = x;
        let mut keys: Vec<String> = s.chars().map(String::from).collect();
        if k == 2 {
            keys.extend(["Espaço".into(), "Apagar".into(), "Limpar".into()])
        }
        for (j, t) in keys.iter().enumerate() {
            let a = r(kx, y + 101.0 + 57.0 * k as f32, if t.chars().count() > 1 { 120.0 } else { 52.0 }, 47.0);
            let on = focus == Some((k, j));
            if on {
                d.ring(a, 8.0, 3.0, 3.0);
            }
            d.rect(a, 8.0, if on { WHITE } else { 0xffffff15 });
            d.text(t, a.x + a.w / 2.0, a.mid(), 22.0, W::R, if on { DARK } else { WHITE }, A::C, a.w);
            d.hit(a, base + k, j);
            kx += a.w + 8.0
        }
    }
}
