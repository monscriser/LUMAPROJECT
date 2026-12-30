//! Funções pequenas compartilhadas: tempo, texto, codificação e leitura tolerante de JSON.
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use unicode_normalization::UnicodeNormalization;

pub const DAY: i64 = 86_400;

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
pub fn now() -> i64 {
    now_ms() / 1000
}

pub fn b36(mut n: u64) -> String {
    let mut out = vec![];
    loop {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

/// Identificador curto e único no processo (não é segredo).
pub fn rid() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mut x = nanos ^ (N.fetch_add(1, Ordering::Relaxed) << 40) ^ ((std::process::id() as u64) << 20);
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    b36((x ^ (x >> 31)) % 2_176_782_336)
}

/// Igual a encodeURIComponent.
pub fn enc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            o.push(b as char)
        } else {
            o.push_str(&format!("%{b:02X}"))
        }
    }
    o
}

/// Minúsculas sem acentos.
pub fn fold(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    s.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).flat_map(|c| c.to_lowercase()).collect()
}

/// Só letras e números sem acento, separados por um espaço.
pub fn alnum(s: &str) -> String {
    let mut o = String::new();
    for c in fold(s).chars() {
        if c.is_ascii_alphanumeric() {
            o.push(c)
        } else if !o.is_empty() && !o.ends_with(' ') {
            o.push(' ')
        }
    }
    o.trim_end().into()
}

pub fn b64(s: &str) -> Option<Vec<u8>> {
    let (mut o, mut acc, mut bits) = (Vec::with_capacity(s.len() * 3 / 4), 0u32, 0);
    let t = s.trim_end_matches('=');
    if t.len() % 4 == 1 {
        return None;
    }
    for c in t.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            o.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(o)
}

/// Texto do EPG Xtream: base64 quando parece base64, senão o próprio texto.
pub fn epg_text(s: &str) -> String {
    let t: String = s.split_whitespace().collect();
    if t.is_empty() {
        return s.trim().into();
    }
    match b64(&t) {
        Some(b) => String::from_utf8(b).unwrap_or_else(|_| s.into()),
        None => s.into(),
    }
}

/// Mesma função da versão web: h*33+c sobre unidades UTF-16.
pub fn djb2(s: &str) -> String {
    let mut h: i32 = 5381;
    for u in s.encode_utf16() {
        h = h.wrapping_shl(5).wrapping_add(h).wrapping_add(u as i32);
    }
    b36(h as u32 as u64)
}

pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
pub fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}
pub fn iso_day(day: i64) -> String {
    let (y, m, d) = civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}
/// "AAAA-MM-DD…" em dias desde 1970.
pub fn parse_day(s: &str) -> Option<i64> {
    let mut p = s.get(..10)?.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days(y, m, d))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tm {
    pub y: i64,
    pub mo: i64,
    pub d: i64,
    pub h: i64,
    pub mi: i64,
    pub wd: usize,
    /// deslocamento do fuso, em segundos
    pub off: i64,
}
/// Hora local da TV.
pub fn local(ts: i64) -> Tm {
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let t = ts as libc::time_t;
        libc::localtime_r(&t, &mut tm);
        Tm {
            y: tm.tm_year as i64 + 1900,
            mo: tm.tm_mon as i64 + 1,
            d: tm.tm_mday as i64,
            h: tm.tm_hour as i64,
            mi: tm.tm_min as i64,
            wd: tm.tm_wday as usize,
            off: tm.tm_gmtoff as i64,
        }
    }
}
/// "AAAA-MM-DD HH:MM:SS" sem fuso; quem chama aplica o deslocamento.
pub fn parse_stamp(s: &str) -> Option<i64> {
    let d = parse_day(s)?;
    let n = |a: usize| s.get(a..a + 2).and_then(|x| x.parse::<i64>().ok());
    Some(d * DAY + n(11)? * 3600 + n(14)? * 60 + n(17).unwrap_or(0))
}
pub fn hm(ts: i64) -> String {
    let t = local(ts);
    format!("{:02}:{:02}", t.h, t.mi)
}
/// 0:00 ou 1:02:03
pub fn clock(sec: f64) -> String {
    let s = if sec.is_finite() { sec.max(0.0) as i64 } else { 0 };
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Leitura tolerante: painéis IPTV misturam número, texto e nulo no mesmo campo.
pub trait J {
    fn s(&self, k: &str) -> String;
    fn n(&self, k: &str) -> f64;
    fn list(&self, k: &str) -> &[Value];
    fn on(&self, k: &str) -> bool;
}
pub fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 9e15 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}
pub fn num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse().ok().filter(|f: &f64| f.is_finite()).unwrap_or(0.0),
        Value::Bool(b) => *b as i32 as f64,
        _ => 0.0,
    }
}
impl J for Value {
    fn s(&self, k: &str) -> String {
        self.get(k).map(text).unwrap_or_default()
    }
    fn n(&self, k: &str) -> f64 {
        self.get(k).map(num).unwrap_or(0.0)
    }
    fn list(&self, k: &str) -> &[Value] {
        self.get(k).and_then(|v| v.as_array()).map(|v| v.as_slice()).unwrap_or(&[])
    }
    fn on(&self, k: &str) -> bool {
        self.get(k).is_some_and(|v| v.as_bool() == Some(true) || num(v) == 1.0)
    }
}

/// Medição ligada pelo administrador da TV antes de abrir o app.
pub fn timing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| cfg!(feature = "webos") && std::path::Path::new("/tmp/lgiptv-tempo.on").exists())
}

#[cfg(test)]
mod t {
    use super::*;
    #[test]
    fn basico() {
        assert_eq!(fold("Órbita É ÇÃO"), "orbita e cao");
        assert_eq!(alnum("  A Última -- Rainha! "), "a ultima rainha");
        assert_eq!(b64("QcOnw6Nv").map(|b| String::from_utf8(b).unwrap()).as_deref(), Some("Ação"));
        assert_eq!(epg_text("Jornal da noite"), "Jornal da noite");
        assert_eq!(iso_day(parse_day("2024-02-29").unwrap()), "2024-02-29");
        assert_eq!(parse_stamp("1970-01-02 01:01:01"), Some(DAY + 3661));
        assert_eq!(enc("a b/ç"), "a%20b%2F%C3%A7");
        assert_eq!(clock(3723.9), "1:02:03");
        assert_eq!(djb2(""), "45h");
        assert_ne!(rid(), rid());
    }
}
