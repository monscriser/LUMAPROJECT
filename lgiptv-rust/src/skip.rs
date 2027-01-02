//! Pular abertura, recapitulação, encerramento e créditos.
//! Marcação manual > bancos públicos > marcação de outro episódio da mesma temporada.
use crate::library::Meta;
use crate::net::{Err, Net};
use crate::store::Store;
use crate::util::{J, enc, fold, now_ms};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

pub const TYPES: [&str; 4] = ["intro", "recap", "outro", "credits"];
pub fn label(t: usize) -> &'static str {
    ["Pular abertura", "Pular recapitulação", "Pular encerramento", "Pular créditos"][t]
}
pub fn name(t: usize) -> &'static str {
    ["Abertura", "Recapitulação", "Encerramento", "Créditos"][t]
}
const DAY: i64 = 86_400_000;
const MAX_LEN: [f64; 4] = [300.0, 300.0, 600.0, 1500.0];

#[derive(Clone, Debug, PartialEq)]
pub struct Seg {
    pub t: usize,
    pub start: f64,
    pub end: f64,
    pub src: String,
    pub manual_only: bool,
}
pub fn pref(st: &Store, k: &str) -> bool {
    st.get("skip_prefs_v1").and_then(|v| v.get(k).and_then(|b| b.as_bool())).unwrap_or(k == "autoNext")
}
pub fn set_pref(st: &Store, k: &str, on: bool) {
    st.update("skip_prefs_v1", |v| {
        if !v.is_object() {
            *v = json!({})
        }
        v[k] = json!(on);
        true
    })
}
fn valid(s: &Seg, dur: f64) -> bool {
    // Algumas fontes incluem créditos iniciais. Só o trecho final pode trocar de episódio.
    if s.t >= 2 && s.start < dur * 0.70 {
        return false;
    }
    let l = s.end - s.start;
    dur >= 60.0 && s.start >= 0.0 && s.end <= dur + 1.0 && (3.0..=MAX_LEN[s.t]).contains(&l)
}
fn seg(t: usize, a: f64, b: f64, src: &str) -> Seg {
    Seg { t, start: a, end: b, src: src.into(), manual_only: false }
}
fn has(v: &Value, k: &str) -> Option<f64> {
    v.get(k).filter(|x| !x.is_null()).map(crate::util::num)
}
fn span(s: &Value) -> Option<(f64, f64)> {
    Some((has(s, "start_ms").map(|x| x / 1e3).or(has(s, "start_sec")).or(has(s, "start"))?, has(s, "end_ms").map(|x| x / 1e3).or(has(s, "end_sec")).or(has(s, "end"))?))
}
/// Um segmento por tipo; a ordem das fontes é a prioridade.
fn pick(lists: &[Vec<Seg>], dur: f64) -> Vec<Seg> {
    (0..4).filter_map(|t| lists.iter().flatten().find(|s| s.t == t && valid(s, dur)).cloned()).collect()
}
pub fn name_key(s: &str) -> String {
    let (mut o, mut d) = (String::new(), 0);
    for c in fold(s).chars() {
        match c {
            '(' | '[' => d += 1,
            ')' | ']' => {
                d = (d - 1).max(0);
                o.push(' ')
            }
            _ if d == 0 => o.push(c),
            _ => {}
        }
    }
    crate::util::alnum(&o)
}
pub fn plain(s: &str) -> String {
    let (mut o, mut d) = (String::new(), 0);
    for c in s.chars() {
        match c {
            '(' | '[' => d += 1,
            ')' | ']' => d = (d - 1).max(0),
            _ if d == 0 => o.push(c),
            _ => {}
        }
    }
    o.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `ext` redireciona os serviços públicos: usado nos testes e para desligá-los.
#[derive(Clone)]
pub struct Db {
    pub st: Store,
    pub net: Net,
    pub ext: Option<String>,
}
static LAST: Mutex<Option<HashMap<&'static str, i64>>> = Mutex::new(None);
fn pace(host: &'static str) {
    let gap = match host {
        "skipdb" => 2100,
        "introdb" => 600,
        "aniskip" => 500,
        "jikan" => 1100,
        "oat" => 2000,
        _ => 1000,
    };
    let wait = {
        let mut g = LAST.lock().unwrap();
        let m = g.get_or_insert_default();
        let at = (m.get(host).copied().unwrap_or(0) + gap).max(now_ms());
        m.insert(host, at);
        at - now_ms()
    };
    if wait > 0 {
        std::thread::sleep(Duration::from_millis(wait as u64))
    }
}
impl Db {
    fn url(&self, u: &str) -> String {
        match &self.ext {
            Some(b) => format!("{b}/{}", u.trim_start_matches("https://")),
            None => u.into(),
        }
    }
    fn get(&self, host: &'static str, u: &str) -> Result<Value, Err> {
        if self.ext.is_none() {
            pace(host)
        }
        match self.net.json(&self.url(u), 8) {
            Err(Err::Status(404)) => Ok(Value::Null),
            r => r,
        }
    }
    fn cache(&self, k: &str, ok: impl Fn(&Value) -> i64) -> Option<Value> {
        let (age, b) = self.st.cache_any(k)?;
        let v: Value = serde_json::from_slice(&b).ok()?;
        (age < ok(&v)).then_some(v)
    }
    fn cinemeta(&self, title: &str, imdb: &str, season: i64) -> (String, String) {
        let key = name_key(title);
        let ck = format!("skip_cm_v4:{}:{season}", if imdb.is_empty() { &key } else { imdb });
        if let Some(v) = self.cache(&ck, |v| if v.s("imdb").is_empty() { 2 * DAY } else { 30 * DAY }) {
            return (v.s("imdb"), v.s("name"));
        }
        let q = plain(title);
        if q.is_empty() {
            return (imdb.into(), String::new());
        }
        let Ok(v) = self.get("cinemeta", &format!("https://v3-cinemeta.strem.io/catalog/series/top/search={}.json", enc(&q))) else { return (imdb.into(), String::new()) };
        let y = |s: &str| s.split(|c: char| !c.is_ascii_digit()).find(|w| w.len() == 4).and_then(|w| w.parse::<i64>().ok()).unwrap_or(0);
        let hint = y(title);
        let mut l: Vec<(String, String, i64)> = v.list("metas").iter().map(|m| (if m.s("imdb_id").is_empty() { m.s("id") } else { m.s("imdb_id") }, m.s("name"), y(&m.s("releaseInfo")))).filter(|m| m.0.starts_with("tt")).collect();
        let first = l.first().cloned();
        if !imdb.is_empty() && l.iter().any(|m| m.0 == imdb) {
            l.retain(|m| m.0 == imdb)
        } else {
            l.retain(|m| {
                let k = name_key(&m.1);
                k == key || k.len() >= 4 && key.starts_with(&k)
            });
        }
        // Remakes têm poucas temporadas: da terceira em diante, prefira a série mais antiga.
        if season > 2 && hint == 0 {
            l.sort_by_key(|m| if m.2 == 0 { 9999 } else { m.2 })
        }
        let r = l.iter().find(|m| hint > 0 && m.2 == hint).or(l.first()).cloned().or(first).unwrap_or((imdb.into(), String::new(), 0));
        self.st.cache_put(&ck, json!({"imdb": r.0, "name": r.1}).to_string().as_bytes());
        (r.0, r.1)
    }
    /// Anime: (id no MyAnimeList, numeração contínua entre temporadas).
    fn mal(&self, names: &[&str], season: i64) -> Option<(i64, bool)> {
        let names: Vec<String> = names.iter().map(|n| plain(n)).filter(|n| !name_key(n).is_empty()).collect();
        let first = names.first()?;
        let s = season.max(1);
        let ck = format!("skip_mal_v3:{}:s{s}", name_key(first));
        let un = |v: &Value| (v.n("id") > 0.0).then(|| (v.n("id") as i64, v.on("continuous")));
        if let Some(v) = self.cache(&ck, |v| if v.n("id") > 0.0 { 30 * DAY } else { 2 * DAY }) {
            return un(&v);
        }
        let ask = |q: &str, vars: Value| -> Option<Value> {
            if self.ext.is_none() {
                pace("anilist")
            }
            self.net.call("POST", &self.url("https://graphql.anilist.co"), &[("Accept", "application/json")], Some(&json!({"query": q, "variables": vars})), 6).ok().filter(|r| r.0 == 200).map(|r| r.1)
        };
        const REL: &str = "relations{edges{relationType node{id idMal format}}}";
        let mut found = None;
        for n in &names {
            let k = name_key(n);
            let Some(v) = ask(&format!("query($s:String){{Page(perPage:5){{media(search:$s,type:ANIME,format:TV){{id idMal title{{romaji english}} {REL}}}}}}}"), json!({"s": n})) else { continue };
            let l = v.pointer("/data/Page/media").and_then(|m| m.as_array()).cloned().unwrap_or_default();
            let l: Vec<Value> = l.into_iter().filter(|m| m.n("idMal") > 0.0).collect();
            // Só nome igual: aceitar o "mais parecido" marcaria séries comuns como anime.
            let Some(mut cur) = l.into_iter().find(|m| m.get("title").is_some_and(|t| name_key(&t.s("romaji")) == k || name_key(&t.s("english")) == k)) else { continue };
            let base = cur.n("idMal") as i64;
            let mut res = Some((base, false));
            for step in 1..s {
                let seq = cur.get("relations").map(|r| r.list("edges")).unwrap_or(&[]).iter().find(|e| e.s("relationType") == "SEQUEL").and_then(|e| e.get("node")).filter(|n| n.s("format") == "TV" && n.n("idMal") > 0.0).cloned();
                let Some(seq) = seq else {
                    res = Some((base, true));
                    break;
                };
                res = Some((seq.n("idMal") as i64, false));
                if step + 1 < s {
                    cur = ask(&format!("query($id:Int){{Media(id:$id){{id idMal {REL}}}}}"), json!({"id": seq.n("id")})).and_then(|v| v.pointer("/data/Media").cloned()).unwrap_or_default()
                }
            }
            found = res;
            break;
        }
        if found.is_none() {
            let v = self.get("jikan", &format!("https://api.jikan.moe/v4/anime?q={}&limit=5", enc(first))).ok()?;
            let k = name_key(first);
            let l: Vec<&Value> = v.list("data").iter().filter(|a| name_key(&a.s("title")) == k || name_key(&a.s("title_english")) == k).collect();
            found = l.iter().find(|a| a.s("type") == "TV").or(l.first()).map(|a| (a.n("mal_id") as i64, s > 1))
        }
        let v = json!({"id": found.map_or(0, |f| f.0), "continuous": found.is_some_and(|f| f.1)});
        self.st.cache_put(&ck, v.to_string().as_bytes());
        found
    }
    fn absolute(&self, imdb: &str, season: i64, ep: i64) -> i64 {
        if imdb.is_empty() || season <= 1 {
            return ep;
        }
        let ck = format!("skip_epcounts_v1:{imdb}");
        let v = self.cache(&ck, |_| 30 * DAY).or_else(|| {
            let v = self.get("cinemeta", &format!("https://v3-cinemeta.strem.io/meta/series/{}.json", enc(imdb))).ok()?;
            let mut c = json!({});
            for x in v.pointer("/meta/videos")?.as_array()? {
                let s = x.s("season");
                if x.n("season") >= 1.0 {
                    c[&s] = json!(c.n(&s) + 1.0)
                }
            }
            self.st.cache_put(&ck, c.to_string().as_bytes());
            Some(c)
        });
        v.map_or(ep, |counts| absolute_number(&counts, season, ep))
    }
    fn introdb(&self, imdb: &str, s: i64, e: i64) -> Result<Vec<Seg>, Err> {
        let v = self.get("introdb", &format!("https://api.introdb.app/segments?imdb_id={}&season={s}&episode={e}", enc(imdb)))?;
        Ok((0..3).filter_map(|t| span(v.get(TYPES[t])?).map(|(a, b)| seg(t, a, b, "introdb"))).collect())
    }
    fn skipdb(&self, imdb: &str, s: i64, e: i64, d: i64) -> Result<Vec<Seg>, Err> {
        let v = self.get("skipdb", &format!("https://api.skipdb.tv/api/segments?imdb_id={}&season={s}&episode={e}&duration={d}", enc(imdb)))?;
        Ok((0..3)
            .filter_map(|t| {
                let x = v.get("segments")?.get(TYPES[t])?;
                matches!(x.s("match").as_str(), "" | "exact" | "agnostic").then(|| span(x)).flatten().map(|(a, b)| seg(t, a, b, "skipdb"))
            })
            .collect())
    }
    fn theintrodb(&self, tmdb: &str, imdb: &str, s: i64, e: i64) -> Result<Vec<Seg>, Err> {
        let id = if tmdb.is_empty() { format!("imdb_id={}", enc(imdb)) } else { format!("tmdb_id={}", enc(tmdb)) };
        let v = self.get("theintrodb", &format!("https://api.theintrodb.org/v3/media?{id}&season={s}&episode={e}"))?;
        let mut o = vec![];
        for (t, k) in TYPES.iter().enumerate() {
            for x in v.list(k) {
                let Some(b) = has(x, "end_ms") else { continue };
                let a = has(x, "start_ms");
                if a.is_some() || t == 0 {
                    o.push(Seg { manual_only: a.is_none(), ..seg(t, a.unwrap_or(0.0) / 1e3, b / 1e3, "theintrodb") })
                }
            }
        }
        Ok(o)
    }
    fn aniskip(&self, mal: i64, e: i64, d: f64) -> Result<Vec<Seg>, Err> {
        let v = self.get("aniskip", &format!("https://api.aniskip.com/v2/skip-times/{mal}/{e}?types=op&types=ed&types=recap&episodeLength={}", d as i64))?;
        Ok(v.list("results")
            .iter()
            .filter_map(|r| {
                let t = match r.s("skipType").as_str() {
                    "op" => 0,
                    "recap" => 1,
                    "ed" => 2,
                    _ => return None,
                };
                let l = r.n("episodeLength");
                let i = r.get("interval")?;
                (l == 0.0 || (l - d).abs() <= 30.0).then(|| seg(t, i.n("startTime"), i.n("endTime"), "aniskip"))
            })
            .collect())
    }
    fn oat(&self, mal: i64, e: i64, d: f64) -> Vec<Seg> {
        let k = format!("skip_oat:{mal}");
        let v = self.cache(&k, |_| 30 * DAY).or_else(|| {
            let v = self.get("oat", "https://raw.githubusercontent.com/jonbarrow/open-anime-timestamps/master/timestamps.json").ok()?;
            let x = v.get(mal.to_string()).cloned().unwrap_or(json!([]));
            self.st.cache_put(&k, x.to_string().as_bytes());
            Some(x)
        });
        let Some(x) = v.as_ref().and_then(|v| v.as_array()).and_then(|l| l.iter().find(|x| x.n("episode_number") as i64 == e)) else { return vec![] };
        [(0, "opening_start"), (2, "ending_start")].iter().filter_map(|(t, k)| has(x, k).filter(|a| *a >= 0.0).map(|a| seg(*t, a, (a + 90.0).min(d), "open-anime-timestamps"))).collect()
    }
    /// Consulta tudo em paralelo. Bloqueante: chame fora da thread de desenho.
    pub fn fetch(&self, m: &Meta, dur: f64) -> Vec<Seg> {
        if !m.is_ep() || dur < 60.0 || m.season < 1 || m.episode < 1 {
            return vec![];
        }
        let d = dur.round();
        let ck = format!("skip_seg_v4:{}:{}:{}:{d}:{}:{}", owner(m), m.season, m.episode, m.imdb, m.tmdb);
        let un = |v: &Value| v.list("segs").iter().filter_map(|s| Some(Seg { manual_only: s.on("manualOnly"), ..seg(TYPES.iter().position(|t| *t == s.s("type"))?, s.n("start"), s.n("end"), &s.s("src")) })).collect::<Vec<_>>();
        if let Some(v) = self.cache(&ck, |v| if v.on("error") { DAY / 24 } else if v.list("segs").is_empty() { 2 * DAY } else { 30 * DAY }) {
            return un(&v);
        }
        let title = if m.series_name.is_empty() { &m.name } else { &m.series_name };
        let (cm, en) = self.cinemeta(title, &m.imdb, m.season);
        let imdb = if m.imdb.is_empty() { cm } else { m.imdb.clone() };
        let (s, e) = (m.season, m.episode);
        let mut fail = false;
        let (l, mal) = std::thread::scope(|sc| {
            let a = (!imdb.is_empty()).then(|| sc.spawn(|| self.introdb(&imdb, s, e)));
            let b = (!imdb.is_empty()).then(|| sc.spawn(|| self.skipdb(&imdb, s, e, d as i64)));
            let c = (!imdb.is_empty() || !m.tmdb.is_empty()).then(|| sc.spawn(|| self.theintrodb(&m.tmdb, &imdb, s, e)));
            let x = self.mal(&[&en, title], s).map(|(id, cont)| {
                let n = if cont { self.absolute(&imdb, s, e) } else { e };
                (id, n, self.aniskip(id, n, d))
            });
            let mut l = vec![];
            let mal = x.map(|(id, n, r)| {
                fail |= r.is_err();
                l.push(r.unwrap_or_default());
                (id, n)
            });
            for h in [a, b, c].into_iter().flatten() {
                let r = h.join().unwrap_or(Err(Err::Net));
                fail |= r.is_err();
                l.push(r.unwrap_or_default())
            }
            (l, mal)
        });
        let mut l = l;
        let mut out = pick(&l, d);
        if let Some((id, n)) = mal
            && !(out.iter().any(|s| s.t == 0) && out.iter().any(|s| s.t == 2))
        {
            l.push(self.oat(id, n, d));
            out = pick(&l, d)
        }
        let v = json!({"error": fail && out.is_empty(), "segs": out.iter().map(|s| json!({"type": TYPES[s.t], "start": s.start, "end": s.end, "src": s.src, "manualOnly": s.manual_only})).collect::<Vec<_>>()});
        self.st.cache_put(&ck, v.to_string().as_bytes());
        out
    }
}
fn absolute_number(counts: &Value, season: i64, ep: i64) -> i64 {
    // O provedor pode manter a numeração contínua mesmo separando os episódios por temporada.
    let count = counts.n(&season.to_string()) as i64;
    if count > 0 && ep > count {
        return ep;
    }
    ep + (1..season).map(|s| counts.n(&s.to_string()) as i64).sum::<i64>()
}

fn owner(m: &Meta) -> String {
    if m.series_id.is_empty() { name_key(&m.series_name) } else { m.series_id.clone() }
}
fn fix_key(m: &Meta) -> String {
    format!("{}:{}:{}", owner(m), m.season, m.episode)
}
/// Marca início ("start") ou fim ("end"). Recusa fim antes do início.
pub fn set_fix(st: &Store, m: &Meta, t: usize, which: &str, sec: f64, known: bool) -> bool {
    let mut ok = false;
    st.update("skip_fix_v1", |v| {
        if !v.is_object() {
            *v = json!({})
        }
        let k = fix_key(m);
        let mut s = v.get(&k).and_then(|e| e.get(TYPES[t])).cloned().unwrap_or(json!({}));
        s[which] = json!((sec * 10.0).round() / 10.0);
        // Só o fim da abertura marcado, e nenhum banco a conhece: ela começa no zero.
        if t == 0 && which == "end" && !known && has(&s, "start").is_none() {
            s["start"] = json!(0.0)
        }
        if let (Some(a), Some(b)) = (has(&s, "start"), has(&s, "end"))
            && b <= a
        {
            return false;
        }
        if !v[&k].is_object() {
            v[&k] = json!({})
        }
        v[&k][TYPES[t]] = s;
        ok = true;
        true
    });
    ok
}
pub fn clear_fix(st: &Store, m: &Meta, t: usize) {
    st.update("skip_fix_v1", |v| {
        let k = fix_key(m);
        let Some(e) = v.get_mut(&k).and_then(|e| e.as_object_mut()) else { return false };
        e.remove(TYPES[t]);
        if e.is_empty() {
            v.as_object_mut().unwrap().remove(&k);
        }
        true
    });
    let k = learn_key(m);
    st.update(LEARN, |v| {
        let Some(e) = v.get_mut(&k).and_then(|e| e.as_object_mut()) else { return false };
        if e.remove(TYPES[t]).is_none() {
            return false;
        }
        if e.keys().all(|k| k == "at") {
            v.as_object_mut().unwrap().remove(&k);
        }
        true
    })
}
// ---- aprendizado: quem pula a abertura na mão ensina o resto da série ----
const LEARN: &str = "skip_learned_v1";
fn learn_owner(m: &Meta) -> String {
    if !m.series_id.is_empty() {
        m.series_id.clone()
    } else {
        name_key(if m.series_name.is_empty() { &m.name } else { &m.series_name })
    }
}
fn learn_key(m: &Meta) -> String {
    format!("{}:{}", learn_owner(m), m.season.max(1))
}
/// (início, fim, vezes confirmada) nesta temporada ou, na falta, em outra da mesma série.
pub fn learned(st: &Store, m: &Meta, t: usize) -> Option<(f64, f64, i64)> {
    let all = st.get(LEARN)?;
    let o = all.as_object()?;
    let un = |e: &Value| {
        let s = e.get(TYPES[t])?;
        let (a, b) = (has(s, "start")?, has(s, "end")?);
        (b > a).then(|| (a, b, s.n("count") as i64))
    };
    let p = format!("{}:", learn_owner(m));
    o.get(&learn_key(m)).and_then(un).or_else(|| o.iter().filter(|(k, _)| k.starts_with(&p)).find_map(|(_, e)| un(e)))
}
fn save_learned(st: &Store, m: &Meta, t: usize, a: f64, b: f64, count: i64) {
    let k = learn_key(m);
    st.update(LEARN, |v| {
        if !v.is_object() {
            *v = json!({})
        }
        if !v[&k].is_object() {
            v[&k] = json!({})
        }
        v[&k][TYPES[t]] = json!({"start": a, "end": b, "count": count});
        v[&k]["at"] = json!(now_ms());
        let o = v.as_object_mut().unwrap();
        while o.len() > 120 {
            let Some(old) = o.iter().min_by_key(|(_, e)| e.n("at") as i64).map(|(k, _)| k.clone()) else { break };
            o.remove(&old);
        }
        true
    })
}
/// Grava uma vez por série. Devolve o trecho aprendido.
pub fn record_learned(st: &Store, m: &Meta, t: usize, a: f64, b: f64, dur: f64) -> Option<(f64, f64)> {
    let f = |x: f64| (x * 10.0).round() / 10.0;
    let (a, b) = (f(a.max(0.0)), f(b));
    if learned(st, m, t).is_some() || !(20.0..=MAX_LEN[t]).contains(&(b - a)) || b > dur + 1.0 {
        return None;
    }
    save_learned(st, m, t, a, b, 1);
    Some((a, b))
}
/// Usar o botão confirma o trecho; a partir daí ele também vale para o pulo automático.
pub fn confirm_learned(st: &Store, m: &Meta, s: &Seg) {
    if s.src == "aprendida" || s.src == "legenda" {
        let n = learned(st, m, s.t).filter(|l| (l.1 - s.end).abs() <= 15.0).map_or(2, |l| (l.2.max(1) + 1).max(2));
        save_learned(st, m, s.t, s.start, s.end, n)
    }
}
fn is_music(s: &str) -> bool {
    if s.contains(['♪', '♫', '♩', '♬']) {
        return true;
    }
    let l = s.to_lowercase();
    const SQ: [&str; 14] = ["music", "música", "musica", "opening", "abertura", "theme song", "intro", "op", "ed", "ending", "encerramento", "ost", "singing", "cantando"];
    const RO: [&str; 7] = ["music", "música", "musica", "opening", "abertura", "theme song", "ost"];
    let hit = |o: char, c: char, w: &[&str]| l.split(o).skip(1).any(|x| x.split_once(c).is_some_and(|(x, _)| w.iter().any(|w| x.starts_with(w))));
    hit('[', ']', &SQ) || hit('(', ')', &RO)
}
/// Abertura e encerramento pela legenda: trecho cantado, ou o silêncio antes da primeira fala.
/// Só oferece o botão; nunca pula sozinho.
pub fn from_cues(cues: &[crate::subs::Cue], dur: f64) -> Vec<Seg> {
    let mut l: Vec<(f64, f64, bool)> = cues.iter().filter(|c| !c.text.trim().is_empty() && c.start >= 0.0 && c.end > c.start).map(|c| (c.start, c.end, is_music(&c.text))).collect();
    if l.len() < 3 || dur < 60.0 {
        return vec![];
    }
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    let f = |x: f64| (x * 10.0).round() / 10.0;
    let cluster = |lo: f64, hi: f64, min_end: f64| {
        let good = |c: &(f64, f64, u32)| c.2 >= 3 && (35.0..=210.0).contains(&(c.1 - c.0)) && c.1 >= min_end;
        let mut c: Option<(f64, f64, u32)> = None;
        for x in l.iter().filter(|x| x.2 && x.0 >= lo && x.0 <= hi) {
            c = match c {
                Some((a, b, n)) if x.0 - b <= 18.0 => Some((a, b.max(x.1), n + 1)),
                Some(c) if good(&c) => return Some(c),
                _ => Some((x.0, x.1, 1)),
            }
        }
        c.filter(good)
    };
    let sub = |t, a, b| Seg { manual_only: true, ..seg(t, a, b, "legenda") };
    let mut o = vec![];
    if let Some((a, b, _)) = cluster(0.0, 360.0, 35.0) {
        o.push(sub(0, if a <= 12.0 { 0.0 } else { f(a) }, f(b)))
    } else if (55.0..=155.0).contains(&l[0].0) && l[1..].iter().take(11).filter(|x| x.0 <= l[0].0 + 60.0).count() >= 3 {
        o.push(sub(0, 0.0, f(l[0].0 - 0.5)))
    }
    if dur > 600.0
        && let Some((a, b, _)) = cluster((dur - 240.0).max(0.0), dur, dur - 35.0)
    {
        o.push(sub(2, f(a), f(b).min(dur)))
    }
    o
}
pub fn fix(st: &Store, m: &Meta, t: usize) -> (Option<f64>, Option<f64>) {
    st.get("skip_fix_v1").and_then(|v| v.get(fix_key(m)).and_then(|e| e.get(TYPES[t])).map(|s| (has(s, "start"), has(s, "end")))).unwrap_or_default()
}
/// Marcação manual > bancos > marcação de outro episódio > aprendida > legenda.
pub fn effective(st: &Store, m: &Meta, fetched: &[Seg], cues: &[Seg], dur: f64) -> Vec<Seg> {
    if !m.is_ep() {
        return vec![];
    }
    let all = st.get("skip_fix_v1");
    (0..4)
        .filter_map(|t| {
            // Revalide também os marcadores gravados em versões anteriores.
            let f = fetched.iter().find(|s| s.t == t && valid(s, dur));
            let (a, b) = fix(st, m, t);
            let shared = || {
                let own = fix_key(m);
                let o = all.as_ref()?.as_object()?;
                [format!("{}:{}:", owner(m), m.season), format!("{}:", owner(m))].iter().find_map(|p| o.iter().filter(|(k, _)| **k != own && k.starts_with(p)).find_map(|(_, e)| e.get(TYPES[t]).and_then(|s| Some((has(s, "start")?, has(s, "end")?)))))
            };
            let manual = a.is_some() || b.is_some();
            let incomplete_db = f.is_some_and(|s| s.manual_only);
            let sh = if !manual && (f.is_none() || incomplete_db) { shared() } else { None };
            if !manual && f.is_none() && sh.is_none() {
                let l = learned(st, m, t).map(|(a, b, n)| Seg { manual_only: n < 2, ..seg(t, a, b, "aprendida") });
                return l.or_else(|| cues.iter().find(|s| s.t == t).cloned()).filter(|s| valid(s, dur));
            }
            let use_sh = !manual && sh.is_some();
            let s = Seg {
                t,
                start: a.or(if use_sh { sh.map(|s| s.0) } else { f.map(|s| s.start) })?,
                end: b.or(if use_sh { sh.map(|s| s.1) } else { f.map(|s| s.end) })?,
                src: if manual { "manual".into() } else if use_sh { "temporada".into() } else { f.map_or("temporada".into(), |s| s.src.clone()) },
                manual_only: !manual && !use_sh && f.is_some_and(|s| s.manual_only),
            };
            (if manual { s.end > s.start && s.start >= 0.0 && s.end <= dur + 1.0 } else { valid(&s, dur) }).then_some(s)
        })
        .collect()
}
/// A abertura aparece 15 s antes, ou desde o começo com os controles abertos.
pub fn active(l: &[Seg], t: f64, controls: bool) -> Option<&Seg> {
    l.iter().find(|s| t >= (if s.t == 0 { if controls { 0.0 } else { (s.start - 15.0).max(0.0) } } else { s.start }) && t < s.end - 0.5)
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::store::temp;
    fn m(e: i64) -> Meta {
        Meta { kind: "episode".into(), id: format!("9{e}"), series_id: "77".into(), series_name: "Mar Aberto".into(), season: 1, episode: e, ..Default::default() }
    }
    #[test]
    fn manual_vence_e_vale_na_temporada() {
        let st = temp();
        let db = [seg(0, 60.0, 150.0, "introdb")];
        assert_eq!(effective(&st, &m(1), &db, &[], 1430.0)[0].end, 150.0);
        assert!(set_fix(&st, &m(1), 0, "start", 70.04, true) && !set_fix(&st, &m(1), 0, "end", 65.0, true));
        assert!(set_fix(&st, &m(1), 0, "end", 160.0, true));
        let e = effective(&st, &m(1), &db, &[], 1430.0);
        assert_eq!((e[0].start, e[0].end, e[0].src.as_str()), (70.0, 160.0, "manual"));
        assert_eq!(effective(&st, &m(2), &[], &[], 1430.0)[0].src, "temporada");
        assert_eq!(effective(&st, &m(2), &db, &[], 1430.0)[0].src, "introdb");
        clear_fix(&st, &m(1), 0);
        assert!(effective(&st, &m(2), &[], &[], 1430.0).is_empty());
    }
    #[test]
    fn aprende_confirma_e_apaga() {
        let st = temp();
        assert!(record_learned(&st, &m(1), 0, 10.0, 25.0, 1430.0).is_none());
        assert_eq!(record_learned(&st, &m(1), 0, 0.0, 92.04, 1430.0), Some((0.0, 92.0)));
        assert!(record_learned(&st, &m(1), 0, 0.0, 120.0, 1430.0).is_none(), "aprende uma vez só");
        let s = effective(&st, &m(5), &[], &[], 1430.0);
        assert!(s[0].end == 92.0 && s[0].manual_only && s[0].src == "aprendida");
        assert_eq!(effective(&st, &m(5), &[seg(0, 60.0, 150.0, "introdb")], &[], 1430.0)[0].src, "introdb");
        confirm_learned(&st, &m(5), &s[0]);
        assert!(!effective(&st, &m(6), &[], &[], 1430.0)[0].manual_only);
        clear_fix(&st, &m(6), 0);
        assert!(effective(&st, &m(6), &[], &[], 1430.0).is_empty());
        assert!(set_fix(&st, &m(1), 0, "end", 80.0, false));
        assert_eq!(effective(&st, &m(1), &[], &[], 1430.0)[0].start, 0.0);
    }
    #[test]
    fn abertura_pela_legenda() {
        let c = |a: f64, b: f64, t: &str| crate::subs::Cue { start: a, end: b, text: t.into(), align: 2, italic: false };
        let l: Vec<_> = (0..6).map(|i| c(30.0 + 12.0 * i as f64, 38.0 + 12.0 * i as f64, "♪ lá lá ♪")).chain([c(140.0, 142.0, "Oi")]).collect();
        let s = from_cues(&l, 1430.0);
        assert!(s.len() == 1 && s[0].start == 30.0 && s[0].end == 98.0 && s[0].manual_only);
        let l: Vec<_> = (0..5).map(|i| c(90.0 + 5.0 * i as f64, 93.0 + 5.0 * i as f64, "Fala (opa)")).collect();
        assert_eq!((from_cues(&l, 1430.0)[0].start, from_cues(&l, 1430.0)[0].end), (0.0, 89.5));
        assert!(is_music("[Opening Song]") && !is_music("Vamos [rápido]"));
    }
    #[test]
    fn janela_e_validade() {
        let l = [seg(0, 60.0, 150.0, "x"), seg(2, 1300.0, 1390.0, "x")];
        assert!(active(&l, 40.0, false).is_none() && active(&l, 40.0, true).is_some());
        assert_eq!(active(&l, 46.0, false).unwrap().t, 0);
        assert!(active(&l, 149.8, false).is_none());
        assert_eq!(active(&l, 1310.0, false).unwrap().t, 2);
        assert!(!valid(&seg(0, 0.0, 400.0, ""), 1430.0) && !valid(&seg(2, 1400.0, 1500.0, ""), 1430.0));
    }
    #[test]
    fn bancos_com_falha_parcial_e_cache() {
        let b = crate::net::fake(|p, _| {
            if p.contains("cinemeta") && p.contains("search=") {
                (200, r#"{"metas":[{"id":"tt9","name":"Mar Aberto","releaseInfo":"2020"}]}"#.into())
            } else if p.contains("introdb.app") {
                assert!(p.contains("imdb_id=tt9"));
                (200, r#"{"intro":{"start_ms":60000,"end_ms":150000}}"#.into())
            } else if p.contains("skipdb") {
                (503, "".into())
            } else if p.contains("theintrodb") {
                (200, r#"{"intro":[{"start_ms":1000,"end_ms":50000}],"credits":[{"start_ms":1350000,"end_ms":1430000}]}"#.into())
            } else {
                (200, "{}".into())
            }
        });
        let st = temp();
        let d = Db { st: st.clone(), net: Net::new(), ext: Some(b) };
        let s = d.fetch(&m(2), 1430.0);
        assert_eq!(s.iter().map(|s| (s.t, s.start, s.src.as_str())).collect::<Vec<_>>(), [(0, 60.0, "introdb"), (3, 1350.0, "theintrodb")]);
        let off = Db { ext: Some("http://127.0.0.1:1".into()), ..d };
        assert_eq!(off.fetch(&m(2), 1430.0), s);
        assert!(off.fetch(&m(3), 1430.0).is_empty());
    }
    #[test]
    fn numeracao_continua_nao_soma_temporadas_duas_vezes() {
        let counts = json!({"1":8,"2":22,"3":17});
        assert_eq!(absolute_number(&counts, 3, 79), 79);
        assert_eq!(absolute_number(&counts, 3, 2), 32);
    }
    #[test]
    fn creditos_iniciais_nao_avancam_episodio() {
        let st = temp();
        let db = vec![seg(0, 1.0, 106.0, "introdb"), seg(2, 1312.0, 1382.0, "introdb"), seg(3, 0.0, 180.89, "theintrodb")];
        let list = effective(&st, &m(79), &db, &[], 1417.0);
        assert_eq!(active(&list, 2.0, false).unwrap().t, 0);
        assert!(active(&list, 107.0, false).is_none());
        assert_eq!(active(&list, 1320.0, false).unwrap().t, 2);
        let end = seg(3, 1383.0, 1416.0, "outro");
        assert_eq!(pick(&[db, vec![end.clone()]], 1417.0).last(), Some(&end));
    }
    #[test]
    fn preferencias() {
        let st = temp();
        assert!(pref(&st, "autoNext") && !pref(&st, "autoIntro") && !pref(&st, "autoCredits"));
        set_pref(&st, "autoNext", false);
        assert!(!pref(&st, "autoNext"));
    }
}
