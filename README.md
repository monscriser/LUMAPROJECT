# LUMAPROJECT — MonsLuma + LG-IPTV (webOS 5 & webOS 25)

Launcher nativo em Rust/SDL2 para Smart TVs LG webOS (fork de [ecklf/lg-luma](https://github.com/ecklf/lg-luma)) integrado ao player [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv) customizado, com foco em fluidez pelo controle remoto, cores adaptativas de alto contraste, novidades reais de streaming cruzadas com o catálogo IPTV e pular abertura automático multi-API.

> **Privacidade:** Nenhuma credencial pessoal de IPTV, token, chave de pareamento, servidor privado ou localização pessoal está incluída neste repositório ou na release.

---

## Capturas de Tela (TVs reais webOS 5 e webOS 25)

### Home com Cor Adaptativa por Região (webOS 5 — wallpaper claro / neve)
![Home webOS 5 com cor adaptativa](docs/screenshots/01-home.png)

### Home com Cor Adaptativa Mista (webOS 25 — céu escuro + nuvem clara)
![Home webOS 25](docs/screenshots/01b-home-webos25.png)

### Wallpapers Estáticos Online · Recentes (Botão Azul) · Favoritos (Botão Verde)
| Wallpapers Online | Recentes (Azul) | Favoritos (Verde) |
|---|---|---|
| ![Wallpapers Online](docs/screenshots/09-wallpapers-online.png) | ![Recentes](docs/screenshots/02-blue-recentes.png) | ![Favoritos](docs/screenshots/03-favorites-overlay.png) |

### Pular Abertura Multi-API no LG-IPTV
| Botão Pular Abertura | Pós-Pulo | Menu Pulos (Manual) |
|---|---|---|
| ![Pular Abertura](docs/screenshots/06-iptv-skip-pill.png) | ![Pós-Pulo](docs/screenshots/07-iptv-after-skip.png) | ![Menu Pulos](docs/screenshots/08-iptv-pulos-menu.png) |

---

## Principais Funcionalidades

### MonsLuma (Launcher Home)
- **Barra superior limpa:** `Animes · Doramas · Séries · Filmes · Novidades da Semana · 🔍`.
- **Cores adaptativas independentes por região:** amostra automaticamente o brilho do wallpaper ativo (online, upload ou embutido) separadamente para **Data/Saudação** e **Clima**, alternando entre tinta escura (`#11151C`) em fundos claros e branca em fundos escuros sem caixas opacas.
- **Soneca com cancelamento em 1 clique (`×`):** botão compacto `×` ao lado da pílula da Soneca na Home (e linha *Desligar soneca* em *Configurações → Sistema*).
- **Aba Doramas (`Doramas na Netflix`)** e **Novidades da Semana:** cruzamento real dos últimos 7 dias no Brasil (**JustWatch GraphQL** + **TMDB**) contra o catálogo IPTV Xtream, exibindo apenas títulos disponíveis no IPTV.
- **Favoritos em 4 categorias (`Animes`, `Doramas`, `Séries`, `Filmes`):** reclassificação automática via TMDB `/tv/{id}` para manter animes (ex.: *One Piece*) e doramas na linha correta, sem duplicações, e retorno gradual nível por nível no botão Voltar.
- **Wallpapers Estáticos Online (`Configurações → Plano de fundo → Wallpapers Online`):** 6 categorias (*Natureza*, *Cidades*, *Espaço*, *Abstratos*, *Minimalistas*, *Apple*), limite de 10 MB, conversão para JPEG 1920×1080 16:9 compatível com webOS 5 e uso 100% offline.
- **Boot otimizado no webOS 25** e compatibilidade total com **webOS 5**.

### LG-IPTV Customizado (`lg-iptv/`)
- **Pular abertura/encerramento automático multi-API:** IntroDB, SkipDB, TheIntroDB, AniSkip (via Jikan/AniList) e Cinemeta, mantendo a marcação manual no menu **Pulos**.
- **Recentes e Continue** integrados ao launcher.

---

## Créditos aos Projetos Originais

- [ecklf/lg-luma](https://github.com/ecklf/lg-luma) — Base original do launcher nativo Luma
- [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv) — Base do player IPTV para webOS
- [webOS Homebrew Channel](https://www.webosbrew.org/) — Ecossistema homebrew webOS
- [TMDB](https://developer.themoviedb.org/) · [simple-justwatch-js](https://github.com/anthonyfranc/simple-justwatch-js) · [JustWatchAPI](https://github.com/kulboyIT/JustWatchAPI)
- [Wallhaven](https://wallhaven.cc/help/api) · [Bing-Wallpaper-Archive](https://github.com/npanuhin/Bing-Wallpaper-Archive) · [macOS-Wallpapers](https://github.com/LAYTAT/macOS-Wallpapers) · [GNOME Backgrounds](https://github.com/GNOME/gnome-backgrounds)
- [IntroDB](https://api.introdb.app/) · [SkipDB](https://github.com/SkipDB-TV/skipdb) · [TheIntroDB](https://theintrodb.org/) · [AniSkip](https://github.com/aniskip/aniskip-api) · [Open Anime Timestamps](https://github.com/jonbarrow/open-anime-timestamps) · [JumpSkip](https://github.com/JumpSkip/mpv-jumpskip) · [Open Skip Database](https://github.com/The-Open-Skip-Database/db)
