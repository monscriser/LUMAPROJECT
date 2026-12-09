# LUMAPROJECT (MonsLuma + LG-IPTV)

Customização completa de tela inicial (**Home**) e player **IPTV** para TVs **LG webOS** (testado em **webOS 5** e **webOS 25**), construída em cima dos projetos open-source **Luma** e **LG-IPTV**, com integração TMDB, Favoritos, Recentes no botão azul, otimização de boot e pulo automático/manual de aberturas e encerramentos via múltiplas APIs públicas.

> **Privacidade:** este repositório contém apenas o código-fonte público. **Nenhuma credencial de IPTV, chave de API, IP ou dado pessoal está incluído.** Cada usuário configura seus próprios dados diretamente nas configurações do app na TV.

---

## Tela Inicial na TV (MonsLuma)

![Tela Inicial do MonsLuma na TV](docs/screenshots/01-home.png)

*Captura real em 1920×1080 direto da TV LG webOS 25: relógio, clima, abas de mídia (Animes, Filmes, Séries), trilhos TMDB, dock de aplicativos e pílulas de Economia de energia e Soneca.*

---

## Prints de Validação Real na TV

### Botão Azul — Recentes do IPTV
Acesso instantâneo ao histórico de filmes e episódios assistidos no LG-IPTV (lido diretamente do armazenamento local do app na TV), com atalho para continuar ou avançar para o próximo episódio:

![Botão Azul Recentes](docs/screenshots/02-blue-recentes.png)

### Botão Verde — Favoritos com Voltar Nível por Nível
Favoritos organizados por categoria (**Animes**, **Filmes**, **Séries**) com navegação de retorno passo a passo (`Episódios` → `Temporadas` → `Favoritos` → `Home`):

| Favoritos (Botão Verde) | Episódios da Temporada |
| :---: | :---: |
| ![Favoritos](docs/screenshots/03-favorites-overlay.png) | ![Episódios](docs/screenshots/04-favorites-episodes.png) |

| 1º Voltar (recua para o seletor de temporada) |
| :---: |
| ![Voltar 1 nível](docs/screenshots/05-favorites-back-level1.png) |

### LG-IPTV — Pular Abertura Automático (APIs) e Manual (`Pulos`)
Detecção automática dos tempos de abertura, recapitulação, encerramento e créditos usando múltiplas APIs públicas — com resolução automática de `imdb_id` até para títulos localizados em português (mesmo quando o servidor Xtream não envia `tmdb_id`/`imdb_id`) e fallback manual preservado:

| Botão `Pular abertura · OK` no tempo exato (`5:14`) | Após apertar OK — pulo concluído (`5:32`) |
| :---: | :---: |
| ![Pular abertura](docs/screenshots/06-iptv-skip-pill.png) | ![Após pular abertura](docs/screenshots/07-iptv-after-skip.png) |

| Menu `Pulos` (pulo automático + marcação manual por episódio) |
| :---: |
| ![Menu Pulos](docs/screenshots/08-iptv-pulos-menu.png) |

---

## Principais Recursos

### MonsLuma (Launcher / Home para webOS)
- **Abas de mídia integradas (Animes, Filmes, Séries)** com trilhos TMDB, detalhes de filme/série, temporadas e abertura direta no LG-IPTV.
- **Botão Azul (Recentes):** lista em tempo real dos últimos filmes e episódios assistidos no LG-IPTV com progresso salvo.
- **Botão Verde (Favoritos):** toque rápido abre seus favoritos; toque longo favorita/desfavorita o título focado; **Voltar** recua um nível por vez antes de fechar.
- **Pílulas rápidas na Home:** controle de **Economia de energia / brilho** e temporizador **Soneca** (`sleepTimer`).
- **Otimização de boot no webOS 25:** lançamento antecipado do manifesto (`lockable: false`), fechamento proativo do `coverUI` e redução do tempo de inicialização.

### LG-IPTV Customizado (`lg-iptv/`)
- **Pular abertura / encerramento multi-API** em [`lg-iptv/js/player/skip.js`](lg-iptv/js/player/skip.js):
  - **Séries:** consulta em paralelo **IntroDB**, **SkipDB** e **TheIntroDB** (com suporte a `tmdb_id` e `imdb_id`).
  - **Animes:** consulta **AniSkip** (resolução de MAL ID via Jikan com fallback automático para **AniList GraphQL**), além das APIs acima e fallback sob demanda para **Open Anime Timestamps**.
  - **Resolução automática de títulos:** quando o servidor Xtream omite `imdb_id`/`tmdb_id`, resolve o `imdb_id` pelo título (incluindo títulos em português) via **Cinemeta** com cache local.
  - **Configuração manual preservada:** quando nenhuma API possui dados (ou para ajustar o tempo), o menu **Pulos** permite marcar início e fim manualmente (`Marcar agora`), sobrescrevendo o banco de dados localmente.
- **Sincronização confiável de progresso (`Continue` e `Recentes`):** gravação consistente em `vod_progress` e suporte a deep links `play_movie`, `play_series` e `play_episode`.

---

## Estrutura do Repositório

- `/` — Código-fonte do **MonsLuma** (Rust / SDL2, `tv-helper`, scripts de Home takeover e testes).
- [`lg-iptv/`](lg-iptv/) — Código-fonte customizado do **LG-IPTV** (HTML/JS/CSS + build Babel ES5 em `dist/`).
- [`docs/screenshots/`](docs/screenshots/) — Capturas reais de validação feitas na TV.

---

## Instalação e Configuração

1. Baixe o pacote `.ipk` na aba **[Releases](https://github.com/monscriser/LUMAPROJECT/releases)** (ou compile a partir do código-fonte conforme [`development.md`](development.md)).
2. Instale na TV LG com root via **webOS Homebrew Channel** ou `ares-install`.
3. Configure **suas próprias credenciais** diretamente pela interface da TV:
   - **MonsLuma → Configurações:** chave de API do TMDB, cidade do clima e dados do seu servidor IPTV (Xtream).
   - **LG-IPTV → Configurações:** URL do servidor, usuário e senha do seu provedor IPTV (ou preencha localmente `lg-iptv/config/config.js` antes de empacotar — nunca suba esse arquivo preenchido).

---

## Referências e Créditos aos Projetos Originais

Este projeto só existe graças aos projetos open-source e bases comunitárias abaixo:

### Projetos Base
- **Luma (webOS Home Launcher):** [ecklf/lg-luma](https://github.com/ecklf/lg-luma) — projeto original no qual o MonsLuma é baseado.
- **LG-IPTV:** [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv) — player IPTV original para webOS no qual nossas melhorias de player e pulo foram construídas.
- **webOS Homebrew Channel:** [webosbrew.org](https://www.webosbrew.org/) — ecossistema de root, instalação e serviços homebrew para LG webOS.

### APIs e Bancos de Dados de Pular Abertura / Encerramento
- **IntroDB:** [api.introdb.app](https://api.introdb.app/)
- **SkipDB:** [SkipDB-TV/skipdb](https://github.com/SkipDB-TV/skipdb)
- **TheIntroDB:** [theintrodb.org](https://theintrodb.org/) · [TheIntroDB/theintrodb-npm](https://github.com/TheIntroDB/theintrodb-npm)
- **AniSkip:** [aniskip/aniskip-api](https://github.com/aniskip/aniskip-api)
- **Open Anime Timestamps:** [jonbarrow/open-anime-timestamps](https://github.com/jonbarrow/open-anime-timestamps)
- **JumpSkip (referência de arquitetura multi-fonte):** [JumpSkip/mpv-jumpskip](https://github.com/JumpSkip/mpv-jumpskip)
- **Open Skip Database (referência):** [The-Open-Skip-Database/db](https://github.com/The-Open-Skip-Database/db)

### Metadados e Serviços Públicos
- **TMDB (The Movie Database):** [themoviedb.org](https://www.themoviedb.org/)
- **Cinemeta (Stremio):** [v3-cinemeta.strem.io](https://v3-cinemeta.strem.io/)
- **Jikan (MyAnimeList API):** [jikan.moe](https://jikan.moe/)
- **AniList GraphQL API:** [anilist.co](https://anilist.co/)
- **Open-Meteo:** [open-meteo.com](https://open-meteo.com/)

---

## Licença

Respeita as licenças dos projetos originais: veja [`license`](license) para o MonsLuma (baseado em `ecklf/lg-luma`) e `lg-iptv/package.json` (ISC, baseado em `sharktie/lg-iptv`).
