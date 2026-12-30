//! Índice de busca e "Novidades da semana".
use crate::catalog::{Item, Kind};
use crate::net::Net;
use crate::store::Store;
use crate::util::{DAY, J, alnum, fold, iso_day, now, parse_day};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// Falso para edições [L], (L), LEG e Legendado. "Loki" e títulos sem marca passam.
pub fn searchable(name: &str) -> bool {
    let f = fold(name.trim());
    let c: Vec<char> = f.chars().collect();
    let is = |t: &str| matches!(t, "l" | "leg" | "leg." | "legendado" | "legendada" | "legendados" | "legendadas");
    let mut i = 0;
    while i < c.len() {
        if "[({".contains(c[i])
            && let Some(e) = c[i + 1..].iter().position(|x| "])}".contains(*x))
        {
            if is(c[i + 1..i + 1 + e].iter().collect::<String>().trim()) {
                return false;
            }
        }
        i += 1
    }
    let words: Vec<&str> = f.split(|x: char| x.is_whitespace() || ":|/–—-".contains(x)).filter(|w| !w.is_empty()).collect();
    if words.iter().any(|w| w.starts_with("legendad") && is(w)) {
        return false;
    }
    !(words.len() > 1 && matches!(words[words.len() - 1], "l" | "leg" | "leg."))
}

pub struct Index {
    pub items: Vec<Item>,
    low: Vec<String>,
}
impl Index {
    /// O filtro vale para o índice de busca e recomendações, não para o catálogo.
    pub fn new(movies: Vec<Item>, series: Vec<Item>) -> Index {
        let mut seen = HashSet::new();
        let items: Vec<Item> = movies.into_iter().chain(series).filter(|i| !i.name.is_empty() && searchable(&i.name) && seen.insert((i.kind, i.id.clone()))).collect();
        let low = items.iter().map(|i| fold(&i.name)).collect();
        Index { items, low }
    }
    pub fn find(&self, q: &str, max: usize) -> Vec<Item> {
        let q = fold(q.trim());
        if q.is_empty() {
            return vec![];
        }
        self.low.iter().enumerate().filter(|(_, n)| n.contains(&q)).take(max).map(|(i, _)| self.items[i].clone()).collect()
    }
}

/// Nome sem marcas de qualidade, idioma e ano.
fn norm(name: &str) -> String {
    let f = fold(name);
    let mut o = String::new();
    let mut rest = f.as_str();
    while let Some(a) = rest.find(['[', '(']) {
        o.push_str(&rest[..a]);
        let close = if rest.as_bytes()[a] == b'[' { ']' } else { ')' };
        let Some(e) = rest[a..].find(close) else { break };
        let t = &rest[a + 1..a + e];
        let year = t.len() == 4 && (t.starts_with("19") || t.starts_with("20")) && t.bytes().all(|b| b.is_ascii_digit());
        if !(year || matches!(t, "l" | "d" | "leg" | "dub" | "dual" | "4k" | "hd" | "fhd" | "uhd")) {
            o.push(' ');
            o.push_str(t)
        }
        o.push(' ');
        rest = &rest[a + e + 1..]
    }
    o.push_str(rest);
    alnum(&o).split(' ').filter(|w| !matches!(*w, "4k" | "hd" | "fhd" | "uhd" | "dublado" | "legendado" | "dual" | "1080p" | "720p")).collect::<Vec<_>>().join(" ")
}
fn name_year(n: &str) -> i64 {
    n.split(|c: char| !c.is_ascii_alphanumeric()).find(|w| w.len() == 4 && (w.starts_with("19") || w.starts_with("20"))).and_then(|w| w.parse().ok()).unwrap_or(0)
}
/// Cruza os lançamentos com o catálogo; mais recentes primeiro, sem repetir.
pub fn weekly_match(ix: &Index, releases: &[Value]) -> Vec<Item> {
    let kind = |r: &Value| if r.s("media_type") == "Series" { Kind::Series } else { Kind::Movie };
    let keys = |r: &Value| {
        let mut k = vec![];
        if r.n("tmdb_id") > 0.0 {
            k.push(format!("t{}", r.s("tmdb_id")))
        }
        if !r.s("imdb_id").is_empty() {
            k.push(format!("i{}", r.s("imdb_id").to_lowercase()))
        }
        for n in [r.s("title"), r.s("original_title")] {
            let n = norm(&n);
            if n.len() > 1 {
                k.push(format!("n{n}"))
            }
        }
        k
    };
    let mut want: HashMap<(Kind, String), Vec<usize>> = HashMap::new();
    for r in releases {
        for k in keys(r) {
            want.insert((kind(r), k), vec![]);
        }
    }
    for (i, it) in ix.items.iter().enumerate() {
        for k in [format!("t{}", it.tmdb), format!("i{}", it.imdb.to_lowercase()), format!("n{}", norm(&it.name))] {
            if k.len() > 1
                && let Some(v) = want.get_mut(&(it.kind, k))
            {
                v.push(i)
            }
        }
    }
    let mut rs: Vec<&Value> = releases.iter().collect();
    rs.sort_by(|a, b| b.s("added_date").cmp(&a.s("added_date")).then(fold(&a.s("title")).cmp(&fold(&b.s("title")))));
    let (mut seen, mut out) = (HashSet::new(), vec![]);
    for r in rs {
        let hit = keys(r).into_iter().find_map(|k| {
            let by_name = k.starts_with('n');
            want[&(kind(r), k)].iter().map(|i| &ix.items[*i]).find(|it| {
                let y = if it.year > 0 { it.year } else { name_year(&it.name) };
                !by_name || r.n("year") == 0.0 || y == 0 || (y - r.n("year") as i64).abs() <= 1
            })
        });
        if let Some(h) = hit
            && seen.insert(h.key())
        {
            out.push(h.clone())
        }
    }
    out
}

const QUERY: &str = "query GetNew($country: Country!, $language: Language!, $date: Date!, $first: Int!, $packages: [String!]) { newTitles(country: $country, date: $date, first: $first, filter: { packages: $packages }) { edges { node { id objectId objectType ... on Movie { content(country: $country, language: $language) { title originalTitle originalReleaseYear externalIds { imdbId tmdbId } } offers(country: $country, platform: WEB) { monetizationType package { shortName } } } ... on Season { content(country: $country, language: $language) { seasonNumber } show { objectId content(country: $country, language: $language) { title originalTitle originalReleaseYear externalIds { imdbId tmdbId } } } offers(country: $country, platform: WEB) { monetizationType package { shortName } } } } } } }";
const PACKAGES: [&str; 16] = ["nfx", "nfa", "amp", "prv", "mxx", "hbm", "hmc", "dnp", "pmp", "atp", "gbp", "cru", "clv", "mbi", "plp", "old"];

pub fn parse_releases(v: &Value, date: &str) -> Vec<Value> {
    let edges = v.pointer("/data/newTitles/edges").and_then(|e| e.as_array()).cloned().unwrap_or_default();
    edges
        .iter()
        .filter_map(|e| {
            let n = e.get("node")?;
            let show = n.s("objectType") == "SEASON";
            if !show && n.s("objectType") != "MOVIE" || !n.list("offers").iter().any(|o| o.get("package").is_some_and(|p| !p.is_null()) && matches!(o.s("monetizationType").as_str(), "FLATRATE" | "FREE" | "ADS")) {
                return None;
            }
            let c = if show { n.get("show")? } else { n }.get("content")?;
            let id = c.get("externalIds").cloned().unwrap_or_default();
            Some(json!({"media_type": if show { "Series" } else { "Movie" }, "title": c.s("title"), "original_title": c.s("originalTitle"), "year": c.n("originalReleaseYear"), "tmdb_id": id.s("tmdbId"), "imdb_id": id.s("imdbId"), "season_number": n.pointer("/content/seasonNumber"), "added_date": date}))
        })
        .collect()
}
fn valid(v: &Value) -> Vec<Value> {
    let today = now() / DAY;
    v.list("releases").iter().filter(|r| parse_day(&r.s("added_date")).is_some_and(|d| (0..=7).contains(&(today - d)))).cloned().collect()
}
/// Lançamentos brasileiros dos últimos 7 dias; usa o cache por 24 horas.
pub fn releases(st: &Store, net: &Net, endpoint: &str, shared: Option<&std::path::Path>) -> Vec<Value> {
    let mut c = st.get("session_weekly_br").map(|v| (*v).clone()).unwrap_or(json!({}));
    if let Some(s) = shared.and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        && s.n("fetched_at_secs") > c.n("fetched_at_secs")
    {
        c = s
    }
    let old = valid(&c);
    if !old.is_empty() && now() - (c.n("fetched_at_secs") as i64) < DAY {
        return old;
    }
    let ts: Vec<_> = (0..7)
        .map(|i| {
            let (net, date, ep) = (net.clone(), iso_day(now() / DAY - i), endpoint.to_string());
            std::thread::spawn(move || {
                let b = json!({"query": QUERY, "variables": {"country": "BR", "language": "pt-BR", "date": date, "first": 40, "packages": PACKAGES}});
                net.call("POST", &ep, &[], Some(&b), 7).map(|(_, v)| parse_releases(&v, &date)).unwrap_or_default()
            })
        })
        .collect();
    let fresh: Vec<Value> = ts.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect();
    if fresh.is_empty() {
        return old;
    }
    let mut seen = HashSet::new();
    let l: Vec<Value> = fresh.into_iter().chain(old).filter(|r| seen.insert((r.s("media_type"), r.s("title"), r.s("year"), r.s("season_number")))).collect();
    st.set("session_weekly_br", json!({"fetched_at_secs": now(), "releases": l}));
    l
}

#[cfg(test)]
mod t {
    use super::*;
    fn it(k: Kind, id: &str, n: &str) -> Item {
        Item::new(k, id, n, "")
    }
    #[test]
    fn filtro_de_edicoes() {
        for n in ["Órbita (L)", "One Piece [L]", "Outro Legendado", "Outro - L", "Outro LEG", "X [ Leg. ]", "X | Legendada 2020", "Filme (Legendado)", "Duna l"] {
            assert!(!searchable(n), "{n}");
        }
        for n in ["Loki", "L", "Leg", "Órbita", "A Lenda", "Legend", "Legendários", "Lego [D]", "Malcolm X", "L.A. Noire", "The L Word", "Elle"] {
            assert!(searchable(n), "{n}");
        }
    }
    #[test]
    fn busca_sem_acento_e_sem_repetir() {
        let ix = Index::new(vec![it(Kind::Movie, "1", "Órbita"), it(Kind::Movie, "1", "Órbita"), it(Kind::Movie, "2", "Órbita [L]")], vec![it(Kind::Series, "1", "Loki"), it(Kind::Series, "2", "One Piece")]);
        assert_eq!(ix.items.len(), 3);
        assert_eq!(ix.find("orbi", 9).len(), 1);
        assert_eq!(ix.find("LOK", 9)[0].name, "Loki");
        assert_eq!(ix.find("o", 2).len(), 2);
        assert!(ix.find("  ", 9).is_empty());
    }
    #[test]
    fn novidades() {
        let mut dune = it(Kind::Movie, "9", "Outro nome");
        dune.tmdb = "55".into();
        let ix = Index::new(vec![it(Kind::Movie, "1", "Órbita (2024) [D] 4K"), it(Kind::Movie, "2", "Órbita (1990)"), dune], vec![it(Kind::Series, "1", "Órbita"), it(Kind::Series, "5", "One Piece")]);
        let r = |t: &str, m: &str, d: &str| json!({"title": t, "media_type": m, "year": 2024, "added_date": d});
        let mut byid = r("Duna", "Movie", "2026-01-03");
        byid["tmdb_id"] = json!(55);
        let out = weekly_match(&ix, &[r("Órbita", "Movie", "2026-01-01"), r("One Piece", "Series", "2026-01-02"), r("One Piece", "Series", "2026-01-01"), byid, r("Nada", "Movie", "2026-01-04")]);
        assert_eq!(out.iter().map(|i| i.key()).collect::<Vec<_>>(), ["movie:9", "series:5", "movie:1"]);
    }
    #[test]
    fn baixa_e_guarda_lancamentos() {
        let st = crate::store::temp();
        let b = crate::net::fake(|_, body| {
            assert!(body.contains("\"BR\""));
            (200, json!({"data":{"newTitles":{"edges":[{"node":{"objectType":"MOVIE","content":{"title":"Órbita","originalReleaseYear":2024,"externalIds":{"tmdbId":"1"}},"offers":[{"monetizationType":"FLATRATE","package":{"shortName":"nfx"}}]}},{"node":{"objectType":"MOVIE","content":{"title":"Aluguel"},"offers":[{"monetizationType":"RENT","package":{}}]}}]}}}).to_string())
        });
        let n = Net::new();
        let l = releases(&st, &n, &b, None);
        assert_eq!((l.len(), l[0].s("title")), (1, "Órbita".into()));
        // Segunda chamada vem do cache, mesmo com o servidor fora.
        assert_eq!(releases(&st, &n, "http://127.0.0.1:1", None).len(), 1);
    }
}
