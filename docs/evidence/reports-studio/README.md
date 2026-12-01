# Estúdio de relatórios — marcos de inventário e biblioteca privada

O primeiro marco entrou no PR #317. O segundo parte de `595429ab`.
A unidade de análise dos blocos é um exemplar. Em SQL, uma agregação pode mudar
essa unidade. A amostra usa os primeiros IDs da instituição e pode privilegiar
exemplares antigos. Para estatísticas operacionais completas, os três relatórios
fixos continuam disponíveis. Seus gráficos contam todos os grupos da consulta.

## Como experimentar

1. Compile o binário com `cargo build --locked -p elzevir`. Em uma instituição
   de teste, crie uma conta com `elzevir staff add --data-dir DIRETORIO --login analista --report-studio --report-sql --report-export`.
   O comando lê a senha pela entrada padrão. Conceda acesso a inventário somente
   a quem pode consultar todas as unidades. As duas últimas opções são independentes.
2. Acesse **Equipe → Relatórios → Estúdio de relatórios de exemplares**.
   Na definição inicial, `withdrawn = :value` com valor 0 seleciona os exemplares
   ainda no acervo. Escolha as colunas, aplique E no encaixe e altere um dos campos.
   O botão Executar prévia mostra a quantidade de exemplares considerados e a de
   linhas exibidas. A coluna `instance_id` identifica a Instância bibliográfica.
3. Dê um nome e salve. A tela reabre a revisão confirmada. Abra o mesmo relatório
   em duas abas para verificar a recusa de uma gravação desatualizada. Busque o
   relatório na biblioteca privada por parte do título. A página mostra 20 por vez.
4. Use a ação explícita de conversão para ver e editar o SQL dos blocos. O SQL
   padrão agrupa exemplares por unidade. Tentar converter essa agregação informa
   o limite da IR e conserva o rascunho SQL. Os parâmetros de execução não ficam
   registrados na definição.
5. Os botões de download executam de novo o rascunho atual. A amostra pode mudar
   entre prévia e download. JSON conserva tipos e NULL e registra os dois limites.
   CSV usa vírgula e TSV usa tabulação, ambos com CRLF e aspas duplas para campos
   que contêm separador, aspas ou quebra de linha. NULL vira campo vazio nesses
   dois formatos. XLSX e ODS distinguem texto, número e célula ausente. Inteiros
   com mais de 15 dígitos são exportados como texto para preservar a precisão.

## Comparação funcional com o Koha

O repositório fixa o Koha 26.05.05, commit `4f25ee4`. O submódulo não estava
inicializado. A comparação usa o código público dessa revisão e as seis imagens
fornecidas. Nenhum cadastro das imagens foi usado no software ou nas evidências.
Não houve execução do servidor Koha nem piloto com bibliotecários.
[Controlador de relatórios da revisão de referência](https://github.com/Koha-Community/Koha/blob/4f25ee4dced64026e546e047a0b7cbb371902e10/reports/guided_reports.pl)

| Capacidade observada ou requerida | Situação nesta branch | Evidência ou próxima dependência |
|---|---|---|
| Consultas prontas e totais | Três relatórios existentes e ranking por medida | Teste HTTP `the_reports_are_shown_and_downloaded_as_csv` e `chart_ranks_all_real_groups_before_adding_the_total` |
| Biblioteca de relatórios | Privada por conta, título, busca, ordem, paginação, gravação com controle de revisão, consulta do histórico, cópia de uma revisão e transferência da definição por arquivo JSON | `inventory_studio_checks_each_route_and_reopens_private_revisions` |
| Categorias, favoritos, compartilhamento | Pendente | Faltam metadados e concessões por definição |
| SQL salvo e parâmetros | Um SELECT, projeção de cinco campos inteiros, comparações, CASE e agregações, um parâmetro inteiro por execução | Testes `reports::studio_tests` e dicionário da tela |
| Programação visual | Projeção ordenável, encaixes de predicados, AND/OR/NOT, arrastar ou usar teclado, desfazer/refazer, conversão do subconjunto | `e2e/report-studio.mjs`; operadores relacionais, subconsultas, mais tipos e parâmetros seguem pendentes |
| Resultados volumosos | A prévia declara 1.000 exemplares e até 100 linhas. Os relatórios fixos existentes têm semântica própria | Os downloads integrais dos blocos usam uma leitura consistente por arquivo. A navegação interativa é ao vivo. Falta cancelamento explícito na interface |
| Formatos de exportação | CSV, TSV, JSON, ODS e XLSX da prévia com permissão própria. CSV, TSV e JSON também cobrem o acervo completo no modo de blocos | Leitura de planilhas por calamine nos testes. Em Chromium, conferência de todas as 30 mil linhas dos três formatos integrais |
| Gráficos | Relatórios prontos têm barras das maiores 12 categorias de cada medida com tabela acessível | Teste do ranking inclui grupo de nome Total, total sintético e exclusão de grupos excedentes. Designer de eixos, séries e outros tipos seguem pendentes |
| Agendamento, cache e resultados salvos | Pendente | Integrar agendador nativo, revisão fixada, revalidação, idempotência, expiração e remoção |
| Dados pessoais, filtros de unidade, publicação e API de resultados | Pendente | Não conceder acesso da prévia institucional a pessoas com escopo menor. Novas projeções exigem política própria |
| Conversão de SQL Koha e catálogo completo | Pendente | Tabelas e funções MariaDB não correspondem à projeção. Projetar fontes de circulação e cardinalidade por Item/Instância/Obra antes de oferecer joins |

## Verificações reproduzíveis

- `cargo test --locked -p elzevir-store --lib reports` cobre isolamento, limite de VM, truncamento, agregação e equivalência de consultas com filtro composto.
- `cargo test --locked -p elzevir --test patrons inventory_studio` cobre login, CSRF, autoria, revisão concorrente, formatos e revogação em sessão ativa.
- `cargo test --locked -p elzevir-store --test backup inventory_report_migration` reabre um banco sintético da versão 76, grava duas revisões e verifica a cópia restaurada.
- `cargo test --locked -p elzevir-app --lib reports` abre os dois formatos de planilha com leitor independente. `cargo test --locked -p elzevir-web --lib` cobre células de texto e o ranking dos gráficos.
- Em uma conta de teste com as três permissões e interface em inglês, execute `node e2e/report-studio.mjs` com `ELZEVIR_URL`, `ELZEVIR_LOGIN` e `ELZEVIR_PASSWORD`. O roteiro usa uma conta nova ou um título de relatório exclusivo em `ELZEVIR_REPORT_NAME`. Chromium 156 e Playwright 1.63 executaram o percurso com mouse e teclado. Os arquivos PNG vêm do aplicativo compilado.

[Blocos](blocks.png) · [Biblioteca](library.png) · [Prévia](preview.png) · [SQL](sql.png) · [Gráfico do acervo](collection-chart.png)

## Desempenho da prévia

`cargo bench --locked -p elzevir-store --bench inventory_preview` cria bancos
temporários com chaves estrangeiras, duas unidades e um exemplar baixado em cada
dez. O tempo medido começa na entrada da porta e termina com a tabela agregada
em memória. Cada tamanho recebe um aquecimento e 51 execuções de uma consulta.
Linux x86-64, AMD EPYC 9V74, cota de quatro CPUs, perfil otimizado. Outras
verificações rodavam no ambiente. A consulta sempre lê até 1.001 linhas da
origem. Estes números medem prévia, não uma varredura integral do acervo.

| Exemplares no banco | Exemplares na projeção | p50 (µs) | p95 (µs) |
|---:|---:|---:|---:|
| 1.000 | 1.000 | 624 | 4.718 |
| 30.000 | 1.000 | 717 | 5.143 |
| 100.000 | 1.000 | 625 | 695 |
| 1.000.000 | 1.000 | 652 | 761 |

O JavaScript do editor tem 7.481 bytes sem compressão e usa apenas APIs do
navegador. Ainda faltam linha de base antes/depois para inicialização e RSS,
latência sob circulação concorrente, vazão de exportação e testes com disco cheio.

## Continuação

1. Definir o filtro institucional por operador e unidade antes de ampliar as
   fontes. Criar fixtures de empréstimo com devolução em outra unidade, categoria
   histórica, anonimização, contribuições e assuntos repetidos. Confrontar as
   contagens com consultas de referência independentes.
2. Estender a execução consistente aos resultados salvos e incluir cancelamento
   na interface. Usar a mesma revisão e parâmetros para exportação e gráficos do
   conjunto completo. Conferir os gráficos com a mesma amostra sintética de 30 mil
   correspondências usada para os downloads.
3. Ampliar a IR, o dicionário e a paleta em conjunto. Cobrir NULL, intervalos,
   datas, joins com cardinalidade, medidas, aliases e conversão por equivalência
   de resultados. Adicionar navegação por erro e diagnóstico por linha no SQL.
4. Implementar favoritos,
   compartilhamento e auditoria de execução/download. Agendar somente após
   provar revalidação na entrega, reinício, fuso e expiração.
5. Qualificar em Windows e Firefox, leitor de tela, zoom de 200%, restauração
   operacional e piloto. Nenhum dado sensível deve fazer parte das amostras
   usadas para repetir as medições.

## Exportação do acervo completo

A navegação por ID entrou no PR #321. A exportação dos blocos em CSV, TSV e JSON usa a mesma
definição, filtro e ordem da navegação. A geração recomeça no primeiro ID, mesmo
se a página aberta estiver no meio do acervo. O arquivo temporário anônimo é
entregue somente após o término da leitura e uma nova verificação da sessão,
da identidade e da permissão de exportação. Cada arquivo usa uma transação de
leitura em uma conexão dedicada. A transação termina antes da entrega do arquivo.
Enquanto ela estiver aberta, o SQLite pode precisar conservar páginas no WAL
para concluir a leitura. O teste
`full_export_keeps_one_snapshot_across_writes_and_releases_it_on_exit` verifica
que uma baixa, uma exclusão e uma inserção entre páginas aparecem na próxima
exportação e que interromper a geração libera a transação.
As planilhas ODS e XLSX e o SQL escrito pelo operador usam a amostra.

Em Chromium, a definição inicial com parâmetro zero foi executada contra 31.000
exemplares sintéticos de IDs consecutivos. Os primeiros 1.000 estavam baixados.
O CSV e o TSV coincidiram, byte por byte, com o cabeçalho e as 30.000 linhas
esperadas. No JSON, a verificação comparou versão, escopo, colunas e valores
numéricos de cada linha após a leitura do arquivo. Os três downloads terminaram
sem inserir linhas de resultado no DOM. O teste HTTP
`inventory_studio_checks_each_route_and_reopens_private_revisions` também cobre
cabeçalho sem dados, ordem, cursor ignorado ao exportar, primeira página sem
correspondências e revogação da permissão em sessão ativa.

## Transferência de definições

Em Chromium, uma conta com permissão de exportação baixou uma revisão antiga
de blocos. Uma conta com acesso ao estúdio em uma segunda instituição sintética
abriu o arquivo, conferiu a árvore de filtros e salvou a definição como revisão
1. O teste HTTP `inventory_studio_checks_each_route_and_reopens_private_revisions`
cobre o conteúdo do JSON exportado, a permissão de SQL no destino, a autoria,
o token de sessão, a versão de arquivo e o limite de tamanho.
