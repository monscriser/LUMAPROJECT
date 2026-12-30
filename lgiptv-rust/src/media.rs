//! Contrato entre a interface e o player do sistema. Na TV o vídeo é decodificado pelo hardware;
//! no PC e nos testes um relógio simulado ocupa o lugar dele.
use crate::dl::R;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub id: i64,
    pub lang: String,
    pub label: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    /// duração em segundos (0 = ao vivo) e faixas
    Loaded { dur: f64, audio: Vec<Track>, subs: Vec<Track> },
    Time(f64),
    Playing,
    Paused,
    Buffering(bool),
    Ended,
    Error(String),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Open {
    pub url: String,
    pub start: f64,
    pub live: bool,
    pub muted: bool,
}
/// Até quatro vídeos (multiview). Só um fica com som.
pub trait Backend: Send {
    fn open(&mut self, slot: usize, o: &Open);
    fn close(&mut self, slot: usize);
    fn pause(&mut self, slot: usize, on: bool);
    fn seek(&mut self, slot: usize, t: f64);
    fn rate(&mut self, slot: usize, r: f64);
    fn audio(&mut self, slot: usize, track: usize);
    /// legenda embutida; None desliga
    fn sub(&mut self, slot: usize, track: Option<usize>);
    fn mute(&mut self, slot: usize, on: bool);
    /// retângulo em 1600×900
    fn place(&mut self, slot: usize, at: R);
    /// `dt` em segundos desde a última chamada
    fn poll(&mut self, dt: f64) -> Vec<(usize, Ev)>;
    fn max(&self) -> usize {
        4
    }
    /// Quantos vídeos a TV decodifica ao mesmo tempo.
    fn at_once(&self) -> usize {
        4
    }
    /// Canais ao vivo começam pelo formato TS, porque a TV não abre HLS ao vivo.
    fn ts_first(&self) -> bool {
        false
    }
    /// falso = o sistema só tem um plano de vídeo
    fn name(&self) -> &'static str;
    /// chamadas recebidas (só no simulado)
    fn history(&self) -> Vec<String> {
        vec![]
    }
}

/// Player simulado. `ruim` na URL provoca erro.
#[derive(Default)]
pub struct Sim {
    s: [Option<Slot>; 4],
    pub dur: f64,
    pub log: Vec<String>,
    pub ts: bool,
    wall: f64,
}
struct Slot {
    o: Open,
    t: f64,
    rate: f64,
    paused: bool,
    loaded: f64,
    ended: bool,
}
impl Sim {
    pub fn new(dur: f64) -> Sim {
        Sim { dur, ..Default::default() }
    }
}
impl Backend for Sim {
    fn ts_first(&self) -> bool {
        self.ts
    }
    fn open(&mut self, i: usize, o: &Open) {
        // Sem a URL no registro: ela tem a senha.
        self.log.push(format!("open {i} {:.0}{}{}", o.start, if o.live { " live" } else { "" }, if o.muted { " mudo" } else { "" }));
        self.s[i] = Some(Slot { o: o.clone(), t: o.start, rate: 1.0, paused: false, loaded: -1.0, ended: false })
    }
    fn close(&mut self, i: usize) {
        if self.s[i].take().is_some() {
            self.log.push(format!("close {i}"))
        }
    }
    fn pause(&mut self, i: usize, on: bool) {
        self.log.push(format!("pause {i} {on}"));
        if let Some(s) = &mut self.s[i] {
            s.paused = on
        }
    }
    fn seek(&mut self, i: usize, t: f64) {
        self.log.push(format!("seek {i} {t:.0}"));
        if let Some(s) = &mut self.s[i] {
            s.t = t;
            s.ended = false
        }
    }
    fn rate(&mut self, i: usize, r: f64) {
        if let Some(s) = &mut self.s[i] {
            s.rate = r
        }
    }
    fn audio(&mut self, i: usize, t: usize) {
        self.log.push(format!("audio {i} {t}"))
    }
    fn sub(&mut self, i: usize, t: Option<usize>) {
        self.log.push(format!("sub {i} {t:?}"))
    }
    fn mute(&mut self, i: usize, on: bool) {
        if let Some(s) = &mut self.s[i] {
            s.o.muted = on
        }
        self.log.push(format!("mute {i} {on}"))
    }
    fn place(&mut self, _: usize, _: R) {}
    fn poll(&mut self, dt: f64) -> Vec<(usize, Ev)> {
        self.wall += dt;
        let (mut out, dur) = (vec![], self.dur);
        for (i, s) in self.s.iter_mut().enumerate() {
            let Some(s) = s else { continue };
            if s.loaded < 0.0 {
                s.loaded = 0.0;
                if s.o.url.contains("ruim") {
                    out.push((i, Ev::Error("Formato não suportado.".into())));
                    s.ended = true;
                    continue;
                }
                let t = |id, l: &str, n: &str| Track { id, lang: l.into(), label: n.into() };
                out.push((i, Ev::Loaded { dur: if s.o.live { 0.0 } else { dur }, audio: vec![t(0, "por", "Português"), t(1, "eng", "Inglês")], subs: vec![t(0, "por", "Português")] }));
                out.push((i, Ev::Playing));
                continue;
            }
            if s.paused || s.ended {
                continue;
            }
            s.t += dt * s.rate;
            if !s.o.live && s.t >= dur {
                s.t = dur;
                s.ended = true;
                out.push((i, Ev::Time(s.t)));
                out.push((i, Ev::Ended));
                // Igual aos players reais: a posição volta a zero ao terminar.
                out.push((i, Ev::Time(0.0)));
                continue;
            }
            out.push((i, Ev::Time(s.t)))
        }
        out
    }
    fn name(&self) -> &'static str {
        "simulado"
    }
    fn history(&self) -> Vec<String> {
        self.log.clone()
    }
}
