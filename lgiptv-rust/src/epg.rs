//! Guia de programação: EPG curto, tabela completa e XMLTV.
use crate::catalog::{Chan, Ctx, H};
use crate::net::Err;
use crate::util::{J, enc, epg_text, now, parse_stamp};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Prog {
    pub title: String,
    pub desc: String,
    pub start: i64,
    pub stop: i64,
    pub archive: bool,
}
pub type Guide = Arc<Vec<Prog>>;

pub fn parse(v: &Value) -> Vec<Prog> {
    let mut l: Vec<Prog> = v
        .list("epg_listings")
        .iter()
        .map(|e| {
            let t = |ts: &[&str], s: &str| ts.iter().map(|k| e.n(k) as i64).find(|n| *n > 0).or_else(|| parse_stamp(&e.s(s))).unwrap_or(0);
            Prog { title: epg_text(&e.s("title")), desc: epg_text(&e.s("description")), start: t(&["start_timestamp"], "start"), stop: t(&["stop_timestamp", "end_timestamp"], "end"), archive: e.on("has_archive") }
        })
        .filter(|p| p.stop > p.start && p.start > 0)
        .collect();
    l.sort_by_key(|p| p.start);
    l.dedup_by_key(|p| p.start);
    l
}
pub fn now_next(l: &[Prog], t: i64) -> (Option<&Prog>, Option<&Prog>) {
    let i = l.partition_point(|p| p.stop <= t);
    match l.get(i) {
        Some(p) if p.start <= t => (Some(p), l.get(i + 1)),
        p => (None, p),
    }
}
pub fn short(c: &Ctx, id: &str) -> Result<Vec<Prog>, Err> {
    if c.cfg.m3u {
        return Ok(vec![]);
    }
    c.net.json(&c.cfg.api(&format!("action=get_short_epg&stream_id={}&limit=10", enc(id))), 12).map(|v| parse(&v))
}
pub fn table(c: &Ctx, id: &str) -> Result<Vec<Prog>, Err> {
    if c.cfg.m3u {
        return Ok(vec![]);
    }
    c.net.json(&c.cfg.api(&format!("action=get_simple_data_table&stream_id={}", enc(id))), 15).map(|v| parse(&v))
}

fn xml(s: &str) -> String {
    let mut s = s.replace("<![CDATA[", "").replace("]]>", "");
    while let Some(i) = s.find('<') {
        match s[i..].find('>') {
            Some(e) => s.replace_range(i..=i + e, ""),
            None => break,
        }
    }
    let (mut o, mut r) = (String::new(), s.as_str());
    while let Some(i) = r.find('&') {
        o.push_str(&r[..i]);
        let end = r[i..].find(';').filter(|e| *e < 12);
        let c = end.and_then(|e| {
            let n = &r[i + 1..i + e];
            Some(match n.to_ascii_lowercase().as_str() {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                x => char::from_u32(if let Some(h) = x.strip_prefix("#x") { u32::from_str_radix(h, 16).ok()? } else { x.strip_prefix('#')?.parse().ok()? })?,
            })
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                o.push(c);
                r = &r[i + e + 1..]
            }
            _ => {
                o.push('&');
                r = &r[i + 1..]
            }
        }
    }
    o.push_str(r);
    o.trim().into()
}
fn attr<'a>(tag: &'a str, name: &str) -> &'a str {
    let mut from = 0;
    while let Some(i) = tag[from..].find(name) {
        let a = from + i;
        from = a + name.len();
        if a > 0 && !tag.as_bytes()[a - 1].is_ascii_whitespace() {
            continue;
        }
        let r = tag[from..].trim_start();
        if let Some(r) = r.strip_prefix('=').map(str::trim_start)
            && let Some(q) = r.chars().next().filter(|c| *c == '"' || *c == '\'')
        {
            return r[1..].split(q).next().unwrap_or("");
        }
    }
    ""
}
fn date(s: &str) -> i64 {
    let s = s.trim();
    let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let (Some(y), Some(m), Some(d), Some(h), Some(mi)) = (n(0, 4), n(4, 6), n(6, 8), n(8, 10), n(10, 12)) else { return 0 };
    let t = crate::util::days(y, m, d) * 86400 + h * 3600 + mi * 60 + n(12, 14).unwrap_or(0);
    let z = s.get(12..).unwrap_or("").trim_start_matches(|c: char| c.is_ascii_digit()).trim();
    let off = z.get(1..3).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) * 3600 + z.get(3..5).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0) * 60;
    if z.starts_with('-') { t + off } else { t - off }
}
#[derive(Default)]
pub struct Xmltv {
    pub names: HashMap<String, String>,
    pub progs: HashMap<String, Guide>,
}
fn inner<'a>(b: &'a str, tag: &str) -> &'a str {
    let Some(i) = b.find(&format!("<{tag}")) else { return "" };
    let Some(s) = b[i..].find('>') else { return "" };
    if b[..i + s].ends_with('/') {
        return "";
    }
    let r = &b[i + s + 1..];
    &r[..r.find(&format!("</{tag}>")).unwrap_or(0)]
}
/// Guarda só o que cai na janela pedida: um guia inteiro não cabe na memória da TV.
pub fn xmltv(t: &str, from: i64, to: i64) -> Xmltv {
    let mut x = Xmltv::default();
    let mut tmp: HashMap<String, Vec<Prog>> = HashMap::new();
    let mut r = t;
    while let Some(i) = r.find("<channel ").into_iter().chain(r.find("<programme ")).min() {
        r = &r[i..];
        let chan = r.starts_with("<channel");
        let close = if chan { "</channel>" } else { "</programme>" };
        let (Some(h), Some(e)) = (r.find('>'), r.find(close)) else { break };
        let (tag, body) = (&r[..h], if h < e { &r[h + 1..e] } else { "" });
        if chan {
            let id = xml(attr(tag, "id"));
            let n = xml(inner(body, "display-name"));
            x.names.insert(if n.is_empty() { id.to_lowercase() } else { n.to_lowercase() }, id.to_lowercase());
        } else {
            let (a, z) = (date(attr(tag, "start")), date(attr(tag, "stop")));
            if a > 0 && z > a && z >= from && a <= to {
                let d = xml(inner(body, "desc"));
                let desc = if d.chars().count() > 400 { d.chars().take(399).chain(['…']).collect() } else { d };
                tmp.entry(xml(attr(tag, "channel")).to_lowercase()).or_default().push(Prog { title: xml(inner(body, "title")), desc, start: a, stop: z, archive: false })
            }
        }
        r = &r[e + close.len()..]
    }
    for (k, mut v) in tmp {
        v.sort_by_key(|p| p.start);
        x.progs.insert(k, Arc::new(v));
    }
    x
}
impl Xmltv {
    pub fn of(&self, c: &Chan, by_id: bool) -> Option<Guide> {
        let n = || self.names.get(&c.name.to_lowercase()).and_then(|id| self.progs.get(id)).cloned();
        if by_id { self.progs.get(&c.epg.to_lowercase()).cloned().or_else(n) } else { n() }
    }
    fn dump(&self) -> Value {
        json!({"n": self.names, "p": self.progs.iter().map(|(k, v)| (k.clone(), json!(v.iter().map(|p| json!([p.title, p.desc, p.start, p.stop])).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>()})
    }
    fn undump(v: &Value) -> Option<Xmltv> {
        let mut x = Xmltv { names: serde_json::from_value(v.get("n")?.clone()).ok()?, ..Default::default() };
        for (k, l) in v.get("p")?.as_object()? {
            let l: Vec<(String, String, i64, i64)> = serde_json::from_value(l.clone()).ok()?;
            x.progs.insert(k.clone(), Arc::new(l.into_iter().map(|(title, desc, start, stop)| Prog { title, desc, start, stop, archive: false }).collect()));
        }
        Some(x)
    }
}
/// Baixa o XMLTV (aceita .gz) ou usa o de até 12 horas atrás.
pub fn load(c: &Ctx, url: &str) -> Result<Xmltv, String> {
    let key = format!("iptv_xmltv_cache:{}", crate::util::djb2(url));
    if let Some(x) = c.st.cache_get(&key, 12 * H).and_then(|b| serde_json::from_slice(&b).ok()).and_then(|v| Xmltv::undump(&v)) {
        return Ok(x);
    }
    let b = c.net.get(url, 60).map_err(|e| e.to_string())?;
    let mut t = vec![];
    if b.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(&b[..]).take(160 << 20).read_to_end(&mut t).map_err(|_| "O guia compactado está danificado.")?;
    } else {
        t = b.to_vec()
    }
    drop(b);
    let s = String::from_utf8_lossy(&t);
    if !s.contains("<programme") {
        return Err("Esse endereço não devolveu um guia XMLTV.".into());
    }
    let x = xmltv(&s, now() - 3 * 3600, now() + 30 * 3600);
    c.st.cache_put(&key, x.dump().to_string().as_bytes());
    Ok(x)
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn curto() {
        let v = json!({"epg_listings":[{"title":"Sm9ybmFs","start_timestamp":"200","stop_timestamp":300},{"title":"Filme","start":"1970-01-01 00:01:40","end":"1970-01-01 00:03:20"},{"title":"x"}]});
        let l = parse(&v);
        assert_eq!((l.len(), l[0].title.as_str(), l[0].start, l[1].title.as_str()), (2, "Filme", 100, "Jornal"));
        assert_eq!(now_next(&l, 150).0.unwrap().title, "Filme");
        assert_eq!(now_next(&l, 150).1.unwrap().title, "Jornal");
        assert!(now_next(&l, 50).0.is_none() && now_next(&l, 50).1.is_some());
        assert!(now_next(&l, 999).1.is_none());
    }
    #[test]
    fn guia_xmltv() {
        let t = r#"<tv><channel id="G.br"><display-name lang="pt">Globo &amp; Cia</display-name></channel>
<programme start="20260101120000 -0300" stop="20260101130000 -0300" channel="G.br"><title lang="pt"><![CDATA[Jornal &#233;]]></title><desc>Dia</desc></programme>
<programme channel='G.br' stop='20260101110000 -0300' start='20260101100000 -0300'><title>Antes</title></programme>
<programme start="20250101100000" stop="20250101110000" channel="G.br"><title>Velho</title></programme></tv>"#;
        let d = crate::util::days(2026, 1, 1) * 86400;
        let x = xmltv(t, d, d + 86400);
        let l = x.of(&Chan { epg: "g.BR".into(), ..Default::default() }, true).unwrap();
        assert_eq!((l.len(), l[0].title.as_str(), l[1].title.as_str(), l[1].start), (2, "Antes", "Jornal é", d + 15 * 3600));
        assert!(x.of(&Chan { name: "globo & cia".into(), ..Default::default() }, false).is_some());
        assert_eq!(Xmltv::undump(&x.dump()).unwrap().progs, x.progs);
    }
}
