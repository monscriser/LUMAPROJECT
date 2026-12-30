# Paridade com a 1.0.36

**TV** = testado em uma TV com controle simulado. **PC** = teste automático ou renderização no PC. **—** = não testado.

| Função | Situação | Onde foi testada |
|---|---|---|
| Início, Continuar assistindo, Minha lista | pronta | PC, TV |
| Filmes e Séries, 4 por linha, categorias | pronta | PC, TV |
| Temporadas e episódios | pronta | PC, TV |
| Busca e novidades | pronta | PC, TV |
| Ajustes com QR Code e servidor local | pronta | PC; na TV só a tela |
| Ao vivo: favoritos, categorias, CH+/− | pronta | PC, TV |
| Guia, agora/a seguir, prévia | pronta | PC, TV |
| Multiview | pronta | PC, TV (no webOS 5, um vídeo por vez) |
| Replay | pronta | PC |
| Player: pausa, avanço, barra de tempo, velocidade | pronta | PC, TV |
| Faixas de áudio | pronta | PC; na TV só o menu |
| Legendas embutidas e externas | pronta | PC; na TV só o menu (sem chave do OpenSubtitles e sem título com legenda) |
| Pular abertura e aprender abertura | pronta | PC, TV |
| Progresso e retomada | pronta | PC, TV |
| Sincronização MonsServer | pronta | PC, TV com o servidor real |
| MonsLuma: ícone, Recentes (azul), Continue assistindo | pronta | TV |
| Pedidos diretos: canal, Ao vivo, filme, episódio | pronta | PC, TV (app fechado e aberto) |
| Segundo plano, Home e reabertura | pronta | TV |
| Listas M3U | pronta | PC |
| Vídeo 4K/HDR | sem mudança própria | — |
| webOS 10 | pronta | TV |

## Medições
LG 55UN7100PSA, webOS 5.6.2, mesma sequência de teclas simuladas. Tempo da tecla até o quadro pronto.

| Tela | App | Mediana | p95 | Pior | Teclas com quadro |
|---|---|---|---|---|---|
| Início | web 1.0.36 | 24 ms | 42 ms | 105 ms | 57/57 |
| Início | Rust | 8 ms | 11 ms | 26 ms | 57/57 |
| Filmes | web 1.0.36 | 26 ms | 151 ms | 197 ms | 45/52 |
| Filmes | Rust | 6 ms | 8 ms | 13 ms | 52/52 |

Medido com a compilação de teste. A grade de Filmes medida tinha poucos títulos (categoria Sugestões).
Primeira tela: 0,5 a 0,7 s. Teste de 30 min (canal ao vivo, 10 trocas de canal, 10 idas à tela inicial): memória entre 27 e 29 MB, sem erro.

## Diferenças de propósito
- Os ícones do player saíram: verde = áudio, amarelo = legendas, azul = pulos, vermelho = velocidade.
- Banners dos canais vêm do catálogo do provedor ou do JustWatch, em qualidade maior.
- A busca ignora acentos.
- Uma sincronização antiga nunca apaga um episódio mais novo.
- "Mais ajustes" virou parte de Ajustes, com QR Code; abas sem uso foram removidas.
- Legendas ASS aparecem com estilo simplificado.
- Títulos em negrito onde o webOS 5 mostrava texto fino.

## Limites conhecidos
- Favoritos no MonsLuma: precisa do MonsLuma 0.4.7 ou mais novo.
- O reprodutor do webOS 5 recusa alguns canais em 1280×960 (erro 601). O app reabre sozinho com limite Full HD.
- ASSRT exige chave própria; o serviço Jikan (reserva do AniList) não respondeu no dia do teste.
