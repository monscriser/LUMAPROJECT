//! Catálogo: categorias, listas, detalhes. Tudo aqui roda fora da thread de desenho.
use crate::config::Cfg;
use crate::net::{Err, Net};
use crate::store::Store;
use crate::util::{J, enc};
use serde::de::{self, Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};
use std::sync::Arc;

pub const H: i64 = 3_600_000;

#[derive(Clone)]
pub struct Ctx {
    pub st: Store,
    pub net: Net,
    pub cfg: Arc<Cfg>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Live,
    Movie,
    Series,
}
impl Kind {
    pub fn tag(self) -> &'static str {
        match self {
            Kind::Live => "live",
            Kind::Movie => "movie",
            Kind::Series => "series",
        }
    }
    /// Sufixo das chaves iptv_fav_cats_* e iptv_hidden_cats_*.
    pub fn suffix(self) -> &'static str {
        match self {
            Kind::Live => "live",
            Kind::Movie => "vod_m",
            Kind::Series => "vod_s",
        }
    }
}

/// Texto tolerante: aceita número, nulo, lista (usa o primeiro) e ignora objetos.
#[derive(Default, Clone)]
pub struct Lax(pub String);
impl<'de> Deserialize<'de> for Lax {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Lax;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("valor simples")
            }
            fn visit_str<E: de::Error>(self, s: &str) -> Result<Lax, E> {
                Ok(Lax(s.into()))
            }
            fn visit_string<E: de::Error>(self, s: String) -> Result<Lax, E> {
                Ok(Lax(s))
            }
            fn visit_i64<E: de::Error>(self, n: i64) -> Result<Lax, E> {
                Ok(Lax(n.to_string()))
            }
            fn visit_u64<E: de::Error>(self, n: u64) -> Result<Lax, E> {
                Ok(Lax(n.to_string()))
            }
            fn visit_f64<E: de::Error>(self, n: f64) -> Result<Lax, E> {
                Ok(Lax(n.to_string()))
            }
            fn visit_bool<E: de::Error>(self, b: bool) -> Result<Lax, E> {
                Ok(Lax(if b { "1".into() } else { String::new() }))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Lax, E> {
                Ok(Lax::default())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Lax, A::Error> {
                let first = a.next_element::<Lax>()?.unwrap_or_default();
                while a.next_element::<IgnoredAny>()?.is_some() {}
                Ok(first)
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Lax, A::Error> {
                while a.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Lax::default())
            }
        }
        d.deserialize_any(V)
    }
}
/// Lista tolerante: item estranho é pulado; {"data":[…]} e {"1":{…}} também servem.
struct Many<T>(Vec<T>);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Many<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(std::marker::PhantomData<T>);
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum One<T> {
            Ok(T),
            No(IgnoredAny),
        }
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Many<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("lista")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Many<T>, A::Error> {
                let mut v = Vec::new();
                while let Some(x) = a.next_element::<T>()? {
                    v.push(x)
                }
                Ok(Many(v))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Many<T>, A::Error> {
                let mut v = Vec::new();
                while let Some(k) = a.next_key::<String>()? {
                    if k == "data" {
                        v.extend(a.next_value::<Many<T>>()?.0)
                    } else if let One::Ok(x) = a.next_value::<One<T>>()? {
                        v.push(x)
                    }
                }
                Ok(Many(v))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Many<T>, E> {
                Ok(Many(vec![]))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Many<T>, E> {
                Ok(Many(vec![]))
            }
        }
        d.deserialize_any(V(std::marker::PhantomData))
    }
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Raw {
    stream_id: Lax,
    series_id: Lax,
    name: Lax,
    title: Lax,
    stream_icon: Lax,
    cover: Lax,
    cover_big: Lax,
    icon: Lax,
    backdrop_path: Lax,
    category_id: Lax,
    container_extension: Lax,
    tmdb: Lax,
    tmdb_id: Lax,
    imdb: Lax,
    imdb_id: Lax,
    year: Lax,
    epg_channel_id: Lax,
    tv_archive: Lax,
    tv_archive_duration: Lax,
    category_name: Lax,
}
fn first(l: [Lax; 4]) -> String {
    l.into_iter().map(|x| x.0).find(|x| !x.trim().is_empty()).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    pub icon: String,
    pub backdrop: String,
    pub ext: String,
    pub cat: String,
    pub tmdb: String,
    pub imdb: String,
    pub year: i64,
}
impl Item {
    pub fn new(kind: Kind, id: &str, name: &str, icon: &str) -> Item {
        Item { kind, id: id.into(), name: name.into(), icon: icon.into(), backdrop: String::new(), ext: String::new(), cat: String::new(), tmdb: String::new(), imdb: String::new(), year: 0 }
    }
    pub fn key(&self) -> String {
        format!("{}:{}", self.kind.tag(), self.id)
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cat {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chan {
    pub id: String,
    pub name: String,
    pub cat: String,
    pub icon: String,
    pub epg: String,
    /// preenchida só em listas M3U
    pub url: String,
    pub archive_days: i64,
}
#[derive(Default)]
pub struct Live {
    pub cats: Vec<Cat>,
    pub chans: Vec<Chan>,
    /// endereço de XMLTV anunciado pela lista M3U
    pub epg_url: String,
}

pub fn parse_items(b: &[u8], kind: Kind) -> Result<Vec<Item>, Err> {
    let l: Many<Raw> = serde_json::from_slice(b).map_err(|_| Err::Parse)?;
    Ok(l.0
        .into_iter()
        .filter_map(|r| {
            let id = if kind == Kind::Series { r.series_id.0 } else { r.stream_id.0 };
            (!id.is_empty()).then(|| Item {
                kind,
                id,
                name: first([r.name, r.title, Lax::default(), Lax::default()]).trim().into(),
                icon: first([r.stream_icon, r.cover, r.cover_big, r.icon]),
                backdrop: r.backdrop_path.0,
                ext: r.container_extension.0,
                cat: r.category_id.0,
                tmdb: first([r.tmdb_id, r.tmdb, Lax::default(), Lax::default()]),
                imdb: first([r.imdb_id, r.imdb, Lax::default(), Lax::default()]),
                year: r.year.0.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0),
            })
        })
        .collect())
}
fn parse_cats(b: &[u8]) -> Result<Vec<Cat>, Err> {
    let l: Many<Raw> = serde_json::from_slice(b).map_err(|_| Err::Parse)?;
    Ok(l.0.into_iter().filter(|r| !r.category_id.0.is_empty()).map(|r| Cat { id: r.category_id.0, name: r.category_name.0.trim().into() }).collect())
}
fn parse_chans(b: &[u8]) -> Result<Vec<Chan>, Err> {
    let l: Many<Raw> = serde_json::from_slice(b).map_err(|_| Err::Parse)?;
    Ok(l.0
        .into_iter()
        .filter(|r| !r.stream_id.0.is_empty())
        .map(|r| Chan {
            id: r.stream_id.0,
            name: r.name.0.trim().into(),
            cat: r.category_id.0,
            icon: r.stream_icon.0,
            epg: r.epg_channel_id.0,
            url: String::new(),
            archive_days: if r.tv_archive.0 == "1" { r.tv_archive_duration.0.parse().unwrap_or(1).max(1) } else { 0 },
        })
        .collect())
}

impl Ctx {
    /// Cache válido, senão rede, senão cache vencido. `ok` recusa respostas vazias ou inválidas.
    fn cached<T>(&self, key: &str, url: &str, ttl: i64, secs: u64, parse: impl Fn(&[u8]) -> Result<T, Err>, keep: impl Fn(&T) -> bool) -> Result<T, Err> {
        if let Some(t) = self.st.cache_get(key, ttl).and_then(|b| parse(&b).ok()).filter(&keep) {
            return Ok(t);
        }
        let r = self.net.get(url, secs).and_then(|b| parse(&b).map(|t| (b, t)));
        match r {
            Ok((b, t)) => {
                if keep(&t) {
                    self.st.cache_put(key, &b)
                }
                Ok(t)
            }
            Err(e) => self.st.cache_any(key).and_then(|(_, b)| parse(&b).ok()).ok_or(e),
        }
    }
    pub fn cats(&self, kind: Kind) -> Result<Vec<Cat>, Err> {
        if self.cfg.m3u {
            return Ok(vec![]);
        }
        let (k, a) = if kind == Kind::Series { ("vod_cats_series_", "get_series_categories") } else { ("vod_cats_movie_", "get_vod_categories") };
        self.cached(&format!("{k}{}", self.cfg.scope()), &self.cfg.api(&format!("action={a}")), 5 * H, 12, parse_cats, |l| !l.is_empty())
    }
    pub fn content(&self, kind: Kind, cat: &str) -> Result<Vec<Item>, Err> {
        if self.cfg.m3u {
            return Ok(vec![]);
        }
        let a = if kind == Kind::Series { "get_series" } else { "get_vod_streams" };
        let key = format!("vod_content_{}_{}_{cat}", self.cfg.scope(), kind.tag());
        let mut l = self.cached(&key, &self.cfg.api(&format!("action={a}&category_id={}", enc(cat))), 5 * H, 20, |b| parse_items(b, kind), |l| !l.is_empty())?;
        // Alguns painéis repetem o mesmo título na categoria.
        let mut seen = std::collections::HashSet::new();
        l.retain(|i| seen.insert(i.id.clone()));
        Ok(l)
    }
    pub fn all(&self, kind: Kind) -> Result<Vec<Item>, Err> {
        if self.cfg.m3u {
            return Ok(vec![]);
        }
        let a = if kind == Kind::Series { "get_series" } else { "get_vod_streams" };
        self.cached(&format!("vod_all_{}_{}", self.cfg.scope(), kind.tag()), &self.cfg.api(&format!("action={a}")), 5 * H, 60, |b| parse_items(b, kind), |l| !l.is_empty())
    }
    pub fn live(&self) -> Result<Live, Err> {
        if self.cfg.m3u {
            let key = format!("iptv_m3u_v2:{}", crate::util::djb2(&self.cfg.playlist));
            return self.cached(&key, &self.cfg.playlist, 4 * H, 45, |b| crate::m3u::parse(&String::from_utf8_lossy(b)).ok_or(Err::Parse), |l| !l.chans.is_empty());
        }
        let sc = self.cfg.scope();
        let cats = {
            let me = self.clone();
            let sc = sc.clone();
            std::thread::spawn(move || me.cached(&format!("iptv_cat_v2:{sc}"), &me.cfg.api("action=get_live_categories"), 4 * H, 20, parse_cats, |l| !l.is_empty()).unwrap_or_default())
        };
        let chans = self.cached(&format!("iptv_ch_v2:{sc}"), &self.cfg.api("action=get_live_streams"), 4 * H, 25, parse_chans, |l| !l.is_empty());
        let cats = cats.join().unwrap_or_default();
        Ok(Live { cats, chans: chans?, epg_url: String::new() })
    }
    pub fn series(&self, id: &str) -> Result<Series, Err> {
        let v = self.net.json(&self.cfg.api(&format!("action=get_series_info&series_id={}", enc(id))), 15)?;
        Ok(Series::parse(id, &v))
    }
    /// Para quem está esperando na tela: um tropeço do servidor ou da rede ganha mais duas chances.
    pub fn series_sure(&self, id: &str) -> Result<Series, Err> {
        let t = std::time::Instant::now();
        for pause in [1, 2] {
            match self.series(id) {
                Result::Err(e) if !matches!(e, Err::Status(401 | 403 | 404)) && t.elapsed().as_secs() < 20 => std::thread::sleep(std::time::Duration::from_secs(pause)),
                r => return r,
            }
        }
        self.series(id)
    }
    pub fn movie(&self, id: &str) -> Result<Movie, Err> {
        let v = self.net.json(&self.cfg.api(&format!("action=get_vod_info&vod_id={}", enc(id))), 15)?;
        Ok(Movie::parse(&v))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub name: String,
    pub plot: String,
    pub genre: String,
    pub year: String,
    pub rating: String,
    pub cast: String,
    pub cover: String,
    pub backdrop: String,
    pub tmdb: String,
    pub imdb: String,
    pub secs: f64,
}
fn pick(v: &Value, ks: &[&str]) -> String {
    for k in ks {
        let s = match v.get(k) {
            Some(Value::Array(a)) => a.iter().map(crate::util::text).find(|s| !s.is_empty()).unwrap_or_default(),
            Some(x) => crate::util::text(x),
            None => String::new(),
        };
        // Alguns painéis enviam a lista como texto JSON.
        let s = if s.starts_with('[') { serde_json::from_str::<Vec<String>>(&s).ok().and_then(|l| l.into_iter().find(|x| !x.is_empty())).unwrap_or_default() } else { s };
        if !s.trim().is_empty() && s != "null" {
            return s.trim().into();
        }
    }
    String::new()
}
/// "01:30:00", "90 min" ou segundos.
pub fn duration(v: &Value) -> f64 {
    let s = v.n("duration_secs");
    if s > 0.0 {
        return s;
    }
    let t = v.s("duration");
    let p: Vec<f64> = t.split(':').filter_map(|x| x.trim().parse().ok()).collect();
    if p.len() >= 2 {
        return p.iter().fold(0.0, |a, b| a * 60.0 + b);
    }
    t.trim().trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<f64>().map(|m| m * 60.0).unwrap_or(0.0)
}
impl Info {
    fn parse(i: &Value) -> Info {
        let date = pick(i, &["releaseDate", "releasedate", "release_date", "year"]);
        Info {
            name: pick(i, &["name", "title", "o_name"]),
            plot: pick(i, &["plot", "description", "overview"]).replace("**", ""),
            genre: pick(i, &["genre"]),
            year: date.get(..4).filter(|y| y.parse::<u32>().is_ok()).unwrap_or("").into(),
            rating: pick(i, &["rating"]),
            cast: pick(i, &["cast", "actors"]),
            cover: pick(i, &["cover", "movie_image", "cover_big", "stream_icon"]),
            backdrop: pick(i, &["backdrop_path", "backdrop", "cover_big"]),
            tmdb: pick(i, &["tmdb_id", "tmdb"]),
            imdb: pick(i, &["imdb_id", "imdb"]),
            secs: duration(i),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sub {
    pub url: String,
    pub label: String,
    pub lang: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ep {
    pub id: String,
    pub num: i64,
    pub season: i64,
    pub title: String,
    pub ext: String,
    pub image: String,
    pub plot: String,
    pub secs: f64,
    pub subs: Vec<Sub>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    pub id: String,
    pub info: Info,
    /// em ordem numérica
    pub seasons: Vec<(i64, Vec<Ep>)>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Movie {
    pub info: Info,
    pub ext: String,
    pub subs: Vec<Sub>,
}
impl Movie {
    pub fn parse(v: &Value) -> Movie {
        let (i, d) = (v.get("info").unwrap_or(&Value::Null), v.get("movie_data").unwrap_or(&Value::Null));
        let mut info = Info::parse(i);
        if info.name.is_empty() {
            info.name = pick(d, &["name", "title"])
        }
        Movie { info, ext: d.s("container_extension"), subs: crate::subs::sidecars(&[i, d, v]) }
    }
}
impl Series {
    pub fn parse<'a>(id: &str, v: &'a Value) -> Series {
        let mut groups: Vec<(i64, &'a Value)> = vec![];
        let mut add = |hint: i64, l: &'a Value| {
            for e in l.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                let s = if hint >= 0 { hint } else { e.n("season") as i64 };
                groups.push((s, e));
            }
        };
        match v.get("episodes") {
            Some(Value::Object(m)) => m.iter().for_each(|(k, l)| add(k.trim().parse().unwrap_or(-1), l)),
            Some(Value::Array(a)) if a.iter().any(|x| x.is_array()) => a.iter().for_each(|l| add(-1, l)),
            Some(l) => add(-1, l),
            None => {}
        }
        let mut by: std::collections::BTreeMap<i64, Vec<Ep>> = Default::default();
        for (s, e) in groups {
            let i = e.get("info").unwrap_or(&Value::Null);
            let num = e.n("episode_num") as i64;
            let title = e.s("title");
            by.entry(s).or_default().push(Ep {
                id: e.s("id"),
                num,
                season: s,
                title: if title.trim().is_empty() { format!("Episódio {num}") } else { title.trim().into() },
                ext: Some(e.s("container_extension")).filter(|x| !x.is_empty()).unwrap_or("mp4".into()),
                image: pick(i, &["movie_image", "cover_big"]),
                plot: pick(i, &["plot", "overview"]),
                secs: duration(i),
                subs: crate::subs::sidecars(&[e, i]),
            })
        }
        for l in by.values_mut() {
            l.retain(|e| !e.id.is_empty());
            l.sort_by_key(|e| e.num);
        }
        Series { id: id.into(), info: Info::parse(v.get("info").unwrap_or(&Value::Null)), seasons: by.into_iter().filter(|x| !x.1.is_empty()).collect() }
    }
    pub fn find(&self, ep: &str) -> Option<(usize, usize)> {
        self.seasons.iter().enumerate().find_map(|(s, (_, l))| l.iter().position(|e| e.id == ep).map(|e| (s, e)))
    }
    pub fn at(&self, season: i64, num: i64) -> Option<(usize, usize)> {
        let s = self.seasons.iter().position(|x| x.0 == season)?;
        Some((s, self.seasons[s].1.iter().position(|e| e.num == num)?))
    }
}

/// Categorias visíveis, com as favoritas primeiro.
pub fn arrange(st: &Store, kind: Kind, cats: &[Cat]) -> Vec<Cat> {
    let ids = |k: String| -> Vec<String> { st.get(&k).and_then(|v| v.as_array().map(|a| a.iter().map(crate::util::text).collect())).unwrap_or_default() };
    let (fav, hid) = (ids(format!("iptv_fav_cats_{}", kind.suffix())), ids(format!("iptv_hidden_cats_{}", kind.suffix())));
    let vis: Vec<&Cat> = cats.iter().filter(|c| !hid.contains(&c.id)).collect();
    let (a, b): (Vec<&Cat>, Vec<&Cat>) = vis.into_iter().partition(|c| fav.contains(&c.id));
    a.into_iter().chain(b).cloned().collect()
}
pub fn toggle_hidden(st: &Store, kind: Kind, id: &str) -> bool {
    toggle_id(st, &format!("iptv_hidden_cats_{}", kind.suffix()), id)
}
/// Liga ou desliga um id numa lista salva; devolve se ficou ligado.
pub fn toggle_id(st: &Store, key: &str, id: &str) -> bool {
    let mut on = false;
    st.update(key, |v| {
        let mut l: Vec<String> = v.as_array().map(|a| a.iter().map(crate::util::text).collect()).unwrap_or_default();
        match l.iter().position(|x| x == id) {
            Some(i) => drop(l.remove(i)),
            None => {
                l.push(id.into());
                on = true
            }
        }
        *v = json!(l);
        true
    });
    on
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn respostas_estranhas() {
        let b = br#"[{"stream_id":7,"name":"A","stream_icon":null,"category_id":3,"rating":{"x":1}},{"stream_id":"8","title":"B","cover":["u1","u2"],"year":"2020-01"},{"name":"sem id"}]"#;
        let l = parse_items(b, Kind::Movie).unwrap();
        assert_eq!((l.len(), l[0].id.as_str(), l[0].cat.as_str(), l[1].name.as_str(), l[1].icon.as_str(), l[1].year), (2, "7", "3", "B", "u1", 2020));
        assert_eq!(parse_items(br#"{"data":[{"stream_id":1,"name":"x"}]}"#, Kind::Movie).unwrap().len(), 1);
        assert!(parse_items(b"null", Kind::Movie).unwrap().is_empty());
        assert!(parse_items(b"<html>", Kind::Movie).is_err());
    }
    #[test]
    fn temporadas_em_ordem_numerica() {
        let mut eps = serde_json::Map::new();
        for s in ["1", "10", "2", "12", "3", "11", "4", "5", "6", "7", "8", "9"] {
            eps.insert(s.into(), json!([{"id": format!("{s}-10"), "episode_num": 10}, {"id": format!("{s}-2"), "episode_num": "2", "title": ""}]));
        }
        let s = Series::parse("1", &json!({"info": {"name": "X", "backdrop_path": ["b"]}, "episodes": eps}));
        assert_eq!(s.seasons.iter().map(|x| x.0).collect::<Vec<_>>(), (1..=12).collect::<Vec<_>>());
        assert_eq!(s.seasons[9].1.iter().map(|e| e.num).collect::<Vec<_>>(), [2, 10]);
        assert_eq!(s.seasons[0].1[0].title, "Episódio 2");
        assert_eq!((s.find("12-2"), s.at(9, 2), s.info.backdrop.as_str()), (Some((11, 0)), Some((8, 0)), "b"));
        let a = Series::parse("1", &json!({"episodes": [[{"id":1,"season":2,"episode_num":1}],[{"id":2,"season":1,"episode_num":1}]]}));
        assert_eq!(a.seasons[0].1[0].id, "2");
    }
    #[test]
    fn usa_cache_vencido_quando_o_servidor_cai() {
        let st = crate::store::temp();
        let cfg = Arc::new(Cfg { server: "http://127.0.0.1:1".into(), ..Default::default() });
        let c = Ctx { st, net: Net::new(), cfg };
        assert!(c.content(Kind::Movie, "1").is_err());
        c.st.cache_put(&format!("vod_content_{}_movie_1", c.cfg.scope()), br#"[{"stream_id":1,"name":"x"},{"stream_id":1,"name":"x"}]"#);
        assert_eq!(c.content(Kind::Movie, "1").unwrap().len(), 1);
    }
    #[test]
    fn ocultas_e_favoritas() {
        let st = crate::store::temp();
        let cats: Vec<Cat> = (1..5).map(|i| Cat { id: i.to_string(), name: format!("c{i}") }).collect();
        st.set("iptv_fav_cats_vod_m", json!([3]));
        assert!(toggle_hidden(&st, Kind::Movie, "1"));
        let ids: Vec<_> = arrange(&st, Kind::Movie, &cats).into_iter().map(|c| c.id).collect();
        assert_eq!(ids, ["3", "2", "4"]);
        assert_eq!(arrange(&st, Kind::Series, &cats).len(), 4);
    }
    #[test]
    fn duracoes() {
        assert_eq!(duration(&json!({"duration":"01:30:00"})), 5400.0);
        assert_eq!(duration(&json!({"duration":"90 min"})), 5400.0);
        assert_eq!(duration(&json!({"duration_secs":"12"})), 12.0);
    }
}
