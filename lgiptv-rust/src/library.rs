//! Progresso, Continuar assistindo, Minha lista e canais favoritos.
use crate::catalog::{Chan, Item, Kind, toggle_id};
use crate::store::Store;
use crate::util::{J, alnum, b36, now_ms, rid, text};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

/// Título de série sem episódio, ano e marcações, para agrupar entradas antigas.
fn series_title(raw: &str) -> String {
    let s = raw.split(" · ").next().unwrap_or("");
    let b = s.as_bytes();
    let mut cut = s.len();
    for i in 0..b.len() {
        let dig = |mut j: usize, max: usize| {
            let a = j;
            while j < b.len() && j - a < max && b[j].is_ascii_digit() {
                j += 1
            }
            (j > a).then_some(j)
        };
        if b[i].eq_ignore_ascii_case(&b's')
            && let Some(mut j) = dig(i + 1, 2)
        {
            while j < b.len() && b[j] == b' ' {
                j += 1
            }
            if j < b.len() && b[j].eq_ignore_ascii_case(&b'e') && dig(j + 1, 3).is_some() {
                cut = i;
                break;
            }
        }
        if b[i] == b'(' && dig(i + 1, 4) == Some(i + 5) && b.get(i + 5) == Some(&b')') {
            cut = i;
            break;
        }
    }
    let (mut o, mut depth) = (String::new(), 0);
    for c in s[..cut].chars() {
        match c {
            '[' => depth += 1,
            ']' if depth > 0 => depth -= 1,
            _ if depth == 0 => o.push(c),
            _ => {}
        }
    }
    alnum(&o)
}
fn is_ep(e: &Value) -> bool {
    e.s("type") == "episode" || !e.s("series_id").is_empty()
}
fn group(e: &Value) -> String {
    if is_ep(e) {
        if !e.s("series_id").is_empty() {
            return format!("s:{}", e.s("series_id"));
        }
        let n = e.s("series_name");
        let t = series_title(&if n.is_empty() { e.s("name") } else { n });
        if !t.is_empty() {
            return format!("st:{t}");
        }
    }
    if !e.s("id").is_empty() { format!("m:{}", e.s("id")) } else { format!("k:{}{}", e.s("key"), e.s("name")) }
}
/// Nunca altera o que está salvo: só escolhe o que mostrar.
pub fn continue_watching(st: &Store) -> Vec<Value> {
    let Some(p) = st.get("vod_progress") else { return vec![] };
    let Some(p) = p.as_object() else { return vec![] };
    let mut icons = HashMap::new();
    let mut all: Vec<(String, &Value)> = vec![];
    for e in p.values().filter(|e| e.is_object()) {
        let nm = if e.s("name").is_empty() { e.s("series_name") } else { e.s("name") };
        if nm.trim().to_lowercase().starts_with("canal ao vivo") {
            continue;
        }
        let g = group(e);
        if !e.s("icon").is_empty() {
            icons.entry(g.clone()).or_insert_with(|| e.s("icon"));
        }
        let (pos, dur) = (e.n("pos"), e.n("dur"));
        if !e.on("upNext") && (dur <= 0.0 || pos <= 5.0) || dur > 0.0 && pos / dur > 0.95 {
            continue;
        }
        all.push((g, e))
    }
    all.sort_by(|a, b| b.1.n("ts").total_cmp(&a.1.n("ts")));
    let (mut seen, mut titles, mut out) = (HashSet::new(), HashSet::new(), vec![]);
    for (g, e) in all {
        let n = e.s("series_name");
        let t = if is_ep(e) { series_title(&if n.is_empty() { e.s("name") } else { n }) } else { String::new() };
        if !seen.insert(g.clone()) || !t.is_empty() && !titles.insert(t) {
            continue;
        }
        let mut e = e.clone();
        if e.s("icon").is_empty()
            && let Some(i) = icons.get(&g)
        {
            e["icon"] = json!(i)
        }
        out.push(e);
        if out.len() == 20 {
            break;
        }
    }
    out
}
pub fn progress(st: &Store, key: &str) -> Option<Value> {
    st.get("vod_progress")?.get(key).cloned()
}
/// Episódio da série visto por último.
pub fn series_progress(st: &Store, sid: &str) -> Option<Value> {
    let p = st.get("vod_progress")?;
    p.as_object()?.values().filter(|e| e.s("type") == "episode" && e.s("series_id") == sid).max_by(|a, b| a.n("ts").total_cmp(&b.n("ts"))).cloned()
}
pub fn done(e: &Value) -> bool {
    e.n("dur") > 0.0 && e.n("pos") / e.n("dur") > 0.95
}
pub fn remove_progress(st: &Store, e: &Value) {
    let g = group(e);
    st.update("vod_progress", |v| v.as_object_mut().map(|m| m.retain(|_, x| group(x) != g)).is_some());
}

/// O que está tocando. Formato igual ao iptv_play_meta da web.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub kind: String,
    pub id: String,
    pub ext: String,
    pub name: String,
    pub series_name: String,
    pub icon: String,
    pub series_id: String,
    pub season: i64,
    pub episode: i64,
    pub tmdb: String,
    pub imdb: String,
}
impl Meta {
    pub fn key(&self) -> String {
        format!("{}:{}", if self.is_ep() { "e" } else if self.kind == "live" { "ch" } else { "m" }, self.id)
    }
    pub fn is_ep(&self) -> bool {
        self.kind == "episode"
    }
    pub fn from_progress(e: &Value) -> Meta {
        Meta { kind: if is_ep(e) { "episode" } else { "movie" }.into(), id: e.s("id"), ext: Some(e.s("ext")).filter(|x| !x.is_empty()).unwrap_or("mp4".into()), name: e.s("name"), series_name: e.s("series_name"), icon: e.s("icon"), series_id: e.s("series_id"), season: e.n("season") as i64, episode: e.n("episode") as i64, tmdb: e.s("tmdb_id"), imdb: e.s("imdb_id") }
    }
    fn entry(&self, pos: f64, dur: f64) -> Value {
        let mut e = json!({"key": self.key(), "type": self.kind, "id": self.id, "ext": self.ext, "name": self.name, "icon": self.icon, "pos": pos.floor(), "dur": dur.floor(), "ts": now_ms()});
        if self.is_ep() {
            e["series_name"] = json!(self.series_name);
            e["series_id"] = json!(self.series_id);
            e["season"] = json!(self.season);
            e["episode"] = json!(self.episode);
        }
        e
    }
}
/// Salva a posição. Uma posição zerada (o player zera ao desmontar) nunca apaga a anterior.
/// `next` entra como "a seguir" quando o episódio termina.
pub fn save_progress(st: &Store, m: &Meta, pos: f64, dur: f64, finished: bool, next: Option<&Meta>) -> bool {
    if m.id.is_empty() || m.kind == "live" || !pos.is_finite() || !dur.is_finite() || !finished && (pos <= 0.0 || dur <= 0.0) {
        return false;
    }
    let over = finished || pos / dur > 0.95;
    if !over && pos <= 5.0 {
        return false;
    }
    st.update("vod_progress", |v| {
        if !v.is_object() {
            *v = json!({})
        }
        let all = v.as_object_mut().unwrap();
        let mut m = m.clone();
        if m.icon.is_empty() {
            m.icon = all.values().filter(|e| if m.is_ep() { !m.series_id.is_empty() && e.s("series_id") == m.series_id } else { e.s("key") == m.key() }).map(|e| e.s("icon")).find(|i| !i.is_empty()).unwrap_or_default()
        }
        if m.is_ep() && !m.series_id.is_empty() {
            all.retain(|_, e| e.s("type") != "episode" || e.s("series_id") != m.series_id)
        }
        if over {
            all.remove(&m.key());
            if let Some(n) = next {
                let mut n = n.clone();
                if n.icon.is_empty() {
                    n.icon = m.icon.clone()
                }
                let mut e = n.entry(0.0, dur.max(1.0));
                e["upNext"] = json!(true);
                all.insert(n.key(), e);
            }
        } else {
            all.insert(m.key(), m.entry(pos, dur));
        }
        trim(all, 80);
        true
    });
    true
}
fn trim(all: &mut Map<String, Value>, max: usize) {
    if all.len() > max {
        let mut ts: Vec<f64> = all.values().map(|e| e.n("ts")).collect();
        ts.sort_by(|a, b| b.total_cmp(a));
        let cut = ts[max - 1];
        all.retain(|_, e| e.n("ts") >= cut)
    }
}

// ---- Minha lista ----
pub fn watchlist(st: &Store) -> Vec<Item> {
    st.get("vod_watchlist")
        .and_then(|v| v.as_array().map(|a| a.iter().map(wl_item).filter(|i| !i.id.is_empty()).collect()))
        .unwrap_or_default()
}
fn wl_item(e: &Value) -> Item {
    let series = e.s("__type") == "series" || e.s("__type").is_empty() && !e.s("series_id").is_empty();
    let or = |a: &str, b: &str| if e.s(a).is_empty() { e.s(b) } else { e.s(a) };
    let mut i = if series { Item::new(Kind::Series, &e.s("series_id"), &e.s("name"), &or("cover", "stream_icon")) } else { Item::new(Kind::Movie, &e.s("stream_id"), &e.s("name"), &or("stream_icon", "cover")) };
    i.ext = e.s("container_extension");
    i
}
pub fn in_list(st: &Store, key: &str) -> bool {
    st.get("vod_watchlist").is_some_and(|v| v.as_array().is_some_and(|a| a.iter().any(|e| e.s("key") == key)))
}
pub fn toggle_list(st: &Store, i: &Item) -> bool {
    let (k, mut added) = (i.key(), false);
    st.update("vod_watchlist", |v| {
        let mut l = v.as_array().cloned().unwrap_or_default();
        let n = l.len();
        l.retain(|e| e.s("key") != k);
        if l.len() == n {
            added = true;
            let mut e = json!({"key": k, "__type": i.kind.tag(), "name": i.name, "ts": now_ms()});
            if i.kind == Kind::Series {
                e["series_id"] = json!(i.id);
                e["cover"] = json!(i.icon)
            } else {
                e["stream_id"] = json!(i.id);
                e["stream_icon"] = json!(i.icon);
                if !i.ext.is_empty() {
                    e["container_extension"] = json!(i.ext)
                }
            }
            l.insert(0, e)
        }
        *v = json!(l);
        true
    });
    added
}

// ---- Canais favoritos ----
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub chans: Vec<String>,
}
fn ids(st: &Store, k: &str) -> Vec<String> {
    st.get(k).and_then(|v| v.as_array().map(|a| a.iter().map(text).collect())).unwrap_or_default()
}
pub fn fav_ids(st: &Store) -> Vec<String> {
    ids(st, "iptv_favourites")
}
pub fn toggle_fav(st: &Store, id: &str) -> bool {
    toggle_id(st, "iptv_favourites", id)
}
pub fn move_fav(st: &Store, id: &str, dir: isize) -> bool {
    let mut ok = false;
    st.update("iptv_favourites", |v| {
        let Some(a) = v.as_array_mut() else { return false };
        if let Some(i) = a.iter().position(|x| text(x) == id) {
            let j = i as isize + dir;
            if j >= 0 && (j as usize) < a.len() {
                a.swap(i, j as usize);
                ok = true
            }
        }
        ok
    });
    ok
}
pub fn fav_cats(st: &Store, k: Kind) -> Vec<String> {
    ids(st, &format!("iptv_fav_cats_{}", k.suffix()))
}
pub fn toggle_fav_cat(st: &Store, k: Kind, id: &str) -> bool {
    toggle_id(st, &format!("iptv_fav_cats_{}", k.suffix()), id)
}
pub fn groups(st: &Store) -> Vec<Group> {
    st.get("iptv_fav_groups")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .enumerate()
        .filter(|x| x.1.is_object())
        .map(|(i, g)| Group { id: Some(g.s("id")).filter(|x| !x.is_empty()).unwrap_or(format!("fg_legacy_{i}")), name: g.s("name"), chans: g.list("channelIds").iter().map(text).collect() })
        .collect()
}
fn save_groups(st: &Store, l: &[Group]) {
    st.set("iptv_fav_groups", json!(l.iter().map(|g| json!({"id": g.id, "name": g.name, "channelIds": g.chans})).collect::<Vec<_>>()))
}
pub fn new_group(st: &Store, name: &str) -> String {
    let mut l = groups(st);
    let id = format!("fg_{}{}", b36(now_ms() as u64), rid());
    l.push(Group { id: id.clone(), name: name.trim().into(), chans: vec![] });
    save_groups(st, &l);
    id
}
pub fn rename_group(st: &Store, id: &str, name: &str) {
    let mut l = groups(st);
    l.iter_mut().filter(|g| g.id == id).for_each(|g| g.name = name.trim().into());
    save_groups(st, &l)
}
pub fn delete_group(st: &Store, id: &str) {
    let mut l = groups(st);
    l.retain(|g| g.id != id);
    save_groups(st, &l)
}
pub fn toggle_in_group(st: &Store, gid: &str, ch: &str) -> bool {
    let (mut l, mut on) = (groups(st), false);
    for g in l.iter_mut().filter(|g| g.id == gid) {
        match g.chans.iter().position(|c| c == ch) {
            Some(i) => drop(g.chans.remove(i)),
            None => {
                g.chans.push(ch.into());
                on = true
            }
        }
    }
    save_groups(st, &l);
    on
}
/// Posições em `all`: favoritos na ordem escolhida, depois os das categorias favoritas.
pub fn fav_channels(st: &Store, all: &[Chan]) -> Vec<usize> {
    let by: HashMap<&str, usize> = all.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
    let mut seen = HashSet::new();
    let mut out: Vec<usize> = fav_ids(st).iter().filter_map(|f| by.get(f.as_str()).copied()).filter(|i| seen.insert(*i)).collect();
    let cats: HashSet<String> = fav_cats(st, Kind::Live).into_iter().collect();
    if !cats.is_empty() {
        out.extend((0..all.len()).filter(|i| cats.contains(&all[*i].cat) && !seen.contains(i)).collect::<Vec<_>>())
    }
    out
}
pub fn group_channels(st: &Store, gid: &str, all: &[Chan]) -> Vec<usize> {
    let by: HashMap<&str, usize> = all.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
    groups(st).iter().find(|g| g.id == gid).map(|g| g.chans.iter().filter_map(|c| by.get(c.as_str()).copied()).collect()).unwrap_or_default()
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::store::temp;
    fn ep(id: &str, n: i64) -> Meta {
        Meta { kind: "episode".into(), id: id.into(), ext: "mkv".into(), name: format!("Mar · {n}"), series_name: "Mar".into(), series_id: "77".into(), season: 9, episode: n, icon: String::new(), ..Default::default() }
    }
    #[test]
    fn progresso_nao_e_apagado_por_zero() {
        let s = temp();
        assert!(save_progress(&s, &ep("902", 2), 525.7, 1430.0, false, None));
        for (p, d) in [(0.0, 0.0), (0.0, 1430.0), (f64::NAN, 1.0), (525.0, 0.0), (3.0, 1430.0)] {
            assert!(!save_progress(&s, &ep("902", 2), p, d, false, None));
        }
        assert_eq!(progress(&s, "e:902").unwrap()["pos"], json!(525));
        assert_eq!(series_progress(&s, "77").unwrap().n("episode"), 2.0);
    }
    #[test]
    fn um_episodio_por_serie_e_a_seguir() {
        let s = temp();
        s.set("vod_progress", json!({"e:1":{"type":"episode","series_id":"77","id":"1","icon":"capa","pos":50,"dur":100,"ts":1}}));
        save_progress(&s, &ep("2", 2), 60.0, 100.0, false, None);
        let c = continue_watching(&s);
        assert_eq!((c.len(), c[0].s("id"), c[0].s("icon")), (1, "2".into(), "capa".into()));
        save_progress(&s, &ep("2", 2), 99.0, 100.0, false, Some(&ep("3", 3)));
        let c = continue_watching(&s);
        assert_eq!((c.len(), c[0].s("id"), c[0].on("upNext"), c[0].n("pos")), (1, "3".into(), true, 0.0));
        save_progress(&s, &ep("3", 3), 0.0, 0.0, true, None);
        assert!(continue_watching(&s).is_empty());
    }
    #[test]
    fn continuar_filtra_e_ordena() {
        let s = temp();
        s.set("vod_progress", json!({
            "m:1":{"type":"movie","id":1,"name":"A","pos":50,"dur":100,"ts":5},
            "m:2":{"type":"movie","id":2,"name":"Canal ao vivo","pos":50,"dur":100,"ts":9},
            "m:3":{"type":"movie","id":3,"name":"C","pos":97,"dur":100,"ts":9},
            "m:4":{"type":"movie","id":4,"name":"D","pos":4,"dur":100,"ts":9},
            "e:5":{"type":"episode","id":5,"name":"Série X S01E02","pos":50,"dur":100,"ts":7},
            "e:6":{"type":"episode","id":6,"name":"Série X (2020)","pos":50,"dur":100,"ts":8}}));
        assert_eq!(continue_watching(&s).iter().map(|e| e.s("id")).collect::<Vec<_>>(), ["6", "1"]);
        assert_eq!(s.get("vod_progress").unwrap().as_object().unwrap().len(), 6);
    }
    #[test]
    fn limite_e_minha_lista() {
        let s = temp();
        for i in 0..90 {
            save_progress(&s, &Meta { kind: "movie".into(), id: i.to_string(), ..Default::default() }, 50.0, 100.0, false, None);
        }
        assert!(s.get("vod_progress").unwrap().as_object().unwrap().len() >= 80);
        let i = Item::new(Kind::Series, "5", "Loki", "c");
        assert!(toggle_list(&s, &i) && in_list(&s, "series:5"));
        assert_eq!(watchlist(&s)[0], i);
        assert!(!toggle_list(&s, &i) && watchlist(&s).is_empty());
    }
    #[test]
    fn favoritos() {
        let s = temp();
        let all: Vec<Chan> = (1..=5).map(|i| Chan { id: i.to_string(), cat: (i % 2).to_string(), ..Default::default() }).collect();
        assert!(fav_channels(&s, &all).is_empty());
        s.set("iptv_favourites", json!([4, 2, 99]));
        assert_eq!(fav_channels(&s, &all), [3, 1]);
        assert!(move_fav(&s, "2", -1) && !move_fav(&s, "2", -1));
        toggle_fav_cat(&s, Kind::Live, "1");
        assert_eq!(fav_channels(&s, &all), [1, 3, 0, 2, 4]);
        let g = new_group(&s, " Jogos ");
        assert!(toggle_in_group(&s, &g, "3") && toggle_in_group(&s, &g, "1") && !toggle_in_group(&s, &g, "3"));
        rename_group(&s, &g, "Esportes");
        assert_eq!((groups(&s)[0].name.as_str(), group_channels(&s, &g, &all)), ("Esportes", vec![0]));
        delete_group(&s, &g);
        assert!(groups(&s).is_empty());
    }
}
