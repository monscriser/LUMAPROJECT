# LUMAPROJECT — MonsLuma + LG-IPTV (webOS 5 & webOS 25)

Launcher nativo em Rust/SDL2 para Smart TVs LG webOS (fork de [ecklf/lg-luma](https://github.com/ecklf/lg-luma)) integrado ao player [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv) customizado, com foco em fluidez pelo controle remoto, cores adaptativas de alto contraste, novidades reais de streaming cruzadas com o catálogo IPTV e pular abertura automático multi-API.

> **Privacidade:** Nenhuma credencial pessoal de IPTV, token, chave de pareamento, servidor privado ou localização pessoal está incluída neste repositório ou na release.

[Baixar o MonsLuma 0.4.6](https://github.com/monscriser/LUMAPROJECT/releases/download/v0.4.6/com.monsluma_0.4.6_arm.ipk) · [Baixar o LG-IPTV 1.0.35](https://github.com/monscriser/LUMAPROJECT/releases/download/v0.4.6/com.sharktie.iptv_custom_1.0.35_all.ipk)

---

## Novidades do MonsLuma 0.4.6

- **Brilho** agora inclui o Modo Cinema. Com o brilho em Desligado, pressione OK uma vez para ativar. O horário local da TV determina o nível. Das 6h às 19h, o brilho fica normal. Às 19h começa o Noturno 1 e às 23h o Noturno 2. Pressione OK novamente para voltar aos níveis manuais. Segure o botão vermelho por 3 segundos para restaurar o brilho.
- **Estação** mantém a dock visível no menu rápido e em Ajustes. O controle continua navegando nas opções do menu.
- **Inicialização** prioriza a primeira tela, adia o carregamento do catálogo e evita decodificar o papel de parede inteiro uma segunda vez quando há uma miniatura.
- **Banners** usam até oito espaços em disco e reutilizam até 32 resultados de busca de imagens por 30 minutos. Pulso, Florada e Brasa passam a preparar a próxima imagem como o Coral quando há uma chave TMDB configurada. O título e o link mudam junto com a imagem.
- **LG-IPTV** segue na versão 1.0.35. Quem já usa essa versão só precisa atualizar o launcher.

## Temas e navegação

Em **Ajustes → Temas**, escolha Geada, Maré, Estação, Horizonte, Pulso, Florada, Brasa ou Coral.

- Geada, Maré e Estação ajustam a dock conforme os apps disponíveis. Use as setas e OK para acessar brilho, recentes e favoritos. Os atalhos do controle continuam disponíveis.
- Horizonte usa a última série assistida no LG-IPTV como destaque quando há imagem disponível.
- Pulso, Florada, Brasa e Coral exibem destaques da semana com acesso ao player. No Coral, a troca aguarda o banner horizontal e o texto de Ajustes fica visível. O botão Ao vivo abre a lista de canais.

## LG-IPTV 1.0.35

- Volte ao episódio anterior ou avance pelo player. Ao sair com Voltar, o player grava o progresso.
- Navegue pelas temporadas em ordem com as setas. A versão inclui correções nas capas, na sincronização do catálogo e no botão Pular abertura. Os intervalos dependem dos dados disponíveis para cada episódio.
- Os dois aplicativos consultam este repositório para buscar atualizações.

Instale os dois IPKs para usar a integração completa. Configure sua fonte de conteúdo no player e o acesso ao TMDB no launcher. Os pacotes não incluem uma assinatura de IPTV.

[Documentação do player](lg-iptv/readme.md)

## Capturas históricas de versões anteriores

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

## Créditos aos Projetos Originais

- [ecklf/lg-luma](https://github.com/ecklf/lg-luma) — Base original do launcher nativo Luma
- [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv) — Base do player IPTV para webOS
- [webOS Homebrew Channel](https://www.webosbrew.org/) — Ecossistema homebrew webOS
- [TMDB](https://developer.themoviedb.org/) · [simple-justwatch-js](https://github.com/anthonyfranc/simple-justwatch-js) · [JustWatchAPI](https://github.com/kulboyIT/JustWatchAPI)
- [Wallhaven](https://wallhaven.cc/help/api) · [Bing-Wallpaper-Archive](https://github.com/npanuhin/Bing-Wallpaper-Archive) · [macOS-Wallpapers](https://github.com/LAYTAT/macOS-Wallpapers) · [GNOME Backgrounds](https://github.com/GNOME/gnome-backgrounds)
- [IntroDB](https://api.introdb.app/) · [SkipDB](https://github.com/SkipDB-TV/skipdb) · [TheIntroDB](https://theintrodb.org/) · [AniSkip](https://github.com/aniskip/aniskip-api) · [Open Anime Timestamps](https://github.com/jonbarrow/open-anime-timestamps) · [JumpSkip](https://github.com/JumpSkip/mpv-jumpskip) · [Open Skip Database](https://github.com/The-Open-Skip-Database/db)
