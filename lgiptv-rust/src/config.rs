//! Perfis de servidor e montagem de URLs.
use crate::store::Store;
use crate::util::{J, b36, djb2, enc, now_ms, rid};
use serde_json::{Value, json};

#[derive(Clone, Default, PartialEq)]
pub struct Cfg {
    pub m3u: bool,
    pub server: String,
    pub servers: Vec<String>,
    pub user: String,
    pub pass: String,
    pub playlist: String,
    pub epg_url: String,
    pub epg_match: String,
    pub id: String,
}
// Sem Debug de propósito: evita imprimir credenciais por engano.

pub fn server_url(u: &str) -> String {
    let mut u = u.trim().to_string();
    if u.is_empty() {
        return u;
    }
    if let Some(i) = u.to_ascii_lowercase().find("/player_api.php") {
        u.truncate(i)
    }
    let u = u.trim_end_matches('/');
    match u.find("://") {
        Some(i) if i > 0 && u.as_bytes()[0].is_ascii_alphabetic() && u[..i].bytes().all(|c| c.is_ascii_alphanumeric() || b"+.-".contains(&c)) => u.into(),
        _ => format!("http://{}", u.trim_start_matches('/')),
    }
}
pub fn candidates(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for e in list {
        let u = server_url(e);
        if u.is_empty() || out.contains(&u) {
            continue;
        }
        out.push(u.clone());
        if u.len() > 6 && u.is_char_boundary(6) && u[..6].eq_ignore_ascii_case("https:") {
            let alt = format!("http:{}", &u[6..]);
            if !out.contains(&alt) {
                out.push(alt)
            }
        }
    }
    out
}
pub fn new_id() -> String {
    format!("p{}{}", b36(now_ms() as u64), rid())
}
pub fn profile(name: &str, server: &str, user: &str, pass: &str) -> Value {
    json!({"id": new_id(), "name": name, "type": "xtream", "username": user, "password": pass, "server_urls": [server], "playlist_url": "", "epg_url": "", "epg_match": "tvg-id"})
}
pub fn profile_m3u(name: &str, url: &str, epg: &str) -> Value {
    json!({"id": new_id(), "name": name, "type": "m3u", "username": "", "password": "", "server_urls": [], "playlist_url": url, "epg_url": epg, "epg_match": "tvg-id"})
}

/// Perfis salvos, convertendo os formatos antigos na primeira leitura.
pub fn profiles(st: &Store) -> Vec<Value> {
    if let Some(v) = st.get("iptv_profiles") {
        let mut l = v.as_array().cloned().unwrap_or_default();
        l.retain(|p| p.is_object());
        for p in &mut l {
            if p.s("type").is_empty() {
                p["type"] = json!(if p.s("playlist_url").is_empty() { "xtream" } else { "m3u" })
            }
            if p.list("server_urls").is_empty() && !p.s("server_url").is_empty() {
                p["server_urls"] = json!([p.s("server_url")])
            }
            if p.s("epg_match").is_empty() {
                p["epg_match"] = json!("tvg-id")
            }
        }
        return l;
    }
    let mut l = vec![];
    if let Some(c) = st.get("iptv_custom_config").filter(|c| !c.s("server_url").is_empty()) {
        let mut p = profile("Principal", &c.s("server_url"), &c.s("username"), &c.s("password"));
        p["epg_url"] = json!(st.text("iptv_custom_epg_url"));
        l.push(p)
    }
    if let Some(c) = st.get("iptv_m3u_config").filter(|c| !c.s("playlist_url").is_empty()) {
        l.push(profile_m3u("Lista M3U", &c.s("playlist_url"), ""))
    }
    if !l.is_empty() {
        st.set("iptv_profiles", json!(l))
    }
    l
}
/// Perfil fixo local (config/perfil.json fora do pacote). Entra só se não houver nenhum perfil igual.
pub fn merge_fixed(st: &Store, f: &Value) {
    if f.s("server_url").is_empty() || f.s("username").is_empty() || f.s("password").is_empty() {
        return;
    }
    let mut l = profiles(st);
    let mut p = profile(&(if f.s("name").is_empty() { "Principal".into() } else { f.s("name") }), &f.s("server_url"), &f.s("username"), &f.s("password"));
    p["id"] = json!("fixed");
    p["epg_url"] = json!(f.s("epg_url"));
    match l.iter().position(|x| x.s("id") == "fixed") {
        Some(i) if l[i].s("username") == p.s("username") && l[i].s("password") == p.s("password") && l[i].list("server_urls").contains(&json!(f.s("server_url"))) => return,
        Some(i) => l[i] = p,
        None => l.insert(0, p),
    }
    st.set("iptv_profiles", json!(l));
}
pub fn active(st: &Store) -> Option<Value> {
    let l = profiles(st);
    let id = st.text("iptv_active_profile");
    l.iter().find(|p| p.s("id") == id).or(l.first()).cloned()
}
pub fn from_profile(p: &Value, resolved: &str) -> Cfg {
    let m3u = p.s("type") == "m3u";
    let servers = candidates(&p.list("server_urls").iter().map(crate::util::text).collect::<Vec<_>>());
    Cfg {
        m3u,
        server: servers.iter().find(|u| *u == resolved).or(servers.first()).cloned().unwrap_or_default(),
        servers,
        user: p.s("username"),
        pass: p.s("password"),
        playlist: p.s("playlist_url").trim().into(),
        epg_url: p.s("epg_url").trim().into(),
        epg_match: p.s("epg_match"),
        id: p.s("id"),
    }
}
pub fn resolve(st: &Store) -> Option<Cfg> {
    let c = from_profile(&active(st)?, &st.text("iptv_active_resolved_url"));
    (if c.m3u { !c.playlist.is_empty() } else { !c.server.is_empty() }).then_some(c)
}
impl Cfg {
    pub fn scope(&self) -> String {
        if self.m3u { format!("m3u:{}", djb2(&self.playlist)) } else { format!("xt:{}", djb2(&format!("{}|{}", self.server, self.user))) }
    }
    pub fn api(&self, params: &str) -> String {
        format!("{}/player_api.php?username={}&password={}{}{}", self.server, enc(&self.user), enc(&self.pass), if params.is_empty() { "" } else { "&" }, params)
    }
    /// kind: live, movie ou series
    pub fn stream(&self, kind: &str, id: &str, ext: &str) -> String {
        format!("{}/{kind}/{}/{}/{}.{}", self.server, enc(&self.user), enc(&self.pass), enc(id), if ext.is_empty() { "mp4" } else { ext })
    }
    pub fn abs(&self, u: &str) -> String {
        let u = u.trim();
        let l = u.to_ascii_lowercase();
        if u.is_empty() || l.starts_with("http://") || l.starts_with("https://") {
            u.into()
        } else if u.starts_with("//") {
            format!("http:{u}")
        } else {
            format!("{}/{}", self.server, u.trim_start_matches('/'))
        }
    }
    pub fn timeshift(&self, id: &str, start: i64, minutes: i64) -> [String; 2] {
        let t = crate::util::local(start);
        let s = format!("{:04}-{:02}-{:02}:{:02}-{:02}", t.y, t.mo, t.d, t.h, t.mi);
        let (u, p, d) = (enc(&self.user), enc(&self.pass), minutes.max(1));
        [format!("{}/timeshift/{u}/{p}/{d}/{s}/{}.m3u8", self.server, enc(id)), format!("{}/streaming/timeshift.php?username={u}&password={p}&stream={}&start={}&duration={d}", self.server, enc(id), enc(&s))]
    }
}
/// Mensagem em português quando a conta não pode ser usada.
pub fn auth_problem(r: &Value) -> Option<String> {
    let i = r.get("user_info")?;
    if i.n("auth") != 1.0 {
        return Some("Acesso recusado. Confira o usuário e a senha.".into());
    }
    Some(match i.s("status").to_lowercase().as_str() {
        "" | "active" => return None,
        "expired" => "Esta assinatura venceu.".into(),
        "banned" => "Esta conta foi bloqueada pelo provedor.".into(),
        "disabled" => "Esta conta foi desativada pelo provedor.".into(),
        s => format!("Esta conta não está ativa ({s})."),
    })
}
/// Tenta cada endereço do perfil e devolve o primeiro que aceita a conta.
pub fn login(net: &crate::net::Net, cfg: &Cfg) -> Result<(String, Value), String> {
    let (mut problem, mut last) = (None, None);
    for u in &cfg.servers {
        let c = Cfg { server: u.clone(), ..cfg.clone() };
        match net.json(&c.api(""), 12) {
            Ok(r) if r.is_object() => match auth_problem(&r) {
                None => return Ok((u.clone(), r)),
                p => problem = problem.or(p),
            },
            Ok(_) => {}
            Err(e) => last = Some(e),
        }
    }
    Err(problem.unwrap_or_else(|| last.map(|e| e.to_string()).unwrap_or("Não foi possível conectar.".into())))
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn urls() {
        assert_eq!(server_url(" painel.test:80/player_api.php?x=1 "), "http://painel.test:80");
        assert_eq!(candidates(&["https://a.test/".into(), "a.test".into()]), ["https://a.test", "http://a.test"]);
        let c = Cfg { server: "http://a".into(), user: "u 1".into(), pass: "p/2".into(), ..Default::default() };
        assert_eq!(c.stream("movie", "9", ""), "http://a/movie/u%201/p%2F2/9.mp4");
        assert_eq!(c.abs("/x.png"), "http://a/x.png");
        assert_eq!(c.abs("//b/x.png"), "http://b/x.png");
    }
    #[test]
    fn escopo_igual_ao_da_web() {
        // Conferido com Config.hash em JavaScript.
        let mut h: i64 = 5381;
        for c in "http://a|u".chars() {
            h = ((h * 33 + c as i64) as u64 & 0xffff_ffff) as i64
        }
        let c = Cfg { server: "http://a".into(), user: "u".into(), ..Default::default() };
        assert_eq!(c.scope(), format!("xt:{}", b36(h as u64)));
    }
    #[test]
    fn perfis_antigos() {
        let s = crate::store::temp();
        assert!(resolve(&s).is_none());
        s.set("iptv_custom_config", json!({"server_url":"a.test","username":"u","password":"p"}));
        let c = resolve(&s).unwrap();
        assert!(c.server == "http://a.test" && !c.m3u);
        s.set("iptv_profiles", json!([{"id":"z","playlist_url":"http://l.test/x"}]));
        assert!(resolve(&s).unwrap().m3u);
    }
    #[test]
    fn troca_de_servidor() {
        let b = crate::net::fake(|_, _| (200, r#"{"user_info":{"auth":1,"status":"Active"}}"#.into()));
        let c = Cfg { servers: vec!["http://127.0.0.1:1".into(), b.clone()], ..Default::default() };
        assert_eq!(login(&crate::net::Net::new(), &c).unwrap().0, b);
        let x = crate::net::fake(|_, _| (200, r#"{"user_info":{"auth":1,"status":"Expired"}}"#.into()));
        assert_eq!(login(&crate::net::Net::new(), &Cfg { servers: vec![x], ..Default::default() }).unwrap_err(), "Esta assinatura venceu.");
    }
}
