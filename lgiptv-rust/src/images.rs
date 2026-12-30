//! Imagens: baixa, recorta e reduz fora da thread de desenho. A mais recente pedida sai primeiro.
use crate::net::Net;
use crate::store::{Store, write_atomic};
use image::{DynamicImage, ImageReader, Limits, imageops::FilterType};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Size {
    /// cartões de 336×188 e miniaturas
    Tile,
    /// logotipos de canal, inteiros
    Logo,
    /// fundo de tela
    Wide,
    /// imagem do canal no painel Ao vivo, inteira
    Banner,
}
impl Size {
    fn px(self) -> (u32, u32) {
        match self {
            Size::Tile => (404, 226),
            Size::Logo => (200, 120),
            Size::Wide => (1280, 720),
            Size::Banner => (1164, 636),
        }
    }
}
type Key = (String, Size);
pub struct Pixels {
    pub id: u32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}
enum State {
    Wait,
    /// decodificada, esperando ir para a placa de vídeo
    Cpu(Pixels),
    Gpu { id: u32, w: u32, h: u32 },
    Fail(Instant),
}
struct Entry {
    s: State,
    used: u64,
}
#[derive(Default)]
struct Queue {
    v: Vec<(Key, u64)>,
    frame: u64,
    stop: bool,
    /// descartados antes de baixar; podem ser pedidos de novo
    lost: Vec<Key>,
}
pub struct Images {
    map: HashMap<Key, Entry>,
    q: Arc<(Mutex<Queue>, Condvar)>,
    rx: Receiver<(Key, Option<(u32, u32, Vec<u8>)>)>,
    frame: u64,
    next: u32,
    bytes: usize,
    pub max_bytes: usize,
    /// texturas que a placa de vídeo pode liberar
    pub drop: Vec<u32>,
}
const RETRY: Duration = Duration::from_secs(90);

fn file(dir: &Path, k: &Key) -> PathBuf {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in k.0.bytes().chain([k.1 as u8]) {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3)
    }
    dir.join(format!("{h:016x}"))
}
pub fn decode(b: &[u8], s: Size) -> Option<DynamicImage> {
    let mut r = ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?;
    let mut l = Limits::default();
    (l.max_image_width, l.max_image_height, l.max_alloc) = (Some(7000), Some(7000), Some(96 << 20));
    r.limits(l);
    let i = r.decode().ok()?;
    let (w, h, (tw, th)) = (i.width(), i.height(), s.px());
    if w < 2 || h < 2 {
        return None;
    }
    // Reduz para cobrir o quadro; o recorte fino é feito no desenho.
    let k = if matches!(s, Size::Logo | Size::Banner) { (tw as f32 / w as f32).min(th as f32 / h as f32) } else { (tw as f32 / w as f32).max(th as f32 / h as f32) }.min(1.0);
    // Capa vertical como fundo: basta a altura da tela.
    let k = if s == Size::Wide && h > w { (900.0 / h as f32).min(1.0) } else { k };
    let mut i = i;
    if s != Size::Logo {
        // Capas verticais: guarda só a faixa que aparece (30% a partir do topo).
        let keep = (w as f32 * th as f32 / tw as f32) as u32;
        if s == Size::Tile && keep < h {
            i = i.crop_imm(0, ((h - keep) as f32 * 0.3) as u32, w, keep.max(1))
        }
    }
    let (nw, nh) = (((i.width() as f32 * k).round() as u32).max(1), ((i.height() as f32 * k).round() as u32).max(1));
    Some(if k < 1.0 {
        // Primeiro uma redução rápida, depois o filtro bom: capas de 2000 px custariam caro na TV.
        let i = if k < 0.4 { i.thumbnail_exact(nw * 2, nh * 2) } else { i };
        i.resize_exact(nw, nh, FilterType::Triangle)
    } else {
        i
    })
}
fn load(net: &Net, dir: &Path, k: &Key) -> Option<(u32, u32, Vec<u8>)> {
    let f = file(dir, k);
    let cached = std::fs::read(&f).ok().and_then(|b| image::load_from_memory(&b).ok());
    let i = match cached {
        Some(i) => {
            // Renova a data para a limpeza apagar só o que não é usado.
            let _ = std::fs::File::open(&f).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            i
        }
        None => {
            let b = net.bytes(&k.0, 12, 12 << 20).ok()?;
            let i = decode(&b, k.1)?;
            let mut o = Cursor::new(vec![]);
            let ok = if i.color().has_alpha() { i.write_to(&mut o, image::ImageFormat::Png).is_ok() } else { i.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut o, 86)).is_ok() };
            if ok {
                let _ = write_atomic(&f, o.get_ref(), false);
            }
            i
        }
    };
    let (w, h) = (i.width(), i.height());
    let mut d = i.into_rgba8().into_raw();
    for p in d.chunks_exact_mut(4) {
        if p[3] < 255 {
            let a = p[3] as u32;
            p[..3].iter_mut().for_each(|c| *c = ((*c as u32 * a + 127) / 255) as u8)
        }
    }
    Some((w, h, d))
}
impl Images {
    pub fn new(net: Net, st: &Store, wake: Arc<dyn Fn() + Send + Sync>) -> Images {
        let dir = st.cache_dir().join("img");
        let _ = std::fs::create_dir_all(&dir);
        let q: Arc<(Mutex<Queue>, Condvar)> = Default::default();
        let (tx, rx) = channel();
        let sweep = dir.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            Store::sweep(&sweep, 120 << 20)
        });
        for i in 0..3 {
            let (net, dir, q, tx, wake): (_, _, _, Sender<_>, _) = (net.clone(), dir.clone(), q.clone(), tx.clone(), wake.clone());
            let _ = std::thread::Builder::new().name(format!("img{i}")).spawn(move || {
                // Prioridade baixa: a decodificação cede a vez ao desenho.
                unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 10) };
                loop {
                    let k = {
                        let mut g = q.0.lock().unwrap();
                        loop {
                            if g.stop {
                                return;
                            }
                            let f = g.frame;
                            // O que saiu da tela não precisa mais ser baixado.
                            let old = std::mem::take(&mut g.v);
                            for x in old {
                                if x.1 + 2 > f { g.v.push(x) } else { g.lost.push(x.0) }
                            }
                            if let Some(i) = (0..g.v.len()).max_by_key(|i| (g.v[*i].1, usize::MAX - i)) {
                                break g.v.remove(i).0;
                            }
                            g = q.1.wait(g).unwrap()
                        }
                    };
                    let r = load(&net, &dir, &k);
                    if tx.send((k, r)).is_err() {
                        return;
                    }
                    wake()
                }
            });
        }
        Images { map: HashMap::new(), q, rx, frame: 1, next: 1, bytes: 0, max_bytes: 40 << 20, drop: vec![] }
    }
    pub fn begin(&mut self) {
        self.frame += 1;
        let lost = {
            let mut g = self.q.0.lock().unwrap();
            g.frame = self.frame;
            std::mem::take(&mut g.lost)
        };
        for k in lost {
            self.map.remove(&k);
        }
        self.pump();
    }
    /// Recebe o que ficou pronto. true se há algo novo para mostrar.
    pub fn pump(&mut self) -> bool {
        let mut any = false;
        for (k, r) in self.rx.try_iter() {
            any = true;
            let s = match r {
                Some((w, h, data)) => {
                    let id = self.next;
                    self.next += 1;
                    State::Cpu(Pixels { id, w, h, data })
                }
                None => State::Fail(Instant::now()),
            };
            let used = self.frame;
            self.map.insert(k, Entry { s, used });
        }
        any
    }
    /// Ok(textura) pronta, Err(true) falhou, Err(false) a caminho.
    pub fn failed(&self, url: &str, s: Size) -> bool {
        matches!(self.map.get(&(url.to_string(), s)).map(|e| &e.s), Some(State::Fail(_)))
    }
    pub fn get(&mut self, url: &str, s: Size) -> Result<(u32, f32, f32), bool> {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(true);
        }
        let k = (url.to_string(), s);
        let f = self.frame;
        if let Some(e) = self.map.get_mut(&k) {
            e.used = f;
            match &e.s {
                State::Gpu { id, w, h } => return Ok((*id, *w as f32, *h as f32)),
                State::Cpu(_) => return Err(false),
                State::Fail(t) if t.elapsed() < RETRY => return Err(true),
                State::Wait => {
                    let mut g = self.q.0.lock().unwrap();
                    if let Some(x) = g.v.iter_mut().find(|x| x.0 == k) {
                        x.1 = f
                    }
                    return Err(false);
                }
                State::Fail(_) => {}
            }
        }
        self.map.insert(k.clone(), Entry { s: State::Wait, used: f });
        self.q.0.lock().unwrap().v.push((k, f));
        self.q.1.notify_one();
        Err(false)
    }
    /// Entrega até `max` bytes para a placa. true se sobrou para o próximo quadro.
    pub fn upload(&mut self, max: usize, mut put: impl FnMut(&Pixels)) -> bool {
        let (mut n, mut more) = (0, false);
        for e in self.map.values_mut() {
            if let State::Cpu(p) = &e.s {
                if n > 0 && n + p.data.len() > max {
                    more = true;
                    continue;
                }
                n += p.data.len();
                put(p);
                self.bytes += p.data.len();
                e.s = State::Gpu { id: p.id, w: p.w, h: p.h }
            }
        }
        while self.bytes > self.max_bytes {
            let f = self.frame;
            let Some(k) = self.map.iter().filter(|(_, e)| matches!(e.s, State::Gpu { .. }) && e.used + 1 < f).min_by_key(|x| x.1.used).map(|x| x.0.clone()) else { break };
            if let Some(Entry { s: State::Gpu { id, w, h }, .. }) = self.map.remove(&k) {
                self.bytes -= (w * h * 4) as usize;
                self.drop.push(id)
            }
        }
        more
    }
    pub fn has_uploads(&self) -> bool {
        self.map.values().any(|e| matches!(e.s, State::Cpu(_)))
    }
    pub fn gpu_bytes(&self) -> usize {
        self.bytes
    }
    /// Libera memória ao suspender.
    pub fn trim(&mut self) {
        for (_, e) in self.map.drain() {
            if let State::Gpu { id, .. } = e.s {
                self.drop.push(id)
            }
        }
        self.bytes = 0
    }
}
impl Drop for Images {
    fn drop(&mut self) {
        self.q.0.lock().unwrap().stop = true;
        self.q.1.notify_all()
    }
}

#[cfg(test)]
mod t {
    use super::*;
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut o = Cursor::new(vec![]);
        image::RgbImage::from_fn(w, h, |x, y| image::Rgb([x as u8, y as u8, 9])).write_to(&mut o, image::ImageFormat::Png).unwrap();
        o.into_inner()
    }
    #[test]
    fn reduz_e_recorta() {
        let i = decode(&png(1000, 1500), Size::Tile).unwrap();
        assert!(i.width() == 404 && (225..=227).contains(&i.height()), "{}x{}", i.width(), i.height());
        assert_eq!(decode(&png(100, 50), Size::Tile).unwrap().width(), 100);
        assert!(decode(b"nada", Size::Tile).is_none());
        assert_eq!(decode(&png(500, 500), Size::Logo).unwrap().height(), 120);
    }
    #[test]
    fn fila_falha_e_limite() {
        let st = crate::store::temp();
        let dir = st.cache_dir().join("img");
        std::fs::create_dir_all(&dir).unwrap();
        let mut im = Images::new(Net::new(), &st, Arc::new(|| {}));
        for i in 0..6 {
            std::fs::write(file(&dir, &(format!("http://x/{i}"), Size::Tile)), png(100, 50)).unwrap()
        }
        im.max_bytes = 100 * 50 * 4 * 3;
        let t = Instant::now();
        let mut ok = 0;
        while ok < 6 && t.elapsed().as_secs() < 5 {
            im.begin();
            ok = (0..6).filter(|i| im.get(&format!("http://x/{i}"), Size::Tile).is_ok()).count();
            im.upload(1 << 20, |_| {});
            std::thread::sleep(Duration::from_millis(5))
        }
        assert_eq!(ok, 6, "o que está na tela nunca é descartado");
        for _ in 0..4 {
            im.begin();
            let _ = im.get("http://x/0", Size::Tile);
            im.upload(1 << 20, |_| {});
        }
        assert!(im.gpu_bytes() <= im.max_bytes && im.drop.len() == 3);
        assert_eq!(im.get("sem-endereco", Size::Tile), Err(true));
        let _ = im.get("http://127.0.0.1:1/x", Size::Tile);
        let t = Instant::now();
        while im.get("http://127.0.0.1:1/x", Size::Tile) != Err(true) && t.elapsed().as_secs() < 5 {
            std::thread::sleep(Duration::from_millis(5));
            im.begin()
        }
        assert_eq!(im.get("http://127.0.0.1:1/x", Size::Tile), Err(true));
    }
}
