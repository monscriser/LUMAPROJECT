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

/// Logotipos oficiais em alta, para fundo escuro: caminho no acervo e os nomes do canal.
const OFFICIAL: &str = include_str!("canais.txt");
const LOGOS: &str = "https://raw.githubusercontent.com/tv-logo/tv-logos/main/countries";

/// Palavras do nome sem qualidade de imagem, país e o que está entre parênteses.
fn words(chan: &str) -> Vec<String> {
    let (mut o, mut d) = (String::new(), 0);
    for c in chan.chars() {
        match c {
            '(' | '[' => d += 1,
            ')' | ']' => d = (d - 1).max(0),
            '|' => o.push(' '),
            _ if d == 0 => o.push(c),
            _ => {}
        }
    }
    const DROP: [&str; 20] = ["24h", "24hs", "24", "horas", "hd", "fhd", "sd", "uhd", "4k", "h265", "h.265", "hevc", "fullhd", "alt", "br", "br:", "temporada", "-", ":", "h"];
    let numbered = |w: &str| w.ends_with(['º', 'ª', '°']);
    o.split_whitespace().filter(|w| !DROP.contains(&fold(w).as_str()) && !numbered(w)).map(String::from).collect()
}
fn number(w: &str) -> bool {
    w.len() <= 2 && w.bytes().all(|b| b.is_ascii_digit())
}
/// Nomes de série a tentar para o canal: "Chaves (2º Temporada)", "24h Friends", "Chaves 1".
/// Emissora conhecida ou canal comum sem número: vazio.
pub fn show_names(chan: &str, cat: &str) -> Vec<String> {
    if !official(chan).is_empty() {
        return vec![];
    }
    let day = |s: &str| s.contains("24h") || s.contains("24 h");
    let (f, w) = (fold(chan), words(chan));
    let last = w.len() > 1 && number(&w[w.len() - 1]);
    if w.is_empty() || !(last || f.contains("temporada") || day(&f) || day(&fold(cat))) {
        return vec![];
    }
    // O nome inteiro vem antes: em "Ben 10" o número faz parte.
    let mut l = vec![w.join(" ")];
    if last {
        l.push(w[..w.len() - 1].join(" "))
    }
    l
}
/// Endereço do logotipo oficial da emissora; vazio quando ela não está na tabela.
pub fn official(chan: &str) -> String {
    let find = |k: &str| OFFICIAL.lines().filter_map(|l| l.split_once(' ')).find(|(_, n)| n.split(' ').any(|n| n == k)).map(|x| x.0);
    let key = |w: &[String]| fold(&w.concat()).replace('+', "plus").chars().filter(char::is_ascii_alphanumeric).collect::<String>();
    let w = words(chan);
    // "Premiere 3" usa a marca Premiere; "Globo SP" usa a marca Globo.
    let base = w.len() > 1 && number(&w[w.len() - 1]);
    let local = w.len() > 1 && ["globo", "sbt", "record", "band"].contains(&fold(&w[0]).as_str());
    find(&key(&w)).or_else(|| base.then(|| find(&key(&w[..w.len() - 1]))).flatten()).or_else(|| local.then(|| find(&key(&w[..1]))).flatten()).map_or(String::new(), |p| format!("{LOGOS}/{p}.png"))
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
/// Primeiro nome que tiver imagem; `true` marca nome de canal, que só pode ser série. Bloqueante: chame fora da thread de desenho.
pub fn find(c: &Ctx, endpoint: &str, names: &[(String, bool)]) -> String {
    for (n, series) in names {
        let k = name_key(n);
        if k.chars().count() < 4 {
            continue;
        }
        let ck = format!("banner_{}:{}:{k}", if *series { "serie_v1" } else { "v1" }, c.cfg.scope());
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
            const Q: &str = "query($q:String!){popularTitles(country:BR,first:4,filter:{searchQuery:$q}){edges{node{objectType content(country:BR,language:\"pt-BR\"){title originalTitle backdrops(profile:S1440,format:JPG){backdropUrl}}}}}}";
            let Ok((200, v)) = c.net.call("POST", endpoint, &[], Some(&json!({"query": Q, "variables": {"q": n}})), 5) else { continue };
            let l = v.pointer("/data/popularTitles/edges").and_then(|l| l.as_array()).cloned().unwrap_or_default();
            u = l
                .iter()
                .filter_map(|e| e.get("node"))
                .filter(|n| !series || n.s("objectType") == "SHOW")
                .filter_map(|n| n.get("content"))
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
        let one = |a: &str, c: &str| show_names(a, c).join("|");
        for (a, b) in [("Todo Mundo Odeia o Chris (1º Temporada)", "Todo Mundo Odeia o Chris"), ("24H Friends HD", "Friends"), ("Chaves 2ª Temporada", "Chaves"), ("HISTORY CHANNEL FHD", ""), ("SPACE", ""), ("Chaves 1", "Chaves 1|Chaves"), ("BR: Chaves 12 FHD", "Chaves 12|Chaves"), ("24h Ben 10", "Ben 10|Ben"), ("Chaves", ""), ("ESPN 2 HD", ""), ("Premiere 3", ""), ("24h", "")] {
            assert_eq!(one(a, ""), b, "{a}")
        }
        assert_eq!(one("Chaves", "CANAIS | 24 Horas"), "Chaves");
        assert_eq!(one("GloboNews", "Notícias 24h"), "");
        assert_eq!(sized("https://image.tmdb.org/t/p/original/a.jpg"), "https://image.tmdb.org/t/p/w1280/a.jpg");
        assert_eq!(sized("http://x/a.jpg"), "http://x/a.jpg");
    }
    #[test]
    fn logotipo_oficial() {
        for (a, b) in [("Discovery Channel", "united-states/discovery-channel-us"), ("DISCOVERY FHD", "united-states/discovery-channel-us"), ("A&E HD", "brazil/a-and-e-br"), ("SporTV 2 [FHD]", "brazil/sportv2-br"), ("Premiere 3", "brazil/premiere-br"), ("Globo SP HD", "brazil/globo-br"), ("GloboNews", "brazil/globo-news-br"), ("BR: Telecine Pipoca", "brazil/tele-cine-pipoca-br"), ("ESPN 4", "brazil/espn-4-br")] {
            assert_eq!(official(a), format!("{LOGOS}/{b}.png"), "{a}")
        }
        for a in ["Chaves 1", "Canal da Cidade", "", "HD", "Globoesporte Retrô"] {
            assert_eq!(official(a), "", "{a}")
        }
    }
}
