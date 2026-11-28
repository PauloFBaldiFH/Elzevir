# ADR 0009 — SQL analítico e blocos para a prévia de exemplares

**Status** — implementado na branch do estúdio, em revisão. A linha de base é
`34d8e654`. O escopo desta decisão é a prévia institucional em `inventory_v1`.

## Limite de confiança

Um operador pode colar SQL, editar o JSON ou chamar a rota diretamente. A conta
e a instituição vêm da sessão. A cada abertura, execução e download a aplicação
consulta novamente as permissões. A gravação revalida a permissão também na
transação da thread escritora. O dono da definição vem do servidor. O operador
deve poder ver inventário em **todas** as unidades dessa instituição para receber
a concessão. Uma unidade isolada exigirá outra projeção com filtro obrigatório
antes da cópia. A concessão de SQL sozinha não autoriza a prévia.

Tabelas e views do banco operacional partilham a mesma conexão e exigiriam uma
prova para cada novo caminho de leitura. Escolhemos copiar somente cinco inteiros
por exemplar para uma conexão nova em memória. A consulta fixa do pool obtém no
máximo 1.001 linhas por chave primária em uma instrução. A última detecta
truncamento. A conexão do pool volta antes da preparação do SQL do operador.
Excluir registros baixados alteraria o significado desse inventário. Para contar
o acervo vigente, o operador escolhe `withdrawn = 0`.

A conexão efêmera usa SQLite 3.54.1 via rusqlite 0.42.0, `query_only`,
`trusted_schema=OFF`, tabelas virtuais desativadas na preparação e um autorizador
que recusa ações por padrão. A gramática da prévia admite um SELECT, uma fonte
e um vocabulário restrito. O preparo verifica a instrução completa. O parâmetro
`:value` recebe um inteiro por binding. Ações de escrita, transações, consultas
ao esquema e funções fora da lista são recusadas. Nenhuma credencial, nome de
leitor, telefone, histórico pessoal, SQL salvo ou título de relatório é copiado.

O servidor aceita dois trabalhos simultâneos de execução/gravação por instância.
A projeção tem até 1.000 linhas, a saída até 100 linhas e 16 colunas. A instrução
tem até 4 KiB e 256 tokens; há limites de profundidade, tamanho de valor, programa
compilado e parâmetros. O progress handler cancela após até 100 mil instruções de
VM ou ao observar 250 ms. O relógio cobre a preparação e execução na conexão
isolada, não é prazo de ponta a ponta. A saída tem orçamento de 128 KiB.
Solicitar exportação cria nova leitura. Cancelamento manual e filas duráveis
precisam de trabalho próprio. Não há cache entre identidades.

## Definições e editor

A IR v1 armazena versão, campos em ordem e predicado tipado. Um campo numérico
se conecta à comparação com o parâmetro, um predicado se conecta aos encaixes
booleanos AND, OR e NOT. Os limites aplicados no servidor são cinco colunas
distintas, 32 nós e oito níveis. A conversão reconhece somente projeção, filtro
compatível e ordem determinística pelo ID. Uma agregação fica em SQL com seu
texto original. Cada conversão é uma ação explícita.

Os controles DOM nativos reusam a mesma árvore para arrastar, usar o teclado e
desfazer. Não adicionam runtime de produção. Blockly permanece uma alternativa
para um catálogo maior, com comparação de acessibilidade, tamanho e custo ainda
pendente. A interface usa os temas e o mecanismo Fluent do Staff.

Definições privadas e revisões ficam no banco da instituição. A migração é
aditiva. Cada gravação compara a revisão e mantém o texto de revisões anteriores.
A auditoria registra a operação, o identificador anterior e a revisão, sem SQL
ou valor do parâmetro. Um backup completo do banco inclui as tabelas. Antes de
voltar a uma versão do binário que desconhece a migração, restaure o backup
pré-atualização em outro diretório. A tela não expõe histórico ou restauração.

## Referências técnicas

- [Autorização durante o preparo](https://sqlite.org/c3ref/set_authorizer.html)
- [Interrupção de consultas](https://sqlite.org/c3ref/progress_handler.html)
- [Limites no SQLite](https://sqlite.org/limits.html)
- [Relatórios do Koha](https://koha-community.org/manual/latest/en/html/reports.html)
