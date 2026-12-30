//! Traz os dados da versão web, uma vez, de um arquivo `importar.json` na pasta de dados.
//! O arquivo tem a lista com senha: é apagado assim que entra. O que havia antes fica guardado
//! em `antes-da-importacao.json`, para desfazer.
use crate::store::Store;
use crate::util::J;
use serde_json::{Map, Value};
use std::path::Path;

/// Só o que o usuário criou. Caches ficam de fora: são refeitos.
const KEYS: [&str; 42] = [
    "skip_learned_v1",
    "iptv_profiles",
    "iptv_active_profile",
    "iptv_active_resolved_url",
    "iptv_custom_config",
    "iptv_m3u_config",
    "iptv_custom_epg_url",
    "iptv_source_type",
    "iptv_default_player",
    "iptv_favourites",
    "iptv_fav_groups",
    "iptv_fav_cats_live",
    "iptv_fav_cats_vod_m",
    "iptv_fav_cats_vod_s",
    "iptv_hidden_cats_live",
    "iptv_hidden_cats_vod_m",
    "iptv_hidden_cats_vod_s",
    "iptv_multiview_tiles",
    "vod_progress",
    "vod_watchlist",
    "vod_track_prefs",
    "vod_audio_pref",
    "vod_subs_pref",
    "vod_subs_size",
    "vod_sub_delay",
    "vod_sub_pos",
    "vod_sub_style",
    "vod_sub_colour",
    "vod_speed",
    "skip_prefs_v1",
    "skip_fix_v1",
    "catchup_favs",
    "catchup_pins",
    "session_pt",
    "monsserver_sync_v1",
    "os_api_key",
    "os_username",
    "os_password",
    "os_language",
    "assrt_token",
    "os_token",
    "os_token_ts",
];
/// Quantos itens entraram; None = não havia o que importar.
pub fn import(root: &Path, st: &Store) -> Option<usize> {
    let f = root.join("importar.json");
    let v = serde_json::from_slice::<Value>(&std::fs::read(&f).ok()?).ok();
    let n = v.as_ref().and_then(|v| v.as_object()).map(|m| apply(m, root, st));
    st.flush();
    // Ilegível também sai: pode ter senha dentro.
    let _ = std::fs::remove_file(&f);
    n
}
fn apply(m: &Map<String, Value>, root: &Path, st: &Store) -> usize {
    let old: Map<String, Value> = KEYS.iter().filter_map(|k| Some((k.to_string(), (*st.get(k)?).clone()))).collect();
    if !old.is_empty() {
        let p = root.join("antes-da-importacao.json");
        let _ = std::fs::write(&p, Value::Object(old).to_string());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
        }
    }
    let mut n = 0;
    // As capas consertadas têm o nome da fonte na chave.
    let covers = m.keys().map(String::as_str).filter(|k| k.starts_with("vod_covers_v1_"));
    for k in KEYS.into_iter().chain(covers) {
        let Some(v) = m.get(k).filter(|v| !v.is_null()) else { continue };
        // localStorage guarda texto; a maioria é JSON dentro do texto.
        let v = match v.as_str() {
            Some(s) => serde_json::from_str(s).unwrap_or(Value::String(s.into())),
            None => v.clone(),
        };
        if k == "vod_progress"
            && let (Some(new), Some(cur)) = (v.as_object(), st.get(k))
        {
            // Progresso mais novo daqui não volta atrás.
            let mut all = cur.as_object().cloned().unwrap_or_default();
            for (id, e) in new {
                if all.get(id).is_none_or(|x| x.n("ts") < e.n("ts")) {
                    all.insert(id.clone(), e.clone());
                }
            }
            st.set(k, Value::Object(all))
        } else {
            st.set(k, v)
        }
        n += 1
    }
    if let Some(p) = m.get("perfil_fixo") {
        crate::config::merge_fixed(st, p);
        n += 1
    }
    n
}
#[cfg(test)]
mod t {
    use super::*;
    use serde_json::json;
    #[test]
    fn importa_apaga_e_guarda_o_anterior() {
        let st = crate::store::temp();
        let root = st.dir().parent().unwrap().to_path_buf();
        st.set("vod_speed", json!(1.5));
        st.set("vod_progress", json!({"m:1": {"ts": 50, "pos": 9}}));
        std::fs::write(
            root.join("importar.json"),
            json!({"iptv_favourites": "[\"7\",\"8\"]", "iptv_active_profile": "p9", "vod_speed": "1", "vod_cache_x": "lixo", "vod_covers_v1_xt:x": "{\"m:1\":\"http://x/a.jpg\"}", "vod_progress": "{\"m:1\":{\"ts\":10,\"pos\":1},\"m:2\":{\"ts\":60,\"pos\":3}}", "perfil_fixo": {"server_url": "http://x", "username": "u", "password": "s"}}).to_string(),
        )
        .unwrap();
        assert_eq!(import(&root, &st), Some(6));
        assert_eq!(crate::library::fav_ids(&st), ["7", "8"]);
        assert_eq!(st.text("iptv_active_profile"), "p9");
        assert!(st.get("vod_cache_x").is_none());
        let p = st.get("vod_progress").unwrap();
        assert_eq!((p["m:1"].n("pos"), p["m:2"].n("pos")), (9.0, 3.0));
        assert_eq!(crate::config::profiles(&st).len(), 1);
        assert!(!root.join("importar.json").exists());
        assert!(std::fs::read_to_string(root.join("antes-da-importacao.json")).unwrap().contains("1.5"));
        assert_eq!(import(&root, &st), None);
    }
}
