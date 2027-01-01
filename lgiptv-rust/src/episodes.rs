//! Miniatura e sinopse de cada episódio pelo TMDB, em português, quando o provedor não manda ou manda
//! a mesma capa em todos. Só vale quando a numeração bate: melhor sem sinopse do que com a de outro episódio.
use crate::catalog::Series;
use crate::net::Net;
use crate::skip::{name_key, plain};
use crate::store::Store;
use crate::util::{J, enc};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// Gravada pelo MonsLuma: é a chave que o dono já usa lá. Sem ela fica o que vier do provedor.
pub const KEY: &str = "tmdb_key";
const WEEK: i64 = 7 * 86_400_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    pub image: String,
    pub plot: String,
}
/// Temporada do provedor: (número, episódios que ela tem).
pub type Have = Vec<(i64, HashSet<i64>)>;
/// Temporada do TMDB: (número, quantos episódios).
pub type Know = Vec<(i64, i64)>;

pub fn have(s: &Series) -> Have {
    s.seasons.iter().filter(|x| x.0 > 0).map(|(n, l)| (*n, l.iter().map(|e| e.num).collect())).collect()
}
/// Quantos seguidos desde o 1: alguns provedores repetem a temporada com a numeração corrida.
fn run(l: &HashSet<i64>) -> i64 {
    (1..).take_while(|n| l.contains(n)).count() as i64
}
fn count(know: &Know, season: i64) -> Option<i64> {
    know.iter().find(|k| k.0 == season).map(|k| k.1)
}
/// Quantas temporadas têm o mesmo tamanho nos dois.
fn alike(have: &Have, know: &Know) -> usize {
    have.iter().filter(|(n, l)| count(know, *n).is_some_and(|c| c > 0 && c == run(l))).count()
}
/// Onde está no TMDB o episódio `num` da temporada `season` do provedor: (temporada, posição desde 0).
pub fn place(have: &Have, know: &Know, season: i64, num: i64) -> Option<(i64, i64)> {
    let mine = &have.iter().find(|h| h.0 == season)?.1;
    if num < 1 || know.is_empty() {
        return None;
    }
    let total: i64 = know.iter().map(|k| k.1).sum();
    let nth = |mut n: i64| {
        for (s, c) in know {
            if n <= *c {
                return Some((*s, n - 1));
            }
            n -= c
        }
        None
    };
    let whole = |l: &HashSet<i64>| run(l) == l.len() as i64;
    // Tudo numa temporada só: numeração corrida.
    if have.len() == 1 && know.len() > 1 && season == 1 && run(mine) > know[0].1 {
        return (whole(mine) && run(mine) <= total).then(|| nth(num)).flatten();
    }
    let last = have.last()?.0;
    let (same, before) = (have.iter().filter(|h| h.0 != last).filter(|(n, l)| count(know, *n) == Some(run(l))).count(), have.len() - 1);
    if have.iter().all(|h| count(know, h.0).is_some()) && same * 2 >= before {
        let c = count(know, season)?;
        let offset: i64 = know.iter().filter(|k| k.0 < season).map(|k| k.1).sum();
        // Fora da sequência que começa no 1, é a numeração corrida desde a primeira temporada.
        let n = if num <= run(mine) { num } else { num - offset };
        return (1..=c).contains(&n).then_some((season, n - 1));
    }
    // O provedor divide em mais temporadas: só com a conta fechando.
    if have.len() > know.len() && have.iter().enumerate().all(|(i, (n, l))| *n == i as i64 + 1 && whole(l)) && have.iter().map(|h| run(&h.1)).sum::<i64>() <= total {
        return nth(num + have.iter().filter(|h| h.0 < season).map(|h| run(&h.1)).sum::<i64>());
    }
    // Sobra o que não depende das outras: a primeira, ou a única delas inteira em outra versão.
    let c = count(know, 1)?;
    ((season == 1 || know.len() == 1 && run(mine) == c) && num <= c).then_some((1, num - 1))
}

#[derive(Clone)]
pub struct Tmdb {
    pub st: Store,
    pub net: Net,
    pub ext: Option<String>,
}
impl Tmdb {
    /// Vale uma semana; sem internet serve o que houver.
    fn get(&self, cache: &str, path: &str, keep: impl Fn(&Value) -> Value) -> Option<Value> {
        let old = self.st.cache_any(cache).and_then(|(age, b)| Some((age, serde_json::from_slice::<Value>(&b).ok()?)));
        if let Some((_, v)) = old.as_ref().filter(|o| (0..WEEK).contains(&o.0)) {
            return Some(v.clone());
        }
        let key = self.st.text(KEY);
        if key.trim().is_empty() {
            return old.map(|o| o.1);
        }
        let base = self.ext.as_ref().map_or("https://api.themoviedb.org".into(), |b| format!("{b}/api.themoviedb.org"));
        let and = if path.contains('?') { '&' } else { '?' };
        match self.net.json(&format!("{base}/3/{path}{and}language=pt-BR&api_key={}", enc(key.trim())), 8) {
            Ok(v) => {
                let v = keep(&v);
                self.st.cache_put(cache, v.to_string().as_bytes());
                Some(v)
            }
            Err(_) => old.map(|o| o.1),
        }
    }
    fn know(&self, id: i64) -> Option<Know> {
        let v = self.get(&format!("ep_tv_v1:{id}"), &format!("tv/{id}"), |v| json!(v.list("seasons").iter().map(|s| json!([s.n("season_number"), s.n("episode_count")])).collect::<Vec<_>>()))?;
        let mut l: Know = v.as_array()?.iter().map(|s| (crate::util::num(&s[0]) as i64, crate::util::num(&s[1]) as i64)).filter(|s| s.0 > 0 && s.1 > 0).collect();
        l.sort();
        Some(l)
    }
    /// A série no TMDB. O nome igual decide; entre iguais, o ano e as temporadas.
    fn show(&self, s: &Series, name: &str, have: &Have) -> Option<(i64, Know)> {
        if let Some(id) = s.info.tmdb.parse::<i64>().ok().filter(|i| *i > 0) {
            return Some((id, self.know(id)?));
        }
        let (key, q) = (name_key(name), plain(name));
        if key.is_empty() {
            return None;
        }
        let v = self.get(&format!("ep_find_v1:{key}"), &format!("search/tv?query={}", enc(&q)), |v| json!(v.list("results").iter().take(8).map(|r| json!({"id": r.n("id"), "a": name_key(&r.s("name")), "b": name_key(&r.s("original_name")), "y": r.s("first_air_date").get(..4).unwrap_or("")})).collect::<Vec<_>>()))?;
        let all = v.as_array()?;
        let same: Vec<&Value> = all.iter().filter(|r| r.s("a") == key || r.s("b") == key).collect();
        let named = !same.is_empty();
        let year = name.split(|c: char| !c.is_ascii_digit()).filter(|w| w.len() == 4).next_back().unwrap_or(&s.info.year);
        let list: Vec<&Value> = if named { same } else { all.iter().take(2).collect() };
        let mut best: Option<((bool, usize), i64, Know)> = None;
        for r in list.into_iter().take(4) {
            let id = r.n("id") as i64;
            let Some(k) = self.know(id) else { continue };
            let score = (!year.is_empty() && r.s("y") == year, alike(have, &k));
            // Com outro nome, só se mais de uma temporada tiver exatamente o mesmo tamanho.
            if (named || score.1 >= 2) && best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, id, k))
            }
        }
        best.map(|b| (b.1, b.2))
    }
    /// Uma temporada do provedor: número do episódio -> o que o TMDB sabe. Bloqueante.
    pub fn season(&self, s: &Series, name: &str, season: i64) -> HashMap<i64, Extra> {
        let have = have(s);
        let Some(nums) = have.iter().find(|h| h.0 == season).map(|h| h.1.clone()) else { return Default::default() };
        let Some((id, know)) = self.show(s, name, &have) else { return Default::default() };
        let mut out = HashMap::new();
        let mut seen: HashMap<i64, Option<Value>> = HashMap::new();
        for n in nums {
            let Some((t, i)) = place(&have, &know, season, n) else { continue };
            let l = seen.entry(t).or_insert_with(|| {
                self.get(&format!("ep_season_v1:{id}:{t}"), &format!("tv/{id}/season/{t}"), |v| json!(v.list("episodes").iter().map(|e| json!([e.s("still_path"), e.s("overview").chars().take(400).collect::<String>()])).collect::<Vec<_>>()))
            });
            let Some(e) = l.as_ref().and_then(|l| l.get(i as usize)) else { continue };
            let (still, plot) = (crate::util::text(&e[0]), crate::util::text(&e[1]));
            let image = if still.starts_with('/') { format!("https://image.tmdb.org/t/p/w300{still}") } else { String::new() };
            if !image.is_empty() || !plot.is_empty() {
                out.insert(n, Extra { image, plot: plot.trim().into() });
            }
        }
        out
    }
}
/// O que o provedor mandou e vale a pena mostrar: a mesma imagem ou o mesmo texto em vários não é do episódio.
pub fn own(s: &Series, season: usize) -> HashMap<i64, Extra> {
    let Some((_, l)) = s.seasons.get(season) else { return Default::default() };
    let many = |f: fn(&crate::catalog::Ep) -> &str| {
        let mut n: HashMap<&str, HashSet<i64>> = HashMap::new();
        for e in l {
            n.entry(f(e)).or_default().insert(e.num);
        }
        n.into_iter().filter(|x| x.1.len() > 2).map(|x| x.0).collect::<HashSet<_>>()
    };
    let (im, pl) = (many(|e| &e.image), many(|e| &e.plot));
    let pick = |v: &str, bad: &HashSet<&str>, show: &str| if bad.contains(v) || v == show { String::new() } else { v.to_string() };
    l.iter().map(|e| (e.num, Extra { image: pick(&e.image, &im, &s.info.cover), plot: pick(&e.plot, &pl, &s.info.plot) })).collect()
}

#[cfg(test)]
mod t {
    use super::*;
    fn h(l: &[(i64, &[std::ops::RangeInclusive<i64>])]) -> Have {
        l.iter().map(|(n, r)| (*n, r.iter().cloned().flatten().collect())).collect()
    }
    #[test]
    fn so_quando_a_numeracao_bate() {
        // Temporadas iguais; a segunda também traz a numeração corrida.
        let (p, t) = (h(&[(1, &[1..=61]), (2, &[1..=16, 62..=77]), (3, &[1..=5])]), vec![(1, 61), (2, 16), (3, 14)]);
        assert_eq!([(1, 61), (2, 3), (2, 62), (2, 77), (3, 5)].map(|(s, n)| place(&p, &t, s, n)), [Some((1, 60)), Some((2, 2)), Some((2, 0)), Some((2, 15)), Some((3, 4))]);
        // Episódio a mais no fim: sem par.
        let (p, t) = (h(&[(1, &[1..=25]), (2, &[1..=30])]), vec![(1, 25), (2, 28)]);
        assert_eq!((place(&p, &t, 2, 28), place(&p, &t, 2, 29)), (Some((2, 27)), None));
        // Mais divisões que o TMDB, com a conta fechando nas fronteiras.
        let (p, t) = (h(&[(1, &[1..=51]), (2, &[1..=51]), (3, &[1..=52]), (4, &[1..=16]), (5, &[1..=8])]), vec![(1, 170), (2, 26)]);
        assert_eq!((place(&p, &t, 2, 1), place(&p, &t, 4, 16), place(&p, &t, 5, 1)), (Some((1, 51)), Some((1, 169)), Some((2, 0))));
        // Um especial no meio desalinha o resto: só a primeira é certa.
        let (p, t) = (h(&[(1, &[1..=24]), (2, &[1..=24]), (3, &[1..=12])]), vec![(1, 59)]);
        assert_eq!((place(&p, &t, 1, 24), place(&p, &t, 2, 1), place(&p, &t, 3, 1)), (Some((1, 23)), None, None));
        // Mesmo número de temporadas, cortadas em outro lugar.
        let (p, t) = (h(&[(1, &[1..=12]), (2, &[1..=12])]), vec![(1, 24), (2, 12)]);
        assert_eq!((place(&p, &t, 1, 12), place(&p, &t, 2, 1)), (Some((1, 11)), None));
        // Tudo junto numa temporada, e as duas versões de uma só.
        assert_eq!(place(&h(&[(1, &[1..=30])]), &vec![(1, 12), (2, 24)], 1, 13), Some((2, 0)));
        let (p, t) = (h(&[(1, &[1..=6]), (2, &[1..=28])]), vec![(1, 28)]);
        assert_eq!((place(&p, &t, 1, 6), place(&p, &t, 2, 28)), (Some((1, 5)), Some((1, 27))));
    }
    #[test]
    fn capa_repetida_nao_e_miniatura() {
        let ep = |n: i64, i: &str, p: &str| json!({"id": n, "episode_num": n, "info": {"movie_image": i, "plot": p}});
        let s = Series::parse("1", &json!({"info": {"name": "X", "cover": "capa", "plot": "geral"}, "episodes": {"1": [ep(1, "a", "um"), ep(2, "b", "igual"), ep(3, "b", "igual"), ep(4, "b", "igual"), ep(5, "capa", "geral")]}}));
        let o = own(&s, 0);
        assert_eq!(o[&1], Extra { image: "a".into(), plot: "um".into() });
        assert!([2, 4, 5].iter().all(|n| o[n] == Extra::default()));
    }
    #[test]
    fn busca_guarda_e_escolhe_pelo_formato() {
        let b = crate::net::fake(|p, _| {
            let eps = |n: i64| json!({"episodes": (1..=n).map(|i| json!({"still_path": format!("/{n}-{i}.jpg"), "overview": format!("Sinopse {i}")})).collect::<Vec<_>>()});
            let v = if p.contains("search/tv") {
                json!({"results": [{"id": 1, "name": "Mar", "first_air_date": "2023-01-01"}, {"id": 2, "name": "Mar", "first_air_date": "1999-01-01"}, {"id": 3, "name": "Outra"}]})
            } else if p.contains("tv/1?") {
                json!({"seasons": [{"season_number": 1, "episode_count": 8}]})
            } else if p.contains("tv/2?") {
                json!({"seasons": [{"season_number": 0, "episode_count": 9}, {"season_number": 1, "episode_count": 3}, {"season_number": 2, "episode_count": 2}]})
            } else {
                eps(if p.contains("season/1") { 3 } else { 2 })
            };
            (200, v.to_string())
        });
        let eps = |n: i64| json!((1..=n).map(|i| json!({"id": i, "episode_num": i})).collect::<Vec<_>>());
        let s = Series::parse("7", &json!({"info": {"name": "Mar"}, "episodes": {"1": eps(3), "2": eps(2)}}));
        let mut t = Tmdb { st: crate::store::temp(), net: Net::new(), ext: Some(b) };
        assert!(t.season(&s, "Mar [L]", 2).is_empty(), "sem chave não pergunta nada");
        t.st.set(KEY, json!("chave"));
        let l = t.season(&s, "Mar [L]", 2);
        assert_eq!((l.len(), &l[&2]), (2, &Extra { image: "https://image.tmdb.org/t/p/w300/2-2.jpg".into(), plot: "Sinopse 2".into() }));
        t.ext = Some("http://127.0.0.1:1".into());
        assert_eq!(t.season(&s, "Mar [L]", 2), l, "sem internet vale o guardado");
        assert!(t.season(&s, "Nada", 1).is_empty());
    }
}
