# MonsLuma e LG-IPTV para LG webOS

O **MonsLuma** substitui a tela inicial da TV e reúne apps, filmes, séries e canais ao vivo. Com o **LG-IPTV**, você pode abrir um destaque direto no player ou continuar a última série pelo controle remoto.

[Baixar MonsLuma 0.4.6](https://github.com/monscriser/LUMAPROJECT/releases/download/v0.4.6/com.monsluma_0.4.6_arm.ipk) · [Baixar LG-IPTV 1.0.35](https://github.com/monscriser/LUMAPROJECT/releases/download/v0.4.6/com.sharktie.iptv_custom_1.0.35_all.ipk) · [Notas da versão e hashes](https://github.com/monscriser/LUMAPROJECT/releases/tag/v0.4.6)

**Código-fonte** · [MonsLuma em Rust e SDL2](src/) · [LG-IPTV em HTML, CSS e JavaScript](lg-iptv/) · [Projeto completo em ZIP](https://github.com/monscriser/LUMAPROJECT/archive/refs/heads/main.zip)

![Horizonte com a última série assistida, temporada, episódio e botão Continuar](docs/temas/horizonte.jpg)

## Oito temas para a tela inicial

Abra **Ajustes → Configurações do launcher → Temas**. Use as setas para escolher e pressione **OK**. Selecione uma imagem abaixo para ampliá-la.

| Geada | Maré |
| --- | --- |
| [![Geada — Relógio central, dock flutuante e atalhos à direita.](docs/home.png)](docs/home.png) | [![Maré — Saudação, clima e conteúdo em destaque acima da dock.](docs/temas/mare.jpg)](docs/temas/mare.jpg) |
| Relógio central, dock flutuante e atalhos à direita. | Saudação, clima e conteúdo em destaque acima da dock. |

| Estação | Horizonte |
| --- | --- |
| [![Estação — Categorias à esquerda e uma dock que se adapta aos apps.](docs/temas/estacao.jpg)](docs/temas/estacao.jpg) | [![Horizonte — A última série ocupa a tela. Use **Continuar** para retomar o episódio.](docs/temas/horizonte.jpg)](docs/temas/horizonte.jpg) |
| Categorias à esquerda e uma dock que se adapta aos apps. | A última série ocupa a tela. Use **Continuar** para retomar o episódio. |

| Pulso | Florada |
| --- | --- |
| [![Pulso — Atalhos coloridos para animes, doramas, séries, filmes e novidades.](docs/temas/pulso.jpg)](docs/temas/pulso.jpg) | [![Florada — O destaque da semana fica logo acima dos apps e atalhos.](docs/temas/florada.jpg)](docs/temas/florada.jpg) |
| Atalhos coloridos para animes, doramas, séries, filmes e novidades. | O destaque da semana fica logo acima dos apps e atalhos. |

| Brasa | Coral |
| --- | --- |
| [![Brasa — A fileira **Continue assistindo** reúne os títulos recentes.](docs/temas/brasa.jpg)](docs/temas/brasa.jpg) | [![Coral — O menu lateral deixa espaço para o banner e as recomendações.](docs/temas/coral.jpg)](docs/temas/coral.jpg) |
| A fileira **Continue assistindo** reúne os títulos recentes. | O menu lateral deixa espaço para o banner e as recomendações. |


No Geada, Maré e Estação, a dock cresce ou diminui conforme os aplicativos disponíveis. Use as setas e **OK** para acessar Brilho, Recentes, Favoritos e Soneca. Os atalhos do controle continuam funcionando.

## Funções pelo controle remoto

| Seletor de temas | Ajustes no Estação |
| --- | --- |
| [![Seletor de temas — Escolha entre os oito temas. A opção em uso recebe a marca **Ativo**.](docs/temas/temas.jpg)](docs/temas/temas.jpg) | [![Ajustes no Estação — A dock permanece visível enquanto as setas navegam pelas configurações.](docs/settings.png)](docs/settings.png) |
| Escolha entre os oito temas. A opção em uso recebe a marca **Ativo**. | A dock permanece visível enquanto as setas navegam pelas configurações. |

| Brilho no Modo Cinema | Ao vivo no Coral |
| --- | --- |
| [![Brilho no Modo Cinema — O nome do modo aparece ao selecionar o ícone de sol.](docs/temas/cinema.jpg)](docs/temas/cinema.jpg) | [![Ao vivo no Coral — Selecione **Ao vivo** e pressione **OK** para abrir os canais no LG-IPTV.](docs/temas/aovivo.jpg)](docs/temas/aovivo.jpg) |
| O nome do modo aparece ao selecionar o ícone de sol. | Selecione **Ao vivo** e pressione **OK** para abrir os canais no LG-IPTV. |

*Capturas do MonsLuma 0.4.6 em 1920 × 1080, feitas com o renderizador nativo e dados de demonstração. O catálogo, o histórico e o clima variam conforme a configuração da TV.*

## O que mudou na versão 0.4.6

### Brilho por horário

Na tela inicial, selecione **Brilho** e pressione **OK** até aparecer **Cinema**. O ajuste acompanha o relógio da TV. Pressione OK novamente para passar aos níveis manuais. Para restaurar o brilho, segure o botão vermelho por três segundos.

| Horário local | Nível automático |
| --- | --- |
| 6h às 19h | Normal |
| 19h às 23h | Noturno 1 |
| 23h às 6h | Noturno 2 |

### Inicialização e cache

O launcher prioriza a primeira tela antes de carregar o catálogo. Quando há uma miniatura disponível, ele usa essa imagem para calcular o contraste do texto sem decodificar novamente o fundo inteiro.

O cache guarda até **oito banners** em disco e reaproveita até **32 resultados de busca** por 30 minutos. Com o TMDB configurado, Pulso, Florada, Brasa e Coral preparam o próximo banner enquanto o atual está na tela. A imagem, o título e o destino do botão mudam juntos.

## Integração com o LG-IPTV 1.0.35

- **Séries** — navegue pelas temporadas em ordem e use os botões de episódio anterior e próximo no player.
- **Progresso** — ao sair com Voltar, o player salva onde você parou. O Horizonte mostra a última série para retomar a reprodução.
- **Pular abertura** — use o botão quando houver marcações para o episódio. Também é possível ajustar os intervalos no menu Pulos.

O MonsLuma é um launcher nativo para TVs LG webOS com root. Para usar a integração completa, instale os dois IPKs, configure a fonte de conteúdo no player e o acesso ao TMDB no launcher. Quem já usa o LG-IPTV 1.0.35 pode atualizar apenas o MonsLuma. Os pacotes não incluem assinatura ou credenciais de IPTV.

[Documentação do LG-IPTV](lg-iptv/readme.md) · [Guia de desenvolvimento do MonsLuma](development.md)

## Créditos aos Projetos Originais

- [ecklf/lg-luma](https://github.com/ecklf/lg-luma) — Base original do launcher nativo Luma
- [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv) — Base do player IPTV para webOS
- [webOS Homebrew Channel](https://www.webosbrew.org/) — Ecossistema homebrew webOS
- [TMDB](https://developer.themoviedb.org/) · [simple-justwatch-js](https://github.com/anthonyfranc/simple-justwatch-js) · [JustWatchAPI](https://github.com/kulboyIT/JustWatchAPI)
- [Wallhaven](https://wallhaven.cc/help/api) · [Bing-Wallpaper-Archive](https://github.com/npanuhin/Bing-Wallpaper-Archive) · [macOS-Wallpapers](https://github.com/LAYTAT/macOS-Wallpapers) · [GNOME Backgrounds](https://github.com/GNOME/gnome-backgrounds)
- [IntroDB](https://api.introdb.app/) · [SkipDB](https://github.com/SkipDB-TV/skipdb) · [TheIntroDB](https://theintrodb.org/) · [AniSkip](https://github.com/aniskip/aniskip-api) · [Open Anime Timestamps](https://github.com/jonbarrow/open-anime-timestamps) · [JumpSkip](https://github.com/JumpSkip/mpv-jumpskip) · [Open Skip Database](https://github.com/The-Open-Skip-Database/db)
