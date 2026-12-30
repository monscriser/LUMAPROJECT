//! Dados do usuário e caches. As chaves e formatos são os do localStorage da versão web.
//! Leitura sai da memória; gravação é atômica e acontece em outra thread.
use crate::util::now_ms;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

enum Msg {
    Put(String, Option<Arc<Value>>),
    Flush(Sender<bool>),
}
struct Inner {
    dir: PathBuf,
    cache: PathBuf,
    mem: Mutex<HashMap<String, Arc<Value>>>,
    tx: Mutex<Sender<Msg>>,
}
#[derive(Clone)]
pub struct Store(Arc<Inner>);

fn fname(key: &str) -> String {
    let mut o = String::new();
    for b in key.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' { o.push(b as char) } else { o.push_str(&format!("%{b:02x}")) }
    }
    if o.len() > 180 {
        o = format!("{}~{}", &o[..150], crate::util::djb2(key));
    }
    o
}
fn key_of(name: &str) -> Option<String> {
    let s = name.strip_suffix(".json")?;
    let (b, mut o, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] == b'%' {
            o.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3
        } else {
            o.push(b[i]);
            i += 1
        }
    }
    String::from_utf8(o).ok()
}
/// Grava em arquivo temporário e só então troca: queda de energia nunca deixa meio arquivo.
pub fn write_atomic(path: &Path, data: &[u8], sync: bool) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", crate::util::rid()));
    let r = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        if sync {
            f.sync_all()?;
        }
        drop(f);
        fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r
}
/// 21.0 vira 21, como o JavaScript gravava: o MonsLuma só aceita temporada, episódio e data inteiros.
/// Diz se mudou algo.
fn whole(v: &mut Value) -> bool {
    match v {
        Value::Number(n) if n.is_f64() => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 9e15 => {
                *v = json!(f as i64);
                true
            }
            _ => false,
        },
        Value::Array(l) => l.iter_mut().fold(false, |c, x| whole(x) | c),
        Value::Object(m) => m.values_mut().fold(false, |c, x| whole(x) | c),
        _ => false,
    }
}
fn private(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
}

fn writer(dir: PathBuf, rx: Receiver<Msg>) {
    let mut ok = true;
    while let Ok(first) = rx.recv() {
        // Junta gravações repetidas da mesma chave (o progresso é salvo com frequência).
        let (mut todo, mut acks) = (HashMap::new(), vec![]);
        for m in std::iter::once(first).chain(rx.try_iter()) {
            match m {
                Msg::Put(k, v) => drop(todo.insert(k, v)),
                Msg::Flush(t) => acks.push(t),
            }
        }
        for (k, v) in todo {
            let p = dir.join(fname(&k) + ".json");
            let r = match v {
                Some(v) => serde_json::to_vec(&*v).map_err(std::io::Error::other).and_then(|b| write_atomic(&p, &b, true)),
                None => fs::remove_file(&p).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }),
            };
            if let Err(e) = r {
                ok = false;
                eprintln!("[dados] falha ao gravar {k}: {:?}", e.kind());
            }
        }
        for t in acks {
            let _ = t.send(ok);
            ok = true;
        }
    }
}

impl Store {
    pub fn open(root: &Path) -> std::io::Result<Store> {
        let (dir, cache) = (root.join("dados"), root.join("cache"));
        fs::create_dir_all(&dir)?;
        fs::create_dir_all(&cache)?;
        private(root);
        let (mut mem, mut fixed) = (HashMap::new(), vec![]);
        for e in fs::read_dir(&dir)?.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.contains(".tmp") {
                let _ = fs::remove_file(e.path());
                continue;
            }
            let Some(k) = key_of(&name) else { continue };
            match fs::read(e.path()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
                Some(mut v) => {
                    let c = whole(&mut v);
                    let v = Arc::new(v);
                    if c {
                        fixed.push(Msg::Put(k.clone(), Some(v.clone())))
                    }
                    mem.insert(k, v);
                }
                // Guarda o arquivo ilegível de lado em vez de apagar.
                None => drop(fs::rename(e.path(), e.path().with_extension("corrompido"))),
            }
        }
        let (tx, rx) = channel();
        fixed.into_iter().for_each(|m| drop(tx.send(m)));
        let d = dir.clone();
        std::thread::Builder::new().name("dados".into()).spawn(move || writer(d, rx))?;
        Ok(Store(Arc::new(Inner { dir, cache, mem: Mutex::new(mem), tx: Mutex::new(tx) })))
    }
    pub fn dir(&self) -> &Path {
        &self.0.dir
    }
    pub fn cache_dir(&self) -> &Path {
        &self.0.cache
    }
    fn send(&self, m: Msg) {
        let _ = self.0.tx.lock().unwrap().send(m);
    }
    pub fn get(&self, k: &str) -> Option<Arc<Value>> {
        self.0.mem.lock().unwrap().get(k).cloned()
    }
    pub fn text(&self, k: &str) -> String {
        self.get(k).map(|v| crate::util::text(&v)).unwrap_or_default()
    }
    pub fn set(&self, k: &str, v: Value) {
        self.update(k, |x| {
            *x = v;
            true
        });
    }
    pub fn remove(&self, k: &str) {
        let mut m = self.0.mem.lock().unwrap();
        if m.remove(k).is_some() {
            self.send(Msg::Put(k.into(), None));
        }
    }
    /// Lê, altera e grava sem que outra thread entre no meio. Devolva false para não gravar.
    pub fn update(&self, k: &str, f: impl FnOnce(&mut Value) -> bool) {
        let mut m = self.0.mem.lock().unwrap();
        let mut v = m.get(k).map(|v| (**v).clone()).unwrap_or(Value::Null);
        if f(&mut v) {
            whole(&mut v);
            let v = Arc::new(v);
            m.insert(k.into(), v.clone());
            self.send(Msg::Put(k.into(), Some(v)));
        }
    }
    pub fn keys(&self) -> Vec<String> {
        self.0.mem.lock().unwrap().keys().cloned().collect()
    }
    /// Espera tudo chegar ao disco. Usado ao suspender e ao sair.
    pub fn flush(&self) -> bool {
        let (t, r) = channel();
        self.send(Msg::Flush(t));
        r.recv_timeout(Duration::from_secs(3)).unwrap_or(false)
    }

    // ---- cache em disco (sempre fora da thread de desenho) ----
    fn cpath(&self, k: &str) -> PathBuf {
        self.0.cache.join(fname(k) + ".json")
    }
    /// (idade em ms, conteúdo)
    pub fn cache_any(&self, k: &str) -> Option<(i64, Vec<u8>)> {
        let b = fs::read(self.cpath(k)).ok()?;
        let nl = b.iter().take(24).position(|c| *c == b'\n')?;
        let ts: i64 = std::str::from_utf8(&b[..nl]).ok()?.parse().ok()?;
        Some((now_ms() - ts, b[nl + 1..].to_vec()))
    }
    pub fn cache_get(&self, k: &str, ttl_ms: i64) -> Option<Vec<u8>> {
        self.cache_any(k).filter(|(age, _)| (0..=ttl_ms).contains(age)).map(|x| x.1)
    }
    pub fn cache_put(&self, k: &str, data: &[u8]) {
        let mut b = format!("{}\n", now_ms()).into_bytes();
        b.extend_from_slice(data);
        let _ = write_atomic(&self.cpath(k), &b, false);
    }
    pub fn cache_drop(&self, prefix: &str) -> usize {
        let p = fname(prefix);
        let mut n = 0;
        for e in fs::read_dir(&self.0.cache).into_iter().flatten().flatten() {
            if e.path().is_file() && e.file_name().to_string_lossy().starts_with(&p) && fs::remove_file(e.path()).is_ok() {
                n += 1
            }
        }
        n
    }
    /// Remove o mais antigo até caber em `max` bytes.
    pub fn sweep(dir: &Path, max: u64) {
        let mut l: Vec<_> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).map(|m| (m.modified().ok(), m.len(), e.path())))
            .collect();
        let mut total: u64 = l.iter().map(|x| x.1).sum();
        l.sort();
        for (_, n, p) in l {
            if total <= max {
                break;
            }
            if fs::remove_file(p).is_ok() {
                total -= n
            }
        }
    }
    pub fn cache_bytes(&self) -> u64 {
        fn walk(d: &Path) -> u64 {
            fs::read_dir(d).into_iter().flatten().flatten().map(|e| if e.path().is_dir() { walk(&e.path()) } else { e.metadata().map(|m| m.len()).unwrap_or(0) }).sum()
        }
        walk(&self.0.cache)
    }

    // ---- migração da versão web ----
    /// Importa {"formato":"lgiptv-export","itens":{chave:texto}}. Faz cópia completa antes.
    pub fn import(&self, src: &[u8]) -> Result<usize, String> {
        let v: Value = serde_json::from_slice(src).map_err(|_| "O arquivo de importação não é um JSON válido.")?;
        let items = v.get("itens").and_then(|x| x.as_object()).filter(|_| v["formato"] == "lgiptv-export").ok_or("Este arquivo não foi gerado pelo exportador do LGIPTV.")?;
        let mut good = vec![];
        for (k, raw) in items {
            if !portable(k) {
                continue;
            }
            let Some(raw) = raw.as_str() else { return Err(format!("Valor inválido em {k}.")) };
            let val = if raw_key(k) {
                Value::String(raw.into())
            } else {
                serde_json::from_str(raw).map_err(|_| format!("Valor inválido em {k}."))?
            };
            good.push((k.clone(), val));
        }
        if good.is_empty() {
            return Err("O arquivo não tem dados do LGIPTV.".into());
        }
        let back = json!({"ts": now_ms(), "itens": self.0.mem.lock().unwrap().iter().map(|(k, v)| (k.clone(), (**v).clone())).collect::<serde_json::Map<_, _>>()});
        write_atomic(&self.0.dir.join("antes-da-importacao.bak"), back.to_string().as_bytes(), true).map_err(|_| "Não foi possível criar a cópia de segurança; nada foi alterado.")?;
        let n = good.len();
        for (k, v) in good {
            self.set(&k, v);
        }
        if self.flush() { Ok(n) } else { Err("Falha ao gravar. A cópia anterior foi mantida.".into()) }
    }
    pub fn undo_import(&self) -> Result<(), String> {
        let p = self.0.dir.join("antes-da-importacao.bak");
        let v: Value = fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or("Não há importação para desfazer.")?;
        let old = v["itens"].as_object().cloned().unwrap_or_default();
        for k in self.keys() {
            if !old.contains_key(&k) {
                self.remove(&k)
            }
        }
        for (k, v) in old {
            self.set(&k, v)
        }
        if !self.flush() {
            return Err("Falha ao gravar.".into());
        }
        let _ = fs::rename(&p, p.with_extension("usado"));
        Ok(())
    }
    pub fn can_undo(&self) -> bool {
        self.0.dir.join("antes-da-importacao.bak").exists()
    }
}

/// Chaves que a versão web grava como texto puro, sem JSON.
pub fn raw_key(k: &str) -> bool {
    k.starts_with("os_") || matches!(k, "vod_subs_pref" | "vod_audio_pref" | "iptv_default_player" | "iptv_last_player" | "iptv_live_engine_hint" | "iptv_pip_mode" | "iptv_ui_scale" | "iptv_multiview_tiles")
}
/// O que migra. Caches e o estado temporário de reprodução ficam de fora.
pub fn portable(k: &str) -> bool {
    raw_key(k)
        || matches!(
            k,
            "iptv_profiles" | "iptv_active_profile" | "iptv_active_resolved_url" | "iptv_source_type" | "iptv_custom_config" | "iptv_m3u_config" | "iptv_custom_epg_url" | "iptv_custom_epg_match" | "vod_progress" | "vod_watchlist" | "iptv_favourites" | "iptv_fav_groups" | "session_pt" | "skip_prefs_v1" | "skip_fix_v1" | "vod_track_prefs" | "monsserver_sync_v1" | "catchup_favs" | "catchup_pins" | "iptv_sub_style"
        )
        || ["iptv_fav_cats_", "iptv_hidden_cats_", "vod_covers_v1_"].iter().any(|p| k.starts_with(p))
}

#[cfg(test)]
pub fn temp() -> Store {
    Store::open(&std::env::temp_dir().join(format!("lgiptv-t-{}-{}", std::process::id(), crate::util::rid()))).unwrap()
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn grava_e_reabre() {
        let s = temp();
        s.set("vod_covers_v1_xt:ab", json!({"a": 1}));
        for i in 0..200 {
            s.set("x", json!(i));
        }
        assert!(s.flush());
        let root = s.dir().parent().unwrap().to_owned();
        let b = Store::open(&root).unwrap();
        assert_eq!(*b.get("vod_covers_v1_xt:ab").unwrap(), json!({"a": 1}));
        assert_eq!(b.text("x"), "199");
        fs::write(root.join("dados/ruim.json"), b"{meio").unwrap();
        let c = Store::open(&root).unwrap();
        assert!(c.get("ruim").is_none() && root.join("dados/ruim.corrompido").exists());
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn cache_expira() {
        let s = temp();
        s.cache_put("vod_content_xt:1", b"[1]");
        assert_eq!(s.cache_get("vod_content_xt:1", 1000).unwrap(), b"[1]");
        assert!(s.cache_get("vod_content_xt:1", -1).is_none());
        assert_eq!(s.cache_drop("vod_content_"), 1);
    }
    #[test]
    fn numero_inteiro_sem_casa_decimal() {
        let st = temp();
        st.set("a", json!({"e:1": {"episode": 21.0, "pos": 1.5, "l": [2.0]}}));
        assert_eq!(st.get("a").unwrap().to_string(), r#"{"e:1":{"episode":21,"l":[2],"pos":1.5}}"#);
        assert!(st.flush());
        // Conserta ao abrir o que uma versão anterior gravou.
        let f = st.dir().join("b.json");
        fs::write(&f, r#"{"ts":1798640343973.0}"#).unwrap();
        let st = Store::open(st.dir().parent().unwrap()).unwrap();
        assert!(st.flush());
        assert_eq!(fs::read_to_string(&f).unwrap(), r#"{"ts":1798640343973}"#);
    }
    #[test]
    fn importa_e_desfaz() {
        let s = temp();
        s.set("vod_watchlist", json!(["antigo"]));
        let f = json!({"formato":"lgiptv-export","itens":{"vod_progress":"{\"m:1\":{\"pos\":9}}","os_username":"123","iptv_epg_v2:x":"lixo","vod_watchlist":"[]"}});
        assert_eq!(s.import(f.to_string().as_bytes()), Ok(3));
        assert_eq!(*s.get("os_username").unwrap(), json!("123"));
        assert!(s.get("iptv_epg_v2:x").is_none());
        s.undo_import().unwrap();
        assert!(s.get("vod_progress").is_none());
        assert_eq!(*s.get("vod_watchlist").unwrap(), json!(["antigo"]));
        assert!(s.undo_import().is_err());
        assert!(s.import(b"{}").is_err());
        let bad = json!({"formato":"lgiptv-export","itens":{"vod_progress":"{","vod_watchlist":"[1]"}});
        assert!(s.import(bad.to_string().as_bytes()).is_err());
        assert_eq!(*s.get("vod_watchlist").unwrap(), json!(["antigo"]));
    }
}
