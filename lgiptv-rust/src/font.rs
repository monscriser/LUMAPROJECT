//! Texto e ícones: rasteriza sob demanda num atlas de 1 byte por pixel.
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum W {
    R,
    M,
    B,
}
pub const ATLAS: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    G(W, char, u16),
    I(&'static str, u16),
}
#[derive(Clone, Copy, Default)]
pub struct Glyph {
    pub u: u16,
    pub v: u16,
    pub w: u16,
    pub h: u16,
    pub dx: f32,
    pub dy: f32,
}
pub struct Fonts {
    f: [fontdue::Font; 3],
    map: HashMap<Key, Glyph>,
    adv: HashMap<(W, char), f32>,
    pub pix: Vec<u8>,
    /// linhas do atlas alteradas desde o último envio
    pub dirty: Option<(usize, usize)>,
    pen: (usize, usize, usize),
    pub full: bool,
}
impl Default for Fonts {
    fn default() -> Self {
        Self::new()
    }
}
impl Fonts {
    pub fn new() -> Fonts {
        let l = |b: &[u8]| fontdue::Font::from_bytes(b, fontdue::FontSettings { scale: 48.0, ..Default::default() }).expect("fonte embutida");
        Fonts {
            f: [l(include_bytes!("../assets/fonts/inter-r.ttf")), l(include_bytes!("../assets/fonts/inter-m.ttf")), l(include_bytes!("../assets/fonts/inter-b.ttf"))],
            map: HashMap::new(),
            adv: HashMap::new(),
            pix: vec![0; ATLAS * ATLAS],
            dirty: None,
            pen: (1, 1, 0),
            full: false,
        }
    }
    fn face(&self, w: W) -> &fontdue::Font {
        &self.f[w as usize]
    }
    /// Avanço por unidade de tamanho.
    fn advance(&mut self, w: W, c: char) -> f32 {
        if let Some(a) = self.adv.get(&(w, c)) {
            return *a;
        }
        let a = self.face(w).metrics(c, 100.0).advance_width / 100.0;
        self.adv.insert((w, c), a);
        a
    }
    pub fn width(&mut self, s: &str, size: f32, w: W, ls: f32) -> f32 {
        s.chars().map(|c| self.advance(w, c) * size + ls).sum::<f32>()
    }
    /// Corta com reticências para caber em `max`.
    pub fn fit(&mut self, s: &str, size: f32, w: W, ls: f32, max: f32) -> String {
        if self.width(s, size, w, ls) <= max {
            return s.into();
        }
        let dots = self.advance(w, '…') * size;
        let (mut x, mut o) = (0.0, String::new());
        for c in s.chars() {
            x += self.advance(w, c) * size + ls;
            if x + dots > max {
                break;
            }
            o.push(c)
        }
        o.trim_end().to_string() + "…"
    }
    pub fn wrap(&mut self, s: &str, size: f32, w: W, ls: f32, max: f32, lines: usize) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for para in s.split('\n') {
            let mut cur = String::new();
            for word in para.split_whitespace() {
                let t = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
                if cur.is_empty() || self.width(&t, size, w, ls) <= max {
                    cur = t
                } else {
                    out.push(std::mem::replace(&mut cur, word.into()))
                }
            }
            if !cur.is_empty() {
                out.push(cur)
            }
        }
        if out.len() > lines {
            let rest = out[lines - 1..].join(" ");
            out.truncate(lines - 1);
            out.push(rest)
        }
        out.iter().map(|l| self.fit(l, size, w, ls, max)).collect()
    }
    pub fn reset(&mut self) {
        self.map.clear();
        self.pix.fill(0);
        self.dirty = Some((0, ATLAS));
        self.pen = (1, 1, 0);
        self.full = false
    }
    fn place(&mut self, k: Key, w: usize, h: usize, px: &[u8], dx: f32, dy: f32) -> Glyph {
        if w == 0 || h == 0 {
            self.map.insert(k, Glyph::default());
            return Glyph::default();
        }
        if self.pen.0 + w + 1 > ATLAS {
            self.pen = (1, self.pen.1 + self.pen.2 + 1, 0)
        }
        if self.pen.1 + h + 1 > ATLAS || w + 2 > ATLAS {
            self.full = true;
            return Glyph::default();
        }
        let (x, y) = (self.pen.0, self.pen.1);
        for r in 0..h {
            self.pix[(y + r) * ATLAS + x..][..w].copy_from_slice(&px[r * w..][..w])
        }
        self.pen = (x + w + 1, y, self.pen.2.max(h));
        let d = self.dirty.unwrap_or((y, y));
        self.dirty = Some((d.0.min(y), d.1.max(y + h)));
        let g = Glyph { u: x as u16, v: y as u16, w: w as u16, h: h as u16, dx, dy };
        self.map.insert(k, g);
        g
    }
    /// `px` é o tamanho em pixels da tela.
    pub fn glyph(&mut self, w: W, c: char, px: u16) -> Glyph {
        let k = Key::G(w, c, px);
        if let Some(g) = self.map.get(&k) {
            return *g;
        }
        let f = self.face(w);
        let c = if c > ' ' && f.lookup_glyph_index(c) == 0 { '?' } else { c };
        let (m, b) = f.rasterize(c, px as f32);
        self.place(k, m.width, m.height, &b, m.xmin as f32, -(m.ymin as f32) - m.height as f32)
    }
    pub fn icon(&mut self, name: &'static str, px: u16) -> Glyph {
        let k = Key::I(name, px);
        if let Some(g) = self.map.get(&k) {
            return *g;
        }
        let b = raster(name, px as usize);
        self.place(k, px as usize, px as usize, &b, 0.0, 0.0)
    }
}

/// Ícones da versão web (24×24), mais os que lá eram caracteres especiais.
pub fn path(n: &str) -> &'static str {
    match n {
        "play" => "M6 3v18l15-9z",
        "pause" => "M6 4h4v16H6zM14 4h4v16h-4z",
        "prev" => "M5 4v16M20 4L8 12l12 8z",
        "next" => "M19 4v16M4 4l12 8-12 8z",
        "plus" => "M12 4v16M4 12h16",
        "check" => "M4 12l5 5L20 6",
        "list" => "M9 6h12M9 12h12M9 18h12M3 6h1M3 12h1M3 18h1",
        "search" => "M17 10a7 7 0 1 1-14 0a7 7 0 0 1 14 0M15 15l6 6",
        "gear" => "M3 7h7m5 0h6M3 17h3m5 0h10M10 7a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0M6 17a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0",
        "back" => "M20 12H4m7-7-7 7 7 7",
        "tv" => "M3 5h18v13H3zM8 21h8M9 2l3 3 3-3",
        "down" => "M5 9l7 7 7-7",
        "up" => "M5 15l7-7 7 7",
        "right" => "M9 5l7 7-7 7",
        "left" => "M15 5l-7 7 7 7",
        "signal" => "M9 8a5 5 0 0 0 0 8M15 8a5 5 0 0 1 0 8M6 5a9 9 0 0 0 0 14M18 5a9 9 0 0 1 0 14M11 12h2",
        "star" | "starfill" => "M12 3l2.8 5.8 6.4.9-4.6 4.4 1.1 6.3L12 17.4l-5.7 3 1.1-6.3L2.8 9.7l6.4-.9z",
        "back10" => "M4 5v5h5M4.6 10a8 8 0 1 1-.4 4.5",
        "fwd30" => "M20 5v5h-5M19.4 10a8 8 0 1 0 .4 4.5",
        "audio" => "M4 14v-2a8 8 0 0 1 16 0v2M4 14h3v6H4zM17 14h3v6h-3z",
        "cc" => "M3 5h18v14H3zM10.5 10.5a2 2 0 1 0 0 3M17 10.5a2 2 0 1 0 0 3",
        "speed" => "M4.5 18a9 9 0 1 1 15 0M12 14l4-5",
        "skip" => "M4 7h9M4 12h9M4 17h9M16 8l4 4-4 4",
        "close" => "M5 5l14 14M19 5L5 19",
        "grid" => "M3 4h8v7H3zM13 4h8v7h-8zM3 13h8v7H3zM13 13h8v7h-8z",
        "pip" => "M3 5h18v14H3zM12 12h6v4h-6z",
        "clock" => "M21 12a9 9 0 1 1-18 0a9 9 0 0 1 18 0M12 7v5l3 2",
        "phone" => "M7 2h10v20H7zM11 18h2",
        "logo" => "M3.65 3.65Q3.65 1.04 6.78 2.61L20.35 9.91Q23.48 12 20.35 14.09L6.78 21.39Q3.65 22.96 3.65 20.35Z",
        "logoin" => "M7.3 7.3L15.65 12L7.3 16.7Z",
        "timer" => "M19 14a7 7 0 1 1-14 0a7 7 0 0 1 14 0M12 14V10.5M10 3h4M12 3v4M18.5 7.5l1.5-1.5",
        "dot" => "M12 8a4 4 0 1 0 .01 0z",
        _ => "M4 4h16v16H4z",
    }
}
fn filled(n: &str) -> bool {
    matches!(n, "play" | "pause" | "starfill" | "dot" | "logo" | "logoin")
}
type P = (f32, f32);
/// Converte o caminho SVG em polilinhas.
fn flatten(d: &str) -> Vec<Vec<P>> {
    let mut toks: Vec<Result<char, f32>> = vec![];
    let b: Vec<char> = d.chars().collect();
    let mut i = 0;
    let (mut arc, mut argn) = (false, 0);
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphabetic() {
            toks.push(Ok(c));
            arc = c == 'a' || c == 'A';
            argn = 0;
            i += 1
        } else if c == ' ' || c == ',' {
            i += 1
        } else {
            let s = i;
            // Marcadores de arco podem vir grudados: "01-.4".
            if arc && matches!(argn % 7, 3 | 4) {
                i += 1
            } else {
                i += 1;
                let mut dot = c == '.';
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == '.' && !dot) {
                    dot |= b[i] == '.';
                    i += 1
                }
            }
            argn += 1;
            toks.push(Err(b[s..i].iter().collect::<String>().parse().unwrap_or(0.0)))
        }
    }
    let (mut out, mut cur, mut p, mut cmd, mut k): (Vec<Vec<P>>, Vec<P>, P, char, usize) = (vec![], vec![], (0.0, 0.0), 'M', 0);
    while k < toks.len() {
        if let Ok(c) = toks[k] {
            cmd = c;
            k += 1;
            if c == 'z' || c == 'Z' {
                if let Some(f) = cur.first().copied() {
                    cur.push(f);
                    p = f
                }
                continue;
            }
        }
        let mut n = || {
            let v = if let Some(Err(v)) = toks.get(k) { *v } else { 0.0 };
            k += 1;
            v
        };
        let rel = cmd.is_ascii_lowercase();
        let o = if rel { p } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                p = (o.0 + n(), o.1 + n());
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur))
                }
                cur = vec![p];
                cmd = if rel { 'l' } else { 'L' };
                continue;
            }
            'L' => p = (o.0 + n(), o.1 + n()),
            'H' => p.0 = o.0 + n(),
            'V' => p.1 = o.1 + n(),
            'A' => {
                let (r, _, _, large, sweep) = (n(), n(), n(), n() != 0.0, n() != 0.0);
                let q = (o.0 + n(), o.1 + n());
                let (dx, dy) = ((q.0 - p.0) / 2.0, (q.1 - p.1) / 2.0);
                let h2 = dx * dx + dy * dy;
                let r = r.max(h2.sqrt());
                let t = ((r * r - h2) / h2.max(1e-6)).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
                let c = (p.0 + dx - dy * t, p.1 + dy + dx * t);
                let (a0, a1) = ((p.1 - c.1).atan2(p.0 - c.0), (q.1 - c.1).atan2(q.0 - c.0));
                let tau = std::f32::consts::TAU;
                let mut d = a1 - a0;
                if sweep && d < 0.0 {
                    d += tau
                }
                if !sweep && d > 0.0 {
                    d -= tau
                }
                for s in 1..24 {
                    let a = a0 + d * s as f32 / 24.0;
                    cur.push((c.0 + r * a.cos(), c.1 + r * a.sin()))
                }
                p = q
            }
            'Q' => {
                let c = (o.0 + n(), o.1 + n());
                let q = (o.0 + n(), o.1 + n());
                for s in 1..10 {
                    let (t, u) = (s as f32 / 10.0, 1.0 - s as f32 / 10.0);
                    cur.push((u * u * p.0 + 2.0 * u * t * c.0 + t * t * q.0, u * u * p.1 + 2.0 * u * t * c.1 + t * t * q.1))
                }
                p = q
            }
            _ => {
                k += 1;
                continue;
            }
        }
        if cur.is_empty() {
            cur.push(p)
        }
        cur.push(p)
    }
    if cur.len() > 1 {
        out.push(cur)
    }
    out
}
fn raster(n: &str, px: usize) -> Vec<u8> {
    let l = flatten(path(n));
    let s = px as f32 / 24.0;
    let fill = filled(n);
    let mut o = vec![0; px * px];
    for y in 0..px {
        for x in 0..px {
            let q = ((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
            let (mut d, mut inside) = (f32::MAX, false);
            for w in l.iter().flat_map(|l| l.windows(2)) {
                let ((ax, ay), (bx, by)) = (w[0], w[1]);
                let (vx, vy) = (bx - ax, by - ay);
                let t = (((q.0 - ax) * vx + (q.1 - ay) * vy) / (vx * vx + vy * vy).max(1e-9)).clamp(0.0, 1.0);
                d = d.min((q.0 - ax - vx * t).hypot(q.1 - ay - vy * t));
                if (ay > q.1) != (by > q.1) && q.0 < vx * (q.1 - ay) / vy + ax {
                    inside = !inside
                }
            }
            let e = if fill && inside { -d } else { d } - if fill { 0.3 } else { 1.0 };
            o[y * px + x] = ((0.5 - e * s).clamp(0.0, 1.0) * 255.0) as u8
        }
    }
    o
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn medidas() {
        let mut f = Fonts::new();
        let a = f.width("Continuar", 22.0, W::M, 0.0);
        assert!((90.0..125.0).contains(&a), "{a}");
        let s = f.fit("Um título absurdamente comprido", 22.0, W::M, 0.0, 120.0);
        assert!(s.ends_with('…') && f.width(&s, 22.0, W::M, 0.0) <= 120.0);
        let l = f.wrap("um dois três quatro cinco seis sete oito nove dez", 22.0, W::R, 0.0, 150.0, 2);
        assert!(l.len() == 2 && l[1].ends_with('…'));
        for c in "ÁÇãéôü–…·\u{4e2d}".chars() {
            assert!(f.glyph(W::R, c, 30).w > 0, "{c}")
        }
    }
    #[test]
    fn icones() {
        for n in ["play", "search", "gear", "signal", "back10", "cc", "audio", "star"] {
            let b = raster(n, 26);
            let on = b.iter().filter(|x| **x > 128).count();
            assert!((40..500).contains(&on), "{n}: {on}")
        }
        assert_eq!(raster("play", 24)[12 * 24 + 10], 255);
    }
}
