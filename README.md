# LUMAPROJECT (MonsLuma + LG-IPTV)

Customização completa de tela inicial (**Home**) e player **IPTV** para TVs **LG webOS** (testado em **webOS 5** e **webOS 25**), construída em cima dos projetos open-source **Luma** e **LG-IPTV**, com abas **Animes · Doramas · Séries · Filmes · Novidades da Semana**, cruzamento inteligente com seu catálogo IPTV, sistema de **Wallpapers Estáticos Online**, Favoritos, Recentes no botão azul, otimização de boot e pulo automático/manual de aberturas via múltiplas APIs públicas.

> **Privacidade:** este repositório contém apenas o código-fonte público. **Nenhuma credencial de IPTV, chave de API, IP ou dado pessoal está incluído.** Cada usuário configura seus próprios dados diretamente nas configurações do app na TV.

---

## Telas Iniciais Reais nas TVs (webOS 25 & webOS 5)

| LG webOS 25 (com Wallpaper baixado via Wallpapers Online) | LG webOS 5 (rotação independente por sessão) |
| :---: | :---: |
| ![Home webOS 25](docs/screenshots/01-home.png) | ![Home webOS 5](docs/screenshots/01b-home-webos5.png) |

---

## Prints de Validação Real na TV

### Wallpapers Estáticos Online (`Configurações → Plano de fundo → Wallpapers Online`)
Abas **Explorar** (6 categorias: *Natureza*, *Cidades*, *Espaço*, *Abstratos*, *Minimalistas* e *Apple*) e **Meus Wallpapers** + botão **Restaurar padrão**, limite rígido de **10 MB** com indicador ao vivo, conversão para **JPEG estático 1920×1080 16:9 (150–400 KB)** compatível com webOS 5 e uso 100% offline:

![Wallpapers Online](docs/screenshots/09-wallpapers-online.png)

### Botão Azul — Recentes do IPTV
Acesso instantâneo ao histórico de filmes e episódios assistidos no LG-IPTV, com atalho para continuar ou avançar para o próximo episódio:

![Botão Azul Recentes](docs/screenshots/02-blue-recentes.png)

### Botão Verde — Favoritos com Voltar Nível por Nível
Toque rápido abre **Favoritos**; segurar o botão Verde por **650 ms** favorita/desfavorita instantaneamente o título focado (em qualquer aba, detalhes ou Novidades da Semana), com navegação de retorno passo a passo (`Episódios` → `Temporadas` → `Favoritos` → `Home`):

| Favoritos (Botão Verde) | Episódios da Temporada | 1º Voltar (Seletor de Temporada) |
| :---: | :---: | :---: |
| ![Favoritos](docs/screenshots/03-favorites-overlay.png) | ![Episódios](docs/screenshots/04-favorites-episodes.png) | ![Voltar 1 nível](docs/screenshots/05-favorites-back-level1.png) |

### LG-IPTV — Pular Abertura Automático (APIs) e Manual (`Pulos`)
Detecção automática dos tempos de abertura, recapitulação, encerramento e créditos usando múltiplas APIs públicas — com resolução automática de `imdb_id` até para títulos em português e fallback manual preservado:

| Botão `Pular abertura · OK` (`5:14`) | Pulo concluído (`5:32`) | Menu `Pulos` (auto + manual) |
| :---: | :---: | :---: |
| ![Pular abertura](docs/screenshots/06-iptv-skip-pill.png) | ![Após pular](docs/screenshots/07-iptv-after-skip.png) | ![Menu Pulos](docs/screenshots/08-iptv-pulos-menu.png) |

---

## Principais Recursos

### MonsLuma (Launcher / Home para webOS)
- **Nova barra superior limpa:** **`Animes` · `Doramas` · `Séries` · `Filmes` · `Novidades da Semana` · `🔍`** (Configurações acessíveis pelo relógio ou botão do controle).
- **Aba Doramas (`Doramas na Netflix`):** K-Dramas atualizados do catálogo Netflix Brasil via TMDB, filtrados pelo seu IPTV, com novidades semanais no 1º boot e rotação aleatória nas rotações seguintes.
- **Aba "Novidades da Semana" (cruzamento inteligente com IPTV):**
  - Lançamentos reais dos últimos **7 dias** no Brasil via **JustWatch GraphQL** (gratuito, sem API key, data real de entrada na plataforma) + fallback **TMDB**.
  - Índice O(N) otimizado reaproveitando o catálogo Xtream já em memória (por `tmdb_id`, `imdb_id` e título normalizado sem `4K`/`FHD`/`HD`/`DUBLADO`/`LEGENDADO`).
  - Exibe **exclusivamente** títulos disponíveis no seu IPTV, sem duplicados, com filtros por tipo (*Filmes*, *Séries*, *Animes*), plataforma (*Netflix*, *Prime Video*, *HBO Max*, *Disney+*, *Demais plataformas*), *Adicionados hoje*, *Novas temporadas* e *Novos episódios* — ocultando categorias vazias.
  - Atualização automática diária (a cada **24 h**), limite de **5 MB**, navegação fluida pelo controle e abertura direta no LG-IPTV.
- **Sistema de Wallpapers Estáticos Online:** limite de **10 MB**, conversão **1920×1080 16:9 JPEG (150–400 KB)**, offline após download, persistente após reiniciar e proteção contra exclusão do wallpaper ativo.
- **Favoritos (650 ms), Capas com retry automático (15 s) e Boot otimizado no webOS 25.**

### LG-IPTV Customizado (`lg-iptv/`)
- **Pular abertura / encerramento multi-API** ([`lg-iptv/js/player/skip.js`](lg-iptv/js/player/skip.js)): IntroDB, SkipDB, TheIntroDB (`tmdb_id` + `imdb_id`), AniSkip (Jikan + fallback AniList GraphQL), Open Anime Timestamps e Cinemeta — preservando a marcação manual no menu **Pulos**.
- **Progresso sincronizado (`Continue` e `Recentes`)** e deep links `play_movie`, `play_series` e `play_episode`.

---

## Instalação e Configuração

1. Baixe o pacote `.ipk` na aba **[Releases](https://github.com/monscriser/LUMAPROJECT/releases)** (ou compile conforme [`development.md`](development.md)).
2. Instale na TV LG com root via **webOS Homebrew Channel** ou `ares-install`.
3. Configure **suas próprias credenciais** diretamente pela interface na TV (chave TMDB e conta Xtream IPTV).

---

## Referências e Créditos aos Projetos Originais

### Projetos Base
- **Luma (webOS Home Launcher):** [ecklf/lg-luma](https://github.com/ecklf/lg-luma)
- **LG-IPTV:** [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv)
- **webOS Homebrew Channel:** [webosbrew.org](https://www.webosbrew.org/)

### Novidades de Streaming e Metadados
- **JustWatch (GraphQL BR):** [anthonyfranc/simple-justwatch-js](https://github.com/anthonyfranc/simple-justwatch-js) · [kulboyIT/JustWatchAPI](https://github.com/kulboyIT/JustWatchAPI)
- **TMDB:** [developer.themoviedb.org](https://developer.themoviedb.org/)
- **Streaming Availability (referência):** [movieofthenight/streaming-availability-api](https://github.com/movieofthenight/streaming-availability-api) · [ts-streaming-availability](https://github.com/movieofthenight/ts-streaming-availability)
- **Watchmode (referência):** [api.watchmode.com/docs](https://api.watchmode.com/docs)
- **Cinemeta:** [v3-cinemeta.strem.io](https://v3-cinemeta.strem.io/) · **Jikan:** [jikan.moe](https://jikan.moe/) · **AniList:** [anilist.co](https://anilist.co/) · **Open-Meteo:** [open-meteo.com](https://open-meteo.com/)

### Repositórios de Wallpapers Estáticos
- **Bing Wallpaper Archive:** [npanuhin/Bing-Wallpaper-Archive](https://github.com/npanuhin/Bing-Wallpaper-Archive)
- **macOS Wallpapers:** [LAYTAT/macOS-Wallpapers](https://github.com/LAYTAT/macOS-Wallpapers)
- **GNOME Backgrounds (CC-BY-SA):** [GNOME/gnome-backgrounds](https://github.com/GNOME/gnome-backgrounds)
- **Wallhaven API:** [wallhaven.cc/help/api](https://wallhaven.cc/help/api)

### APIs de Pular Abertura / Encerramento
- **IntroDB:** [api.introdb.app](https://api.introdb.app/) · **SkipDB:** [SkipDB-TV/skipdb](https://github.com/SkipDB-TV/skipdb) · **TheIntroDB:** [theintrodb.org](https://theintrodb.org/) · [TheIntroDB/theintrodb-npm](https://github.com/TheIntroDB/theintrodb-npm) · **AniSkip:** [aniskip/aniskip-api](https://github.com/aniskip/aniskip-api) · **Open Anime Timestamps:** [jonbarrow/open-anime-timestamps](https://github.com/jonbarrow/open-anime-timestamps) · **JumpSkip:** [JumpSkip/mpv-jumpskip](https://github.com/JumpSkip/mpv-jumpskip) · **Open Skip Database:** [The-Open-Skip-Database/db](https://github.com/The-Open-Skip-Database/db)

---

## Licença

Respeita as licenças dos projetos originais: veja [`license`](license) para o MonsLuma (baseado em `ecklf/lg-luma`) e `lg-iptv/package.json` (ISC, baseado em `sharktie/lg-iptv`).
