//! Sincronização com o MonsServer. Quem decide o conflito é a data de cada registro.
use crate::library::Meta;
use crate::net::Net;
use crate::library::leaving;
use crate::store::Store;
use crate::util::{J, b36, now_ms, rid};
use serde_json::{Value, json};
use std::sync::Mutex;

const KEY: &str = "monsserver_sync_v1";
const MAX_QUEUE: usize = 200;

pub fn configure(st: &Store, c: &Value) {
    if c.s("server_url").is_empty() || c.s("device_token").is_empty() {
        return;
    }
    st.update(KEY, |s| {
        fix(s);
        // Mudar de servidor zera o cursor; senão o novo servidor pularia o histórico.
        let u = url(&c.s("server_url"));
        if s.s("server_url") != u {
            s["last_revision"] = json!(0)
        }
        s["enabled"] = json!(true);
        s["server_url"] = json!(u);
        for k in ["device_token", "device_id", "device_name", "household_id"] {
            if !c.s(k).is_empty() {
                s[k] = json!(c.s(k))
            }
        }
        true
    })
}
fn url(u: &str) -> String {
    let u = u.trim().trim_end_matches('/');
    if u.is_empty() || u.starts_with("http://") || u.starts_with("https://") { u.into() } else { format!("https://{u}") }
}
fn fix(s: &mut Value) {
    if !s.is_object() {
        *s = json!({"enabled": true, "server_url": "", "device_token": "", "device_id": "", "device_name": "LG webOS TV", "household_id": "", "last_revision": 0, "last_sync_ms": 0, "last_error": ""})
    }
    for k in ["pending_events", "pending_lists"] {
        if !s[k].is_array() {
            s[k] = json!([])
        }
    }
}
fn cap(s: &mut Value) {
    for k in ["pending_events", "pending_lists"] {
        if let Some(a) = s[k].as_array_mut()
            && a.len() > MAX_QUEUE
        {
            a.drain(..a.len() - MAX_QUEUE);
        }
    }
}
pub fn ready(st: &Store) -> bool {
    st.get(KEY).is_some_and(|s| s.get("enabled") != Some(&json!(false)) && !s.s("server_url").is_empty() && !s.s("device_token").is_empty())
}
pub fn pending(st: &Store) -> bool {
    ready(st) && st.get(KEY).is_some_and(|s| !s.list("pending_events").is_empty() || !s.list("pending_lists").is_empty())
}
pub fn status(st: &Store) -> String {
    let Some(s) = st.get(KEY).filter(|_| ready(st)) else { return "Não configurado".into() };
    if !s.s("last_error").is_empty() {
        return format!("Falha: {}", s.s("last_error"));
    }
    let t = s.n("last_sync_ms") as i64;
    if t == 0 { "Aguardando".into() } else { format!("Sincronizado às {}", crate::util::hm(t / 1000)) }
}

pub fn merge(st: &Store, progress: &[Value], lists: &[Value]) {
    if !progress.is_empty() {
        let mut gone = vec![];
        st.update("vod_progress", |v| {
            if !v.is_object() {
                *v = json!({})
            }
            let all = v.as_object_mut().unwrap();
            let mut changed = false;
            for r in progress {
                changed |= merge_one(all, r, &mut gone)
            }
            changed
        });
        if !gone.is_empty() {
            crate::library::remember(st, gone)
        }
    }
    if !lists.is_empty() {
        st.update("vod_watchlist", |v| {
            let mut l = v.as_array().cloned().unwrap_or_default();
            let mut changed = false;
            for r in lists {
                let mt = r.s("media_type");
                if r.s("list_type") != "my_list" || r.s("xtream_id").is_empty() || mt != "movie" && mt != "series" {
                    continue;
                }
                let k = format!("{mt}:{}", r.s("xtream_id"));
                let i = l.iter().position(|e| e.s("key") == k);
                if i.is_some_and(|i| l[i].n("ts") > r.n("updated_at")) {
                    continue;
                }
                let old = i.map(|i| l.remove(i));
                changed |= old.is_some();
                if r.n("deleted") != 0.0 {
                    continue;
                }
                let mut e = old.unwrap_or(json!({"key": k, "__type": mt}));
                e["ts"] = json!(r.n("updated_at"));
                if !r.s("title").is_empty() {
                    e["name"] = json!(r.s("title"))
                }
                let (a, b) = if mt == "series" { ("series_id", "cover") } else { ("stream_id", "stream_icon") };
                e[a] = json!(r.s("xtream_id"));
                if !r.s("poster").is_empty() {
                    e[b] = json!(r.s("poster"))
                }
                l.insert(0, e);
                changed = true
            }
            *v = json!(l);
            changed
        })
    }
}
/// `gone`: o que dá lugar a outro episódio ou terminou, para o histórico desta TV.
fn merge_one(all: &mut serde_json::Map<String, Value>, r: &Value, gone: &mut Vec<(String, String, Value)>) -> bool {
    let ep = r.s("media_type") == "episode";
    let id = if ep { r.s("episode_id") } else { r.s("xtream_id") };
    if id.is_empty() || r.s("title").trim().to_lowercase().starts_with("canal ao vivo") {
        return false;
    }
    let key = format!("{}:{id}", if ep { "e" } else { "m" });
    let ts = r.n("updated_at");
    let old = all.get(&key).cloned().unwrap_or(Value::Null);
    if old.n("ts") > ts {
        return false;
    }
    let sid = if ep { r.s("series_id") } else { String::new() };
    let same = |e: &Value| !sid.is_empty() && e.s("type") == "episode" && e.s("series_id") == sid;
    // Outro episódio da mesma série visto depois aqui também vence uma resposta antiga.
    if all.iter().any(|(k, e)| *k != key && same(e) && e.n("ts") > ts) {
        return false;
    }
    let icon = Some(old.s("icon")).filter(|i| !i.is_empty()).or_else(|| all.values().filter(|e| same(e)).map(|e| e.s("icon")).find(|i| !i.is_empty())).unwrap_or_default();
    let finished = r.on("completed");
    if finished && ep {
        gone.extend(leaving(&json!({"type": "episode", "series_id": sid, "id": id, "dur": r.n("duration_sec"), "ts": ts, "season": r.n("season"), "episode": r.n("episode")}), true))
    }
    if finished || matches!(r.s("manual_override").as_str(), "restart" | "unwatched") {
        let mut ch = all.remove(&key).is_some();
        if finished && ep && !r.s("next_episode_id").is_empty() {
            let nid = r.s("next_episode_id");
            let nk = format!("e:{nid}");
            all.iter().filter(|(k, e)| **k != nk && same(e)).for_each(|(_, e)| gone.extend(leaving(e, false)));
            all.retain(|k, e| *k == nk || !same(e));
            if all.get(&nk).is_none_or(|e| e.n("ts") < ts) {
                let nz = |a: f64, b: f64| if a > 0.0 { a } else { b };
                all.insert(nk.clone(), json!({"key": nk, "type": "episode", "id": nid, "ext": ext(r, &old), "name": r.s("title"), "series_name": r.s("title"), "icon": icon, "series_id": sid, "season": nz(r.n("next_season"), r.n("season").max(1.0)), "episode": nz(r.n("next_episode"), r.n("episode") + 1.0), "pos": 0, "upNext": true, "dur": r.n("duration_sec"), "ts": ts}));
                ch = true
            }
        }
        return ch;
    }
    if r.n("position_sec") <= 5.0 {
        return false;
    }
    all.iter().filter(|(k, e)| **k != key && same(e)).for_each(|(_, e)| gone.extend(leaving(e, false)));
    all.retain(|k, e| *k == key || !same(e));
    let or = |a: String, k: &str| if a.is_empty() { old.s(k) } else { a };
    let dur = if r.n("duration_sec") > 0.0 { r.n("duration_sec") } else { old.n("dur") };
    let mut e = json!({"key": key, "type": if ep { "episode" } else { "movie" }, "id": id, "ext": ext(r, &old), "name": or(r.s("title"), "name"), "icon": icon, "pos": r.n("position_sec"), "dur": dur, "ts": if ts > 0.0 { ts } else { now_ms() as f64 }});
    if ep {
        e["series_name"] = json!(or(r.s("title"), "series_name"));
        e["series_id"] = json!(sid);
        e["season"] = json!(r.n("season"));
        e["episode"] = json!(r.n("episode"))
    }
    all.insert(key, e);
    true
}
fn ext(r: &Value, old: &Value) -> String {
    [r.s("extension"), old.s("ext")].into_iter().find(|x| !x.is_empty()).unwrap_or("mp4".into())
}

#[derive(Default)]
struct Pace {
    key: String,
    at: i64,
    pos: f64,
    fails: u32,
    retry: i64,
}
pub struct Sync {
    session: String,
    p: Mutex<Pace>,
    busy: Mutex<()>,
}
impl Default for Sync {
    fn default() -> Self {
        Sync { session: format!("lg_{}{}", b36(now_ms() as u64), rid()), p: Default::default(), busy: Default::default() }
    }
}
impl Sync {
    /// Coloca a posição na fila. Devolve se vale a pena sincronizar agora.
    pub fn record(&self, st: &Store, m: &Meta, pos: f64, dur: f64, finished: bool, now_: bool, next: Option<&Meta>) -> bool {
        if !ready(st) || m.id.is_empty() || m.kind == "live" || !finished && pos <= 0.0 {
            return false;
        }
        let ck = if m.is_ep() { format!("episode:{}:{}", if m.series_id.is_empty() { "0" } else { &m.series_id }, m.id) } else { format!("movie:{}", m.id) };
        let t = now_ms();
        {
            let mut p = self.p.lock().unwrap();
            if !now_ && !finished && p.key == ck && (t - p.at < 30_000 || (pos - p.pos).abs() < 3.0) {
                return false;
            }
            (p.key, p.at, p.pos) = (ck.clone(), t, pos)
        }
        let e = |b: bool, s: &str| if b { s.to_string() } else { String::new() };
        let ev = json!({"event_id": format!("lg_{}_{}", b36(t as u64), rid()), "session_id": self.session, "content_key": ck, "media_type": if m.is_ep() { "episode" } else { "movie" },
            "xtream_id": e(!m.is_ep(), &m.id), "series_id": e(m.is_ep(), &m.series_id), "episode_id": e(m.is_ep(), &m.id), "extension": m.ext, "title": if m.series_name.is_empty() { &m.name } else { &m.series_name },
            "season": m.season, "episode": m.episode, "next_episode_id": next.map(|n| n.id.clone()).unwrap_or_default(), "next_season": next.map_or(0, |n| n.season), "next_episode": next.map_or(0, |n| n.episode),
            "position_sec": pos.max(0.0), "duration_sec": dur.max(0.0), "completed": finished || dur > 60.0 && pos / dur >= 0.9, "manual_override": "none", "updated_at": t});
        st.update(KEY, |s| {
            fix(s);
            let q = s["pending_events"].as_array_mut().unwrap();
            q.retain(|x| x.s("content_key") != ck);
            q.push(ev);
            cap(s);
            true
        });
        true
    }
    pub fn record_list(&self, st: &Store, i: &crate::catalog::Item, added: bool) {
        if ready(st) {
            st.update(KEY, |s| {
                fix(s);
                s["pending_lists"].as_array_mut().unwrap().push(json!({"list_type": "my_list", "media_type": i.kind.tag(), "xtream_id": i.id, "title": i.name, "poster": i.icon, "deleted": !added as i32, "updated_at": now_ms()}));
                cap(s);
                true
            })
        }
    }
    /// Envia a fila e baixa novidades. Roda fora da thread de desenho. true = dados locais mudaram.
    pub fn run(&self, st: &Store, net: &Net, force: bool) -> bool {
        let Ok(_one) = self.busy.try_lock() else { return false };
        if !ready(st) || !force && now_ms() < self.p.lock().unwrap().retry {
            return false;
        }
        let (r, changed) = self.go(st, net);
        let mut p = self.p.lock().unwrap();
        if r.is_err() {
            p.fails = (p.fails + 1).min(6);
            p.retry = now_ms() + (15_000i64 << (p.fails - 1)).min(300_000)
        } else {
            (p.fails, p.retry) = (0, 0)
        }
        st.update(KEY, |s| {
            fix(s);
            s["last_error"] = json!(r.as_ref().err().cloned().unwrap_or_default());
            if r.is_ok() {
                s["last_sync_ms"] = json!(now_ms())
            }
            true
        });
        changed
    }
    fn go(&self, st: &Store, net: &Net) -> (Result<(), String>, bool) {
        let s = st.get(KEY).unwrap_or_default();
        let (base, auth) = (url(&s.s("server_url")), format!("Bearer {}", s.s("device_token")));
        let h = [("Accept", "application/json"), ("Authorization", auth.as_str())];
        let call = |m: &str, p: &str, b: Option<&Value>| match net.call(m, &format!("{base}{p}"), &h, b, 9) {
            Ok((c, v)) if (200..300).contains(&c) => Ok(v),
            Ok((c, _)) => Err(format!("o servidor respondeu com erro {c}")),
            Err(e) => Err(e.to_string()),
        };
        let mut push = Ok(());
        let (ev, li): (Vec<Value>, Vec<Value>) = (s.list("pending_events").iter().take(100).cloned().collect(), s.list("pending_lists").iter().take(100).cloned().collect());
        if !ev.is_empty() || !li.is_empty() {
            match call("POST", "/v1/sync/push", Some(&json!({"events": ev, "list_changes": li}))) {
                Ok(_) => st.update(KEY, |s| {
                    fix(s);
                    s["pending_events"].as_array_mut().unwrap().retain(|e| !ev.iter().any(|x| x["event_id"] == e["event_id"]));
                    s["pending_lists"].as_array_mut().unwrap().retain(|e| !li.contains(e));
                    true
                }),
                Err(e) => push = Err(e),
            }
        }
        let mut changed = false;
        loop {
            let s = st.get(KEY).unwrap_or_default();
            let since = if s.on("library_v2") { s.n("last_revision") } else { 0.0 };
            let v = match call("GET", &format!("/v1/sync/pull?since={since}&limit=200"), None) {
                Ok(v) => v,
                Err(e) => return (Err(e), changed),
            };
            if !v["progress"].is_array() || !v["lists"].is_array() || v.get("server_revision").is_none() {
                return (Err("resposta inválida".into()), changed);
            }
            let more = v.on("has_more");
            let mut cur = v.n("server_revision");
            if more {
                for k in ["progress", "lists"] {
                    if v.list(k).len() >= 200 {
                        cur = cur.min(v.list(k).last().unwrap().n("revision"))
                    }
                }
                if cur <= since {
                    return (Err("resposta inválida".into()), changed);
                }
            }
            merge(st, v.list("progress"), v.list("lists"));
            changed |= !v.list("progress").is_empty() || !v.list("lists").is_empty();
            st.update(KEY, |s| {
                s["library_v2"] = json!(true);
                s["last_revision"] = json!(cur);
                true
            });
            if !more {
                return (push, changed);
            }
        }
    }
}

#[cfg(test)]
mod t {
    use super::*;
    use crate::store::temp;
    use std::sync::Arc;
    fn m() -> Meta {
        Meta { kind: "episode".into(), id: "902".into(), series_id: "77".into(), series_name: "Mar".into(), season: 9, episode: 2, ext: "mkv".into(), ..Default::default() }
    }
    #[test]
    fn resposta_antiga_nao_apaga() {
        let st = temp();
        crate::library::save_progress(&st, &m(), 525.0, 1430.0, false, None);
        let old = now_ms() - 60_000;
        let r = |id: &str, pos: i32, ts: i64, done: i32| json!({"media_type":"episode","episode_id":id,"series_id":"77","title":"Mar","season":9,"episode":2,"position_sec":pos,"duration_sec":1430,"updated_at":ts,"completed":done,"next_episode_id":"903"});
        merge(&st, &[r("902", 30, old, 0), r("902", 0, old, 1), r("901", 900, old, 0), json!({"media_type":"episode","episode_id":"902","series_id":"77","manual_override":"restart","updated_at":old})], &[]);
        assert_eq!(crate::library::progress(&st, "e:902").unwrap().n("pos"), 525.0);
        assert_eq!(st.get("vod_progress").unwrap().as_object().unwrap().len(), 1);
        merge(&st, &[r("902", 0, now_ms() + 5, 1)], &[]);
        let p = crate::library::progress(&st, "e:903").unwrap();
        assert!(p.on("upNext") && st.get("vod_progress").unwrap().get("e:902").is_none() && crate::library::progress(&st, "e:902").unwrap().on("seen") && p.s("ext") == "mkv");
    }
    #[test]
    fn listas() {
        let st = temp();
        let r = |d: i32, ts: i64| json!({"list_type":"my_list","media_type":"series","xtream_id":"5","title":"Loki","poster":"p","deleted":d,"updated_at":ts});
        merge(&st, &[], &[r(0, 10)]);
        assert_eq!(crate::library::watchlist(&st)[0].icon, "p");
        merge(&st, &[], &[r(1, 9)]);
        assert_eq!(crate::library::watchlist(&st).len(), 1);
        merge(&st, &[], &[r(1, 11)]);
        assert!(crate::library::watchlist(&st).is_empty());
    }
    #[test]
    fn fila_paginas_e_falha() {
        let st = temp();
        let s = Sync::default();
        assert!(!s.record(&st, &m(), 50.0, 100.0, false, true, None));
        let seen: Arc<Mutex<Vec<String>>> = Default::default();
        let sn = seen.clone();
        let b = crate::net::fake(move |p, body| {
            sn.lock().unwrap().push(p.into());
            if p.ends_with("push") {
                return if body.contains("\"position_sec\":50") { (500, "{}".into()) } else { (200, "{}".into()) };
            }
            let row = |rev: i64| json!({"media_type":"movie","xtream_id":rev.to_string(),"title":"F","position_sec":99,"duration_sec":1000,"updated_at":rev,"revision":rev});
            if p.contains("since=0&") {
                (200, json!({"progress":(1..=200).map(row).collect::<Vec<_>>(),"lists":[],"server_revision":999,"has_more":true}).to_string())
            } else {
                (200, json!({"progress":[row(201)],"lists":[],"server_revision":201,"has_more":false}).to_string())
            }
        });
        configure(&st, &json!({"server_url": b, "device_token": "tk"}));
        assert!(s.record(&st, &m(), 50.0, 100.0, false, false, None));
        assert!(!s.record(&st, &m(), 52.0, 100.0, false, false, None), "ritmo de 30 s");
        let n = Net::new();
        assert!(s.run(&st, &n, true));
        let k = st.get(KEY).unwrap();
        assert_eq!((k.list("pending_events").len(), k.n("last_revision"), k.s("last_error").contains("500")), (1, 201.0, true));
        assert!(seen.lock().unwrap().iter().any(|p| p.contains("since=200&")));
        assert!(!s.run(&st, &n, false), "espera antes de tentar de novo");
        assert!(s.record(&st, &m(), 60.0, 100.0, false, true, None));
        s.run(&st, &n, true);
        let k = st.get(KEY).unwrap();
        assert!(k.list("pending_events").is_empty() && k.s("last_error").is_empty());
    }
}
