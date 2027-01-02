# MONSLUMA + LGIPTV

<!-- MonsLuma 0.5.2 · LGIPTV 1.2.7 -->

**English** · [Português (Brasil)](README.pt-BR.md) · [Español](README.es.md)

### A new home screen and a native IPTV player for LG webOS TVs

**MonsLuma** replaces the home screen of rooted LG TVs with eight themes, recommendations and your last series one press away. **LGIPTV** is the matching player, now rewritten as a native app in Rust. They work together or separately.

> **MonsLuma 0.5.2** lets you install and update LGIPTV directly from **Settings → System**, using the official repository feed with SHA-256 verification. **LGIPTV 1.2.7** now supports **3 languages (English, Portuguese and Spanish)** automatically detected from the TV's saved language, adds quick access to the Skips menu by pressing Right past the last player button, percentage seeking (`0`–`9`) in movies and series, easy **MonsServer** QR pairing, and a built-in updater.
>
> No channels, playlists or accounts are included: you need your own IPTV service.

[Download MonsLuma 0.5.2](https://github.com/monscriser/LUMAPROJECT/releases/download/v0.5.2/com.monsluma_0.5.2_arm.ipk) · [Download LGIPTV 1.2.7](https://github.com/monscriser/LUMAPROJECT/releases/download/v0.5.2/com.sharktie.iptv_1.2.7_arm.ipk) · [MonsServer guide](docs/MONS-SERVER.md) · [Release notes](https://github.com/monscriser/LUMAPROJECT/releases/latest) · [Report an issue](https://github.com/monscriser/LUMAPROJECT/issues)

<p align="center">
  <img src="docs/temas/horizonte.jpg" width="49%" alt="MonsLuma Horizonte theme with the last series and Continue button">
  <img src="docs/lgiptv/inicio.jpg" width="49%" alt="LGIPTV Home with Continue watching">
</p>
<p align="center">
  <img src="docs/temas/brasa.jpg" width="49%" alt="MonsLuma Brasa theme">
  <img src="docs/lgiptv/aovivo.jpg" width="49%" alt="LGIPTV Live TV with favorites and what is on now">
</p>
<p align="center"><sub>MonsLuma, Horizonte theme · LGIPTV Home · Brasa theme · LGIPTV Live TV.<br>Real app screens rendered on a PC at 1920×1080 with demo data. Theme screens were captured on 0.4.6; on Horizonte, HDMI now takes the place of Apps. The apps are shown in Portuguese.</sub></p>

## Quick overview

| Feature | Details |
| --- | --- |
| Launcher | Eight themes, app dock, weather, universal search, sleep timer |
| Continue watching | The last series and episode straight from the home screen |
| Weekly releases | New movies, series and anime found in your own catalog |
| Brightness | Manual levels or Cinema mode, which follows the clock |
| Player | Movies, series, live TV, guide, multiview, replay and Xtream or M3U sources |
| Setup | QR Code: fill in your list on the phone, over the local network |
| Skip intro | Community markers, plus it learns the range you set |
| Sync | Optional, with your own [MonsServer](docs/MONS-SERVER.md) (QR Code pairing) |
| Updates | Both MonsLuma and LGIPTV update from the official feed with SHA-256 checks |
| Languages | English, Português (Brasil) and Español (automatic from TV language) |
| Tested on | webOS 5.6 and webOS 10.3 |
| Content | Not included |

## Eight themes

Open **Settings → Launcher settings → Temas** (themes), choose with the arrows and press **OK**.

| **Geada** | **Maré** |
| --- | --- |
| [![Geada](docs/home.png)](docs/home.png) | [![Maré](docs/temas/mare.jpg)](docs/temas/mare.jpg) |
| Central clock and floating dock | Greeting, weather and highlights |
| **Estação** | **Horizonte** |
| [![Estação](docs/temas/estacao.jpg)](docs/temas/estacao.jpg) | [![Horizonte](docs/temas/horizonte.jpg)](docs/temas/horizonte.jpg) |
| Categories on the left, adaptive dock | The last series fills the screen |
| **Pulso** | **Florada** |
| [![Pulso](docs/temas/pulso.jpg)](docs/temas/pulso.jpg) | [![Florada](docs/temas/florada.jpg)](docs/temas/florada.jpg) |
| Colorful category shortcuts | Weekly highlight above your apps |
| **Brasa** | **Coral** |
| [![Brasa](docs/temas/brasa.jpg)](docs/temas/brasa.jpg) | [![Coral](docs/temas/coral.jpg)](docs/temas/coral.jpg) |
| Movie banner and Continue watching | Sidebar with live TV shortcut |

## LGIPTV: the player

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
<p align="center"><sub>Movies · Episodes · Guide · Search · Phone setup. In the guide, the empty box plays the channel on the TV.</sub></p>

- **Home** resumes what you were watching and shows how much is left.
- **Live TV** has favorites, categories, guide, replay when the provider offers it, and up to four channels on screen. The TV may play only one video at a time.
- **Episodes** show where you stopped and what you have finished. History stays on the TV. With a TMDB key set in MonsLuma, missing pictures and summaries are filled in.
- **Search** ignores accents, shows movies and series together and keeps the keyboard on the left with the results beside it.
- **A channel that drops** is reopened in the player, the guide and multiview.
- **Color buttons:** green for audio, yellow for subtitles, blue for skips, red for speed.

## Performance

Time from a key press to the finished frame. Same key sequence on an LG 55UN7100PSA with webOS 5.6.2.

| Screen | Web version | Rust | Slowest 5%: web → Rust |
| --- | --- | --- | --- |
| Home | 24 ms | **8 ms** | 42 → 11 ms |
| Movies | 26 ms | **6 ms** | 151 → 8 ms |

The first screen appears in 0.5 to 0.7 s. In a 30-minute test, memory stayed between 27 and 29 MB. The Movies grid measured had few titles. [Full measurements (Portuguese)](lgiptv-rust/docs/PARIDADE.md).

## Installation

1. Use a rooted LG TV with [Homebrew Channel](https://www.webosbrew.org/). MonsLuma needs root.
2. Download the two IPKs above.
3. Install them with [webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop).
4. In LGIPTV, open **Settings** and scan the QR Code to enter your list.
5. For recommendations, enter your TMDB key in the launcher settings.

> **Coming from the web version?** The Rust app uses the same ID and replaces it. Your list, favorites and progress are not carried over automatically. [Import them first (guide in Portuguese)](lgiptv-rust/docs/MIGRACAO.md) or set the app up again via QR Code.

<details>
<summary><b>Cinema mode</b></summary>

Select **Brightness** and press **OK** until **Cinema** appears. Hold the red button for three seconds to restore the brightness.

| Local time | Level |
| --- | --- |
| 06:00–19:00 | Normal |
| 19:00–23:00 | Night 1 |
| 23:00–06:00 | Night 2 |
</details>

## What's new

```
0.3.0 ── adaptive color · sleep timer · favorites and wallpapers
0.3.1 ── skip intro from several sources · Continue watching
0.4.5 ── eight themes
0.4.6 ── Cinema mode · banner cache · Estação dock
0.4.7 ── LGIPTV in Rust · new favorites · covers · weekly releases after boot
0.4.8 ── chosen wallpaper kept on new installations
0.4.9 ── HDMI on Horizonte · larger notices · LGIPTV episode history and new search
0.5.0 ── install/update LGIPTV from MonsLuma · LGIPTV updater · MonsServer QR pairing & guide · yellow button Live TV fix
0.5.1 ── webOS jail-safe updater · fast reopen after update · MonsServer URL normalization
0.5.2 ── LGIPTV automatic 3-language support from TV (EN, PT-BR, ES) · Skips menu via extra Right press · 0-9 % seek · season intro skip priority fix
```

## Known limits

- 4K/HDR video, subtitles and audio track switching in LGIPTV have not been checked on a TV yet.
- On webOS 5, the TV plays one video at a time in multiview.

## Source code

[MonsLuma, Rust and SDL2](src/) · [LGIPTV, Rust](lgiptv-rust/) · [MonsServer guide](docs/MONS-SERVER.md)

## Credits

- [ecklf/lg-luma](https://github.com/ecklf/lg-luma) — Original base of the native Luma launcher
- [sharktie/lg-iptv](https://github.com/sharktie/lg-iptv) — Base of the IPTV player for webOS
- [webOS Homebrew Channel](https://www.webosbrew.org/) — webOS homebrew ecosystem
- [TMDB](https://developer.themoviedb.org/) · [simple-justwatch-js](https://github.com/anthonyfranc/simple-justwatch-js) · [JustWatchAPI](https://github.com/kulboyIT/JustWatchAPI)
- [Wallhaven](https://wallhaven.cc/help/api) · [Bing-Wallpaper-Archive](https://github.com/npanuhin/Bing-Wallpaper-Archive) · [macOS-Wallpapers](https://github.com/LAYTAT/macOS-Wallpapers) · [GNOME Backgrounds](https://github.com/GNOME/gnome-backgrounds)
- [IntroDB](https://api.introdb.app/) · [SkipDB](https://github.com/SkipDB-TV/skipdb) · [TheIntroDB](https://theintrodb.org/) · [AniSkip](https://github.com/aniskip/aniskip-api) · [Open Anime Timestamps](https://github.com/jonbarrow/open-anime-timestamps) · [JumpSkip](https://github.com/JumpSkip/mpv-jumpskip) · [Open Skip Database](https://github.com/The-Open-Skip-Database/db)

Unofficial project, not affiliated with LG or the services shown. Names and logos belong to their owners.
