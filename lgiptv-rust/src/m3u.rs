//! Listas M3U.
use crate::catalog::{Cat, Chan, Live};
use std::collections::HashMap;

fn attr(line: &str, name: &str) -> String {
    let low = line.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = low[from..].find(name) {
        let at = from + i;
        from = at + name.len();
        let before = at == 0 || matches!(low.as_bytes()[at - 1], b' ' | b'\t' | b',');
        let Some(rest) = line[from..].strip_prefix('=').filter(|_| before) else { continue };
        return match rest.chars().next() {
            Some(q @ ('"' | '\'')) => rest[1..].split(q).next().unwrap_or("").trim().into(),
            _ => rest.split([' ', '\t', '"', '\'', ',']).next().unwrap_or("").into(),
        };
    }
    String::new()
}
fn title(line: &str) -> &str {
    let mut q = None;
    for (i, c) in line.char_indices() {
        match q {
            Some(x) if x == c => q = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => q = Some(c),
            None if c == ',' => return line[i + 1..].trim(),
            None => {}
        }
    }
    ""
}
pub fn parse(text: &str) -> Option<Live> {
    if !text.contains("#EXTINF") {
        return None;
    }
    let (mut out, mut cats, mut inf, mut grp) = (Live::default(), HashMap::<String, String>::new(), None::<&str>, "");
    for l in text.trim_start_matches('\u{feff}').split(['\n', '\r']).map(str::trim).filter(|l| !l.is_empty()) {
        if l.starts_with("#EXTM3U") {
            let u = Some(attr(l, "url-tvg")).filter(|x| !x.is_empty()).unwrap_or_else(|| attr(l, "x-tvg-url"));
            out.epg_url = u.split(',').next().unwrap_or("").trim().into();
        } else if l.starts_with("#EXTINF") {
            (inf, grp) = (Some(l), "")
        } else if let Some(g) = l.strip_prefix("#EXTGRP:") {
            grp = g.trim()
        } else if !l.starts_with('#')
            && let Some(x) = inf.take()
        {
            let or = |a: String, b: &str| if a.is_empty() { b.to_string() } else { a };
            let tvg = attr(x, "tvg-name");
            let name = or(or(title(x).into(), &tvg), "Sem nome");
            let group = or(or(attr(x, "group-title"), grp), "Sem categoria");
            let n = cats.len() + 1;
            let cat = cats
                .entry(group.clone())
                .or_insert_with(|| {
                    out.cats.push(Cat { id: n.to_string(), name: group });
                    n.to_string()
                })
                .clone();
            out.chans.push(Chan { id: (out.chans.len() + 1).to_string(), epg: or(or(attr(x, "tvg-id"), &tvg), &name), name, cat, icon: attr(x, "tvg-logo"), url: l.into(), archive_days: 0 });
        }
    }
    Some(out)
}
#[cfg(test)]
mod t {
    #[test]
    fn lista() {
        let l = super::parse("\u{feff}#EXTM3U x-tvg-url=\"http://e/a.xml,http://e/b.xml\"\r\n#EXTINF:-1 tvg-id=\"g.br\" tvg-logo='l.png' group-title=\"Notícias, 24h\",Canal, Um\r\n#EXTVLCOPT:x\r\nhttp://s/1\r\n#EXTINF:-1,Dois\n#EXTGRP:Esportes\nhttp://s/2\n#EXTINF:-1 group-title=\"Notícias, 24h\" tvg-name=Tres,\nhttp://s/3").unwrap();
        assert_eq!(l.epg_url, "http://e/a.xml");
        assert_eq!(l.chans.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Canal, Um", "Dois", "Tres"]);
        assert_eq!((l.cats.len(), l.chans[2].cat.as_str(), l.chans[0].icon.as_str(), l.chans[1].epg.as_str()), (2, "1", "l.png", "Dois"));
        assert!(super::parse("<html>").is_none());
    }
}
