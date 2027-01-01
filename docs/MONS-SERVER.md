# MonsServer: Guia de Instalação e Configuração

O **MonsServer** é um servidor opcional e gratuito (Cloudflare Workers + D1 Free Tier) para sincronizar entre as suas TVs LG (**MonsLuma** e **LGIPTV**) e o celular (**MonsFlix**):
- Progresso de filmes e episódios (Continuar assistindo)
- Minha Lista (filmes e séries salvos)

**Privacidade:** o MonsServer nunca recebe nem armazena credenciais IPTV, URLs de servidor IPTV ou chaves TMDB. Cada dispositivo usa um token individual revogável (guardado apenas como hash SHA-256 no banco D1).

---

## 1. Como criar o seu próprio MonsServer grátis na Cloudflare

1. Crie uma conta gratuita em [dash.cloudflare.com](https://dash.cloudflare.com) (não exige cartão de crédito para Workers + D1 no plano gratuito).
2. Instale o [Node.js](https://nodejs.org/) (v20 ou superior) no PC.
3. No diretório do servidor, execute o script de publicação:
   - **Windows (PowerShell):**
     ```powershell
     powershell -ExecutionPolicy Bypass -File scripts\deploy.ps1
     ```
   - **Linux / macOS:**
     ```bash
     bash scripts/deploy.sh
     ```
4. O script faz login na Cloudflare, cria o banco D1 (`monsdb`), aplica as migrations e publica o Worker no endereço:
   ```text
   https://monsserver.<seu-subdominio>.workers.dev
   ```
5. Para testar se está no ar, abra `https://monsserver.<seu-subdominio>.workers.dev/health` no navegador. A resposta esperada inclui `"ok": true`.

---

## 2. Como configurar no LGIPTV (pelo celular, sem digitar na TV)

1. No **LGIPTV**, abra a aba **Ajustes**.
2. Aponte a câmera do celular para o **QR Code** exibido na TV (o celular precisa estar na mesma rede Wi-Fi).
3. Na página que abrir no celular, toque na aba **MonsServer**.
4. Preencha o **Endereço do MonsServer** (`https://monsserver.<seu-subdominio>.workers.dev`).
5. Escolha uma das opções:
   - **Primeira TV (criar grupo):** deixe o campo **Código de pareamento** em branco e toque em **Salvar na TV**. A página mostrará um código temporário de 6 caracteres (válido por 10 minutos).
   - **Segunda TV ou aparelho adicional:** digite o código de 6 caracteres gerado no primeiro aparelho e toque em **Salvar na TV**.
6. Pronto: o status **MonsServer** nos Ajustes da TV passa a mostrar o horário da última sincronização.

---

## 3. Como configurar no MonsLuma

1. Abra **Configurações -> Sistema -> Sincronização · MonsServer**.
2. Ative a sincronização e use **Parear dispositivo (código temporário)** para gerar ou vincular um código entre seus aparelhos.
3. Use **Sincronizar agora** ou **Diagnóstico de conexão** para confirmar a comunicação com o seu Worker.

---

## 4. API principal (`v1`)

| Endpoint | Uso |
| --- | --- |
| `GET /health` | Verifica se o Worker e o banco D1 estão ativos |
| `POST /v1/auth/bootstrap` | Cria um novo grupo e registra o primeiro dispositivo |
| `POST /v1/auth/pair/create` | Gera código temporário de 6 caracteres (10 min) |
| `POST /v1/auth/pair/claim` | Vincula outro dispositivo usando o código temporário |
| `GET /v1/devices` | Lista dispositivos vinculados |
| `DELETE /v1/devices/:id` | Revoga o acesso de um dispositivo |
| `POST /v1/sync/push` | Envia eventos de progresso e lista |
| `GET /v1/sync/pull?since=<rev>` | Busca alterações desde a última revisão |
| `GET /v1/diagnostics` | Contagem de dispositivos, progresso e revisão atual |
