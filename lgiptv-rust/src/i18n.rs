//! Tradução automática do LGIPTV em Português (Brasil), English e Español,
//! detectada pelo idioma salvo na TV webOS (ou nas preferências do MonsLuma).
use std::borrow::Cow;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Lang {
    Pt = 0,
    En = 1,
    Es = 2,
}

static CURRENT: AtomicU8 = AtomicU8::new(Lang::Pt as u8);

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Es,
        _ => Lang::Pt,
    }
}

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn parse(code: &str) -> Lang {
    let c = code.trim().to_ascii_lowercase();
    if c.starts_with("en") {
        Lang::En
    } else if c.starts_with("es") {
        Lang::Es
    } else {
        Lang::Pt
    }
}

/// Lê o idioma local (preferência do MonsLuma ou variável de ambiente LANG).
pub fn init_local() {
    if let Ok(bytes) = std::fs::read("/media/developer/com.monsluma/preferences.json")
        && let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && let Some(code) = v.get("language").and_then(|s| s.as_str())
        && !code.is_empty()
    {
        set(parse(code));
        return;
    }
    if let Ok(env) = std::env::var("LANG")
        && !env.is_empty()
        && !env.starts_with('C')
        && !env.starts_with("POSIX")
    {
        set(parse(&env));
    }
}

/// Traduz textos da interface para o idioma atual da TV. Em português tem custo zero.
pub fn tr(s: &str) -> Cow<'_, str> {
    let lang = current();
    if lang == Lang::Pt || s.is_empty() {
        return Cow::Borrowed(s);
    }
    if let Some(hit) = exact(s, lang) {
        return Cow::Borrowed(hit);
    }
    if let Some(dyn_s) = dynamic(s, lang) {
        return Cow::Owned(dyn_s);
    }
    Cow::Borrowed(s)
}

fn pick(lang: Lang, en: &'static str, es: &'static str) -> &'static str {
    match lang {
        Lang::En => en,
        Lang::Es => es,
        Lang::Pt => en,
    }
}

fn exact(s: &str, lang: Lang) -> Option<&'static str> {
    let (en, es) = match s {
        // Abas e seções principais
        "Início" => ("Home", "Inicio"),
        "Ao vivo" => ("Live TV", "En vivo"),
        "Filmes" => ("Movies", "Películas"),
        "Séries" => ("Series", "Series"),
        "Minha lista" => ("My list", "Mi lista"),
        "Buscar" => ("Search", "Buscar"),
        "Ajustes" => ("Settings", "Ajustes"),
        "Continuar assistindo" => ("Continue watching", "Continuar viendo"),
        "Favoritos" => ("Favorites", "Favoritos"),
        "Todos os canais" => ("All channels", "Todos los canales"),
        "Categorias" => ("Categories", "Categorías"),
        "Guia" => ("Guide", "Guía"),
        "Replay" => ("Catch-up", "Replay"),
        "Multitela" => ("Multiview", "Multipantalla"),
        "Assistir" => ("Watch", "Ver"),
        "Retomar" => ("Resume", "Reanudar"),
        "Recomeçar" => ("Start over", "Empezar de nuevo"),
        "Adicionar à lista" => ("Add to list", "Añadir a la lista"),
        "Remover da lista" => ("Remove from list", "Quitar de la lista"),
        "Episódios" => ("Episodes", "Episodios"),
        "Sem programação" => ("No schedule", "Sin programación"),
        "Carregando canais…" => ("Loading channels…", "Cargando canales…"),
        "Carregando categorias…" => ("Loading categories…", "Cargando categorías…"),
        "Nenhum resultado encontrado." => ("No results found.", "No se encontraron resultados."),
        "Configure sua lista em Ajustes." => ("Set up your list in Settings.", "Configura tu lista en Ajustes."),

        // Player e menus
        "Pausar" => ("Pause", "Pausar"),
        "Reproduzir" => ("Play", "Reproducir"),
        "Anterior" => ("Previous", "Anterior"),
        "Próximo" => ("Next", "Siguiente"),
        "Pular" => ("Skip", "Saltar"),
        "Pular abertura" => ("Skip intro", "Saltar intro"),
        "Pular recapitulação" => ("Skip recap", "Saltar resumen"),
        "Pular encerramento" => ("Skip outro", "Saltar cierre"),
        "Pular créditos" => ("Skip credits", "Saltar créditos"),
        "Abertura" => ("Intro", "Intro"),
        "Recapitulação" => ("Recap", "Resumen"),
        "Encerramento" => ("Outro", "Cierre"),
        "Créditos" => ("Credits", "Créditos"),
        "Áudio" => ("Audio", "Audio"),
        "Legendas" => ("Subtitles", "Subtítulos"),
        "Legendas online" => ("Online subtitles", "Subtítulos en línea"),
        "Velocidade" => ("Speed", "Velocidad"),
        "Pulos" => ("Skips", "Saltos"),
        "Desligada" => ("Off", "Desactivados"),
        "Desligado" => ("Off", "Desactivado"),
        "Ligado" => ("On", "Activado"),
        "Tamanho" => ("Size", "Tamaño"),
        "Cor" => ("Color", "Color"),
        "Posição" => ("Position", "Posición"),
        "Atraso" => ("Delay", "Retraso"),
        "Pequena" => ("Small", "Pequeño"),
        "Média" => ("Medium", "Mediano"),
        "Grande" => ("Large", "Grande"),
        "Branca" => ("White", "Blanco"),
        "Amarela" => ("Yellow", "Amarillo"),
        "Ciano" => ("Cyan", "Cian"),
        "Marcar agora" => ("Mark now", "Marcar ahora"),
        "Marcação apagada" => ("Marker cleared", "Marca eliminada"),
        "O fim precisa vir depois do início." => ("End must be after start.", "El final debe ser después del inicio."),
        "Canal adicionado aos favoritos" => ("Channel added to favorites", "Canal añadido a favoritos"),
        "Canal removido dos favoritos" => ("Channel removed from favorites", "Canal quitado de favoritos"),
        "O canal parou de responder." => ("Channel stopped responding.", "El canal dejó de responder."),
        "O servidor demorou demais para responder." => ("Server took too long to respond.", "El servidor tardó demasiado en responder."),
        "Não há endereço para este título." => ("No stream URL for this title.", "No hay dirección para este título."),
        "OK: escolher   ·   Laterais: ajustar   ·   Voltar: fechar" => (
            "OK: select   ·   Left/Right: adjust   ·   Back: close",
            "OK: elegir   ·   Lados: ajustar   ·   Volver: cerrar",
        ),
        "OK: escolher   ·   Voltar: fechar" => (
            "OK: select   ·   Back: close",
            "OK: elegir   ·   Volver: cerrar",
        ),

        // Ajustes, QR Code, MonsServer e Atualização
        "Configurar lista pelo celular" => ("Set up playlist by phone", "Configurar lista por móvil"),
        "Formato padrão" => ("Default format", "Formato predeterminado"),
        "Automático" => ("Automatic", "Automático"),
        "Verificar atualizações" => ("Check for updates", "Buscar actualizaciones"),
        "Atualizar LGIPTV" => ("Update LGIPTV", "Actualizar LGIPTV"),
        "Procurando atualização…" => ("Checking for updates…", "Buscando actualización…"),
        "Já está na versão mais recente" => ("Already up to date", "Ya tienes la versión más reciente"),
        "Conectado" => ("Connected", "Conectado"),
        "Desconectado" => ("Disconnected", "Desconectado"),
        "Não configurado" => ("Not configured", "No configurado"),
        _ => return None,
    };
    Some(pick(lang, en, es))
}

fn dynamic(s: &str, lang: Lang) -> Option<String> {
    if let Some(rest) = s.strip_prefix("Temporada ")
        && let Some((se, ep)) = rest.split_once(" · Episódio ")
    {
        return Some(match lang {
            Lang::En => format!("Season {se} · Episode {ep}"),
            Lang::Es => format!("Temporada {se} · Episodio {ep}"),
            Lang::Pt => s.to_owned(),
        });
    }
    if let Some(ep) = s.strip_prefix("Especiais · Episódio ") {
        return Some(match lang {
            Lang::En => format!("Specials · Episode {ep}"),
            Lang::Es => format!("Especiales · Episodio {ep}"),
            Lang::Pt => s.to_owned(),
        });
    }
    if let Some(rest) = s.strip_prefix("Próximo episódio em ")
        && let Some(secs) = rest.strip_suffix(" s  ·  OK para cancelar")
    {
        return Some(match lang {
            Lang::En => format!("Next episode in {secs} s  ·  OK to cancel"),
            Lang::Es => format!("Siguiente episodio en {secs} s  ·  OK para cancelar"),
            Lang::Pt => s.to_owned(),
        });
    }
    if let Some(rest) = s.strip_prefix("Versão ")
        && rest.ends_with(" disponível")
    {
        let ver = rest.trim_end_matches(" disponível");
        return Some(match lang {
            Lang::En => format!("Version {ver} available"),
            Lang::Es => format!("Versión {ver} disponible"),
            Lang::Pt => s.to_owned(),
        });
    }
    if let Some(rest) = s.strip_suffix(": início") {
        let base = exact(rest, lang).unwrap_or(rest);
        return Some(match lang {
            Lang::En => format!("{base}: start"),
            Lang::Es => format!("{base}: inicio"),
            Lang::Pt => s.to_owned(),
        });
    }
    if let Some(rest) = s.strip_suffix(": fim") {
        let base = exact(rest, lang).unwrap_or(rest);
        return Some(match lang {
            Lang::En => format!("{base}: end"),
            Lang::Es => format!("{base}: fin"),
            Lang::Pt => s.to_owned(),
        });
    }
    if let Some(rest) = s.strip_suffix(": apagar marcação") {
        let base = exact(rest, lang).unwrap_or(rest);
        return Some(match lang {
            Lang::En => format!("{base}: clear marker"),
            Lang::Es => format!("{base}: borrar marca"),
            Lang::Pt => s.to_owned(),
        });
    }
    None
}

#[cfg(test)]
mod t {
    use super::*;

    #[test]
    fn detecta_e_traduz_tres_idiomas() {
        assert_eq!(parse("pt-BR"), Lang::Pt);
        assert_eq!(parse("en-US"), Lang::En);
        assert_eq!(parse("es-419"), Lang::Es);
        assert_eq!(parse("fr-FR"), Lang::Pt);

        set(Lang::En);
        assert_eq!(tr("Início"), "Home");
        assert_eq!(tr("Pular abertura"), "Skip intro");
        assert_eq!(tr("Temporada 2 · Episódio 5"), "Season 2 · Episode 5");
        assert_eq!(tr("Abertura: início"), "Intro: start");

        set(Lang::Es);
        assert_eq!(tr("Filmes"), "Películas");
        assert_eq!(tr("Pular abertura"), "Saltar intro");
        assert_eq!(tr("Temporada 2 · Episódio 5"), "Temporada 2 · Episodio 5");
        assert_eq!(tr("Abertura: fim"), "Intro: fin");

        // Restaura PT para não afetar outros testes em paralelo.
        set(Lang::Pt);
        assert_eq!(tr("Início"), "Início");
    }
}
