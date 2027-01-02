# MONSLUMA + LGIPTV

<!-- MonsLuma 0.5.2 · LGIPTV 1.2.7 -->

[English](README.md) · **Português (Brasil)** · [Español](README.es.md)

### Uma nova tela inicial e um player IPTV nativo para TVs LG webOS

O **MonsLuma** troca a tela inicial de TVs LG com root por oito temas, recomendações e a sua última série a um toque. O **LGIPTV** é o player que acompanha, agora reescrito como app nativo em Rust. Os dois funcionam juntos ou separados.

> **MonsLuma 0.5.2** permite instalar e atualizar o LGIPTV direto em **Configurações → Sistema**, usando o repositório oficial com verificação SHA-256. O **LGIPTV 1.2.7** agora tem **suporte automático a 3 idiomas (Português, Inglês e Espanhol)** detectados pelo idioma salvo na TV, menu de pulos acessível com um toque extra à direita no player, pulo por porcentagem (`0` a `9`) em filmes e séries, pareamento rápido do **MonsServer** pelo QR Code e atualizador integrado.
>
> Não inclui canais, listas ou contas: você precisa do seu próprio serviço de IPTV.

[Baixar MonsLuma 0.5.2](https://github.com/monscriser/LUMAPROJECT/releases/download/v0.5.2/com.monsluma_0.5.2_arm.ipk) · [Baixar LGIPTV 1.2.7](https://github.com/monscriser/LUMAPROJECT/releases/download/v0.5.2/com.sharktie.iptv_1.2.7_arm.ipk) · [Guia do MonsServer](docs/MONS-SERVER.md) · [Notas da versão](https://github.com/monscriser/LUMAPROJECT/releases/latest) · [Relatar um problema](https://github.com/monscriser/LUMAPROJECT/issues)

<p align="center">
  <img src="docs/temas/horizonte.jpg" width="49%" alt="Tema Horizonte do MonsLuma com a última série e o botão Continuar">
  <img src="docs/lgiptv/inicio.jpg" width="49%" alt="Início do LGIPTV com Continuar assistindo">
</p>
<p align="center">
  <img src="docs/temas/brasa.jpg" width="49%" alt="Tema Brasa do MonsLuma">
  <img src="docs/lgiptv/aovivo.jpg" width="49%" alt="Ao vivo no LGIPTV com favoritos e o programa atual">
</p>
<p align="center"><sub>MonsLuma, tema Horizonte · Início do LGIPTV · Tema Brasa · Ao vivo no LGIPTV.<br>Telas reais dos apps, geradas no PC em 1920×1080 com dados de demonstração. As dos temas foram capturadas na 0.4.6; no Horizonte, o HDMI agora ocupa o lugar de Apps.</sub></p>

## Visão geral

| Recurso | Detalhes |
| --- | --- |
| Launcher | Oito temas, dock de apps, clima, busca universal e soneca |
| Continuar assistindo | A última série e o episódio direto da tela inicial |
| Novidades da Semana | Filmes, séries e animes novos encontrados no seu catálogo |
| Brilho | Níveis manuais ou Modo Cinema, que segue o relógio |
| Player | Filmes, séries, ao vivo, guia, multitela, replay e fontes Xtream ou M3U |
| Configuração | QR Code: preencha a lista no celular, pela rede local |
| Pular abertura | Marcações da comunidade, e o app aprende o trecho que você ajustar |
| Sincronização | Opcional, com o seu próprio [MonsServer](docs/MONS-SERVER.md) (pareamento pelo QR Code) |
| Atualizações | MonsLuma e LGIPTV atualizam pelo repositório oficial com checagem SHA-256 |
| Idiomas | Português (Brasil), English e Español (automático pelo idioma salvo na TV) |
| Testado em | webOS 5.6 e webOS 10.3 |
| Conteúdo | Não incluído |

## Oito temas

Abra **Ajustes → Configurações do launcher → Temas**, escolha com as setas e pressione **OK**.

| **Geada** | **Maré** |
| --- | --- |
| [![Geada](docs/home.png)](docs/home.png) | [![Maré](docs/temas/mare.jpg)](docs/temas/mare.jpg) |
| Relógio central e dock flutuante | Saudação, clima e destaques |
| **Estação** | **Horizonte** |
| [![Estação](docs/temas/estacao.jpg)](docs/temas/estacao.jpg) | [![Horizonte](docs/temas/horizonte.jpg)](docs/temas/horizonte.jpg) |
| Categorias à esquerda e dock adaptável | A última série ocupa a tela |
| **Pulso** | **Florada** |
| [![Pulso](docs/temas/pulso.jpg)](docs/temas/pulso.jpg) | [![Florada](docs/temas/florada.jpg)](docs/temas/florada.jpg) |
| Atalhos coloridos por categoria | Destaque da semana acima dos apps |
| **Brasa** | **Coral** |
| [![Brasa](docs/temas/brasa.jpg)](docs/temas/brasa.jpg) | [![Coral](docs/temas/coral.jpg)](docs/temas/coral.jpg) |
| Banner de filme e Continue assistindo | Barra lateral com atalho Ao vivo |

## LGIPTV: o player

<p align="center">
  <img src="docs/lgiptv/filmes.jpg" width="49%" alt="LGIPTV">
  <img src="docs/lgiptv/episodios.jpg" width="49%" alt="LGIPTV">
</p>
<p align="center">
  <img src="docs/lgiptv/guia.jpg" width="100%" alt="LGIPTV">
</p>
<p align="center">
  <img src="docs/lgiptv/busca.jpg" width="49%" alt="LGIPTV">
  <img src="docs/lgiptv/ajustes.jpg" width="49%" alt="LGIPTV">
</p>
<p align="center"><sub>Filmes · Episódios · Guia · Busca · Configuração pelo celular. No guia, o quadro vazio mostra o canal na TV.</sub></p>

- **Início** retoma o que você estava vendo e mostra quanto falta.
- **Ao vivo** tem favoritos, categorias, guia, replay quando o provedor oferece e até quatro canais na tela. A TV pode tocar só um vídeo por vez.
- **Episódios** mostram onde você parou e o que já terminou. O histórico fica na TV. Com a chave do TMDB no MonsLuma, miniaturas e sinopses que faltam são completadas.
- **Busca** ignora acentos, mostra filmes e séries juntos e deixa o teclado à esquerda, com os resultados ao lado.
- **Canal que cai** é reaberto no player, no guia e na multitela.
- **Botões coloridos:** verde para áudio, amarelo para legendas, azul para pulos e vermelho para velocidade.

## Desempenho

Tempo entre apertar a tecla e o quadro pronto. Mesma sequência de teclas em uma LG 55UN7100PSA com webOS 5.6.2.

| Tela | Versão web | Rust | 5% mais lentos: web → Rust |
| --- | --- | --- | --- |
| Início | 24 ms | **8 ms** | 42 → 11 ms |
| Filmes | 26 ms | **6 ms** | 151 → 8 ms |

A primeira tela aparece em 0,5 a 0,7 s. Em um teste de 30 minutos, a memória ficou entre 27 e 29 MB. A grade de Filmes medida tinha poucos títulos. [Medições completas](lgiptv-rust/docs/PARIDADE.md).

## Instalação

1. Use uma TV LG com root e [Homebrew Channel](https://www.webosbrew.org/). O MonsLuma precisa de root.
2. Baixe os dois IPKs acima.
3. Instale com o [webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop).
4. No LGIPTV, abra **Ajustes** e leia o QR Code para informar a sua lista.
5. Para ter recomendações, informe a sua chave do TMDB nos ajustes do launcher.

> **Vem da versão web?** O app em Rust usa o mesmo ID e entra no lugar dela. A lista, os favoritos e o progresso não passam sozinhos. [Importe antes](lgiptv-rust/docs/MIGRACAO.md) ou configure de novo pelo QR Code.

<details>
<summary><b>Modo Cinema</b></summary>

Selecione **Brilho** e pressione **OK** até aparecer **Cinema**. Para restaurar o brilho, segure o botão vermelho por três segundos.

| Horário local | Nível |
| --- | --- |
| 06:00–19:00 | Normal |
| 19:00–23:00 | Noturno 1 |
| 23:00–06:00 | Noturno 2 |
</details>

## Novidades

```
0.3.0 ── cor adaptativa · soneca · favoritos e papéis de parede
0.3.1 ── pular abertura com várias fontes · Continuar assistindo
0.4.5 ── oito temas
0.4.6 ── Modo Cinema · cache de banners · dock do Estação
0.4.7 ── LGIPTV em Rust · novos favoritos · capas · Novidades depois de ligar
0.4.8 ── papel de parede escolhido continua em instalações novas
0.4.9 ── HDMI no Horizonte · avisos maiores · histórico de episódios e busca nova no LGIPTV
0.5.0 ── instalar/atualizar LGIPTV pelo MonsLuma · atualizador no LGIPTV · pareamento MonsServer no QR Code · guia MonsServer · volta do ao vivo no botão amarelo
0.5.1 ── atualizador compatível com jail do webOS · reabertura rápida após atualizar · URL do MonsServer normalizada
0.5.2 ── LGIPTV em 3 idiomas automáticos pela TV (PT-BR, EN, ES) · menu de pulos à direita no player · pulo por % (0-9) · melhoria no pulo de abertura da temporada
```

## Limites conhecidos

- Vídeo 4K/HDR, legendas e troca de faixa de áudio no LGIPTV ainda não foram conferidos em uma TV.
- No webOS 5, a TV toca um vídeo por vez na multitela.

## Código-fonte

[MonsLuma, Rust e SDL2](src/) · [LGIPTV, Rust](lgiptv-rust/) · [Guia do MonsServer](docs/MONS-SERVER.md)

## Créditos

- [ecklf/lg-luma](https://github.com/ecklf/lg-luma) — Base original do launcher nativo Luma
- [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv) — Base do player IPTV para webOS
- [webOS Homebrew Channel](https://www.webosbrew.org/) — Ecossistema homebrew webOS
- [TMDB](https://developer.themoviedb.org/) · [simple-justwatch-js](https://github.com/anthonyfranc/simple-justwatch-js) · [JustWatchAPI](https://github.com/kulboyIT/JustWatchAPI)
- [Wallhaven](https://wallhaven.cc/help/api) · [Bing-Wallpaper-Archive](https://github.com/npanuhin/Bing-Wallpaper-Archive) · [macOS-Wallpapers](https://github.com/LAYTAT/macOS-Wallpapers) · [GNOME Backgrounds](https://github.com/GNOME/gnome-backgrounds)
- [IntroDB](https://api.introdb.app/) · [SkipDB](https://github.com/SkipDB-TV/skipdb) · [TheIntroDB](https://theintrodb.org/) · [AniSkip](https://github.com/aniskip/aniskip-api) · [Open Anime Timestamps](https://github.com/jonbarrow/open-anime-timestamps) · [JumpSkip](https://github.com/JumpSkip/mpv-jumpskip) · [Open Skip Database](https://github.com/The-Open-Skip-Database/db)

Projeto não oficial, sem vínculo com a LG ou com os serviços mostrados. Nomes e logotipos pertencem aos seus donos.
