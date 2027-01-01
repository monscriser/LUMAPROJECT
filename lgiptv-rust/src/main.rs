//! Janela, controle remoto e laço de desenho.
use lgiptv::app::{App, Key};
use lgiptv::dl::Dl;
use lgiptv::gfx::Gfx;
use lgiptv::media::Sim;
use lgiptv::store::Store;
use sdl2::sys;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Tecla do controle ou do teclado. Valores crus: o SDL da LG usa códigos fora da lista padrão.
fn key(code: u32, sym: i32) -> Option<Key> {
    Some(match sym {
        2_097_169 => Key::Red,
        2_097_170 => Key::Green,
        2_097_171 => Key::Yellow,
        2_097_172 => Key::Blue,
        _ => match code {
            82 => Key::Up,
            81 => Key::Down,
            80 => Key::Left,
            79 => Key::Right,
            40 | 88 | 77 => Key::Ok,
            41 | 42 | 270 | 482 => Key::Back,
            505 => Key::Exit,
            480 | 75 => Key::ChUp,
            481 | 78 => Key::ChDown,
            486 | 58 => Key::Red,
            487 | 59 => Key::Green,
            488 | 60 => Key::Yellow,
            489 | 61 => Key::Blue,
            30..=38 => Key::Digit((code - 29) as u8),
            39 | 98 => Key::Digit(0),
            89..=97 => Key::Digit((code - 88) as u8),
            44 | 261 => Key::Toggle,
            72 => Key::Pause,
            260 | 120 => Key::Stop,
            258 | 286 => Key::Fwd,
            259 | 285 => Key::Rew,
            _ => match sym {
                // Teclas de mídia que chegam só como símbolo.
                415 => Key::Play,
                19 => Key::Pause,
                413 => Key::Stop,
                417 => Key::Fwd,
                412 => Key::Rew,
                _ => return None,
            },
        },
    })
}
fn named(s: &str) -> Option<Key> {
    Some(match s {
        "Up" => Key::Up,
        "Down" => Key::Down,
        "Left" => Key::Left,
        "Right" => Key::Right,
        "Ok" => Key::Ok,
        "Back" => Key::Back,
        "Exit" => Key::Exit,
        "Red" => Key::Red,
        "Green" => Key::Green,
        "Yellow" => Key::Yellow,
        "Blue" => Key::Blue,
        "ChUp" => Key::ChUp,
        "ChDown" => Key::ChDown,
        "Toggle" => Key::Toggle,
        "Stop" => Key::Stop,
        "Fwd" => Key::Fwd,
        "Rew" => Key::Rew,
        _ => return s.parse().ok().map(Key::Digit),
    })
}
#[derive(Default)]
struct Opt {
    data: Option<PathBuf>,
    size: Option<(u32, u32)>,
    script: Option<PathBuf>,
    out: PathBuf,
    ext: Option<String>,
    link: String,
}
fn options() -> Opt {
    let mut o = Opt { out: ".".into(), ..Default::default() };
    let mut a = std::env::args().skip(1);
    while let Some(x) = a.next() {
        let mut v = || a.next().unwrap_or_default();
        match x.as_str() {
            "--dados" => o.data = Some(v().into()),
            "--tamanho" => o.size = v().split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))),
            "--roteiro" => o.script = Some(v().into()),
            "--saida" => o.out = v().into(),
            "--servicos" => o.ext = Some(v()),
            // A TV passa os parâmetros de abertura como JSON.
            j if j.starts_with('{') => o.link = x,
            _ => {}
        }
    }
    o
}
/// Roteiro de teste: `key Right*5`, `wait 1.5`, `shot nome`, `tab 2`, `link {...}`, `bench Right*200`.
struct Script {
    lines: std::vec::IntoIter<String>,
    until: f64,
    keys: Vec<(Key, bool)>,
    bench: bool,
}
impl Script {
    fn load(p: &std::path::Path) -> Option<Script> {
        let t = std::fs::read_to_string(p).ok()?;
        Some(Script { lines: t.lines().map(String::from).collect::<Vec<_>>().into_iter(), until: 0.0, keys: vec![], bench: false })
    }
}
fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v.get(((v.len() as f64 * p) as usize).min(v.len().max(1) - 1)).copied().unwrap_or(0.0)
}
fn rss() -> (String, String) {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let g = |k: &str| s.lines().find(|l| l.starts_with(k)).map(|l| l.split_whitespace().nth(1).unwrap_or("0").parse::<f64>().unwrap_or(0.0) / 1024.0).map_or("?".into(), |m| format!("{m:.0}"));
    (g("VmRSS"), g("VmHWM"))
}

type Made = Result<(App, Dl, PathBuf, f64), String>;
/// A preparação que corre ao lado da janela, ou a que já terminou antes dela.
enum Prep {
    Busy(std::thread::JoinHandle<Made>),
    #[cfg(feature = "webos")]
    Done(Box<std::thread::Result<Made>>),
}
impl Prep {
    fn end(self) -> std::thread::Result<Made> {
        match self {
            Prep::Busy(t) => t.join(),
            #[cfg(feature = "webos")]
            Prep::Done(r) => *r,
        }
    }
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}
fn run() -> Result<(), String> {
    let t0 = Instant::now();
    let o = options();
    let tv = cfg!(feature = "webos");
    #[cfg(feature = "webos")]
    lgiptv::webos::before_video();
    let sdl = sdl2::init()?;
    // SAFETY: SDL_PushEvent pode ser chamado de qualquer thread depois do SDL_Init.
    static PENDING: AtomicBool = AtomicBool::new(false);
    // Antes de a janela existir não há fila de eventos: o primeiro giro do laço recolhe tudo.
    static READY: AtomicBool = AtomicBool::new(false);
    let wake: lgiptv::app::Wake = Arc::new(|| {
        if READY.load(Ordering::Acquire) && !PENDING.swap(true, Ordering::AcqRel) {
            unsafe {
                let mut e: sys::SDL_Event = std::mem::zeroed();
                e.type_ = sys::SDL_EventType::SDL_USEREVENT as u32;
                sys::SDL_PushEvent(&mut e);
            }
        }
    });
    // Dados, letras, capas e a primeira tela ficam prontos enquanto a TV cria a janela.
    let prep = {
        let (data, ext, wake) = (o.data.clone(), o.ext.clone(), wake.clone());
        let scale = o.size.map_or(if tv { 1920.0 } else { 1280.0 }, |s| s.0 as f32) / 1600.0;
        std::thread::Builder::new().name("abertura".into()).stack_size(4 << 20).spawn(move || -> Made {
            let letters = std::thread::spawn(Dl::new);
            let dir = match data {
                Some(d) => d,
                #[cfg(feature = "webos")]
                None => lgiptv::webos::data_dir()?,
                #[cfg(not(feature = "webos"))]
                None => PathBuf::from(std::env::var("HOME").unwrap_or(".".into())).join(".config/lgiptv-rust"),
            };
            let st = Store::open(&dir).map_err(|e| format!("dados em {}: {e}", dir.display()))?;
            if let Some(n) = lgiptv::migrate::import(&dir, &st) {
                eprintln!("dados da versão anterior: {n} itens importados")
            }
            let mut a = App::new(st, Box::new(Sim::new(1430.0)), wake, ext);
            let mut d = letters.join().map_err(|_| "Falha ao preparar as letras.")?;
            d.begin(scale);
            a.draw(&mut d);
            Ok((a, d, dir, ms(t0)))
        }).map_err(|e| e.to_string())?
    };
    // Aberto pela TV só para ficar pronto: tudo carregado, sem janela, até alguém abrir de verdade.
    #[cfg(feature = "webos")]
    let (prep, o, links, t0) = if lgiptv::app::waits(&o.link) {
        let links = lgiptv::webos::lifecycle(wake.clone());
        let ready = prep.join();
        eprintln!("LGIPTV pronto em segundo plano em {} ms", t0.elapsed().as_millis());
        match links.recv() {
            Ok(lgiptv::webos::Life::Relaunch(link)) => {
                let t0 = Instant::now();
                let ready = ready.map(|r| r.map(|(mut a, d, dir, t)| {
                    // O que foi lido na partida pode ter horas.
                    a.hidden = true;
                    a.resume();
                    (a, d, dir, t)
                }));
                (Prep::Done(Box::new(ready)), Opt { link, ..o }, Some(links), t0)
            }
            _ => return Ok(()),
        }
    } else {
        (Prep::Busy(prep), o, None, t0)
    };
    #[cfg(not(feature = "webos"))]
    let prep = Prep::Busy(prep);
    let t_sdl = ms(t0);
    let video = sdl.video()?;
    let at = video.gl_attr();
    at.set_context_profile(sdl2::video::GLProfile::GLES);
    at.set_context_version(2, 0);
    at.set_double_buffer(true);
    at.set_alpha_size(8);
    at.set_depth_size(0);
    at.set_stencil_size(0);
    let (w, h) = o.size.unwrap_or(if tv { (1920, 1080) } else { (1280, 720) });
    let mut b = video.window("LGIPTV", w, h);
    b.opengl().position_centered();
    if tv {
        b.fullscreen_desktop();
    }
    let t_vid = ms(t0);
    let win = b.build().map_err(|e| e.to_string())?;
    let t_bld = ms(t0);
    let _gl = win.gl_create_context()?;
    let t_win = ms(t0);
    gl::load_with(|n| video.gl_get_proc_address(n).cast());
    // Primeira troca já aqui: é ela que faz a TV mostrar a janela e entregar as teclas ao app.
    let _ = video.gl_set_swap_interval(0);
    unsafe {
        gl::ClearColor(0.031, 0.043, 0.071, 1.0);
        gl::Clear(gl::COLOR_BUFFER_BIT)
    }
    win.gl_swap_window();
    let vsync = o.script.is_none() || tv;
    let _ = video.gl_set_swap_interval(if vsync { 1 } else { 0 });
    let t_gl = ms(t0);
    let mut gfx = Gfx::new()?;
    let t_prog = ms(t0);
    let (w, h) = win.drawable_size();
    let (mut a, mut d, dir, t_app) = prep.end().map_err(|_| "Falha ao preparar o app.")??;
    #[cfg(feature = "webos")]
    {
        a.media = Box::new(lgiptv::webos::Player::new(wake.clone(), w as f32 / 1600.0))
    }
    a.dirty = true;
    READY.store(true, Ordering::Release);
    let t_all = ms(t0);
    #[cfg(feature = "webos")]
    let links = links.unwrap_or_else(|| lgiptv::webos::lifecycle(wake.clone()));
    let mut script = o.script.as_deref().and_then(Script::load);
    #[cfg(feature = "webos")]
    if script.is_none() {
        script = lgiptv::webos::test_script().and_then(|p| Script::load(&p))
    }
    if !o.link.is_empty() {
        a.tick(0.0);
        a.link(&o.link)
    }
    eprintln!("LGIPTV {} pronto em {} ms, {w}x{h}, vídeo {}", a.version, t0.elapsed().as_millis(), a.media.name());

    if lgiptv::util::timing() {
        eprintln!("abertura: sdl {t_sdl:.0}, vídeo {t_vid:.0}, janela {t_bld:.0}, contexto {t_win:.0}, gl {t_gl:.0}, programa {t_prog:.0}; preparo {t_app:.0}; junta {t_all:.0} ms")
    }
    let mut first = true;
    let mut pressed: Option<Instant> = None;
    // Seta segurada: (tecla, próxima repetição, limite). Vale enquanto a TV não mandar a repetição dela.
    let mut held: Option<(Key, Instant, Instant)> = None;
    let mut lat: Vec<f64> = vec![];
    let mut cpu: Vec<f64> = vec![];
    let mut shot: Option<String> = None;
    let mut more = false;
    // Medição de ponta a ponta: hora de cada quadro que respondeu a uma tecla.
    let timing = lgiptv::util::timing();
    let (mut mx, mut my) = (0.0f32, 0.0f32);
    while !a.quit {
        let now = t0.elapsed().as_secs_f64();
        #[cfg(feature = "webos")]
        while let Ok(l) = links.try_recv() {
            match l {
                lgiptv::webos::Life::Relaunch(p) => {
                    unsafe { sys::SDL_RaiseWindow(win.raw()) };
                    a.resume();
                    a.link(&p)
                }
                lgiptv::webos::Life::Close => a.exit(),
            }
        }
        let tk = Instant::now();
        let mut delay = a.tick(now);
        let tk = ms(tk);
        if timing && tk > 8.0 {
            eprintln!("t={now:.3} preparo {tk:.0} ms")
        }
        // ---- roteiro ----
        if let Some(s) = &mut script {
            delay = 0.005;
            if now >= s.until && shot.is_none() && !a.quit {
                if let Some((k, rep)) = s.keys.pop() {
                    pressed = Some(Instant::now());
                    a.key(k, rep);
                    if !s.bench {
                        s.until = now + 0.05
                    }
                    if s.keys.is_empty() && s.bench {
                        s.until = now + 0.1
                    }
                } else if let Some(l) = s.lines.next() {
                    let (c, x) = l.split_once(' ').unwrap_or((&l, ""));
                    if s.bench && c != "bench" {
                        println!("{:>5} teclas: p50 {:.2} ms, p95 {:.2} ms, máx {:.2} ms; preparo p95 {:.2} ms", lat.len(), pct(&mut lat, 0.5), pct(&mut lat, 0.95), pct(&mut lat, 1.0), pct(&mut cpu, 0.95));
                        s.bench = false
                    }
                    match c {
                        "wait" => s.until = now + x.parse::<f64>().unwrap_or(1.0),
                        "shot" => {
                            shot = Some(x.into());
                            a.dirty = true
                        }
                        "tab" => a.open_tab(x.parse().unwrap_or(0)),
                        "link" => a.link(x),
                        "guide" => a.open_guide(),
                        "replay" => a.open_replay(),
                        "suspend" => a.suspend(),
                        "resume" => a.resume(),
                        "ponto" => a.pointer(&d, x.split(' ').next().and_then(|v| v.parse().ok()).unwrap_or(0.0), x.split(' ').nth(1).and_then(|v| v.parse().ok()).unwrap_or(0.0), true),
                        "mem" => {
                            let m = rss();
                            println!("memória: {} MB agora, {} MB de pico, {} MB de imagens na GPU; {x}", m.0, m.1, a.imgs.gpu_bytes() >> 20)
                        }
                        "say" => println!("{x}"),
                        "pos" => {
                            if let Some(p) = &a.player {
                                println!("vídeo: {:?} em {:.1} s de {:.1} s", p.state, p.pos, p.dur)
                            } else {
                                println!("vídeo: fechado")
                            }
                        }
                        "quit" => a.exit(),
                        "key" | "bench" => {
                            for t in x.split_whitespace().rev() {
                                let (n, c) = t.split_once('*').map_or((t, 1), |(n, c)| (n, c.parse().unwrap_or(1)));
                                if let Some(k) = named(n) {
                                    s.keys.extend((0..c).map(|i| (k, i + 1 < c && s.bench)))
                                }
                            }
                            if c == "bench" {
                                lat.clear();
                                cpu.clear();
                                s.bench = true
                            }
                        }
                        _ => {}
                    }
                } else {
                    a.exit()
                }
            }
        }
        // ---- desenho ----
        if (a.dirty || more || shot.is_some() || a.imgs.has_uploads()) && !a.hidden {
            let f = Instant::now();
            // Durante a navegação sobe pouco por quadro, para a tecla responder na hora.
            more = gfx.upload(&mut a.imgs, if first { 12_000_000 } else if pressed.is_some() { 400_000 } else { 3_000_000 });
            let up = ms(f);
            d.begin(w as f32 / 1600.0);
            a.draw(&mut d);
            let mount = ms(f) - up;
            gfx.draw(&mut d, w as i32, h as i32);
            let send = ms(f) - up - mount;
            cpu.push(f.elapsed().as_secs_f64() * 1e3);
            if let Some(n) = shot.take() {
                let _ = gfx.shot(w as i32, h as i32).save(if tv { dir.clone() } else { o.out.clone() }.join(format!("{n}.png")));
            }
            if script.is_some() && !tv {
                unsafe { gl::Finish() }
            }
            win.gl_swap_window();
            if timing && (ms(f) > 25.0 || now < 2.0) {
                eprintln!("t={now:.3} quadro {:.0} ms: imagens {up:.0}, montagem {mount:.0}, envio {send:.0}, troca {:.0}", ms(f), ms(f) - up - mount - send)
            }
            if let Some(p) = pressed.take() {
                lat.push(p.elapsed().as_secs_f64() * 1e3);
                if timing {
                    let u = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros());
                    eprintln!("quadro {u}")
                }
            }
            if std::mem::take(&mut first) {
                eprintln!("primeira tela em {} ms", t0.elapsed().as_millis())
            }
            delay = 0.0
        }
        // ---- eventos ----
        // Escondido não há desenho: sem esta pausa, o quadro pendente faria o laço girar sem parar.
        let mut wait = if a.hidden && script.is_none() {
            500
        } else if a.dirty || more {
            0
        } else {
            (delay * 1000.0) as i32
        };
        if a.hidden {
            held = None
        }
        if let Some((k, next, end)) = held {
            let now = Instant::now();
            if now >= end {
                held = None
            } else if now >= next {
                held = Some((k, now + Duration::from_millis(100), end));
                pressed.get_or_insert(now);
                a.key(k, true);
                wait = 0
            } else {
                wait = wait.min((next - now).as_millis() as i32 + 1)
            }
        }
        loop {
            let mut e = std::mem::MaybeUninit::<sys::SDL_Event>::uninit();
            // SAFETY: o SDL preenche o evento inteiro quando devolve 1; só leio o campo do tipo certo.
            let e = unsafe {
                if sys::SDL_WaitEventTimeout(e.as_mut_ptr(), wait) != 1 {
                    break;
                }
                e.assume_init()
            };
            wait = 0;
            let ty = unsafe { e.type_ };
            use sys::SDL_EventType as T;
            if ty == T::SDL_USEREVENT as u32 {
                PENDING.store(false, Ordering::Release);
            } else if ty == T::SDL_QUIT as u32 || ty == T::SDL_APP_TERMINATING as u32 {
                a.exit()
            } else if ty == T::SDL_KEYDOWN as u32 {
                let (code, sym, rep) = unsafe { (std::ptr::addr_of!(e.key.keysym.scancode).cast::<u32>().read(), e.key.keysym.sym, e.key.repeat != 0) };
                if let Some(k) = key(code, sym) {
                    pressed.get_or_insert_with(Instant::now);
                    if timing {
                        eprintln!("recebi {k:?} rep={rep} codigo={code}")
                    }
                    held = (!rep && matches!(k, Key::Up | Key::Down | Key::Left | Key::Right)).then(|| {
                        let now = Instant::now();
                        (k, now + Duration::from_millis(450), now + Duration::from_secs(15))
                    });
                    a.key(k, rep);
                    // Um quadro por tecla: a resposta não espera a fila acabar.
                    break;
                } else if tv && !matches!(code, 384 | 484 | 485) {
                    eprintln!("tecla sem função: {code} {sym}")
                }
            } else if ty == T::SDL_KEYUP as u32 {
                held = None
            } else if ty == T::SDL_MOUSEMOTION as u32 {
                let m = unsafe { e.motion };
                (mx, my) = (m.x as f32 * 1600.0 / w as f32, m.y as f32 * 900.0 / h as f32);
                a.pointer(&d, mx, my, false)
            } else if ty == T::SDL_MOUSEBUTTONDOWN as u32 {
                let m = unsafe { e.button };
                (mx, my) = (m.x as f32 * 1600.0 / w as f32, m.y as f32 * 900.0 / h as f32);
                a.pointer(&d, mx, my, true)
            } else if ty == T::SDL_MOUSEWHEEL as u32 {
                let y = unsafe { e.wheel.y };
                if y != 0 {
                    a.key(if y > 0 { Key::Up } else { Key::Down }, true)
                }
            } else if ty == T::SDL_WINDOWEVENT as u32 {
                use sys::SDL_WindowEventID as W;
                let x = unsafe { e.window.event } as u32;
                if x == W::SDL_WINDOWEVENT_HIDDEN as u32 || x == W::SDL_WINDOWEVENT_MINIMIZED as u32 {
                    a.suspend()
                } else if x == W::SDL_WINDOWEVENT_SHOWN as u32 || x == W::SDL_WINDOWEVENT_RESTORED as u32 {
                    a.resume()
                } else if x == W::SDL_WINDOWEVENT_EXPOSED as u32 {
                    a.dirty = true
                }
            }
        }
    }
    let _ = (mx, my);
    // Some da tela na hora; o envio termina por trás.
    unsafe { sys::SDL_MinimizeWindow(win.raw()) };
    a.last_sync();
    if tv {
        eprintln!("saída: {}", if lgiptv::sync::pending(&a.st) { "envio fica para a próxima abertura" } else { "tudo enviado" })
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("LGIPTV: {e}");
        std::process::exit(1)
    }
}
