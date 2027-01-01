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
// Letras e números fecham um bloco de 6 por 6, com três teclas largas embaixo.
pub const BLOCK: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890";
pub const BLOCK_ROWS: usize = 7;
pub fn block_cols(row: usize) -> usize {
    if row < 6 { 6 } else { 3 }
}
pub fn block_type(q: &mut String, row: usize, col: usize) {
    match BLOCK.as_bytes().get(row * 6 + col) {
        None if col == 1 => {
            q.pop();
        }
        None if col == 2 => q.clear(),
        c if q.chars().count() < 44 => q.push(c.map_or(' ', |c| *c as char)),
        _ => {}
    }
}
/// Setas na janela de texto: teclado à esquerda; a linha BLOCK_ROWS são os dois botões à direita.
pub fn ask_move(k: Key, y: &mut usize, x: &mut usize) {
    let keys = *y < BLOCK_ROWS;
    (*y, *x) = match k {
        Key::Left if keys => (*y, x.saturating_sub(1)),
        Key::Left if *x == 0 => (BLOCK_ROWS - 1, 2),
        Key::Left => (*y, 0),
        Key::Right if keys && *x + 1 < block_cols(*y) => (*y, *x + 1),
        Key::Right if keys => (BLOCK_ROWS, 0),
        Key::Right => (*y, 1),
        Key::Up if !keys => (BLOCK_ROWS - 2, 5),
        Key::Up if *y + 1 == BLOCK_ROWS => (*y - 1, *x * 2),
        Key::Up => (y.saturating_sub(1), *x),
        Key::Down if *y + 2 == BLOCK_ROWS => (*y + 1, *x / 2),
        Key::Down if *y + 1 == BLOCK_ROWS => (BLOCK_ROWS, 0),
        Key::Down if keys => (*y + 1, *x),
        _ => (*y, *x),
    }
}
/// Teclas de 72 por 76; a linha n vira a linha `base + n` do foco.
pub fn block_draw(d: &mut Dl, x: f32, y: f32, base: usize, focus: Option<(usize, usize)>) {
    for k in 0..BLOCK_ROWS {
        let n = block_cols(k);
        let w = if n == 6 { 72.0 } else { 152.0 };
        for j in 0..n {
            let a = r(x + (w + 8.0) * j as f32, y + 84.0 * k as f32, w, 76.0);
            let on = focus == Some((k, j));
            if on {
                d.ring(a, 10.0, 3.0, 3.0);
            }
            d.rect(a, 10.0, if on { WHITE } else { 0xffffff15 });
            let (t, size) = if n == 6 { (&BLOCK[k * 6 + j..k * 6 + j + 1], 28.0) } else { (["Espaço", "Apagar", "Limpar"][j], 24.0) };
            d.text(t, a.x + a.w / 2.0, a.mid(), size, W::M, if on { DARK } else { WHITE }, A::C, a.w);
            d.hit(a, base + k, j)
        }
    }
}
