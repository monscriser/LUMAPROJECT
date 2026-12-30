//! HTTP. Erros nunca carregam a URL, porque ela contém usuário e senha.
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Err {
    Status(u16),
    Timeout,
    Net,
    Parse,
}
impl std::fmt::Display for Err {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Err::Status(s) => write!(f, "O servidor respondeu com erro {s}."),
            Err::Timeout => f.write_str("O servidor demorou para responder."),
            Err::Net => f.write_str("Sem conexão com o servidor."),
            Err::Parse => f.write_str("O servidor enviou uma resposta inválida."),
        }
    }
}
type Body = Result<Arc<Vec<u8>>, Err>;
type Slot = Arc<(Mutex<Option<Body>>, Condvar)>;

#[derive(Clone)]
pub struct Net {
    agent: ureq::Agent,
    flying: Arc<Mutex<HashMap<String, Slot>>>,
}
pub const UA: &str = "Mozilla/5.0 (Web0S; Linux/SmartTV) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/94.0 Safari/537.36 WebAppManager";
const MAX_BODY: u64 = 96 << 20;

fn map(e: ureq::Error) -> Err {
    match e {
        ureq::Error::StatusCode(s) => Err::Status(s),
        ureq::Error::Timeout(_) => Err::Timeout,
        ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut => Err::Timeout,
        _ => Err::Net,
    }
}
impl Default for Net {
    fn default() -> Self {
        Self::new()
    }
}
impl Net {
    pub fn new() -> Net {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let agent = ureq::Agent::config_builder().user_agent(UA).max_idle_connections_per_host(4).timeout_connect(Some(Duration::from_secs(8))).build().into();
        Net { agent, flying: Default::default() }
    }
    fn raw(&self, url: &str, secs: u64, max: u64) -> Result<Vec<u8>, Err> {
        let t = std::time::Instant::now();
        let r = self.fetch(url, secs, max);
        if crate::util::timing() {
            // Só o nome da ação: o endereço tem a senha.
            let what: String = url.split_once("action=").map_or("imagem ou outro", |x| x.1).chars().take_while(|c| c.is_ascii_alphabetic() || matches!(c, '_' | ' ')).take(30).collect();
            eprintln!("rede {what}: {} ms, {}", t.elapsed().as_millis(), r.as_ref().map_or_else(|e| format!("{e:?}"), |b| format!("{} KB", b.len() >> 10)))
        }
        r
    }
    fn fetch(&self, url: &str, secs: u64, max: u64) -> Result<Vec<u8>, Err> {
        let mut r = self.agent.get(url).config().timeout_global(Some(Duration::from_secs(secs))).build().call().map_err(map)?;
        r.body_mut().with_config().limit(max).read_to_vec().map_err(map)
    }
    /// Baixa uma vez só, mesmo que vários pedidos iguais cheguem ao mesmo tempo.
    pub fn get(&self, url: &str, secs: u64) -> Body {
        let (slot, mine) = {
            let mut f = self.flying.lock().unwrap();
            match f.get(url) {
                Some(s) => (s.clone(), false),
                None => {
                    let s: Slot = Default::default();
                    f.insert(url.into(), s.clone());
                    (s, true)
                }
            }
        };
        if mine {
            let r = self.raw(url, secs, MAX_BODY).map(Arc::new);
            *slot.0.lock().unwrap() = Some(r.clone());
            self.flying.lock().unwrap().remove(url);
            slot.1.notify_all();
            return r;
        }
        let (g, _) = slot.1.wait_timeout_while(slot.0.lock().unwrap(), Duration::from_secs(secs + 2), |x| x.is_none()).unwrap();
        g.clone().unwrap_or(Err(Err::Timeout))
    }
    pub fn bytes(&self, url: &str, secs: u64, max: u64) -> Result<Vec<u8>, Err> {
        self.raw(url, secs, max)
    }
    pub fn json(&self, url: &str, secs: u64) -> Result<Value, Err> {
        serde_json::from_slice(&self.get(url, secs)?).map_err(|_| Err::Parse)
    }
    /// Devolve o código HTTP e o corpo, também em erros 4xx/5xx.
    pub fn call(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&Value>, secs: u64) -> Result<(u16, Value), Err> {
        let t = Some(Duration::from_secs(secs));
        let mut r = if let Some(b) = body {
            let mut q = if method == "PUT" { self.agent.put(url) } else { self.agent.post(url) }.header("Content-Type", "application/json; charset=utf-8");
            for (k, v) in headers {
                q = q.header(*k, *v)
            }
            q.config().timeout_global(t).http_status_as_error(false).build().send(b.to_string()).map_err(map)?
        } else {
            let mut q = self.agent.get(url);
            for (k, v) in headers {
                q = q.header(*k, *v)
            }
            q.config().timeout_global(t).http_status_as_error(false).build().call().map_err(map)?
        };
        let s = r.status().as_u16();
        let b = r.body_mut().with_config().limit(16 << 20).read_to_vec().map_err(map)?;
        Ok((s, serde_json::from_slice(&b).unwrap_or(Value::Null)))
    }
}

/// Resposta HTTP mínima para os testes, sem tocar na rede externa.
#[cfg(test)]
pub fn fake(handler: impl Fn(&str, &str) -> (u16, String) + Send + Sync + 'static) -> String {
    use std::io::{BufRead, BufReader, Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", l.local_addr().unwrap());
    let h = Arc::new(handler);
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let h = h.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(s);
                let mut line = String::new();
                r.read_line(&mut line).ok();
                let (mut n, mut hd) = (0, String::new());
                while r.read_line(&mut hd).unwrap_or(0) > 2 {
                    if let Some(v) = hd.to_lowercase().strip_prefix("content-length:") {
                        n = v.trim().parse().unwrap_or(0)
                    }
                    hd.clear()
                }
                let mut b = vec![0; n];
                r.read_exact(&mut b).ok();
                let (c, t) = h(line.split(' ').nth(1).unwrap_or(""), &String::from_utf8_lossy(&b));
                let _ = write!(r.get_mut(), "HTTP/1.1 {c} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{t}", t.len());
            });
        }
    });
    addr
}

#[cfg(test)]
mod t {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    #[test]
    fn junta_pedidos_iguais_e_nao_vaza_url() {
        static HITS: AtomicU32 = AtomicU32::new(0);
        let b = fake(|p, _| {
            if p.starts_with("/x") {
                HITS.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(200));
                (200, "[1]".into())
            } else {
                (503, String::new())
            }
        });
        let n = Net::new();
        let ts: Vec<_> = (0..8).map(|_| { let (n, u) = (n.clone(), format!("{b}/x?password=segredo")); std::thread::spawn(move || n.json(&u, 5).unwrap()) }).collect();
        for t in ts {
            assert_eq!(t.join().unwrap(), serde_json::json!([1]));
        }
        assert_eq!(HITS.load(Ordering::SeqCst), 1);
        let e = n.json(&format!("{b}/y?password=segredo"), 5).unwrap_err();
        assert_eq!(e, Err::Status(503));
        assert!(!format!("{e} {e:?}").contains("segredo"));
        assert_eq!(n.json("http://127.0.0.1:1/?password=segredo", 2), Err(Err::Net));
    }
}
