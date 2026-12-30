//! Imagem panorâmica para o painel Ao vivo: catálogo da própria lista, depois JustWatch.
//! Só vale nome igual; sem resultado, o painel mostra o logotipo do canal.
use crate::catalog::{Ctx, Kind};
use crate::skip::name_key;
use crate::util::{J, fold};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const DAY: i64 = 86_400_000;
type Shows = Arc<HashMap<String, String>>;
static SHOWS: Mutex<Option<(String, Shows)>> = Mutex::new(None);

/// Nome da série num canal dedicado a ela: "Chaves (2º Temporada)", "24h Friends". Canal comum: vazio.
pub fn show_name(chan: &str) -> String {
    let f = fold(chan);
    if !(f.contains("temporada") || f.contains("24h") || f.contains("24 h")) {
        return String::new();
    }
    let (mut o, mut d) = (String::new(), 0);
    for c in chan.chars() {
        match c {
            '(' | '[' => d += 1,
            ')' | ']' => d = (d - 1).max(0),
            _ if d == 0 => o.push(c),
            _ => {}
        }
    }
    const DROP: [&str; 13] = ["24h", "24hs", "24", "horas", "hd", "fhd", "sd", "uhd", "4k", "h265", "temporada", "-", "|"];
    let numbered = |w: &str| w.ends_with(['º', 'ª', '°']);
    o.split_whitespace().filter(|w| !DROP.contains(&fold(w).as_str()) && !numbered(w)).collect::<Vec<_>>().join(" ")
}
/// O TMDB serve a mesma imagem em vários tamanhos.
fn sized(u: &str) -> String {
    match u.split_once("image.tmdb.org/t/p/").and_then(|(a, b)| Some((a, b.split_once('/')?.1))) {
        Some((a, f)) => format!("{a}image.tmdb.org/t/p/w1280/{f}"),
        None => u.into(),
    }
}
fn shows(c: &Ctx) -> Shows {
    let sc = c.cfg.scope();
    let mut g = SHOWS.lock().unwrap();
    if let Some((s, m)) = &*g
        && *s == sc
    {
        return m.clone();
    }
    let Ok(l) = c.all(Kind::Series) else { return Default::default() };
    let mut m = HashMap::new();
    for i in l {
        let u = c.cfg.abs(&i.backdrop);
        if u.starts_with("http") {
            m.entry(name_key(&i.name)).or_insert(u);
        }
    }
    let m = Arc::new(m);
    *g = Some((sc, m.clone()));
    m
}
/// Primeiro nome que tiver imagem. Bloqueante: chame fora da thread de desenho.
pub fn find(c: &Ctx, endpoint: &str, names: &[String]) -> String {
    for n in names {
        let k = name_key(n);
        if k.chars().count() < 4 {
            continue;
        }
        let ck = format!("banner_v1:{}:{k}", c.cfg.scope());
        if let Some((age, b)) = c.st.cache_any(&ck) {
            if !b.is_empty() && age < 30 * DAY {
                return String::from_utf8_lossy(&b).into()
            }
            if b.is_empty() && age < 2 * DAY {
                continue;
            }
        }
        let mut u = shows(c).get(&k).map(|u| sized(u)).unwrap_or_default();
        if u.is_empty() {
            const Q: &str = "query($q:String!){popularTitles(country:BR,first:4,filter:{searchQuery:$q}){edges{node{content(country:BR,language:\"pt-BR\"){title originalTitle backdrops(profile:S1440,format:JPG){backdropUrl}}}}}}";
            let Ok((200, v)) = c.net.call("POST", endpoint, &[], Some(&json!({"query": Q, "variables": {"q": n}})), 5) else { continue };
            let l = v.pointer("/data/popularTitles/edges").and_then(|l| l.as_array()).cloned().unwrap_or_default();
            u = l
                .iter()
                .filter_map(|e| e.pointer("/node/content"))
                .filter(|x| name_key(&x.s("title")) == k || name_key(&x.s("originalTitle")) == k)
                .find_map(|x| x.list("backdrops").first().map(|b| b.s("backdropUrl")).filter(|u| u.starts_with('/')))
                .map_or(String::new(), |p| format!("https://images.justwatch.com{p}"))
        }
        c.st.cache_put(&ck, u.as_bytes());
        if !u.is_empty() {
            return u;
        }
    }
    String::new()
}
#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn nomes_de_canal() {
        for (a, b) in [("Todo Mundo Odeia o Chris (1º Temporada)", "Todo Mundo Odeia o Chris"), ("24H Friends HD", "Friends"), ("Chaves 2ª Temporada", "Chaves"), ("HISTORY CHANNEL FHD", ""), ("SPACE", "")] {
            assert_eq!(show_name(a), b)
        }
        assert_eq!(sized("https://image.tmdb.org/t/p/original/a.jpg"), "https://image.tmdb.org/t/p/w1280/a.jpg");
        assert_eq!(sized("http://x/a.jpg"), "http://x/a.jpg");
    }
}
