# Migração e volta

## Como os dados passaram
O importador (`src/bin`, `src/migrate.rs`) lê uma **cópia** do armazenamento do app web dentro da TV e grava `importar.json`
na pasta do app. O app consome esse arquivo na primeira abertura. Nada sai da TV e o original não é alterado.
Dados do app: `/media/developer/com.sharktie.iptv/dados`. A pasta precisa pertencer ao usuário do app
(cada ID tem um número próprio), senão a importação não é lida e o app abre vazio.

Rode o importador **antes** de instalar: ele também lê a configuração do app antigo.

## Voltar para a versão web
Instale por cima o IPK da versão web (`lg-iptv/`). O armazenamento do app web continua na TV. O progresso mais novo só volta se você usa a sincronização com o MonsServer.
