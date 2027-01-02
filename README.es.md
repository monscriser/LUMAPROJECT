# MONSLUMA + LGIPTV

<!-- MonsLuma 0.5.2 · LGIPTV 1.2.7 -->

[English](README.md) · [Português (Brasil)](README.pt-BR.md) · **Español**

### Una nueva pantalla de inicio y un reproductor IPTV nativo para TV LG webOS

**MonsLuma** reemplaza la pantalla de inicio de los TV LG con root por ocho temas, recomendaciones y tu última serie a un toque. **LGIPTV** es el reproductor que lo acompaña, ahora reescrito como app nativa en Rust. Funcionan juntos o por separado.

> **MonsLuma 0.5.2** permite instalar y actualizar LGIPTV directamente desde **Ajustes → Sistema**, usando el repositorio oficial con verificación SHA-256. **LGIPTV 1.2.7** ahora incluye **soporte automático para 3 idiomas (Español, Inglés y Portugués)** detectados por el idioma guardado en el TV, acceso rápido al menú de saltos pulsando Derecha al final del reproductor, salto por porcentaje (`0`–`9`) en películas y series, emparejamiento rápido de **MonsServer** con QR y actualizador integrado.
>
> No incluye canales, listas ni cuentas: necesitas tu propio servicio de IPTV.

[Descargar MonsLuma 0.5.2](https://github.com/monscriser/LUMAPROJECT/releases/download/v0.5.2/com.monsluma_0.5.2_arm.ipk) · [Descargar LGIPTV 1.2.7](https://github.com/monscriser/LUMAPROJECT/releases/download/v0.5.2/com.sharktie.iptv_1.2.7_arm.ipk) · [Guía de MonsServer](docs/MONS-SERVER.md) · [Notas de la versión](https://github.com/monscriser/LUMAPROJECT/releases/latest) · [Informar de un problema](https://github.com/monscriser/LUMAPROJECT/issues)

<p align="center">
  <img src="docs/temas/horizonte.jpg" width="49%" alt="Tema Horizonte de MonsLuma con la última serie y el botón Continuar">
  <img src="docs/lgiptv/inicio.jpg" width="49%" alt="Inicio de LGIPTV con Continuar viendo">
</p>
<p align="center">
  <img src="docs/temas/brasa.jpg" width="49%" alt="Tema Brasa de MonsLuma">
  <img src="docs/lgiptv/aovivo.jpg" width="49%" alt="TV en vivo en LGIPTV con favoritos y el programa actual">
</p>
<p align="center"><sub>MonsLuma, tema Horizonte · Inicio de LGIPTV · Tema Brasa · TV en vivo en LGIPTV.<br>Pantallas reales de las apps, generadas en PC a 1920×1080 con datos de demostración. Las de los temas son de la 0.4.6; en Horizonte, HDMI ocupa ahora el lugar de Apps. Las apps se muestran en portugués.</sub></p>

## Resumen

| Función | Detalles |
| --- | --- |
| Launcher | Ocho temas, dock de apps, clima, búsqueda universal y temporizador |
| Continuar viendo | La última serie y el episodio desde la pantalla de inicio |
| Novedades de la semana | Películas, series y anime nuevos encontrados en tu catálogo |
| Brillo | Niveles manuales o Modo Cinema, que sigue el reloj |
| Reproductor | Películas, series, TV en vivo, guía, multipantalla, replay y fuentes Xtream o M3U |
| Configuración | Código QR: completa tu lista en el móvil, por la red local |
| Saltar intro | Marcas de la comunidad, y la app aprende el tramo que ajustes |
| Sincronización | Opcional, con tu propio [MonsServer](docs/MONS-SERVER.md) (emparejamiento con QR) |
| Actualizaciones | MonsLuma y LGIPTV se actualizan desde el repositorio oficial con SHA-256 |
| Idiomas | Español, English y Português (Brasil) (automático según el idioma del TV) |
| Probado en | webOS 5.6 y webOS 10.3 |
| Contenido | No incluido |

## Ocho temas

Abre **Ajustes → Ajustes del lanzador → Temas**, elige con las flechas y pulsa **OK**.

| **Geada** | **Maré** |
| --- | --- |
| [![Geada](docs/home.png)](docs/home.png) | [![Maré](docs/temas/mare.jpg)](docs/temas/mare.jpg) |
| Reloj central y dock flotante | Saludo, clima y destacados |
| **Estação** | **Horizonte** |
| [![Estação](docs/temas/estacao.jpg)](docs/temas/estacao.jpg) | [![Horizonte](docs/temas/horizonte.jpg)](docs/temas/horizonte.jpg) |
| Categorías a la izquierda y dock adaptable | La última serie ocupa la pantalla |
| **Pulso** | **Florada** |
| [![Pulso](docs/temas/pulso.jpg)](docs/temas/pulso.jpg) | [![Florada](docs/temas/florada.jpg)](docs/temas/florada.jpg) |
| Accesos de colores por categoría | Destacado de la semana sobre las apps |
| **Brasa** | **Coral** |
| [![Brasa](docs/temas/brasa.jpg)](docs/temas/brasa.jpg) | [![Coral](docs/temas/coral.jpg)](docs/temas/coral.jpg) |
| Banner de película y Continuar viendo | Barra lateral con acceso a TV en vivo |

## LGIPTV: el reproductor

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
<p align="center"><sub>Películas · Episodios · Guía · Búsqueda · Configuración con el móvil. En la guía, el recuadro vacío muestra el canal en el TV.</sub></p>

- **Inicio** retoma lo que estabas viendo y muestra cuánto falta.
- **En vivo** tiene favoritos, categorías, guía, replay si el proveedor lo ofrece y hasta cuatro canales en pantalla. El TV puede reproducir solo un vídeo a la vez.
- **Episodios** con el punto donde te quedaste y lo que ya terminaste. El historial se queda en el TV. Con la clave de TMDB en MonsLuma se completan las miniaturas y sinopsis que faltan.
- **Búsqueda** sin distinguir acentos, con películas y series juntas, el teclado a la izquierda y los resultados al lado.
- **Un canal que se cae** se vuelve a abrir en el reproductor, la guía y la multipantalla.
- **Botones de colores:** verde para audio, amarillo para subtítulos, azul para saltos y rojo para velocidad.

## Rendimiento

Tiempo entre pulsar la tecla y el cuadro listo. Misma secuencia de teclas en un LG 55UN7100PSA con webOS 5.6.2.

| Pantalla | Versión web | Rust | 5% más lentos: web → Rust |
| --- | --- | --- | --- |
| Inicio | 24 ms | **8 ms** | 42 → 11 ms |
| Películas | 26 ms | **6 ms** | 151 → 8 ms |

La primera pantalla aparece en 0,5 a 0,7 s. En una prueba de 30 minutos, la memoria se mantuvo entre 27 y 29 MB. La cuadrícula de Películas medida tenía pocos títulos. [Mediciones completas (en portugués)](lgiptv-rust/docs/PARIDADE.md).

## Instalación

1. Usa un TV LG con root y [Homebrew Channel](https://www.webosbrew.org/). MonsLuma necesita root.
2. Descarga los dos IPK de arriba.
3. Instálalos con [webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop).
4. En LGIPTV, abre **Ajustes** y escanea el código QR para introducir tu lista.
5. Para ver recomendaciones, introduce tu clave de TMDB en los ajustes del launcher.

> **¿Vienes de la versión web?** La app en Rust usa el mismo ID y la reemplaza. Tu lista, los favoritos y el progreso no pasan solos. [Impórtalos antes (guía en portugués)](lgiptv-rust/docs/MIGRACAO.md) o configura la app de nuevo con el código QR.

<details>
<summary><b>Modo Cinema</b></summary>

Selecciona el icono del sol y pulsa **OK** hasta que aparezca **Cinema**. Para restaurar el brillo, mantén pulsado el botón rojo tres segundos.

| Hora local | Nivel |
| --- | --- |
| 06:00–19:00 | Normal |
| 19:00–23:00 | Nocturno 1 |
| 23:00–06:00 | Nocturno 2 |
</details>

## Novedades

```
0.3.0 ── color adaptativo · temporizador · favoritos y fondos
0.3.1 ── saltar intro con varias fuentes · Continuar viendo
0.4.5 ── ocho temas
0.4.6 ── Modo Cinema · caché de banners · dock de Estação
0.4.7 ── LGIPTV en Rust · nuevos favoritos · carátulas · novedades al encender
0.4.8 ── el fondo elegido se conserva en instalaciones nuevas
0.4.9 ── HDMI en Horizonte · avisos más grandes · historial de episodios y nueva búsqueda en LGIPTV
0.5.0 ── instalar/actualizar LGIPTV desde MonsLuma · actualizador en LGIPTV · emparejamiento MonsServer con QR y guía · arreglo del botón amarillo en vivo
0.5.1 ── actualizador compatible con el jail de webOS · reapertura rápida · normalización de URL de MonsServer
0.5.2 ── LGIPTV en 3 idiomas automáticos por el TV (ES, EN, PT-BR) · menú de saltos a la derecha en el reproductor · salto por % (0-9) · mejora en el salto de intro de temporada
```

## Límites conocidos

- El vídeo 4K/HDR, los subtítulos y el cambio de pista de audio en LGIPTV aún no se han comprobado en un TV.
- En webOS 5, el TV reproduce un vídeo a la vez en la multipantalla.

## Código fuente

[MonsLuma, Rust y SDL2](src/) · [LGIPTV, Rust](lgiptv-rust/) · [Guía de MonsServer](docs/MONS-SERVER.md)

## Créditos

- [ecklf/lg-luma](https://github.com/ecklf/lg-luma) — Base original del launcher nativo Luma
- [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv) — Base del reproductor IPTV para webOS
- [webOS Homebrew Channel](https://www.webosbrew.org/) — Ecosistema homebrew de webOS
- [TMDB](https://developer.themoviedb.org/) · [simple-justwatch-js](https://github.com/anthonyfranc/simple-justwatch-js) · [JustWatchAPI](https://github.com/kulboyIT/JustWatchAPI)
- [Wallhaven](https://wallhaven.cc/help/api) · [Bing-Wallpaper-Archive](https://github.com/npanuhin/Bing-Wallpaper-Archive) · [macOS-Wallpapers](https://github.com/LAYTAT/macOS-Wallpapers) · [GNOME Backgrounds](https://github.com/GNOME/gnome-backgrounds)
- [IntroDB](https://api.introdb.app/) · [SkipDB](https://github.com/SkipDB-TV/skipdb) · [TheIntroDB](https://theintrodb.org/) · [AniSkip](https://github.com/aniskip/aniskip-api) · [Open Anime Timestamps](https://github.com/jonbarrow/open-anime-timestamps) · [JumpSkip](https://github.com/JumpSkip/mpv-jumpskip) · [Open Skip Database](https://github.com/The-Open-Skip-Database/db)

Proyecto no oficial, sin relación con LG ni con los servicios mostrados. Los nombres y logotipos pertenecen a sus dueños.
