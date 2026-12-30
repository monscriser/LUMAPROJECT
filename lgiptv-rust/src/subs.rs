//! Legendas: arquivos do provedor, SRT/VTT/ASS, OpenSubtitles e ASSRT.
use crate::catalog::Sub;
use crate::net::Net;
use crate::store::Store;
use crate::util::{J, enc, fold, now_ms};
use serde_json::{Value, json};

pub fn lang_name(code: &str) -> String {
    let c = code.to_lowercase();
    let c = c.split(['-', '_']).next().unwrap_or("");
    match c {
        "" => "",
        "pt" | "por" | "pob" => "Português",
        "en" | "eng" => "Inglês",
        "es" | "spa" => "Espanhol",
        "fr" | "fre" | "fra" => "Francês",
        "de" | "ger" | "deu" => "Alemão",
        "it" | "ita" => "Italiano",
        "ja" | "jpn" => "Japonês",
        "ko" | "kor" => "Coreano",
        "zh" | "chi" | "zho" => "Chinês",
        "ru" | "rus" => "Russo",
        "ar" | "ara" => "Árabe",
        "nl" | "dut" | "nld" => "Holandês",
        "pl" | "pol" => "Polonês",
        "tr" | "tur" => "Turco",
        "hi" | "hin" => "Hindi",
        "sv" | "swe" => "Sueco",
        "no" | "nor" => "Norueguês",
        "da" | "dan" => "Dinamarquês",
        "fi" | "fin" => "Finlandês",
        "el" | "gre" | "ell" => "Grego",
        "he" | "heb" => "Hebraico",
        "ro" | "rum" | "ron" => "Romeno",
        "cs" | "cze" | "ces" => "Tcheco",
        "hu" | "hun" => "Húngaro",
        "bg" | "bul" => "Búlgaro",
        "uk" | "ukr" => "Ucraniano",
        "und" => "Desconhecido",
        _ => return code.to_uppercase(),
    }
    .into()
}
pub fn is_pt(label: &str) -> bool {
    let f = fold(label);
    f.contains("portugu") || f.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| matches!(w, "pt" | "por" | "ptbr" | "pob" | "br"))
}
const EXT: [&str; 5] = ["srt", "vtt", "ass", "ssa", "sub"];
fn lang_of_url(u: &str) -> String {
    let f = u.split('?').next().unwrap_or("").rsplit('/').next().unwrap_or("").to_lowercase();
    let mut p: Vec<&str> = f.split(['.', '_', '-']).collect();
    if p.len() > 2 && p.pop().is_some_and(|e| EXT.contains(&e)) {
        let l = p.pop().unwrap_or("");
        if (2..=3).contains(&l.len()) && lang_name(l) != l.to_uppercase() {
            return l.into();
        }
    }
    String::new()
}
fn one(v: &Value, key: &str) -> Option<Sub> {
    if let Some(s) = v.as_str() {
        let l = if key.is_empty() { lang_of_url(s) } else { key.into() };
        return (!s.trim().is_empty()).then(|| Sub { url: s.trim().into(), label: Some(lang_name(&l)).filter(|x| !x.is_empty()).unwrap_or("Legenda".into()), lang: l });
    }
    let url = ["url", "file", "src", "link", "subtitle_file", "path", "href"].iter().map(|k| v.s(k)).find(|s| !s.trim().is_empty())?;
    let tag = |k: &str| v.get("tags").map(|t| t.s(k)).unwrap_or_default();
    let nz = |l: &[String]| l.iter().find(|s| !s.is_empty()).cloned().unwrap_or_default();
    let lang = nz(&[v.s("lang"), v.s("language"), tag("language"), key.into(), lang_of_url(&url)]);
    Some(Sub { url: url.trim().into(), label: nz(&[v.s("title"), v.s("name"), v.s("label"), tag("title"), lang_name(&lang), "Legenda".into()]), lang })
}
/// Procura legendas em arquivo nos campos que os painéis costumam usar.
pub fn sidecars(objs: &[&Value]) -> Vec<Sub> {
    let mut out: Vec<Sub> = vec![];
    for o in objs {
        for k in ["subtitles", "subtitle", "subs", "sub", "subtitle_tracks", "text_tracks"] {
            let Some(v) = o.get(k) else { continue };
            let parsed;
            let v = match v.as_str() {
                Some(s) if s.trim_start().starts_with(['[', '{']) => {
                    parsed = serde_json::from_str(s).unwrap_or(Value::Null);
                    &parsed
                }
                _ => v,
            };
            let l: Vec<Sub> = match v {
                Value::Array(a) => a.iter().filter_map(|x| one(x, "")).collect(),
                Value::Object(m) => m.iter().filter_map(|(k, x)| one(x, k)).collect(),
                Value::String(_) => one(v, "").into_iter().collect(),
                _ => vec![],
            };
            for s in l {
                if !out.iter().any(|x| x.url == s.url) {
                    out.push(s)
                }
            }
        }
    }
    out
}
/// Tenta arquivos com o mesmo nome do vídeo no servidor.
pub fn probe(net: &Net, stream: &str) -> Vec<Sub> {
    let q = stream.split('?').next().unwrap_or("");
    let Some((stem, e)) = q.rsplit_once('.').filter(|(_, e)| (2..=4).contains(&e.len())) else { return vec![] };
    if e == "m3u8" {
        return vec![];
    }
    for set in [vec!["srt", "vtt", "ass"], vec!["pt.srt", "pt-br.srt", "por.srt", "en.srt"]] {
        let ts: Vec<_> = set
            .into_iter()
            .map(|x| {
                let (n, u) = (net.clone(), format!("{stem}.{x}"));
                std::thread::spawn(move || n.bytes(&u, 4, 512 << 10).ok().filter(|b| !parse(&decode(b)).is_empty()).map(|_| u))
            })
            .collect();
        let l: Vec<Sub> = ts.into_iter().filter_map(|t| t.join().ok().flatten()).filter_map(|u| one(&json!(u), "")).collect();
        if !l.is_empty() {
            return l;
        }
    }
    vec![]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// posição no estilo do teclado numérico (2 = embaixo, 8 = em cima)
    pub align: u8,
    pub italic: bool,
}
/// UTF-8, UTF-16 com marca ou Windows-1252 (comum em SRT brasileiro).
pub fn decode(b: &[u8]) -> String {
    if b.starts_with(&[0xff, 0xfe]) || b.starts_with(&[0xfe, 0xff]) {
        let le = b[0] == 0xff;
        return String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect::<Vec<_>>());
    }
    let b = b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(b);
    match std::str::from_utf8(b) {
        Ok(s) => s.into(),
        Err(_) => b
            .iter()
            .map(|c| match c {
                0x80 => '€',
                0x85 => '…',
                0x91 => '‘',
                0x92 => '’',
                0x93 => '“',
                0x94 => '”',
                0x96 => '–',
                0x97 => '—',
                c => *c as char,
            })
            .collect(),
    }
}
fn time(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let p: Vec<f64> = s.split(':').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    (2..=3).contains(&p.len()).then(|| p.iter().fold(0.0, |a, b| a * 60.0 + b))
}
fn untag(s: &str) -> String {
    let (mut o, mut rest) = (String::new(), s);
    while let Some(i) = rest.find('<') {
        o.push_str(&rest[..i]);
        match rest[i..].find('>').filter(|_| rest[i + 1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/')) {
            Some(e) => rest = &rest[i + e + 1..],
            None => {
                o.push('<');
                rest = &rest[i + 1..]
            }
        }
    }
    o.push_str(rest);
    o.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}
/// Tira {\…} e devolve (texto, alinhamento, itálico, é desenho).
fn ass_text(s: &str) -> (String, u8, bool, bool) {
    let (mut o, mut rest, mut an, mut it, mut draw) = (String::new(), s, 0, false, false);
    while let Some(i) = rest.find('{') {
        o.push_str(&rest[..i]);
        let Some(e) = rest[i..].find('}') else {
            rest = &rest[i..];
            break;
        };
        for t in rest[i + 1..i + e].split('\\').skip(1) {
            if let Some(n) = t.strip_prefix("an") {
                an = n.trim().parse().unwrap_or(0)
            } else if t.starts_with("i1") {
                it = true
            } else if t.strip_prefix('p').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| n > 0) {
                draw = true
            }
        }
        rest = &rest[i + e + 1..]
    }
    o.push_str(rest);
    (o.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " "), an, it, draw)
}
pub fn parse(t: &str) -> Vec<Cue> {
    let t = t.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    let mut out = if t.contains("[Script Info]") || t.contains("[Events]") { parse_ass(&t) } else { parse_srt(&t) };
    out.retain(|c| c.end > c.start && !c.text.trim().is_empty());
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}
fn parse_srt(t: &str) -> Vec<Cue> {
    let (mut out, lines): (Vec<Cue>, Vec<&str>) = (vec![], t.lines().collect());
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        i += 1;
        let Some((a, b)) = l.split_once("-->") else { continue };
        let mut opts = b.split_whitespace();
        let (Some(start), Some(end)) = (time(a), opts.next().and_then(time)) else { continue };
        let mut align = 2;
        for o in opts {
            if let Some(n) = o.strip_prefix("line:").and_then(|n| n.trim_end_matches('%').parse::<f64>().ok())
                && (0.0..40.0).contains(&n)
            {
                align = 8
            }
        }
        let mut txt = vec![];
        while i < lines.len() && !lines[i].trim().is_empty() {
            txt.push(lines[i].trim());
            i += 1
        }
        let raw = txt.join("\n");
        let (s, an, it, _) = ass_text(&raw);
        out.push(Cue { start, end, italic: it || raw.starts_with("<i>"), text: untag(&s), align: if an > 0 { an } else { align } })
    }
    out
}
fn parse_ass(t: &str) -> Vec<Cue> {
    let (mut out, mut sect, mut fmt, mut sfmt) = (vec![], "", vec![], vec![]);
    let mut styles: std::collections::HashMap<String, (u8, bool)> = Default::default();
    for l in t.lines().map(str::trim) {
        if l.starts_with('[') {
            sect = l;
            continue;
        }
        let Some((k, v)) = l.split_once(':') else { continue };
        let v = v.trim_start();
        if k == "Format" {
            let f: Vec<String> = v.split(',').map(|x| x.trim().to_lowercase()).collect();
            if sect == "[Events]" { fmt = f } else { sfmt = f }
        } else if k == "Style" {
            let c: Vec<&str> = v.split(',').map(str::trim).collect();
            let g = |n: &str| sfmt.iter().position(|x| x == n).and_then(|i| c.get(i).copied()).unwrap_or("");
            styles.insert(g("name").trim_start_matches('*').into(), (g("alignment").parse().unwrap_or(2), g("italic").starts_with("-1")));
        } else if k == "Dialogue" && !fmt.is_empty() {
            let c: Vec<&str> = v.splitn(fmt.len(), ',').collect();
            let g = |n: &str| fmt.iter().position(|x| x == n).and_then(|i| c.get(i).copied()).unwrap_or("");
            let (Some(start), Some(end)) = (time(g("start")), time(g("end"))) else { continue };
            let (text, an, it, draw) = ass_text(g("text"));
            let st = styles.get(g("style").trim().trim_start_matches('*')).copied().unwrap_or((2, false));
            if !draw {
                out.push(Cue { start, end, text, align: if (1..=9).contains(&an) { an } else { st.0 }, italic: it || st.1 })
            }
        }
    }
    out
}
/// Falas ativas em `t`; já ordenadas por início.
pub fn active(c: &[Cue], t: f64) -> impl Iterator<Item = &Cue> {
    let hi = c.partition_point(|x| x.start <= t);
    // Falas longas são raras: 40 anteriores bastam.
    c[hi.saturating_sub(40)..hi].iter().filter(move |x| t < x.end)
}

// ---- busca online ----
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub title: String,
    pub year: String,
    pub season: i64,
    pub episode: i64,
    pub imdb: String,
    pub tmdb: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub assrt: bool,
    pub id: String,
    pub lang: String,
    pub release: String,
    pub downloads: i64,
    pub hi: bool,
}
pub const OS: &str = "https://api.opensubtitles.com/api/v1";
pub const ASSRT: &str = "https://api.assrt.net/v1";

fn year_of(s: &str) -> String {
    let ys: Vec<(usize, &str)> = s.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| w.len() == 4 && (w.starts_with("19") || w.starts_with("20")) && w.bytes().all(|b| b.is_ascii_digit())).map(|w| (w.as_ptr() as usize - s.as_ptr() as usize, w)).collect();
    if ys.len() == 1 && ys[0].0 == 0 { String::new() } else { ys.last().map(|y| y.1.to_string()).unwrap_or_default() }
}
/// Nome limpo para buscar legenda: sem prefixo, marcações, ano e qualidade.
pub fn clean_title(raw: &str) -> String {
    let dotted = raw.matches('.').count() > 1 && !raw.contains(' ');
    let s: String = raw.chars().map(|c| if c == '_' || dotted && c == '.' { ' ' } else { c }).collect();
    let mut s = s.trim().to_string();
    if let Some((a, b)) = s.split_once([':', '|']).or_else(|| s.split_once(" - "))
        && (2..=4).contains(&a.trim().len())
        && a.trim().bytes().all(|c| c.is_ascii_uppercase())
        && b.starts_with(' ')
    {
        s = b.trim().into()
    }
    let y = year_of(&s);
    let (mut o, mut d) = (String::new(), 0);
    for c in s.chars() {
        match c {
            '[' | '(' => d += 1,
            ']' | ')' => d = (d - 1).max(0),
            _ if d == 0 => o.push(c),
            _ => {}
        }
    }
    if let Some(i) = Some(&y).filter(|y| !y.is_empty()).and_then(|y| o.rfind(y.as_str()))
        && o[..i].chars().any(char::is_alphanumeric)
    {
        o.truncate(i)
    }
    const JUNK: &[&str] = &["4k", "uhd", "2160p", "1080p", "1080i", "720p", "480p", "hdr", "hdr10", "dv", "hevc", "h264", "h265", "x264", "x265", "xvid", "av1", "webdl", "webrip", "bluray", "brrip", "bdrip", "dvdrip", "hdrip", "hdts", "remux", "imax", "extended", "uncut", "repack", "multi", "dual", "dublado", "legendado", "aac", "ac3", "eac3", "dts", "atmos", "truehd"];
    o.split_whitespace().filter(|w| !JUNK.contains(&fold(w).as_str())).collect::<Vec<_>>().join(" ").trim_matches(|c: char| " -–—|:.".contains(c)).into()
}
fn os_error(s: u16, b: &Value) -> String {
    match s {
        401 | 403 => "O OpenSubtitles recusou a chave. Confira em Ajustes → Legendas.".into(),
        406 => "Limite diário de downloads atingido. Entre com sua conta em Ajustes → Legendas.".into(),
        429 => "Muitos pedidos seguidos. Aguarde um instante.".into(),
        500.. => "O OpenSubtitles está com problemas agora.".into(),
        _ => Some(b.s("message")).filter(|m| !m.is_empty()).unwrap_or(format!("O OpenSubtitles respondeu com erro {s}.")),
    }
}
fn os_call(st: &Store, net: &Net, base: &str, path: &str, body: Option<Value>, token: &str) -> Result<Value, String> {
    let key = st.text("os_api_key");
    let auth = format!("Bearer {token}");
    let mut h = vec![("Api-Key", key.as_str())];
    if !token.is_empty() {
        h.push(("Authorization", &auth))
    }
    let (s, v) = net.call(if body.is_some() { "POST" } else { "GET" }, &format!("{base}{path}"), &h, body.as_ref(), 15).map_err(|e| e.to_string())?;
    if (200..300).contains(&s) { Ok(v) } else { Err(os_error(s, &v)) }
}
fn os_token(st: &Store, net: &Net, base: &str) -> String {
    let (u, p) = (st.text("os_username"), st.text("os_password"));
    if u.is_empty() || p.is_empty() {
        return String::new();
    }
    let t = st.text("os_token");
    if !t.is_empty() && now_ms() - st.text("os_token_ts").parse::<i64>().unwrap_or(0) < 20 * 3_600_000 {
        return t;
    }
    let t = os_call(st, net, base, "/login", Some(json!({"username": u, "password": p})), "").map(|v| v.s("token")).unwrap_or_default();
    if !t.is_empty() {
        st.set("os_token", json!(t));
        st.set("os_token_ts", json!(now_ms().to_string()))
    }
    t
}
pub fn online_ready(st: &Store) -> bool {
    !st.text("os_api_key").is_empty() || !st.text("assrt_token").is_empty()
}
pub fn search(st: &Store, net: &Net, q: &Query, os: &str, assrt: &str) -> Result<Vec<Found>, String> {
    let (mut out, mut err) = (vec![], None);
    let clean = clean_title(&q.title);
    if !st.text("os_api_key").is_empty() {
        let lang = Some(st.text("os_language")).filter(|l| !l.is_empty()).unwrap_or("pt-br".into());
        let ep = q.season > 0 || q.episode > 0;
        let year = if q.year.is_empty() { year_of(&q.title) } else { q.year.clone() };
        let mut plans = vec![];
        let pre = if ep { "parent_" } else { "" };
        if !q.imdb.is_empty() {
            plans.push(format!("{pre}imdb_id={}", enc(q.imdb.trim_start_matches("tt"))))
        }
        if !q.tmdb.is_empty() {
            plans.push(format!("{pre}tmdb_id={}", enc(&q.tmdb)))
        }
        if !clean.is_empty() {
            if !ep && !year.is_empty() {
                plans.push(format!("query={}&year={year}", enc(&clean)))
            }
            plans.push(format!("query={}", enc(&clean)))
        }
        for p in plans {
            let e = if ep { format!("&season_number={}&episode_number={}&type=episode", q.season, q.episode) } else { "&type=movie".into() };
            match os_call(st, net, os, &format!("/subtitles?{p}{e}&languages={}&order_by=download_count&order_direction=desc", enc(&lang)), None, "") {
                Ok(v) => out.extend(v.list("data").iter().filter_map(|r| {
                    let a = r.get("attributes")?;
                    let f = a.list("files").first()?;
                    (!f.s("file_id").is_empty()).then(|| Found { assrt: false, id: f.s("file_id"), lang: a.s("language"), release: Some(a.s("release")).filter(|x| !x.is_empty()).unwrap_or_else(|| f.s("file_name")), downloads: a.n("download_count") as i64, hi: a.on("hearing_impaired") })
                })),
                Err(e) => {
                    err = Some(e);
                    break;
                }
            }
            if !out.is_empty() {
                break;
            }
        }
    }
    let tk = st.text("assrt_token");
    if !tk.is_empty() && clean.len() > 2 {
        let t = if q.season > 0 { format!("{clean} S{:02}E{:02}", q.season, q.episode) } else { format!("{clean} {}", q.year) };
        match net.json(&format!("{assrt}/sub/search?token={}&cnt=15&q={}", enc(&tk), enc(t.trim())), 12) {
            Ok(v) if v.n("status") == 0.0 => out.extend(v.get("sub").map(|s| s.list("subs")).unwrap_or(&[]).iter().map(|s| {
                let d = s.get("lang").map(|l| l.s("desc")).unwrap_or_default();
                Found { assrt: true, id: s.s("id"), lang: if d.contains('英') { "en" } else { "zh" }.into(), release: if s.s("videoname").is_empty() { s.s("native_name") } else { s.s("videoname") }, downloads: 0, hi: false }
            })),
            Ok(_) => err = err.or(Some("O ASSRT recusou a busca.".into())),
            Err(e) => err = err.or(Some(e.to_string())),
        }
    }
    if out.is_empty() { err.map_or(Ok(vec![]), Err) } else { Ok(out) }
}
/// Baixa e já interpreta a legenda escolhida.
pub fn download(st: &Store, net: &Net, f: &Found, os: &str, assrt: &str) -> Result<Vec<Cue>, String> {
    let url = if f.assrt {
        let v = net.json(&format!("{assrt}/sub/detail?token={}&id={}", enc(&st.text("assrt_token")), enc(&f.id)), 12).map_err(|e| e.to_string())?;
        let s = v.pointer("/sub/subs/0").cloned().unwrap_or_default();
        let ok = |u: &str| EXT.iter().any(|e| u.to_lowercase().split('?').next().unwrap_or("").ends_with(&format!(".{e}")));
        s.list("filelist").iter().find(|x| ok(&x.s("f"))).map(|x| x.s("url")).or(Some(s.s("url")).filter(|u| ok(u))).ok_or("Esta legenda só existe compactada.")?
    } else {
        let t = os_token(st, net, os);
        os_call(st, net, os, "/download", Some(json!({"file_id": f.id.parse::<i64>().unwrap_or(0)})), &t)?.s("link")
    };
    fetch(net, &url)
}
pub fn fetch(net: &Net, url: &str) -> Result<Vec<Cue>, String> {
    if url.is_empty() {
        return Err("A legenda não tem endereço para baixar.".into());
    }
    let c = parse(&decode(&net.bytes(url, 15, 4 << 20).map_err(|e| e.to_string())?));
    if c.is_empty() { Err("O arquivo não é uma legenda válida.".into()) } else { Ok(c) }
}

/// Escolha lembrada por título, com uma preferência geral de reserva. what: "sub" ou "audio".
pub fn recall(st: &Store, key: &str, what: &str) -> String {
    st.get("vod_track_prefs").and_then(|v| v.get(key).map(|r| r.s(what))).filter(|x| !x.is_empty()).unwrap_or_else(|| st.text(if what == "sub" { "vod_subs_pref" } else { "vod_audio_pref" }))
}
pub fn remember(st: &Store, key: &str, what: &str, val: &str) {
    st.set(if what == "sub" { "vod_subs_pref" } else { "vod_audio_pref" }, json!(val));
    st.update("vod_track_prefs", |v| {
        if !v.is_object() {
            *v = json!({})
        }
        let m = v.as_object_mut().unwrap();
        let mut r = m.get(key).cloned().filter(|x| x.is_object()).unwrap_or(json!({}));
        r[what] = json!(val);
        r["ts"] = json!(now_ms());
        m.insert(key.into(), r);
        while m.len() > 200 {
            let k = m.iter().min_by(|a, b| a.1.n("ts").total_cmp(&b.1.n("ts"))).map(|x| x.0.clone()).unwrap();
            m.remove(&k);
        }
        true
    });
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn formatos() {
        let s = parse("1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Olá</i>\r\nmundo\r\n\r\n2\r\n00:01,000 --> 00:02,000\r\n{\\an8}5 < 6\r\n");
        assert_eq!((s.len(), s[0].text.as_str(), s[0].align, s[1].text.as_str(), s[1].italic), (2, "5 < 6", 8, "Olá\nmundo", true));
        let v = parse("WEBVTT\n\nNOTE x\n\na\n00:01.000 --> 00:02.000 line:10%\nOi &amp; tchau\n");
        assert_eq!((v[0].text.as_str(), v[0].align), ("Oi & tchau", 8));
        let a = parse("[Script Info]\n[V4+ Styles]\nFormat: Name, Italic, Alignment\nStyle: Topo,-1,8\n[Events]\nFormat: Layer, Start, End, Style, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Topo,{\\fad(1,2)}Um, dois\\Ntrês\nDialogue: 0,0:00:01.00,0:00:02.00,X,{\\p1}m 0 0");
        assert_eq!((a.len(), a[0].text.as_str(), a[0].align, a[0].italic), (1, "Um, dois\ntrês", 8, true));
        assert!(parse("<html>erro</html>").is_empty());
        assert_eq!(decode(b"a\xe7\xe3o"), "ação");
        assert_eq!(active(&s, 1.6).count(), 2);
        assert_eq!(active(&s, 2.5).count(), 1);
    }
    #[test]
    fn campos_do_painel() {
        let v = json!({"subtitles": [{"file": "/a.srt", "language": "por"}, "http://x/b.en.srt", {"codec_type": "subtitle", "index": 2}], "subs": "[{\"url\":\"/a.srt\"}]"});
        let l = sidecars(&[&v]);
        assert_eq!(l.iter().map(|s| (s.url.as_str(), s.label.as_str())).collect::<Vec<_>>(), [("/a.srt", "Português"), ("http://x/b.en.srt", "Inglês")]);
        assert_eq!(sidecars(&[&json!({"subtitles": {"pt": "u.vtt"}})])[0].lang, "pt");
        assert!(is_pt("pt-BR") && is_pt("Português") && !is_pt("English"));
    }
    #[test]
    fn titulos() {
        assert_eq!(clean_title("BR: Órbita (2024) [L] 1080p"), "Órbita");
        assert_eq!(clean_title("1917"), "1917");
        assert_eq!(clean_title("The.Lost.City.2022.1080p"), "The Lost City");
        assert_eq!(year_of("Blade Runner 2049 (2017)"), "2017");
    }
    #[test]
    fn opensubtitles() {
        let st = crate::store::temp();
        let n = Net::new();
        assert!(!online_ready(&st));
        st.set("os_api_key", json!("k"));
        let me: std::sync::Arc<std::sync::Mutex<String>> = Default::default();
        let m2 = me.clone();
        let b = crate::net::fake(move |p, _| {
            if p.starts_with("/subtitles?query=Mar&season") {
                (200, json!({"data":[{"attributes":{"language":"pt-br","release":"R","files":[{"file_id":7}]}}]}).to_string())
            } else if p == "/download" {
                (200, json!({"link": format!("{}/f.srt", m2.lock().unwrap())}).to_string())
            } else if p == "/f.srt" {
                (200, "1\n00:00:01,000 --> 00:00:02,000\noi\n".into())
            } else {
                (406, "{}".into())
            }
        });
        *me.lock().unwrap() = b.clone();
        let r = search(&st, &n, &Query { title: "Mar [L]".into(), season: 1, episode: 2, ..Default::default() }, &b, "").unwrap();
        assert_eq!(download(&st, &n, &r[0], &b, "").unwrap()[0].text, "oi");
        assert!(search(&st, &n, &Query { title: "Outro".into(), ..Default::default() }, &b, "").unwrap_err().contains("Limite diário"));
    }
    #[test]
    fn lembra_por_titulo() {
        let st = crate::store::temp();
        remember(&st, "m:1", "sub", "Português");
        remember(&st, "m:2", "sub", "off");
        assert_eq!((recall(&st, "m:1", "sub"), recall(&st, "m:9", "sub")), ("Português".into(), "off".into()));
    }
}
