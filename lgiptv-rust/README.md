# LGIPTV em Rust

App nativo do LGIPTV (visual Sessão) para TVs LG webOS. Substitui a versão web 1.0.36, com o mesmo ID (`com.sharktie.iptv`).

- [Paridade e testes](docs/PARIDADE.md)
- [Migração e volta à versão antiga](docs/MIGRACAO.md)

## Instalar
Baixe `com.sharktie.iptv_1.1.6_arm.ipk` na [página de versões](https://github.com/monscriser/LUMAPROJECT/releases/latest) e instale com o webOS Dev Manager.

O pacote não traz lista, conta ou senha. Informe a sua em **Ajustes**, pelo controle ou pelo QR Code.
**Quem vem da versão web:** a lista, os favoritos e o progresso não passam sozinhos. Rode o importador antes ([como fazer](docs/MIGRACAO.md)) ou configure de novo.

## Compilar
Tudo roda no Linux ou no WSL, com Rust e o alvo `armv7-unknown-linux-gnueabi`.

    # testes no PC
    CARGO_TARGET_DIR=<pasta de compilação> cargo test --lib

    # binário da TV
    WEBOS_NDK=<toolchain webOS> SDL_WEBOS=<SDL-webOS compilado> sh tools/build-webos.sh --release

    # pacote: binário (já sem símbolos), SDL-webOS, ares-package.js, id, versão, título
    node tools/package.mjs <lgiptv> <SDL_WEBOS> <ares-package.js> com.sharktie.iptv 1.1.6 "IPTV player"

Ao mudar a versão, atualize `Cargo.toml` e `Cargo.lock`: a compilação usa `--locked`.
O pacote sai em `dist/`.

## Ferramentas
- `tools/mock-server.mjs`: servidor de mentira para testar no PC.
- `tools/dedo.c`: controle remoto simulado na TV (`108` aperta, `108*5` repete, `108@4000` segura). Ignora a tecla 116, que desliga a TV.
- Arquivos em `/tmp` da TV: `lgiptv-tempo.on` registra a latência, `lgiptv-mudo` abre vídeos sem som, `lgiptv-video.log.on` registra as mensagens do reprodutor (contém endereços: não compartilhe).

## Licenças
Textos em `licencas/` e `assets/fonts/OFL.txt`. Confira-os antes de distribuir o app.
