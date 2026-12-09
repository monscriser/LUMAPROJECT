# LUMAPROJECT (MonsLuma + LG-IPTV)

Customização completa de tela inicial (**Home**) e player **IPTV** para TVs **LG webOS** (testado em **webOS 5** e **webOS 25**), construída em cima dos projetos open-source **Luma** e **LG-IPTV**, com abas **Animes · Doramas · Séries · Filmes · Novidades da Semana**, cruzamento inteligente com seu catálogo IPTV, sistema de **Wallpapers Estáticos Online**, Favoritos, Recentes no botão azul, otimização de boot e pulo automático/manual de aberturas via múltiplas APIs públicas.

> **Privacidade:** este repositório contém apenas o código-fonte público. **Nenhuma credencial de IPTV, chave de API, IP ou dado pessoal está incluído.** Cada usuário configura seus próprios dados diretamente nas configurações do app na TV.

---

## Tela Inicial na TV (MonsLuma)

![Tela Inicial do MonsLuma na TV](docs/screenshots/01-home.png)

*Captura real em 1920×1080 direto da TV LG webOS 25: nova barra superior limpa (`Animes · Doramas · Séries · Filmes · Novidades da Semana · Busca`), relógio, clima, trilhos TMDB, dock de aplicativos e pílulas de Economia de energia e Soneca.*

---

## Prints de Validação Real na TV

### Botão Azul — Recentes do IPTV
Acesso instantâneo ao histórico de filmes e episódios assistidos no LG-IPTV (lido diretamente do armazenamento local do app na TV), com atalho para continuar ou avançar para o próximo episódio:

![Botão Azul Recentes](docs/screenshots/02-blue-recentes.png)

### Botão Verde — Favoritos com Voltar Nível por Nível
Toque rápido abre **Favoritos**; segurar o botão Verde por **650 ms** favorita/desfavorita instantaneamente o título focado (em qualquer aba, detalhes ou Novidades da Semana), com navegação de retorno passo a passo (`Episódios` → `Temporadas` → `Favoritos` → `Home`):

| Favoritos (Botão Verde) | Episódios da Temporada |
| :---: | :---: |
| ![Favoritos](docs/screenshots/03-favorites-overlay.png) | ![Episódios](docs/screenshots/04-favorites-episodes.png) |

| 1º Voltar (recua para o seletor de temporada) |
| :---: |
| ![Voltar 1 nível](docs/screenshots/05-favorites-back-level1.png) |

### LG-IPTV — Pular Abertura Automático (APIs) e Manual (`Pulos`)
Detecção automática dos tempos de abertura, recapitulação, encerramento e créditos usando múltiplas APIs públicas — com resolução automática de `imdb_id` até para títulos em português e fallback manual preservado:

| Botão `Pular abertura · OK` no tempo exato (`5:14`) | Após apertar OK — pulo concluído (`5:32`) |
| :---: | :---: |
| ![Pular abertura](docs/screenshots/06-iptv-skip-pill.png) | ![Após pular abertura](docs/screenshots/07-iptv-after-skip.png) |

| Menu `Pulos` (pulo automático + marcação manual por episódio) |
| :---: |
| ![Menu Pulos](docs/screenshots/08-iptv-pulos-menu.png) |

---

## Principais Recursos

### MonsLuma (Launcher / Home para webOS)
- **Nova barra superior limpa:** **`Animes` · `Doramas` · `Séries` · `Filmes` · `Novidades da Semana` · `🔍`** (Configurações acessíveis pelo relógio ou botão de Configurações do controle).
- **Aba Doramas (`Doramas na Netflix`):** K-Dramas atualizados do catálogo Netflix Brasil via TMDB, filtrados pelo que está disponível no seu IPTV.
- **Rotação inteligente pós-boot:** no 1º boot exibe as novidades semanais; nas rotações seguintes alterna aleatoriamente por sessão para não repetir sempre os mesmos títulos.
- **Aba "Novidades da Semana" (cruzamento inteligente com IPTV):**
  - Consulta os lançamentos reais dos últimos **7 dias** no Brasil via **JustWatch GraphQL** (gratuito, sem API key, com data real de entrada na plataforma) + fallback **TMDB**.
  - Índice O(N) otimizado reaproveitando o catálogo Xtream já em memória (por `tmdb_id`, `imdb_id` e título normalizado sem `4K`/`FHD`/`HD`/`DUBLADO`/`LEGENDADO`).
  - Exibe **exclusivamente** títulos disponíveis no seu IPTV, sem duplicados, com filtros por tipo (*Filmes*, *Séries*, *Animes*), plataforma (*Netflix*, *Prime Video*, *HBO Max*, *Disney+*, *Demais plataformas*), *Adicionados hoje*, *Novas temporadas* e *Novos episódios* — ocultando categorias vazias.
  - Atualização automática a cada **24 h**, botão **Atualizar** manual com cooldown, data/hora da última atualização, selo **NOVO**, limite de **5 MB** e abertura direta no LG-IPTV.
- **Sistema de Wallpapers Estáticos Online (`Configurações → Plano de fundo → Wallpapers Online`):**
  - Abas **Explorar** (6 categorias: *Natureza*, *Cidades*, *Espaço*, *Abstratos*, *Minimalistas* e *Apple*) e **Meus Wallpapers** + botão **Restaurar padrão**.
  - Baixa somente o wallpaper escolhido pelo usuário, convertendo automaticamente para **JPEG estático 1920×1080 (16:9, 150–400 KB)** compatível com webOS 5, funcionando **100% offline** e persistindo após reiniciar.
  - **Limite rígido de 10 MB** com indicador ao vivo de espaço usado/livre, separação entre salvos permanentes e cache temporário e proteção contra exclusão do wallpaper ativo.
- **Botão Azul (Recentes) e Botão Verde (Favoritos):** acesso rápido ao histórico do IPTV e favoritos com feedback instantâneo em 650 ms.
- **Carregamento confiável de capas:** retry automático após 15 s e suporte a redirects de CDN.
- **Boot otimizado no webOS 25:** lançamento antecipado do manifesto (`lockable: false`), fechamento proativo do `coverUI` e `homeAutoLaunch` preservado.

### LG-IPTV Customizado (`lg-iptv/`)
- **Pular abertura / encerramento multi-API** ([`lg-iptv/js/player/skip.js`](lg-iptv/js/player/skip.js)): IntroDB, SkipDB, TheIntroDB (`tmdb_id` + `imdb_id`), AniSkip (Jikan + fallback AniList GraphQL), Open Anime Timestamps (fallback sob demanda) e resolução automática de `imdb_id` via Cinemeta — mantendo a marcação manual no menu **Pulos**.
- **Progresso sincronizado (`Continue` e `Recentes`):** gravação consistente em `vod_progress` e deep links `play_movie`, `play_series` e `play_episode`.

---

## Instalação e Configuração

1. Baixe o pacote `.ipk` na aba **[Releases](https://github.com/monscriser/LUMAPROJECT/releases)** (ou compile conforme [`development.md`](development.md)).
2. Instale na TV LG com root via **webOS Homebrew Channel** ou `ares-install`.
3. Configure **suas próprias credenciais** diretamente pela interface na TV (chave TMDB e conta Xtream IPTV).

---

## Referências e Créditos aos Projetos Originais

Este projeto só existe graças aos projetos open-source e bases comunitárias abaixo:

### Projetos Base
- **Luma (webOS Home Launcher):** [ecklf/lg-luma](https://github.com/ecklf/lg-luma)
- **LG-IPTV:** [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv)
- **webOS Homebrew Channel:** [webosbrew.org](https://www.webosbrew.org/)

### Novidades de Streaming e Metadados
- **JustWatch (GraphQL BR):** [anthonyfranc/simple-justwatch-js](https://github.com/anthonyfranc/simple-justwatch-js) · [kulboyIT/JustWatchAPI](https://github.com/kulboyIT/JustWatchAPI)
- **TMDB (The Movie Database):** [developer.themoviedb.org](https://developer.themoviedb.org/)
- **Streaming Availability (referência):** [movieofthenight/streaming-availability-api](https://github.com/movieofthenight/streaming-availability-api) · [ts-streaming-availability](https://github.com/movieofthenight/ts-streaming-availability)
- **Watchmode (referência):** [api.watchmode.com/docs](https://api.watchmode.com/docs)
- **Cinemeta:** [v3-cinemeta.strem.io](https://v3-cinemeta.strem.io/) · **Jikan:** [jikan.moe](https://jikan.moe/) · **AniList:** [anilist.co](https://anilist.co/) · **Open-Meteo:** [open-meteo.com](https://open-meteo.com/)

### Repositórios de Wallpapers Estáticos
- **Bing Wallpaper Archive:** [npanuhin/Bing-Wallpaper-Archive](https://github.com/npanuhin/Bing-Wallpaper-Archive)
- **macOS Wallpapers:** [LAYTAT/macOS-Wallpapers](https://github.com/LAYTAT/macOS-Wallpapers)
- **GNOME Backgrounds (CC-BY-SA):** [GNOME/gnome-backgrounds](https://github.com/GNOME/gnome-backgrounds)
- **Wallhaven API:** [wallhaven.cc/help/api](https://wallhaven.cc/help/api)

### APIs de Pular Abertura / Encerramento
- **IntroDB:** [api.introdb.app](https://api.introdb.app/)
- **SkipDB:** [SkipDB-TV/skipdb](https://github.com/SkipDB-TV/skipdb)
- **TheIntroDB:** [theintrodb.org](https://theintrodb.org/) · [TheIntroDB/theintrodb-npm](https://github.com/TheIntroDB/theintrodb-npm)
- **AniSkip:** [aniskip/aniskip-api](https://github.com/aniskip/aniskip-api)
- **Open Anime Timestamps:** [jonbarrow/open-anime-timestamps](https://github.com/jonbarrow/open-anime-timestamps)
- **JumpSkip:** [JumpSkip/mpv-jumpskip](https://github.com/JumpSkip/mpv-jumpskip)
- **Open Skip Database:** [The-Open-Skip-Database/db](https://github.com/The-Open-Skip-Database/db)

---

## Licença

Respeita as licenças dos projetos originais: veja [`license`](license) para o MonsLuma (baseado em `ecklf/lg-luma`) e `lg-iptv/package.json` (ISC, baseado em `sharktie/lg-iptv`).
