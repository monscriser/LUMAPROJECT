//! Roda na TV, como administrador, sobre uma CÓPIA do armazenamento do app web.
//! uso: importador <pasta leveldb copiada> <pasta do app web> <importar.json de saída> [sem-servidor]
//! Só imprime nomes e quantidades. Nunca valores.
#[cfg(feature = "webos")]
#[path = "../webos_compat.rs"]
mod webos_compat;

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

type Db = BTreeMap<Vec<u8>, (u64, Option<Vec<u8>>)>;
fn var(b: &[u8], p: &mut usize) -> Option<usize> {
    let (mut v, mut s) = (0u64, 0);
    loop {
        let c = *b.get(*p)?;
        *p += 1;
        v |= ((c & 127) as u64) << s;
        if c < 128 {
            return Some(v as usize);
        }
        s += 7;
        if s > 63 {
            return None;
        }
    }
}
fn snappy(b: &[u8]) -> Option<Vec<u8>> {
    let mut p = 0;
    let n = var(b, &mut p)?;
    let mut o: Vec<u8> = Vec::with_capacity(n.min(1 << 26));
    let le = |p: usize, k: usize| -> Option<usize> { Some(b.get(p..p + k)?.iter().rev().fold(0, |a, x| a << 8 | *x as usize)) };
    while p < b.len() {
        let t = b[p] as usize;
        p += 1;
        let (len, off) = match t & 3 {
            0 => {
                let mut l = t >> 2;
                if l >= 60 {
                    let k = l - 59;
                    l = le(p, k)?;
                    p += k
                }
                o.extend(b.get(p..p + l + 1)?);
                p += l + 1;
                continue;
            }
            1 => (4 + (t >> 2 & 7), { p += 1; (t >> 5) << 8 | le(p - 1, 1)? }),
            2 => (1 + (t >> 2), { p += 2; le(p - 2, 2)? }),
            _ => (1 + (t >> 2), { p += 4; le(p - 4, 4)? }),
        };
        let from = o.len().checked_sub(off).filter(|_| off > 0)?;
        for i in 0..len {
            o.push(o[from + i])
        }
    }
    (o.len() == n).then_some(o)
}
fn block(f: &[u8], off: usize, n: usize) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
    let raw = f.get(off..off + n)?;
    let d = match f.get(off + n)? {
        0 => raw.to_vec(),
        1 => snappy(raw)?,
        _ => return None,
    };
    let r = u32::from_le_bytes(d.get(d.len().checked_sub(4)?..)?.try_into().ok()?) as usize;
    let end = d.len().checked_sub(4 + 4 * r)?;
    let (mut p, mut key, mut out) = (0, vec![], vec![]);
    while p < end {
        let (s, u, v) = (var(&d, &mut p)?, var(&d, &mut p)?, var(&d, &mut p)?);
        key.truncate(s);
        key.extend(d.get(p..p + u)?);
        out.push((key.clone(), d.get(p + u..p + u + v)?.to_vec()));
        p += u + v
    }
    Some(out)
}
fn put(db: &mut Db, k: &[u8], seq: u64, v: Option<Vec<u8>>) {
    if db.get(k).is_none_or(|x| x.0 <= seq) {
        db.insert(k.to_vec(), (seq, v));
    }
}
fn table(f: &[u8], db: &mut Db) -> Option<()> {
    let foot = f.get(f.len().checked_sub(48)?..)?;
    let mut p = 0;
    var(foot, &mut p)?;
    var(foot, &mut p)?;
    let (io, il) = (var(foot, &mut p)?, var(foot, &mut p)?);
    for (_, h) in block(f, io, il)? {
        let mut p = 0;
        let (o, n) = (var(&h, &mut p)?, var(&h, &mut p)?);
        for (k, v) in block(f, o, n)? {
            let (u, t) = k.split_at(k.len().checked_sub(8)?);
            let t = u64::from_le_bytes(t.try_into().ok()?);
            put(db, u, t >> 8, (t & 255 == 1).then_some(v))
        }
    }
    Some(())
}
fn batch(b: &[u8], db: &mut Db) -> Option<()> {
    let mut seq = u64::from_le_bytes(b.get(..8)?.try_into().ok()?);
    let mut p = 12;
    while p < b.len() {
        let t = b[p];
        p += 1;
        let n = var(b, &mut p)?;
        let k = b.get(p..p + n)?.to_vec();
        p += n;
        let v = if t == 1 {
            let n = var(b, &mut p)?;
            p += n;
            Some(b.get(p - n..p)?.to_vec())
        } else {
            None
        };
        put(db, &k, seq, v);
        seq += 1
    }
    Some(())
}
fn log(f: &[u8], db: &mut Db) {
    let mut acc = vec![];
    for bl in f.chunks(32768) {
        let mut p = 0;
        while p + 7 <= bl.len() {
            let (n, t) = (u16::from_le_bytes([bl[p + 4], bl[p + 5]]) as usize, bl[p + 6]);
            let Some(d) = bl.get(p + 7..p + 7 + n) else { break };
            if t == 0 {
                break;
            }
            if t == 1 || t == 2 {
                acc.clear()
            }
            acc.extend(d);
            if t == 1 || t == 4 {
                let _ = batch(&acc, db);
            }
            p += 7 + n
        }
    }
}
/// Texto do Chromium: 1º byte 0 = UTF-16LE, 1 = Latin-1.
fn text(b: &[u8]) -> String {
    match b.split_first() {
        Some((0, r)) => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        Some((_, r)) => r.iter().map(|c| *c as char).collect(),
        None => String::new(),
    }
}
fn json(p: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (dir, app, out) = (Path::new(&a[1]), Path::new(&a[2]), Path::new(&a[3]));
    let mut db = Db::new();
    let mut files: Vec<_> = std::fs::read_dir(dir).expect("pasta").flatten().map(|e| e.path()).collect();
    files.sort();
    for f in files {
        let b = std::fs::read(&f).unwrap_or_default();
        match f.extension().and_then(|e| e.to_str()) {
            Some("ldb") if table(&b, &mut db).is_none() => println!("aviso: {} lido em parte", f.display()),
            Some("log") => log(&b, &mut db),
            _ => {}
        }
    }
    let mut m = Map::new();
    let mut origins: BTreeMap<String, usize> = BTreeMap::new();
    for (k, (_, v)) in &db {
        let (Some(v), Some(z)) = (v, k.iter().position(|c| *c == 0)) else { continue };
        if k[0] != b'_' {
            continue;
        }
        let o = String::from_utf8_lossy(&k[1..z]).into_owned();
        *origins.entry(o.clone()).or_default() += 1;
        if o.contains("com.sharktie.iptv") {
            m.insert(text(&k[z + 1..]), Value::String(text(v)));
        }
    }
    println!("origens: {origins:?}");
    for (k, v) in &m {
        let t = v.as_str().unwrap_or("");
        let n = match serde_json::from_str::<Value>(t) {
            Ok(Value::Array(a)) => format!("{} itens", a.len()),
            Ok(Value::Object(o)) => format!("{} campos", o.len()),
            _ => "valor simples".into(),
        };
        // Chaves de cache podem ter endereço no nome.
        let safe: String = k.split([':', '|', '/', '@']).next().unwrap_or("").chars().take(40).collect();
        println!("  {safe}: {n}, {} bytes", t.len())
    }
    if let Some(p) = json(&app.join("config/fixed-profile.json")) {
        println!("perfil fixo: presente");
        m.insert("perfil_fixo".into(), p);
    }
    if !m.contains_key("monsserver_sync_v1")
        && let Some(c) = json(&app.join("dist/js/core/monsserver-cfg.json"))
    {
        println!("MonsServer: configuração do pacote");
        m.insert("monsserver_sync_v1".into(), c);
    }
    // Caches do app web não servem aqui e só pesam.
    m.retain(|k, _| !["vod_content", "vod_cats", "iptv_ch_", "iptv_cat_", "skip_seg", "session_"].iter().any(|p| k.starts_with(p)) || k == "session_pt");
    if a.get(4).is_some_and(|x| x == "sem-servidor") {
        m.remove("monsserver_sync_v1");
    }
    std::fs::write(out, Value::Object(m).to_string()).expect("gravar");
}
