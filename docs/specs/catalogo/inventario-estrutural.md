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
Registra a ordem das colunas quando declarada, a largura e posições de tuplas.
Uma tupla sem cabeçalho conserva suas posições. NOW() recebe classificação de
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
