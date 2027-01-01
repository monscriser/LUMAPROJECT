//! Atualização automática do LGIPTV pelo repositório oficial no GitHub.
//! Desativada em compilações particulares com `--features no-updater`.
use crate::net::Net;
use serde_json::Value;

pub const AUTO_UPDATE_ENABLED: bool = !cfg!(feature = "no-updater");
pub const FEED: &str = "https://github.com/monscriser/LUMAPROJECT/releases/latest/download/repo.json";
const RELEASES: &str = "https://github.com/monscriser/LUMAPROJECT/releases/download/";
const MAX_IPK: u64 = 96 * 1024 * 1024;
const PKG_ID: &str = "com.sharktie.iptv";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

fn parse_version(s: &str) -> Option<[u64; 3]> {
    if s.len() > 32 {
        return None;
    }
    let mut parts = s.split('.');
    let mut out = [0u64; 3];
    for slot in &mut out {
        let p = parts.next()?;
        if p.is_empty() || (p.len() > 1 && p.starts_with('0')) || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = p.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

pub fn newer(current: &str, candidate: &str) -> bool {
    matches!((parse_version(current), parse_version(candidate)), (Some(a), Some(b)) if b > a)
}

pub fn parse_feed(bytes: &[u8]) -> Result<Release, String> {
    let feed: Value = serde_json::from_slice(bytes).map_err(|_| "Não foi possível ler o catálogo de versões.")?;
    let mut matches = feed["packages"]
        .as_array()
        .ok_or("Catálogo de versões inválido.")?
        .iter()
        .filter(|p| p["id"] == PKG_ID);
    let manifest = matches.next().map(|p| &p["manifest"]).ok_or("LGIPTV não encontrado no catálogo.")?;
    if matches.next().is_some() || manifest["id"] != PKG_ID {
        return Err("Catálogo de versões ambíguo.".into());
    }
    let text = |k: &str| manifest[k].as_str().unwrap_or_default().to_owned();
    let rel = Release {
        version: text("version"),
        url: text("ipkUrl"),
        sha256: manifest["ipkHash"]["sha256"].as_str().unwrap_or_default().to_ascii_lowercase(),
        size: manifest["ipkSize"].as_u64().unwrap_or(0),
    };
    if parse_version(&rel.version).is_none() {
        return Err("Versão inválida no catálogo.".into());
    }
    let file = rel.url.strip_prefix(RELEASES).unwrap_or_default();
    if !file.ends_with("_arm.ipk") || file.contains(['?', '#', '\\']) || file.contains("..") {
        return Err("Endereço de pacote fora do repositório oficial.".into());
    }
    if rel.sha256.len() != 64 || !rel.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Assinatura SHA-256 inválida no catálogo.".into());
    }
    if rel.size == 0 || rel.size > MAX_IPK {
        return Err("Tamanho de pacote inválido no catálogo.".into());
    }
    Ok(rel)
}

pub fn check(net: &Net, feed_url: &str, current: &str) -> Result<Option<Release>, String> {
    if !AUTO_UPDATE_ENABLED {
        return Ok(None);
    }
    let bytes = net.get(feed_url, 15).map_err(|_| "Não foi possível consultar atualizações agora.")?;
    let rel = parse_feed(&bytes)?;
    Ok(newer(current, &rel.version).then_some(rel))
}

/// SHA-256 padrão (FIPS 180-4) sem dependências extras.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, b) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

/// Diretório temporário compartilhado entre o jail do app e o host webOS.
#[cfg_attr(not(feature = "webos"), allow(dead_code))]
fn stage_parent() -> std::path::PathBuf {
    let shared = std::path::Path::new("/media/developer/temp");
    if shared.is_dir() || std::fs::create_dir_all(shared).is_ok() {
        return shared.to_path_buf();
    }
    std::env::temp_dir()
}

pub fn install(net: &Net, rel: &Release) -> Result<String, String> {
    if !AUTO_UPDATE_ENABLED {
        return Err("Atualização automática desativada nesta compilação.".into());
    }
    let bytes = net.get(&rel.url, 120).map_err(|_| "Falha ao baixar a atualização.")?;
    if bytes.len() as u64 != rel.size || sha256_hex(&bytes) != rel.sha256 {
        return Err("O pacote baixado não confere com a assinatura oficial.".into());
    }
    #[cfg(feature = "webos")]
    {
        let dir = stage_parent().join(format!("lgiptv-upd-{}", crate::util::now_ms()));
        std::fs::create_dir_all(&dir).map_err(|_| "Sem espaço temporário na TV.")?;
        let ipk = dir.join("lgiptv.ipk");
        if std::fs::write(&ipk, bytes.as_slice()).is_err() {
            let _ = std::fs::remove_dir_all(&dir);
            return Err("Não foi possível gravar o pacote na TV.".into());
        }
        let id = crate::webos::app_id();
        let ipk_str = ipk.to_string_lossy();
        let dir_str = dir.to_string_lossy();
        let script = format!(
            "OUT=/tmp/lgiptv-upd.log; : >\"$OUT\"; \
             luna-send -i -w 180000 luna://com.webos.appInstallService/dev/install '{{\"id\":\"{id}\",\"ipkUrl\":\"{ipk_str}\",\"subscribe\":true}}' >>\"$OUT\" 2>&1 </dev/null & \
             PID=$!; i=0; \
             while [ $i -lt 180 ]; do \
               grep -q '\"state\": *\"installed\"' \"$OUT\" && break; \
               grep -q -E '\"returnValue\": *false|\"state\": *\"[^\"]*(fail|error|cancel)' \"$OUT\" && break; \
               kill -0 \"$PID\" 2>/dev/null || break; \
               i=$((i + 1)); sleep 1; \
             done; \
             kill \"$PID\" 2>/dev/null || true; wait \"$PID\" 2>/dev/null || true; \
             rm -rf '{dir_str}'; \
             luna-send -n 1 luna://com.webos.applicationManager/launch '{{\"id\":\"{id}\"}}' >/dev/null 2>&1"
        );
        let cmd = format!("systemd-run --unit=lgiptv-upd-{} --collect /bin/sh -c '{}'", crate::util::now_ms(), script.replace('\'', "'\\''"));
        let payload = serde_json::json!({"command": cmd}).to_string();
        let status = std::process::Command::new("luna-send")
            .args(["-n", "1", "-w", "15000", "luna://org.webosbrew.hbchannel.service/exec", &payload])
            .status();
        let ok = status.as_ref().is_ok_and(|s| s.success());
        if !ok {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(if status.is_err() {
                "Homebrew Channel indisponível para instalar a atualização."
            } else {
                "A TV recusou iniciar a instalação."
            }.into());
        }
        Ok(format!("Instalando versão {}. O app vai reabrir.", rel.version))
    }
    #[cfg(not(feature = "webos"))]
    {
        let _ = bytes;
        Err("Instalação disponível apenas na TV webOS.".into())
    }
}

#[cfg(test)]
mod t {
    use super::*;
    use serde_json::json;

    #[test]
    fn sha256_confere_com_padrao() {
        assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn compara_versoes_e_valida_catalogo() {
        assert!(newer("1.2.4", "1.2.5"));
        assert!(newer("1.2.9", "1.2.10"));
        assert!(!newer("1.2.5", "1.2.5"));
        assert!(!newer("1.3.0", "1.2.9"));
        let sha = "a".repeat(64);
        let url = "https://github.com/monscriser/LUMAPROJECT/releases/download/v0.5.0/com.sharktie.iptv_1.2.5_arm.ipk";
        let feed = json!({"packages": [
            {"id": "com.monsluma", "manifest": {"id": "com.monsluma", "version": "0.5.0"}},
            {"id": "com.sharktie.iptv", "manifest": {"id": "com.sharktie.iptv", "version": "1.2.5", "ipkUrl": url, "ipkHash": {"sha256": sha}, "ipkSize": 1024}}
        ]});
        let rel = parse_feed(feed.to_string().as_bytes()).unwrap();
        assert_eq!(rel.version, "1.2.5");
        assert_eq!(rel.size, 1024);
        let bad = json!({"packages": [{"id": "com.sharktie.iptv", "manifest": {"id": "com.sharktie.iptv", "version": "1.2.5", "ipkUrl": "https://evil.test/x_arm.ipk", "ipkHash": {"sha256": sha}, "ipkSize": 1024}}]});
        assert!(parse_feed(bad.to_string().as_bytes()).is_err());
    }
}
