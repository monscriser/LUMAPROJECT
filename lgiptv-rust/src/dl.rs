//! Lista de desenho. Coordenadas no espaço de 1600×900 da versão web.
use crate::font::{ATLAS, Fonts, W};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}
impl R {
    pub fn grow(self, d: f32) -> R {
        r(self.x - d, self.y - d, self.w + 2.0 * d, self.h + 2.0 * d)
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn mid(self) -> f32 {
        self.y + self.h / 2.0
    }
}
pub const SCREEN: R = r(0.0, 0.0, 1600.0, 900.0);

/// 0xRRGGBBAA
pub type C = u32;
pub fn alpha(c: C, a: f32) -> C {
    c & 0xffff_ff00 | ((c & 255) as f32 * a.clamp(0.0, 1.0)) as u32
}
fn pre(c: C) -> [u8; 4] {
    let a = c & 255;
    let p = |s: u32| (((c >> s & 255) * a + 127) / 255) as u8;
    [p(24), p(16), p(8), a as u8]
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct V {
    pub p: [f32; 2],
    pub uv: [f32; 2],
    pub c: [u8; 4],
    pub b: [f32; 4],
    pub m: [f32; 2],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Batch {
    pub tex: u32,
    pub clip: Option<[i32; 4]>,
    /// recorta um buraco transparente para o vídeo que fica atrás da interface
    pub hole: bool,
    pub start: usize,
    pub n: usize,
}
#[derive(Clone, Copy, PartialEq)]
pub enum A {
    L,
    C,
    R,
}

pub struct Dl {
    pub f: Fonts,
    pub v: Vec<V>,
    pub b: Vec<Batch>,
    pub scale: f32,
    clip: Option<R>,
    /// textos desenhados no quadro, para os testes
    pub said: Option<Vec<(String, R)>>,
    /// áreas clicáveis pelo Magic Remote: (área, linha, coluna)
    pub hits: Vec<(R, i32, i32)>,
}
impl Default for Dl {
    fn default() -> Self {
        Self::new()
    }
}
impl Dl {
    pub fn new() -> Dl {
        Dl { f: Fonts::new(), v: vec![], b: vec![], scale: 1.2, clip: None, said: None, hits: vec![] }
    }
    pub fn begin(&mut self, scale: f32) {
        if self.f.full {
            self.f.reset()
        }
        self.v.clear();
        self.b.clear();
        self.hits.clear();
        self.clip = None;
        self.scale = scale;
        if let Some(s) = &mut self.said {
            s.clear()
        }
    }
    fn quad(&mut self, q: [[f32; 2]; 4], uv: [f32; 4], c: [[u8; 4]; 4], bx: Option<(R, f32)>, mode: f32, tex: u32, hole: bool) {
        let clip = self.clip.map(|c| {
            let s = self.scale;
            [(c.x * s).round() as i32, (c.y * s).round() as i32, (c.w * s).round() as i32, (c.h * s).round() as i32]
        });
        let i = self.v.len();
        let same = self.b.last().is_some_and(|b| (b.tex == tex || tex == 0 || b.tex == 0) && b.clip == clip && b.hole == hole);
        if same {
            let b = self.b.last_mut().unwrap();
            b.n += 4;
            b.tex = b.tex.max(tex)
        } else {
            self.b.push(Batch { tex, clip, hole, start: i, n: 4 })
        }
        let uvs = [[uv[0], uv[1]], [uv[2], uv[1]], [uv[2], uv[3]], [uv[0], uv[3]]];
        for k in 0..4 {
            let b = bx.map_or([0.0; 4], |(r, _)| [q[k][0] - r.x - r.w / 2.0, q[k][1] - r.y - r.h / 2.0, r.w / 2.0, r.h / 2.0]);
            self.v.push(V { p: q[k], uv: uvs[k], c: c[k], b, m: [bx.map_or(-1.0, |x| x.1), mode] })
        }
    }
    fn px(&self, a: R) -> R {
        let s = self.scale;
        let (x, y) = ((a.x * s).round(), (a.y * s).round());
        r(x, y, ((a.x + a.w) * s).round() - x, ((a.y + a.h) * s).round() - y)
    }
    fn shape(&mut self, a: R, rad: f32, c: [C; 4], uv: [f32; 4], tex: u32, hole: bool) {
        let p = self.px(a);
        if p.w <= 0.0 || p.h <= 0.0 || !hole && c.iter().all(|c| c & 255 == 0) {
            return;
        }
        let mode = if tex > 0 { 2.0 } else { 0.0 };
        let c = c.map(pre);
        if rad <= 0.0 {
            return self.quad([[p.x, p.y], [p.right(), p.y], [p.right(), p.bottom()], [p.x, p.bottom()]], uv, c, None, mode, tex, hole);
        }
        let g = p.grow(1.0);
        let (du, dv) = ((uv[2] - uv[0]) / p.w, (uv[3] - uv[1]) / p.h);
        let rad = (rad * self.scale).min(p.w / 2.0).min(p.h / 2.0);
        self.quad([[g.x, g.y], [g.right(), g.y], [g.right(), g.bottom()], [g.x, g.bottom()]], [uv[0] - du, uv[1] - dv, uv[2] + du, uv[3] + dv], c, Some((p, rad)), mode, tex, hole)
    }
    pub fn rect(&mut self, a: R, rad: f32, c: C) {
        self.shape(a, rad, [c; 4], [0.0; 4], 0, false)
    }
    pub fn vgrad(&mut self, a: R, rad: f32, top: C, bot: C) {
        self.shape(a, rad, [top, top, bot, bot], [0.0; 4], 0, false)
    }
    /// Faixa em degradê dentro de um retângulo arredondado; `y0` e `y1` são frações da altura.
    pub fn shade(&mut self, a: R, rad: f32, y0: f32, y1: f32, c0: C, c1: C) {
        let p = self.px(a);
        let (t, b) = ((p.y + p.h * y0).round(), (p.y + p.h * y1).round());
        let c = [pre(c0), pre(c0), pre(c1), pre(c1)];
        self.quad([[p.x, t], [p.right(), t], [p.right(), b], [p.x, b]], [0.0; 4], c, Some((p, rad * self.scale)), 0.0, 0, false)
    }
    pub fn hit(&mut self, a: R, y: usize, x: usize) {
        self.hits.push((a, y as i32, x as i32))
    }
    pub fn hgrad(&mut self, a: R, l: C, rt: C) {
        self.shape(a, 0.0, [l, rt, rt, l], [0.0; 4], 0, false)
    }
    pub fn bordered(&mut self, a: R, rad: f32, c: C, w: f32, border: C) {
        self.rect(a, rad, border);
        self.rect(a.grow(-w), rad - w, c)
    }
    /// Anel de foco: branco por fora, escuro entre ele e o elemento.
    pub fn ring(&mut self, a: R, rad: f32, dark: f32, white: f32) {
        self.rect(a.grow(dark + white), rad + dark + white, 0xffffffff);
        if dark > 0.0 {
            self.rect(a.grow(dark), rad + dark, 0x080b12ff)
        }
    }
    pub fn hole(&mut self, a: R, rad: f32) {
        self.shape(a, rad, [0xffffffff; 4], [0.0; 4], 0, true)
    }
    /// Preenche `a` recortando a imagem; `fy` escolhe a parte vertical (0.3 = web).
    pub fn cover(&mut self, a: R, rad: f32, t: (u32, f32, f32), fy: f32, tint: C) {
        let (k, ka) = (t.1 / t.2, a.w / a.h);
        let uv = if k > ka {
            let u = ka / k;
            [0.5 - u / 2.0, 0.0, 0.5 + u / 2.0, 1.0]
        } else {
            let v = k / ka;
            let o = (1.0 - v) * fy;
            [0.0, o, 1.0, o + v]
        };
        self.shape(a, rad, [tint; 4], uv, t.0, false)
    }
    pub fn contain(&mut self, a: R, t: (u32, f32, f32), tint: C) {
        let s = (a.w / t.1).min(a.h / t.2);
        let (w, h) = (t.1 * s, t.2 * s);
        self.shape(r(a.x + (a.w - w) / 2.0, a.y + (a.h - h) / 2.0, w, h), 0.0, [tint; 4], [0.0, 0.0, 1.0, 1.0], t.0, false)
    }
    pub fn clip(&mut self, c: Option<R>) {
        self.clip = c
    }
    pub fn clipped(&self) -> Option<R> {
        self.clip
    }
    /// Uma linha, centrada verticalmente em `y`. Devolve a largura.
    pub fn text(&mut self, s: &str, x: f32, y: f32, size: f32, w: W, c: C, al: A, max: f32) -> f32 {
        self.styled(s, x, y, size, w, c, al, max, if size >= 30.0 { -size * 0.026 } else { -size * 0.012 }, 0.0)
    }
    pub fn styled(&mut self, s: &str, x: f32, y: f32, size: f32, w: W, c: C, al: A, max: f32, ls: f32, skew: f32) -> f32 {
        if s.is_empty() || max <= 0.0 {
            return 0.0;
        }
        let s = crate::i18n::tr(s);
        let s = self.f.fit(&s, size, w, ls, max);
        let width = self.f.width(&s, size, w, ls);
        let x0 = match al {
            A::L => x,
            A::C => x - width / 2.0,
            A::R => x - width,
        };
        let k = self.scale;
        // Altura das maiúsculas da Inter: 0,727 do tamanho.
        let base = ((y + size * 0.3635) * k).round();
        let px = (size * k).round().max(1.0) as u16;
        let col = pre(c);
        let mut pen = x0;
        for ch in s.chars() {
            let g = self.f.glyph(w, ch, px);
            if g.w > 0 {
                let (gx, gy) = ((pen * k + g.dx).round(), base + g.dy);
                let (x1, y1) = (gx + g.w as f32, gy + g.h as f32);
                let a = ATLAS as f32;
                let (o0, o1) = ((base - gy) * skew, (base - y1) * skew);
                self.quad([[gx + o0, gy], [x1 + o0, gy], [x1 + o1, y1], [gx + o1, y1]], [g.u as f32 / a, g.v as f32 / a, (g.u + g.w) as f32 / a, (g.v + g.h) as f32 / a], [col; 4], None, 1.0, 0, false)
            }
            pen += self.f.width(ch.encode_utf8(&mut [0; 4]), size, w, ls)
        }
        if let Some(l) = &mut self.said {
            l.push((s, r(x0, y - size / 2.0, width, size)))
        }
        width
    }
    pub fn para(&mut self, s: &str, x: f32, y: f32, size: f32, w: W, c: C, max: f32, lines: usize, lh: f32) -> usize {
        let s = crate::i18n::tr(s);
        let l = self.f.wrap(&s, size, w, 0.0, max, lines);
        for (i, t) in l.iter().enumerate() {
            self.text(t, x, y + lh * i as f32, size, w, c, A::L, max + 1.0);
        }
        l.len()
    }
    /// Ícone centrado em (x, y).
    pub fn icon(&mut self, n: &'static str, x: f32, y: f32, size: f32, c: C) {
        let k = self.scale;
        let g = self.f.icon(n, (size * k).round() as u16);
        let (gx, gy) = ((x * k - g.w as f32 / 2.0).round(), (y * k - g.h as f32 / 2.0).round());
        let a = ATLAS as f32;
        self.quad([[gx, gy], [gx + g.w as f32, gy], [gx + g.w as f32, gy + g.h as f32], [gx, gy + g.h as f32]], [g.u as f32 / a, g.v as f32 / a, (g.u + g.w) as f32 / a, (g.v + g.h) as f32 / a], [pre(c); 4], None, 1.0, 0, false)
    }
    pub fn tw(&mut self, s: &str, size: f32, w: W) -> f32 {
        let s = crate::i18n::tr(s);
        self.f.width(&s, size, w, if size >= 30.0 { -size * 0.026 } else { -size * 0.012 })
    }
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn junta_em_poucos_lotes() {
        let mut d = Dl::new();
        d.begin(1.2);
        for i in 0..12 {
            d.rect(r(i as f32 * 60.0, 0.0, 50.0, 50.0), 8.0, 0xffffffff);
            d.text("Teste", i as f32 * 60.0, 20.0, 20.0, W::M, 0xffffffff, A::L, 90.0);
        }
        assert_eq!(d.b.len(), 1);
        d.cover(r(0.0, 0.0, 10.0, 10.0), 2.0, (3, 10.0, 20.0), 0.3, 0xffffffff);
        d.cover(r(0.0, 0.0, 10.0, 10.0), 2.0, (4, 10.0, 20.0), 0.3, 0xffffffff);
        d.hole(r(0.0, 0.0, 10.0, 10.0), 0.0);
        assert_eq!(d.b.len(), 3);
        assert_eq!(d.b.iter().map(|b| b.n).sum::<usize>(), d.v.len());
        assert_eq!(pre(0xffffff80), [128; 4]);
    }
}
