# Inventário de VALUES e relatório MARCXML (fase 1d)

A equipe seleciona um membro do conjunto privado pelo SHA-256 e escolhe o
leitor pela estrutura observada. A CLI e o Staff usam a mesma leitura. Cada
relatório identifica a origem, o lote, a revisão, o digest do manifesto, o
digest do membro e os deslocamentos em bytes no original. A seleção exige
digest único e autorização para examinar fontes mistas. Uma mudança de
revisão, cancelamento, erro de leitura ou truncamento invalida o resultado.

O leitor SQL conta tuplas, células nulas, textos vazios e expressões pendentes
em INSERT INTO e INSERT IGNORE INTO, incluindo listas de várias tuplas.
Aceita identificadores e valores segundo o subconjunto MySQL das amostras.
Registra a ordem das colunas quando declarada, a largura e o byte inicial da primeira tupla de cada disposição de colunas.
Uma tupla sem cabeçalho conserva suas posições. `NOW()` e `DATE(NOW())` recebem classificação de
expressão pendente. O inventário não executa instruções nem consulta o relógio.
Tabelas homônimas de membros distintos mantêm inventários independentes.

No relatório híbrido cada linha física contém prefixo, documento MARCXML
escapado e bloco externo. Os três intervalos referem-se aos bytes preservados.
O leitor valida o documento com o parser MARCXML nativo e compara o identificador
do prefixo ao 001 e ao 999$c quando presente. A proposta de exemplar exige
identidade concordante, bloco externo reconhecido e identificador de exemplar.
A equipe deve revisar o significado dos valores e os cadastros de destino na
futura projeção. Nenhum registro de catálogo, leitor ou autoridade é gravado.

Critérios de aceitação incluem as 22 descrições, 93 cópias, 604 campos e 1.299
subcampos nos quatro originais OpenBiblio. A amostra SLiMS deve distinguir
15 tuplas bibliográficas e dez de exemplar. O relatório híbrido deve localizar
30 descrições, zero campos 952 internos e 30 propostas externas. Os testes
incluem origem isolada, identificação conflitante, entrada inválida, cancelamento
e igualdade dos resultados da CLI e do Staff.

## Conferência pela CLI e no Staff

Em um diretório de dados existente, prepare um conjunto e anote o lote, a
revisão e o SHA-256 do membro informado pela CLI.

```sh
elzevir import stage-set --data-dir DADOS --operator 2 --origin biblioteca-a \
  samples-import-tool/04-openbiblio/biblio.sql samples-import-tool/MARCXML-sample.sql
elzevir import inspect --data-dir DADOS --operator 2 LOTE REVISAO \
  --sha256 DIGEST_DO_SQL --reader sql-values
elzevir import inspect --data-dir DADOS --operator 2 LOTE REVISAO \
  --sha256 DIGEST_DO_RELATORIO --reader marcxml-report
```

No Staff, abra o conjunto, escolha o membro e o leitor e clique em
**Inspecionar fonte**. A tela mostra as contagens da fonte e até 50 posições
com evidências. Os detalhes incluem o mesmo JSON da CLI. Para repetir a inspeção de conteúdo
idêntico em outro conjunto, use `report.reader` e `report.member_sha256` com
o lote e a revisão do novo conjunto. Os offsets começam em
zero, relativos ao início do membro. No relatório MARCXML, o fim da linha é
exclusivo e inclui o terminador quando presente.

Uma coluna declarada usa o nome ASCII em minúsculas. O nome da tabela conserva
a grafia de origem. Uma declaração sem inserções produz contagem zero. A leitura
aceita até 1.024 tabelas, 4.096 disposições de colunas, 65.536 nomes de coluna
acumulados, 1.024 posições por tupla, 16 MiB por instrução e 1 MiB por valor.
Instruções de inicialização fora da gramática e comentários SQL condicionais
exigem revisão da fonte.

O relatório híbrido aceita até 100 mil linhas de 4 MiB cada, dentro do limite
de 512 MiB por membro. Um código de barras repetido retira também a primeira
proposta, mesmo quando a repetição aparece depois da página exibida. Campos
externos desconhecidos, divergência de identidade e exemplares já presentes
em 952 aparecem com decisões próprias. Um bloco truncado invalida a leitura
inteira. O original preserva os valores e os intervalos dos três componentes.
