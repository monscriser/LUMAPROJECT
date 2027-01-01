//! Configuração pelo celular: página servida pela TV, só enquanto a tela de Ajustes está aberta.
//! O endereço leva um código aleatório; sem ele o servidor responde 404.
use crate::config;
use crate::net::Net;
use crate::store::Store;
use crate::util::J;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

pub const FORMATS: [(&str, &str); 3] = [("auto", "Automático"), ("hls", "HLS (m3u8)"), ("ts", "MPEG-TS (ts)")];
pub fn format(st: &Store) -> usize {
    let v = st.text("iptv_default_player");
    FORMATS.iter().position(|f| f.0 == v).unwrap_or(0)
}

pub struct Server {
    pub url: String,
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
}
fn token() -> std::io::Result<String> {
    let mut b = [0u8; 10];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b.iter().map(|x| b"abcdefghjkmnpqrstuvwxyz23456789"[*x as usize % 31] as char).collect())
}
/// Endereço da TV na rede local. Só escolhe a rota; nenhum pacote é enviado.
fn lan() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(a) if !a.is_loopback() && !a.is_unspecified() => Some(a),
        _ => None,
    }
}
impl Server {
    /// `changed` é chamado em outra thread quando uma lista ou o formato é salvo.
    pub fn start(st: Store, net: Net, changed: impl Fn() + Send + Sync + 'static) -> Result<Server, String> {
        let ip = lan().ok_or("Conecte a TV à rede para usar o QR Code.")?;
        Self::on(ip, st, net, changed)
    }
    fn on(ip: Ipv4Addr, st: Store, net: Net, changed: impl Fn() + Send + Sync + 'static) -> Result<Server, String> {
        let l = (8765..8775).chain([0]).find_map(|p| TcpListener::bind((ip, p)).ok()).ok_or("Não foi possível abrir a página de configuração.")?;
        let addr = l.local_addr().map_err(|e| e.to_string())?;
        let tk = token().map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let (s2, path, ch) = (stop.clone(), format!("/{tk}"), Arc::new(changed));
        let busy = Arc::new(AtomicU32::new(0));
        std::thread::spawn(move || {
            for c in l.incoming() {
                if s2.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(c) = c else { continue };
                if busy.load(Ordering::SeqCst) >= 6 {
                    continue;
                }
                busy.fetch_add(1, Ordering::SeqCst);
                let (st, net, path, ch, busy) = (st.clone(), net.clone(), path.clone(), ch.clone(), busy.clone());
                std::thread::spawn(move || {
                    let _ = serve(c, &st, &net, &path, &*ch);
                    busy.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        Ok(Server { url: format!("http://{addr}/{tk}"), addr, stop })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(300));
    }
}
fn serve(mut c: TcpStream, st: &Store, net: &Net, path: &str, changed: &dyn Fn()) -> std::io::Result<()> {
    let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = c.set_write_timeout(Some(Duration::from_secs(5)));
    let (mut b, mut k) = (Vec::new(), [0u8; 4096]);
    let (head, len) = loop {
        let n = c.read(&mut k)?;
        if n == 0 || b.len() > 32 << 10 {
            return Ok(());
        }
        b.extend_from_slice(&k[..n]);
        if let Some(i) = b.windows(4).position(|w| w == b"\r\n\r\n") {
            let h = String::from_utf8_lossy(&b[..i]).into_owned();
            let l = h.lines().find_map(|l| l.split_once(':').filter(|x| x.0.eq_ignore_ascii_case("content-length")).and_then(|x| x.1.trim().parse::<usize>().ok())).unwrap_or(0);
            b.drain(..i + 4);
            break (h, l);
        }
    };
    let mut w = head.split(' ');
    let (method, url) = (w.next().unwrap_or(""), w.next().unwrap_or(""));
    let (code, kind, body) = if url != path && url != format!("{path}/salvar") {
        ("404 Not Found", "text/plain", "Abra pelo QR Code da TV.".to_string())
    } else if method == "GET" && url == path {
        ("200 OK", "text/html", page(st))
    } else if method == "POST" && url != path && len <= 16 << 10 {
        while b.len() < len {
            let n = c.read(&mut k)?;
            if n == 0 {
                return Ok(());
            }
            b.extend_from_slice(&k[..n])
        }
        let r = serde_json::from_slice(&b[..len]).map_err(|_| "Pedido inválido.".to_string()).and_then(|v| save(st, net, &v));
        if r.is_ok() {
            changed()
        }
        ("200 OK", "application/json", json!({"ok": r.is_ok(), "msg": r.unwrap_or_else(|e| e)}).to_string())
    } else {
        ("400 Bad Request", "text/plain", "Pedido inválido.".into())
    };
    write!(c, "HTTP/1.1 {code}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nConnection: close\r\n\r\n{body}", body.len())
}
/// Testa a lista antes de salvar; uma lista que não abre não substitui a atual.
pub fn save(st: &Store, net: &Net, v: &Value) -> Result<String, String> {
    let f = v.s("formato");
    let f = FORMATS.iter().find(|x| x.0 == f).map(|x| x.0);
    let t = |k: &str| v.s(k).trim().to_string();
    if v.s("tipo") == "monsserver" {
        let raw_url = t("ms_url");
        if raw_url.is_empty() {
            return Err("Informe o endereço do MonsServer.".into());
        }
        let trimmed = raw_url.trim_end_matches('/');
        let base = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else {
            format!("https://{trimmed}")
        };
        let base = base.strip_suffix("/v1").unwrap_or(&base).trim_end_matches('/').to_string();
        let code = t("ms_codigo").to_ascii_uppercase();
        let dev = Some(t("ms_nome")).filter(|n| !n.is_empty()).unwrap_or("LG webOS TV".into());
        let ver = env!("CARGO_PKG_VERSION");
        let (endpoint, body) = if code.is_empty() {
            (
                format!("{base}/v1/auth/bootstrap"),
                json!({"device_name": dev, "platform": "webos-lgiptv", "app_version": ver, "create_pairing_code": true}),
            )
        } else {
            (
                format!("{base}/v1/auth/pair/claim"),
                json!({"code": code, "device_name": dev, "platform": "webos-lgiptv", "app_version": ver}),
            )
        };
        let (status, ans) = net.call("POST", &endpoint, &[], Some(&body), 20).map_err(|e| format!("Falha ao conectar no MonsServer: {e}"))?;
        let token = ans.s("device_token");
        if status >= 400 || token.is_empty() {
            let err = ans.s("error");
            return Err(if !err.is_empty() { err } else { format!("O MonsServer recusou o pareamento (HTTP {status}).") });
        }
        crate::sync::configure(
            st,
            &json!({
                "server_url": base,
                "device_token": token,
                "device_id": ans.s("device_id"),
                "device_name": dev,
                "household_id": ans.s("household_id"),
            }),
        );
        if !st.flush() {
            return Err("A TV não conseguiu gravar a configuração do MonsServer.".into());
        }
        let pair = ans.s("pairing_code");
        return Ok(if !pair.is_empty() {
            format!("MonsServer conectado! Código para outros aparelhos: {pair}")
        } else {
            "MonsServer pareado com sucesso! Pode voltar para a TV.".into()
        });
    }
    let mut msg = "Formato da mídia salvo.";
    if v.s("tipo") != "nenhum" {
        let name = Some(t("nome")).filter(|n| !n.is_empty()).unwrap_or("Minha lista IPTV".into());
        let m3u = v.s("tipo") == "m3u";
        let (p, url) = if m3u {
            let u = config::server_url(&t("url"));
            if u.is_empty() {
                return Err("Informe o endereço da lista.".into());
            }
            let b = net.get(&u, 45).map_err(|e| e.to_string())?;
            if crate::m3u::parse(&String::from_utf8_lossy(&b)).is_none_or(|l| l.chans.is_empty()) {
                return Err("Esse endereço não devolveu uma lista M3U.".into());
            }
            (config::profile_m3u(&name, &u, &t("epg")), String::new())
        } else {
            if t("servidor").is_empty() || t("usuario").is_empty() || v.s("senha").is_empty() {
                return Err("Preencha servidor, usuário e senha.".into());
            }
            let mut p = config::profile(&name, &t("servidor"), &t("usuario"), &v.s("senha"));
            p["epg_url"] = json!(t("epg"));
            let (u, _) = config::login(net, &config::from_profile(&p, ""))?;
            (p, u)
        };
        let mut p = p;
        let mut l = config::profiles(st);
        let same = |x: &Value| x.s("type") == p.s("type") && x.s("username") == p.s("username") && x["server_urls"] == p["server_urls"] && x.s("playlist_url") == p.s("playlist_url");
        match l.iter().position(same) {
            Some(i) => {
                p["id"] = l[i]["id"].clone();
                l[i] = p.clone()
            }
            None => l.push(p.clone()),
        }
        st.set("iptv_profiles", json!(l));
        st.set("iptv_active_profile", p["id"].clone());
        st.set("iptv_active_resolved_url", json!(url));
        st.set("iptv_source_type", p["type"].clone());
        msg = "Lista salva. Pode voltar para a TV."
    }
    if let Some(f) = f {
        st.set("iptv_default_player", json!(f))
    }
    if st.flush() { Ok(msg.into()) } else { Err("A TV não conseguiu gravar os dados.".into()) }
}
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
fn page(st: &Store) -> String {
    // A página nunca mostra servidor, usuário ou senha já salvos.
    let cur = config::active(st).map(|p| format!("Lista atual: <b>{}</b>", esc(&p.s("name")))).unwrap_or("Nenhuma lista configurada.".into());
    let f = format(st);
    let opts: String = FORMATS.iter().enumerate().map(|(i, x)| format!("<option value={}{}>{}</option>", x.0, if i == f { " selected" } else { "" }, x.1)).collect();
    include_str!("../assets/configurar.html").replace("{{ATUAL}}", &cur).replace("{{FORMATOS}}", &opts)
}
/// Matriz do QR Code, linha por linha.
pub fn qr(text: &str) -> Option<(usize, Vec<bool>)> {
    let q = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let n = q.size();
    Some((n as usize, (0..n * n).map(|i| q.get_module(i % n, i / n)).collect()))
}

#[cfg(test)]
mod t {
    use super::*;
    fn ask(url: &str, body: Option<Value>) -> (u16, String) {
        let n = Net::new();
        let r = url.strip_prefix("http://").unwrap();
        let (h, p) = r.split_once('/').unwrap();
        let mut c = TcpStream::connect(h).unwrap();
        let b = body.map(|b| b.to_string()).unwrap_or_default();
        write!(c, "{} /{p} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{b}", if b.is_empty() { "GET" } else { "POST" }, b.len()).unwrap();
        let mut s = String::new();
        c.read_to_string(&mut s).unwrap();
        drop(n);
        (s[9..12].parse().unwrap(), s.split_once("\r\n\r\n").unwrap().1.into())
    }
    #[test]
    fn configura_pelo_celular() {
        let st = crate::store::temp();
        let panel = crate::net::fake(|p, _| if p.contains("password=certa") { (200, r#"{"user_info":{"auth":1,"status":"Active"}}"#.into()) } else if p == "/l.m3u" { (200, "#EXTM3U\n#EXTINF:-1,Um\nhttp://s/1".into()) } else { (200, r#"{"user_info":{"auth":0}}"#.into()) });
        static N: AtomicU32 = AtomicU32::new(0);
        let s = Server::on(Ipv4Addr::LOCALHOST, st.clone(), Net::new(), || {
            N.fetch_add(1, Ordering::SeqCst);
        }).unwrap();
        let base = s.url.rsplit_once('/').unwrap().0;
        assert_eq!(ask(&format!("{base}/"), None).0, 404);
        assert_eq!(ask(&format!("{base}/salvar"), Some(json!({}))).0, 404);
        assert!(ask(&s.url, None).1.contains("Nenhuma lista configurada"));
        let post = |v: Value| serde_json::from_str::<Value>(&ask(&format!("{}/salvar", s.url), Some(v)).1).unwrap();
        let r = post(json!({"tipo":"xtream","servidor":panel,"usuario":"u","senha":"errada","formato":"ts"}));
        assert!(!r.on("ok") && r.s("msg").contains("Acesso recusado"));
        assert!(config::profiles(&st).is_empty() && format(&st) == 0);
        for _ in 0..2 {
            assert!(post(json!({"tipo":"xtream","nome":"<Casa>","servidor":panel,"usuario":"u","senha":"certa","formato":"ts"})).on("ok"));
        }
        assert_eq!((config::profiles(&st).len(), format(&st)), (1, 2));
        assert_eq!(config::resolve(&st).unwrap().server, panel);
        let h = ask(&s.url, None).1;
        assert!(h.contains("&lt;Casa&gt;") && !h.contains("certa") && !h.contains(&panel));
        assert!(post(json!({"tipo":"m3u","url":format!("{panel}/l.m3u")})).on("ok"));
        assert!(config::resolve(&st).unwrap().m3u);
        assert!(post(json!({"tipo":"nenhum","formato":"hls"})).on("ok"));
        assert_eq!((format(&st), N.load(Ordering::SeqCst)), (1, 4));
        let a = s.addr;
        drop(s);
        std::thread::sleep(Duration::from_millis(100));
        assert!(TcpStream::connect(a).is_err(), "fecha ao sair da tela");
    }
    #[test]
    fn codigo_qr() {
        let (n, m) = qr("http://192.168.0.10:8765/abcdefghjk").unwrap();
        assert!(n >= 21 && m.len() == n * n && m[0] && m[6] && !m[7]);
    }
    #[test]
    fn configura_monsserver_pelo_celular() {
        let st = crate::store::temp();
        let ms = crate::net::fake(|p, _| match p {
            "/v1/auth/bootstrap" => (201, r#"{"household_id":"h1","device_id":"d1","device_token":"tok1","pairing_code":"K7M9P2"}"#.into()),
            "/v1/auth/pair/claim" => (201, r#"{"household_id":"h1","device_id":"d2","device_token":"tok2"}"#.into()),
            _ => (404, "{}".into()),
        });
        let net = Net::new();
        let ok1 = save(&st, &net, &json!({"tipo":"monsserver","ms_url":ms,"ms_nome":"TV Quarto"})).unwrap();
        assert!(ok1.contains("K7M9P2") && crate::sync::ready(&st));
        let ok2 = save(&st, &net, &json!({"tipo":"monsserver","ms_url":ms,"ms_codigo":"k7m9p2","ms_nome":"TV Sala"})).unwrap();
        assert!(ok2.contains("pareado") && crate::sync::ready(&st));
    }
}
