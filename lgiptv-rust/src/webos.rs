//! Partes que só existem na TV: barramento Luna, ciclo de vida e o player de hardware da LG
//! (`com.webos.media`), desenhado numa janela atrás da interface.
use crate::dl::{R, SCREEN};
use crate::media::{Backend, Ev, Open, Track};
use crate::util::J;
use libc::{c_char, c_int, c_ulong, c_void};
use serde_json::{Value, json};
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, OnceLock};

type Wake = Arc<dyn Fn() + Send + Sync>;

fn install() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}
/// ID do pacote instalado: o mesmo programa serve ao ID de teste e ao definitivo.
pub fn app_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let v = std::fs::read(install().join("appinfo.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or_default();
        Some(v.s("id")).filter(|s| !s.is_empty()).unwrap_or("com.monscriser.lgiptv.rust".into())
    })
}
/// Antes de abrir a janela, com uma só thread.
pub fn before_video() {
    // SAFETY: nenhuma outra thread existe ainda.
    unsafe {
        std::env::set_var("APPID", app_id());
        std::env::set_var("SDL_VIDEO_WAYLAND_WMCLASS", app_id());
        if Path::new("/tmp/lgiptv-video.log.on").exists() {
            std::env::set_var("WAYLAND_DEBUG", "client")
        }
        // Registro em arquivo na memória da TV; some ao desligar. Nunca recebe endereços nem senhas.
        if let Ok(f) = std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(format!("/tmp/{}.log", app_id())) {
            use std::os::fd::IntoRawFd;
            let fd = f.into_raw_fd();
            libc::dup2(fd, 1);
            libc::dup2(fd, 2);
        }
    }
    sdl2::hint::set("SDL_WEBOS_ACCESS_POLICY_KEYS_BACK", "true");
    sdl2::hint::set("SDL_WEBOS_ACCESS_POLICY_KEYS_EXIT", "true");
    // O ciclo de vida é tratado aqui, para receber os parâmetros de quem abriu.
    sdl2::hint::set("SDL_WEBOS_REGISTER_APP", "0");
    // Sem isto o SDL declara a janela opaca e o vídeo, que fica atrás, não aparece.
    sdl2::hint::set("SDL_VIDEO_EGL_ALLOW_TRANSPARENCY", "1");
}
/// Pasta que sobrevive a atualizações do pacote.
pub fn data_dir() -> Result<PathBuf, String> {
    let id = app_id();
    let l = [PathBuf::from("/media/developer").join(id), PathBuf::from("/media/developer/temp").join(id), PathBuf::from("/media/internal").join(format!(".{id}"))];
    let ok = |p: &PathBuf| std::fs::create_dir_all(p).is_ok() && std::fs::write(p.join(".teste"), b"1").and_then(|_| std::fs::remove_file(p.join(".teste"))).is_ok();
    l.iter().find(|p| p.join("importar.json").is_file() && ok(p)).or_else(|| l.iter().find(|p| p.join("dados").is_dir() && ok(p))).or_else(|| l.iter().find(|p| ok(p))).cloned().ok_or("Sem lugar para guardar os dados na TV.".into())
}
/// Roteiro de teste, só se o administrador da TV o deixou lá.
pub fn test_script() -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let p = PathBuf::from("/tmp/lgiptv-roteiro.txt");
    let m = std::fs::symlink_metadata(&p).ok()?;
    (m.is_file() && m.uid() == 0).then_some(p)
}

// ---- barramento Luna ----
#[repr(C)]
struct LsError {
    code: c_int,
    message: *mut c_char,
    file: *const c_char,
    line: c_int,
    function: *const c_char,
    padding: *mut c_void,
    magic: c_ulong,
}
type LsCb = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> bool;
#[link(name = "luna-service2")]
unsafe extern "C" {
    fn LSErrorInit(e: *mut LsError) -> bool;
    fn LSErrorFree(e: *mut LsError);
    fn LSRegister(name: *const c_char, h: *mut *mut c_void, e: *mut LsError) -> bool;
    fn LSGmainContextAttach(h: *mut c_void, ctx: *mut c_void, e: *mut LsError) -> bool;
    fn LSCall(h: *mut c_void, uri: *const c_char, p: *const c_char, cb: LsCb, user: *mut c_void, token: *mut c_ulong, e: *mut LsError) -> bool;
    fn LSCallOneReply(h: *mut c_void, uri: *const c_char, p: *const c_char, cb: LsCb, user: *mut c_void, token: *mut c_ulong, e: *mut LsError) -> bool;
    fn LSMessageGetPayload(m: *mut c_void) -> *const c_char;
}
#[link(name = "glib-2.0")]
unsafe extern "C" {
    fn g_main_context_new() -> *mut c_void;
    fn g_main_context_iteration(ctx: *mut c_void, may_block: c_int) -> c_int;
    fn g_main_context_wakeup(ctx: *mut c_void);
}
type Handler = Box<dyn FnMut(Value) + Send>;
struct Call {
    uri: String,
    payload: Value,
    sub: bool,
    cb: Handler,
}
/// Uma conexão numa thread própria; as chamadas entram numa fila.
#[derive(Clone)]
pub struct Bus {
    q: Arc<Mutex<Vec<Call>>>,
    ctx: usize,
}
fn payload(m: *mut c_void) -> Value {
    if m.is_null() {
        return Value::Null;
    }
    // SAFETY: a mensagem vale durante o callback; o texto termina em zero.
    unsafe {
        let p = LSMessageGetPayload(m);
        if p.is_null() { Value::Null } else { serde_json::from_slice(CStr::from_ptr(p).to_bytes()).unwrap_or_default() }
    }
}
fn deliver(m: *mut c_void, cb: &mut Handler) {
    let v = payload(m);
    // Um pânico não pode atravessar o código C.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb(v)));
}
extern "C" fn once(_: *mut c_void, m: *mut c_void, u: *mut c_void) -> bool {
    // SAFETY: LSCallOneReply chama uma única vez; retomo a posse da caixa.
    let mut cb = unsafe { Box::from_raw(u.cast::<Handler>()) };
    deliver(m, &mut cb);
    true
}
extern "C" fn many(_: *mut c_void, m: *mut c_void, u: *mut c_void) -> bool {
    // SAFETY: a caixa de uma assinatura nunca é liberada.
    deliver(m, unsafe { &mut *u.cast::<Handler>() });
    true
}
impl Bus {
    pub fn open(name: &str) -> Bus {
        // SAFETY: o contexto vive até o fim do processo.
        let ctx = unsafe { g_main_context_new() } as usize;
        let b = Bus { q: Default::default(), ctx };
        let (q, name) = (b.q.clone(), CString::new(name).unwrap());
        let _ = std::thread::Builder::new().name("luna".into()).spawn(move || unsafe {
            let ctx = ctx as *mut c_void;
            let mut e: LsError = std::mem::zeroed();
            LSErrorInit(&mut e);
            let mut h = std::ptr::null_mut();
            if !LSRegister(name.as_ptr(), &mut h, &mut e) || !LSGmainContextAttach(h, ctx, &mut e) {
                eprintln!("Luna: conexão recusada ({}) {}", e.code, if e.message.is_null() { "".into() } else { CStr::from_ptr(e.message).to_string_lossy() });
                LSErrorFree(&mut e);
                return;
            }
            loop {
                for c in std::mem::take(&mut *q.lock().unwrap()) {
                    let (uri, p) = (CString::new(c.uri.clone()).unwrap(), CString::new(c.payload.to_string()).unwrap_or_default());
                    let u = Box::into_raw(Box::new(c.cb)).cast::<c_void>();
                    let mut t = 0;
                    let ok = if c.sub { LSCall(h, uri.as_ptr(), p.as_ptr(), many, u, &mut t, &mut e) } else { LSCallOneReply(h, uri.as_ptr(), p.as_ptr(), once, u, &mut t, &mut e) };
                    if !ok {
                        eprintln!("Luna: {} recusado ({})", c.uri, e.code);
                        LSErrorFree(&mut e);
                        LSErrorInit(&mut e);
                        // Quem chamou recebe a falha como resposta.
                        let mut cb = Box::from_raw(u.cast::<Handler>());
                        cb(json!({"returnValue": false, "errorText": "chamada recusada"}))
                    }
                }
                g_main_context_iteration(ctx, 1);
            }
        });
        b
    }
    pub fn call(&self, uri: &str, payload: Value, sub: bool, cb: impl FnMut(Value) + Send + 'static) {
        self.q.lock().unwrap().push(Call { uri: uri.into(), payload, sub, cb: Box::new(cb) });
        // SAFETY: pode ser chamado de qualquer thread.
        unsafe { g_main_context_wakeup(self.ctx as *mut c_void) }
    }
}

// ---- ciclo de vida ----
pub enum Life {
    Relaunch(String),
    Close,
}
// O SDL já registra o nome do app no barramento, pela libhelpers. Reaproveito essa conexão:
// um segundo registro com o mesmo nome é recusado. (Mesma solução do MonsLuma.)
#[repr(C)]
struct HCtx {
    cb: extern "C" fn(*mut c_void, *mut c_void, *mut HCtx) -> c_int,
    user: *mut c_void,
    unknown: *mut c_void,
    multiple: c_int,
    public: c_int,
    token: c_ulong,
}
type HCall = unsafe extern "C" fn(*const c_char, *const c_char, *mut HCtx) -> c_int;
extern "C" fn helper(_: *mut c_void, m: *mut c_void, c: *mut HCtx) -> c_int {
    if !c.is_null() {
        // SAFETY: contexto e caixa vivem até o fim do processo.
        deliver(m, unsafe { &mut *(*c).user.cast::<Handler>() })
    }
    1
}
pub fn lifecycle(wake: Wake) -> Receiver<Life> {
    let (tx, rx) = channel();
    let cb: Handler = Box::new(move |v| {
        let ev = if v.s("event").is_empty() { v.s("message") } else { v.s("event") };
        let l = match ev.as_str() {
            "relaunch" => Life::Relaunch(v.get("parameters").or(v.get("params")).map_or("{}".into(), |p| if let Some(s) = p.as_str() { s.into() } else { p.to_string() })),
            "close" => Life::Close,
            _ => return eprintln!("ciclo de vida: {}{}", ev, v.s("errorText")),
        };
        let _ = tx.send(l);
        wake()
    });
    // SAFETY: mesma biblioteca que o SDL já abriu; nunca é descarregada.
    unsafe {
        let l = sdl2::sys::SDL_LoadObject(c"libhelpers.so.2".as_ptr());
        let f = if l.is_null() { std::ptr::null_mut() } else { sdl2::sys::SDL_LoadFunction(l, c"HLunaServiceCall".as_ptr()) };
        if f.is_null() {
            eprintln!("ciclo de vida: libhelpers indisponível");
            return rx;
        }
        let call = std::mem::transmute::<*mut c_void, HCall>(f);
        let c = Box::into_raw(Box::new(HCtx { cb: helper, user: Box::into_raw(Box::new(cb)).cast(), unknown: std::ptr::null_mut(), multiple: 1, public: 1, token: 0 }));
        let p = CString::new(json!({"id": app_id()}).to_string()).unwrap();
        if call(c"luna://com.webos.applicationManager/registerApp".as_ptr(), p.as_ptr(), c) != 0 {
            eprintln!("ciclo de vida: registro recusado")
        }
    }
    rx
}

// ---- vídeo ----
unsafe extern "C" {
    fn SDL_webOSCreateExportedWindow(kind: c_int) -> *const c_char;
    fn SDL_webOSSetExportedWindow(id: *const c_char, src: *mut sdl2::sys::SDL_Rect, dst: *mut sdl2::sys::SDL_Rect) -> sdl2::sys::SDL_bool;
}
#[derive(Default)]
struct Shared {
    id: String,
    closed: bool,
    wait: Vec<(&'static str, Value)>,
    ev: Vec<Ev>,
    size: Option<(i32, i32)>,
    loaded: bool,
    dur: f64,
    audio: Vec<Track>,
    subs: Vec<Track>,
    t0: Option<std::time::Instant>,
}
struct Slot {
    s: Arc<Mutex<Shared>>,
    placed: Option<(R, Option<(i32, i32)>)>,
    at: R,
}
pub struct Player {
    bus: Bus,
    wake: Wake,
    scale: f32,
    win: [Option<CString>; 4],
    slots: [Option<Slot>; 4],
}
const M: &str = "luna://com.webos.media/";
impl Player {
    pub fn new(wake: Wake, scale: f32) -> Player {
        crate::i18n::init_local();
        let bus = Bus::open(&format!("com.webos.media.client.lgiptv{}", std::process::id()));
        // Consulta o idioma salvo na TV (localeInfo.locales.UI) e redesenha se mudar.
        let wake_lang = wake.clone();
        bus.call(
            "luna://com.webos.settingsservice/getSystemSettings",
            json!({"keys": ["localeInfo"]}),
            false,
            move |v| {
                if let Some(ui) = v.pointer("/settings/localeInfo/locales/UI").and_then(|s| s.as_str())
                    && !ui.is_empty()
                {
                    let next = crate::i18n::parse(ui);
                    if next != crate::i18n::current() {
                        crate::i18n::set(next);
                        wake_lang();
                    }
                }
            },
        );
        Player { bus, wake, scale, win: Default::default(), slots: Default::default() }
    }
    fn send(&self, i: usize, what: &'static str, p: Value) {
        let Some(s) = &self.slots[i] else { return };
        let mut g = s.s.lock().unwrap();
        if g.id.is_empty() { g.wait.push((what, p)) } else { cmd(&self.bus, &g.id, what, p) }
    }
}
fn cmd(bus: &Bus, id: &str, what: &'static str, mut p: Value) {
    p["mediaId"] = json!(id);
    bus.call(&format!("{M}{what}"), p, false, move |v| {
        if v.get("returnValue") == Some(&json!(false)) {
            eprintln!("player: {what} recusado: {}", v.s("errorText"))
        }
    })
}
fn tracks(v: &Value, k: &str, lang: &str) -> Vec<Track> {
    v.list(k).iter().enumerate().map(|(i, t)| Track { id: i as i64, lang: if t.s(lang).is_empty() { t.s("language") } else { t.s(lang) }, label: String::new() }).map(|mut t| { if matches!(t.lang.as_str(), "(null)" | "und" | "null") { t.lang.clear() } t }).collect()
}
/// Mensagens do uMediaServer: cada uma traz só o que mudou.
fn event(g: &mut Shared, v: &Value) {
    if let Some(i) = v.get("sourceInfo") {
        let p = i.list("programInfo").first().cloned().unwrap_or_default();
        g.dur = p.n("duration").max(i.n("duration")).max(0.0) / 1000.0;
        g.audio = tracks(&p, "audioTrackInfo", "language");
        g.subs = tracks(&p, "subtitleTrackInfo", "language");
        if let Some(x) = p.list("videoTrackInfo").first() {
            g.size = Some((x.n("width") as i32, x.n("height") as i32)).filter(|s| s.0 > 0 && s.1 > 0)
        }
    }
    if let Some(i) = v.get("videoInfo") {
        g.size = Some((i.n("width") as i32, i.n("height") as i32)).filter(|s| s.0 > 0 && s.1 > 0).or(g.size)
    }
    if v.get("loadCompleted").is_some() && !g.loaded {
        g.loaded = true;
        g.ev.push(Ev::Loaded { dur: g.dur, audio: g.audio.clone(), subs: g.subs.clone() })
    }
    if let Some(t) = v.get("currentTime") {
        let ms = if t.is_object() { t.n("currentTime") } else { crate::util::num(t) };
        // Só o último tempo interessa.
        g.ev.retain(|e| !matches!(e, Ev::Time(_)));
        g.ev.push(Ev::Time(ms / 1000.0))
    }
    if v.get("playing").is_some()
        && let Some(t) = g.t0.take()
    {
        eprintln!("player: tocando {} ms depois do pedido", t.elapsed().as_millis())
    }
    for (k, e) in [("playing", Ev::Playing), ("paused", Ev::Paused), ("bufferingStart", Ev::Buffering(true)), ("bufferingEnd", Ev::Buffering(false)), ("endOfStream", Ev::Ended)] {
        if v.get(k).is_some() {
            g.ev.push(e)
        }
    }
    if let Some(e) = v.get("error") {
        let c = e.n("errorCode") as i64;
        eprintln!("player: erro {c}");
        g.ev.push(Ev::Error(match c {
            100..=199 => "A TV não conseguiu decodificar este vídeo.".into(),
            200..=299 => "O servidor não respondeu. Confira a internet e a sua lista.".into(),
            _ => format!("A TV recusou este vídeo (código {c})."),
        }))
    }
}
/// Abre o vídeo no uMediaServer e acompanha as mensagens dele.
fn load(bus: Bus, wake: Wake, sh: Arc<Mutex<Shared>>, url: String, opt: Value, muted: bool) {
    let b0 = bus.clone();
    b0.call(&format!("{M}load"), json!({"uri": url, "type": "media", "payload": {"option": opt}}), false, move |v| {
        let id = v.s("mediaId");
        let mut g = sh.lock().unwrap();
        if id.is_empty() {
            eprintln!("player: abertura recusada: {} {}", v.s("errorCode"), v.s("errorText"));
            g.ev.push(Ev::Error("A TV não aceitou abrir o vídeo.".into()));
            return wake();
        }
        if g.closed {
            return cmd(&bus, &id, "unload", json!({}));
        }
        g.id = id.clone();
        let (b2, sh, w2, url, opt, mine) = (bus.clone(), sh.clone(), wake.clone(), url.clone(), opt.clone(), id.clone());
        bus.call(&format!("{M}subscribe"), json!({"mediaId": id, "subscribe": true}), true, move |v| {
            let mut g = sh.lock().unwrap();
            if g.closed || g.id != mine {
                return;
            }
            // Diagnóstico: só com o arquivo criado pelo administrador da TV.
            if v.get("currentTime").is_none() && v.get("bufferRange").is_none() && Path::new("/tmp/lgiptv-video.log.on").exists() {
                eprintln!("vídeo: {}", v.to_string().chars().take(900).collect::<String>())
            }
            // "Resource Allocation Error": a TV reserva mal o decodificador em tamanhos incomuns (1280×960).
            // Com o limite Full HD ela aceita. Não vale como padrão: poderia limitar vídeos 4K.
            if v.get("error").is_some_and(|e| e.n("errorCode") as i64 == 601) && opt.get("adaptiveStreaming").is_none() {
                eprintln!("player: reabrindo com limite Full HD");
                g.id.clear();
                drop(g);
                cmd(&b2, &mine, "unload", json!({}));
                let mut o = opt.clone();
                o["adaptiveStreaming"] = json!({"maxWidth": 1920, "maxHeight": 1080, "maxFrameRate": 60});
                return load(b2.clone(), w2.clone(), sh.clone(), url.clone(), o, muted);
            }
            event(&mut g, &v);
            if !g.ev.is_empty() {
                drop(g);
                w2()
            }
        });
        if muted {
            cmd(&bus, &id, "setVolume", json!({"volume": 0}))
        }
        cmd(&bus, &id, "play", json!({}));
        for (w, p) in std::mem::take(&mut g.wait) {
            cmd(&bus, &id, w, p)
        }
    });
}
/// Testes de madrugada: sem som enquanto o administrador da TV deixar este arquivo.
fn quiet() -> bool {
    Path::new("/tmp/lgiptv-mudo").exists()
}
/// Versão principal do webOS.
fn release() -> u32 {
    static V: OnceLock<u32> = OnceLock::new();
    *V.get_or_init(|| {
        let v = std::fs::read("/var/run/nyx/os_info.json").ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|v| v.s("webos_release")).unwrap_or_default();
        v.split('.').next().and_then(|n| n.parse().ok()).unwrap_or(5)
    })
}
impl Backend for Player {
    fn open(&mut self, i: usize, o: &Open) {
        self.close(i);
        if self.win[i].is_none() {
            // SAFETY: a janela principal já existe; o texto pertence ao SDL e é copiado.
            let p = unsafe { SDL_webOSCreateExportedWindow(0) };
            if !p.is_null() {
                self.win[i] = Some(unsafe { CStr::from_ptr(p) }.to_owned())
            }
        }
        let s = Arc::new(Mutex::new(Shared { t0: Some(std::time::Instant::now()), ..Default::default() }));
        let Some(w) = &self.win[i] else {
            s.lock().unwrap().ev.push(Ev::Error("A TV não liberou a janela de vídeo.".into()));
            self.slots[i] = Some(Slot { s, placed: None, at: SCREEN });
            return;
        };
        let hls = o.url.split('?').next().unwrap_or("").ends_with(".m3u8");
        let mut opt = json!({"appId": app_id(), "windowId": w.to_string_lossy(), "mediaTransportType": if hls { "HLS" } else { "URI" }});
        if o.start > 0.0 {
            opt["transmission"] = json!({"playTime": {"start": (o.start * 1000.0) as i64}})
        }
        load(self.bus.clone(), self.wake.clone(), s.clone(), o.url.clone(), opt, o.muted || quiet());
        self.slots[i] = Some(Slot { s, placed: None, at: SCREEN })
    }
    fn close(&mut self, i: usize) {
        if let Some(s) = self.slots[i].take() {
            let mut g = s.s.lock().unwrap();
            g.closed = true;
            if !g.id.is_empty() {
                cmd(&self.bus, &g.id, "unload", json!({}))
            }
        }
    }
    fn pause(&mut self, i: usize, on: bool) {
        self.send(i, if on { "pause" } else { "play" }, json!({}))
    }
    fn seek(&mut self, i: usize, t: f64) {
        self.send(i, "seek", json!({"position": (t * 1000.0) as i64}))
    }
    fn rate(&mut self, i: usize, r: f64) {
        self.send(i, "setPlayRate", json!({"playRate": r, "audioOutput": true}))
    }
    fn audio(&mut self, i: usize, t: usize) {
        self.send(i, "selectTrack", json!({"type": "audio", "index": t}))
    }
    fn sub(&mut self, i: usize, t: Option<usize>) {
        if let Some(t) = t {
            self.send(i, "selectTrack", json!({"type": "text", "index": t}))
        }
        self.send(i, "setSubtitleEnable", json!({"enable": t.is_some()}))
    }
    fn mute(&mut self, i: usize, on: bool) {
        self.send(i, "setVolume", json!({"volume": if on || quiet() { 0 } else { 100 }}))
    }
    fn place(&mut self, i: usize, at: R) {
        if let Some(s) = &mut self.slots[i] {
            s.at = at
        }
    }
    fn poll(&mut self, _: f64) -> Vec<(usize, Ev)> {
        let mut out = vec![];
        for i in 0..4 {
            let Some(s) = &mut self.slots[i] else { continue };
            let (ev, size) = {
                let mut g = s.s.lock().unwrap();
                (std::mem::take(&mut g.ev), g.size)
            };
            out.extend(ev.into_iter().map(|e| (i, e)));
            if s.placed != Some((s.at, size))
                && let Some(w) = &self.win[i]
            {
                s.placed = Some((s.at, size));
                let (vw, vh) = size.unwrap_or((1920, 1080));
                // Mantém a proporção do vídeo dentro da área.
                let k = (s.at.w / vw as f32).min(s.at.h / vh as f32);
                let (dw, dh) = (vw as f32 * k, vh as f32 * k);
                let px = |x: f32| (x * self.scale).round() as i32;
                let mut src = sdl2::sys::SDL_Rect { x: 0, y: 0, w: vw, h: vh };
                let mut dst = sdl2::sys::SDL_Rect { x: px(s.at.x + (s.at.w - dw) / 2.0), y: px(s.at.y + (s.at.h - dh) / 2.0), w: px(dw).max(1), h: px(dh).max(1) };
                // SAFETY: chamado na thread da janela, com retângulos válidos.
                unsafe {
                    SDL_webOSSetExportedWindow(w.as_ptr(), &mut src, &mut dst);
                }
            }
        }
        out
    }
    /// Medido no webOS 5.6 e no 10.3: abrir outro vídeo derruba o que toca.
    fn at_once(&self) -> usize {
        1
    }
    /// webOS 10.3.2: o reprodutor baixa o HLS ao vivo e nunca começa; o TS do mesmo canal abre em 3 s. No 5 o HLS funciona.
    fn ts_first(&self) -> bool {
        release() > 5
    }
    fn name(&self) -> &'static str {
        "com.webos.media"
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        (0..4).for_each(|i| self.close(i));
        // Dá tempo de a TV receber o fechamento antes de o processo acabar.
        std::thread::sleep(std::time::Duration::from_millis(150))
    }
}
