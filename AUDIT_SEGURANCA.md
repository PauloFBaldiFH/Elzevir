# Auditoria de segurança, dados e velocidade do Elzevir

31 de dezembro de 2026. Fase 1, somente leitura: nenhum código, configuração ou dado do Elzevir foi mudado.

- **Versão auditada:** commit `d98f709522` da main, de 31/12/2026 às 07:36 (número 0.1.0-alpha.5).
- **Ficaram de fora, por ainda estarem em construção:** login pela instituição, segundo fator, API da equipe, repositório acadêmico e aplicativo de celular (está no repositório, mas o próprio projeto o chama de rascunho). O empréstimo entre bibliotecas está terminado e entrou.
- **Dados:** todos fictícios, em cópias próprias. Não usei a sua instalação, nenhum Koha e nenhum servidor de fora.

> Este repositório é público. Por isso, dos achados de segurança, aqui ficam só o título e a gravidade. Os detalhes estão na conversa do projeto.

## 1. Resumo

### Uma biblioteca pequena já poderia usar isto com segurança?

**Ainda não como único sistema. Para ensaio, ou ao lado do sistema atual, sim.**

Faltam oito correções, quase todas pequenas (PRs 1 a 8 do plano). Depois delas, sim, com quatro cuidados:

1. um no-break no computador em que o sistema roda;
2. o backup diário ligado e uma cópia fora desse computador;
3. a área da equipe só nesse computador, ou numa rede que os leitores não usam;
4. senhas fortes para a equipe.

**O que me dá confiança.** Nenhum visitante e nenhum leitor conseguiu ver dados de outra pessoa ou mudar alguma coisa. Fechei o programa à força 15 vezes no meio do trabalho, com 1.231 operações confirmadas, e nenhuma se perdeu. Atualizei dados de quatro versões anteriores sem perda. Um backup feito com o balcão em uso voltou igual. Com 10 mil títulos, o balcão e o catálogo respondem em até 0,1 segundo.

**O que me preocupa.** Os quatro primeiros achados da lista: em situações raras, mas reais, a biblioteca perde trabalho ou não consegue usar a cópia boa. O quinto só atrapalha acervos médios e grandes. A auditoria de busca, integrações e operação achou outras falhas graves, como multas enormes quando o relógio do computador está errado. Elas também precisam entrar antes do uso como único sistema.

### Os 10 achados mais graves

|  | Achado | Gravidade | O que acontece |
|---|---|---|---|
| 1 | D1. Queda de energia apaga trabalho já confirmado na tela | Alta | Somem até cerca de 30 segundos de empréstimos, devoluções e pagamentos, sem aviso |
| 2 | D2. Se o arquivo do banco some, o sistema abre como biblioteca nova | Alta | Nada avisa e, em 7 backups, as cópias boas são trocadas por cópias vazias |
| 3 | D6. A cópia boa é recusada quando o banco estraga ou some | Alta | A restauração para com uma mensagem técnica. Há um contorno, que nenhum documento conta |
| 4 | D10. Recuperar uma atualização interrompida, dias depois, apaga o trabalho feito nesse meio-tempo | Alta | Raro, mas podem ser semanas de trabalho. Contorno: fazer um backup antes de recuperar |
| 5 | V1. Busca pública lenta em acervos médios e grandes | Alta | 1 segundo por busca com 100 mil títulos e 4 com 500 mil, e o balcão fica lento junto. Com 10 mil ninguém percebe |
| 6 | S1. Login da equipe | Média | Detalhes só na conversa |
| 7 | S2. Dados de leitores excluídos | Média | Detalhes só na conversa |
| 8 | D3. Backup diário desligado de fábrica | Média | Uma biblioteca sem técnico pode ficar sem nenhuma cópia |
| 9 | S3. Área da equipe na rede interna | Média | Detalhes só na conversa |
| 10 | S6. Regras de senha da equipe | Média | Detalhes só na conversa |

**Os 10 continuam na main atual.** Em 31/12/2026, às 11h58, compilei a main (commit `accbaf43d7`) e repeti os testes de nove deles. O da rede interna (S3) conferi pela leitura. O D5 também continua. Nos nove commits que entraram depois, até `421ceed9`, os trechos desses achados não mudaram.

## 2. Achados por área e gravidade

**Defeito confirmado** é o que reproduzi. **Risco possível** é o que pode dar errado em certas condições. **Melhoria** resolve um problema real, mas nada está quebrado. **Dúvida para você** depende da sua resposta.

| Área | Alta | Média | Baixa |
|---|---|---|---|
| Segurança e privacidade | 0 | 7 | 11 |
| Dados que não se perdem, instalação e atualização | 4 | 3 | 3 |
| Velocidade | 1 | 1 | 2 |
| Bibliotecas externas e licenças | 0 | 1 | 3 |

### Segurança e privacidade

O que testei e **passou**:

- **Permissões:** 509 endereços da equipe com 85 contas (uma para cada permissão, uma sem nenhuma e uma com todas) e 501 formulários. O servidor recusa em todos os casos, não só esconde o botão. Leitores de outra unidade não aparecem para quem não pode vê-los.
- **Leitor contra leitor:** listas, reservas, empréstimos, pedidos e API de outra pessoa são recusados.
- **Formulários forjados:** nenhum foi aceito.
- **Código malicioso em textos:** coloquei em 99 campos e abri 861 endereços. Nunca foi executado.
- **Modo SQL dos relatórios:** 23 consultas hostis. Não muda dados e respeita as permissões.
- **Campos internos dos registros:** não saem no catálogo, na API, no SRU, no OAI-PMH, nas exportações nem na busca pública.
- **Catálogo fechado e páginas restritas:** com o catálogo fechado, só abrem a tela de entrada, a conferência de nada-consta, a descrição da API e o `robots.txt`.
- **Assistente de IA:** não recebe nome nem dado de nenhum leitor (com ele ligado, vão só contagens e datas), não grava nada sozinho e trata texto malicioso de um registro como texto. Os 73 testes do projeto passaram, com um fornecedor simulado.
- **Registros do sistema e arquivo de suporte:** nenhum dado pessoal em 63 execuções.
- **Senhas e chaves:** nenhuma de verdade nos dois repositórios, nem no histórico. As de serviços ficam fora do banco e dos backups.
- **Aplicativo de computador:** só li o código. Os dados da circulação offline ficam criptografados, com a chave guardada pelo sistema operacional.

O que **não** passou, ou pode melhorar:

| Achado | Gravidade |
|---|---|
| S1. Login da equipe | Média |
| S2. Dados de leitores excluídos | Média |
| S3. Área da equipe na rede interna | Média |
| S4. Conexões do endereço local | Média |
| S5. Permissão de contas da equipe em redes | Média |
| S6. Regras de senha da equipe | Média |
| S10. Proteção das cópias de backup | Média |
| S7. Troca da própria senha pela equipe | Baixa |
| S8. Recuperação de senha do leitor | Baixa |
| S9. Bloqueio de entrada do leitor | Baixa |
| S11. Assinatura dos pacotes | Baixa |
| S12. Autoatendimento | Baixa |
| S13. Imagens das notícias | Baixa |
| S14. Proteções extras do navegador | Baixa |
| S15. Permissões de arquivo | Baixa |
| S16. Downloads do repositório digital | Baixa |
| S17. Duração da sessão da equipe | Baixa |
| S18. Fontes de capas | Baixa |

Os detalhes, com quem conseguiria explorar e de onde, estão só na conversa do projeto.

### Dados que não se perdem, instalação e atualização

A auditoria de busca, integrações e operação (ramo `claude/project-thread-dcke4x`) andou ao mesmo tempo. Li o relatório dela só depois de fechar a minha lista. Marquei em cada achado o que ela também achou. Ela ainda tem estes, que tocam o mesmo assunto e que não repeti:

- **O-4:** com o relógio do computador errado, o sistema cobra multas enormes e, se a limpeza de cadastros antigos estiver ligada, apaga leitores.
- **B-1 e B-4:** depois de disco cheio ou de queda de energia, a busca deixa de achar livros que existem.
- **B-3:** um arquivo da busca estragado impede o sistema de ligar.
- **E-1:** a cópia não volta num computador novo se a biblioteca usava e-mail ou WhatsApp com senha.

#### D1. Uma queda de energia pode apagar até cerca de 30 segundos de trabalho já confirmado na tela

**Defeito confirmado**, gravidade **alta**.

- **O que observei:** Simulei a queda com um disco virtual: um empréstimo por segundo e a energia cortada em 11 momentos. O banco ficou inteiro nas 11 vezes, mas sumiram de 0 a 25 empréstimos já confirmados; o mais antigo tinha sido confirmado 24 segundos antes do corte. O motivo é que o programa confirma na tela antes de mandar o disco guardar. Com o modo seguro (`FULL`), 6 cortes, nenhuma perda.
- **Efeito no dia a dia:** Depois de um apagão, livros que saíram aparecem na estante, pagamentos recebidos voltam a ser dívida e ninguém é avisado.
- **Como repetir:** Disco virtual ext4 em arquivo, biblioteca fictícia dentro dele, um empréstimo por segundo; copiar o arquivo do disco no meio (é o que a energia deixaria) e abrir a cópia.
- **Onde no código:** `crates/elzevir-store/src/schema.rs:2334` (abertura do banco: `PRAGMA synchronous = NORMAL`)
- **Correção proposta:** Usar o modo seguro de gravação. O custo medido foi de 1 a 2 milésimos de segundo por empréstimo, que ninguém percebe, e nenhum na importação de 5 mil títulos. Um no-break continua recomendado.
- **Testes necessários:** Conferir o modo do banco na abertura; repetir a simulação do corte; medir o empréstimo antes e depois.
- **Observação:** O modo atual está pedido no documento 01 da arquitetura, linha 78. Não reabro a decisão: aponto que ela perde dados e proponho trocá-la.

#### D2. Se o arquivo do banco some ou fica vazio, o sistema abre como biblioteca nova, sem avisar, e as cópias boas acabam apagadas

**Defeito confirmado**, gravidade **alta**.

- **O que observei:** Apaguei o arquivo `elzevir.db` (e, noutra vez, deixei-o com 0 byte). O programa iniciou normalmente, com catálogo vazio e nenhuma conta. Com o limite de 3 cópias, bastaram 3 backups para as 3 cópias boas (4,5 MB) serem trocadas por cópias da biblioteca vazia (0,1 MB). De fábrica o limite é de 7.
- **Efeito no dia a dia:** Um antivírus que põe o arquivo em quarentena, ou alguém que o apaga por engano, vira perda total se ninguém agir em uma semana de backups diários.
- **Como repetir:** Parar o programa, renomear `elzevir.db`, iniciar, fazer backups até passar do limite.
- **Onde no código:** `crates/elzevir-store/src/schema.rs` (abertura cria o banco quando falta); `crates/elzevir/src/operations.rs:879` `retain()` e `crates/elzevir/src/operations_config.rs:22` (guarda 7 cópias)
- **Correção proposta:** Se a pasta tem sinais de biblioteca (configuração, backups, índice) e o banco falta ou está vazio, não iniciar: explicar e oferecer a restauração. E o rodízio nunca apagar a última cópia que tem dados quando a nova é de uma biblioteca vazia.
- **Testes necessários:** Iniciar sem o arquivo e com arquivo de 0 byte: recusa explicada; rodízio com cópia vazia mantém a boa; primeira instalação continua funcionando.
- **Observação:** A auditoria de operação achou o mesmo (O-2).

#### D6. A restauração é recusada justamente quando o banco está estragado, sumido ou é de uma versão mais nova

**Defeito confirmado**, gravidade **alta**.

- **O que observei:** Antes de restaurar, o sistema copia o banco atual, para poder voltar atrás. Se o banco atual não pode ser lido, essa cópia falha e a restauração para, com "cannot create restore safety image" ou "file unavailable". Aconteceu nos cinco estragos que testei (começo apagado, três páginas apagadas, arquivo cortado, vazio e sumido) e também ao voltar à versão anterior depois de uma atualização.
- **Efeito no dia a dia:** A biblioteca tem a cópia boa na mão e não consegue usá-la. Há um contorno, que testei e nenhum documento conta: tirar os arquivos `elzevir.db*` da pasta, ligar, desligar e só então restaurar. Para voltar à versão anterior, é preciso também informar a chave de recuperação à mão.
- **Como repetir:** Fazer uma cópia, estragar ou apagar `elzevir.db` e rodar `elzevir backup restore` com a cópia boa.
- **Onde no código:** `crates/elzevir/src/backup_cli.rs:937-944` (cópia de segurança do banco atual antes de restaurar) e `crates/elzevir-store/src/backup.rs` `snapshot_offline()`
- **Correção proposta:** Se a cópia do banco atual falhar, guardar os arquivos como estão e seguir com a restauração. Usar a chave que já está na pasta. Escrever o passo a passo no manual.
- **Testes necessários:** Restaurar sobre cada um dos cinco estragos e sobre um banco mais novo; os arquivos estragados ficam guardados.
- **Observação:** A parte do banco estragado foi achada antes pela auditoria de operação (O-1). Li o relatório dela depois de fechar a minha lista e repeti o teste. A volta à versão anterior é minha.

#### D10. Recuperar uma atualização interrompida, dias depois, apaga o trabalho feito nesse meio-tempo

**Defeito confirmado**, gravidade **alta**.

- **O que observei:** Cortei uma atualização no fim, liguei o sistema, fiz 5 empréstimos e mandei recuperar. O sistema voltou à cópia de antes da atualização, e os 5 empréstimos sumiram, sem aviso. O banco substituído fica numa pasta oculta ao lado da biblioteca (`.elzevir-restore-…`), mas nada na tela diz isso. Aconteceu com o sistema desligado (2 vezes em 2) e também com ele ligado, quando o corte pega a volta à versão anterior. Com ele ligado e já na versão nova, nada some. A atualização seguinte só é aceita depois de recuperar, então isso pode acontecer semanas depois.
- **Efeito no dia a dia:** É raro, mas pode apagar semanas de trabalho. Contorno: fazer um backup antes de recuperar.
- **Como repetir:** Encerrar o atualizador à força na última etapa, trabalhar, parar o sistema e rodar `elzevir recover-update`.
- **Onde no código:** `crates/elzevir/src/update_recovery.rs` `recover_with()`
- **Correção proposta:** Com o sistema desligado, primeiro ligar a versão nova e ver se ela responde. Se for preciso voltar, comparar com a cópia, perguntar quando houve trabalho depois dela e guardar sempre o banco substituído.
- **Testes necessários:** Cortar em cada etapa, trabalhar e recuperar, com o sistema ligado e desligado: nada some.
- **Observação:** Achado da auditoria de operação (O-3), que já avisou você. Repeti o teste, porque faz parte desta auditoria.

#### D3. O backup diário vem desligado de fábrica

**Melhoria**, gravidade **média**.

- **O que observei:** A instalação nova não agenda nenhum backup. O painel sugere e a tela Saúde do sistema avisa, mas a página inicial da equipe não.
- **Efeito no dia a dia:** A biblioteca sem técnico, que mais precisa, é a que tem mais chance de ficar sem cópia.
- **Como repetir:** Instalar do zero e abrir Administração, Saúde do sistema.
- **Onde no código:** `docs/specs/operations/scheduler.md` ("By default it schedules nothing"); `crates/elzevir/src/operations_config.rs`
- **Correção proposta:** Ligar de fábrica um backup diário local, com 7 cópias, em instalações novas, e avisar na página inicial da equipe quando o último backup passou de 2 dias. Quem já instalou recebe só o aviso.
- **Testes necessários:** Instalação nova agenda; instalação antiga não muda; aviso aparece e some.
- **Observação:** É mudança de valor padrão: depende da sua aprovação (pergunta 2). A auditoria de operação achou o mesmo (E-10).

#### D4. O backup recomeça a cada gravação e pode não terminar com o balcão em uso num acervo grande

**Defeito confirmado**, gravidade **média**.

- **O que observei:** A cópia recomeça sempre que alguém grava. Com 100 mil títulos (banco de 1,3 GB): 28 s com o balcão parado e 26 s com um empréstimo a cada 2 ou 5 segundos, mas com um por segundo não terminou em 40 s, só depois que os empréstimos pararam. Com 500 mil (6,8 GB): 170 s parado, 150 s com um empréstimo a cada 20 segundos, e com um a cada 5 segundos não terminou em 4 minutos; nesse tempo um empréstimo chegou a levar 7,9 s. O limite interno é de 15 minutos, e aí o backup falha. O que fica pronto é sempre íntegro.
- **Efeito no dia a dia:** Numa rede movimentada, o backup feito durante o expediente falha depois de 15 minutos. De madrugada funciona.
- **Como repetir:** Acervo grande, um empréstimo a cada poucos segundos, `elzevir backup now`.
- **Onde no código:** `crates/elzevir-store/src/backup.rs` `snapshot()` (cópia em pedaços de 128 páginas por outra conexão; limite de 15 minutos)
- **Correção proposta:** Copiar a partir de uma leitura fixa do banco (uma transação de leitura aberta durante a cópia, ou `VACUUM INTO`), que não recomeça.
- **Testes necessários:** Backup com gravações contínuas termina e a cópia restaurada é consistente; medir antes e depois.
- **Observação:** A auditoria de operação achou o mesmo (E-4).

#### D5. Se a cópia feita antes da atualização falha, o sistema fica desligado

**Defeito confirmado**, gravidade **média**.

- **O que observei:** Com o disco quase cheio, a atualização falhou ao fazer a cópia e disse "a versão anterior e o banco foram restaurados". Os dados estavam certos, mas o programa, que estava ligado, ficou desligado. A segunda parada interna esquece que ele estava ligado antes.
- **Efeito no dia a dia:** O catálogo e o balcão ficam fora do ar até alguém iniciar à mão, com uma mensagem que parece dizer que está tudo certo.
- **Como repetir:** Programa ligado, disco da biblioteca com menos de 2 MB livres, `elzevir update` com um pacote local.
- **Onde no código:** `crates/elzevir/src/update.rs` `Context::stop()` e `finalize()`
- **Correção proposta:** Guardar o estado (ligado ou desligado) só na primeira parada e religar no fim. A mensagem deve dizer por que falhou.
- **Testes necessários:** Falha na cópia com o programa ligado: ele volta ligado; com ele desligado: continua desligado.

#### D7. Banco danificado: a mensagem é técnica, em inglês, e não diz o que fazer

**Melhoria**, gravidade **baixa**.

- **O que observei:** Com o começo do arquivo estragado, o programa não inicia e mostra "sqlite: file is not a database". Estragos em partes ainda não lidas não são percebidos até alguém passar por elas ou até o próximo backup, que confere o banco.
- **Efeito no dia a dia:** A pessoa não sabe o que fazer, e a restauração também é recusada (D6).
- **Como repetir:** Escrever lixo no começo de uma cópia de `elzevir.db` e iniciar.
- **Onde no código:** `crates/elzevir/src/main.rs` (início do servidor); `crates/elzevir-store/src/error.rs`
- **Correção proposta:** Mensagem no idioma da biblioteca, com o caminho: Backup, Restaurar, última cópia de tal dia.
- **Testes necessários:** Banco com começo estragado e banco cortado: mensagem com o próximo passo.

#### D8. Disco cheio aparece como "o sistema está ocupado"

**Melhoria**, gravidade **baixa**.

- **O que observei:** Com o disco cheio, o empréstimo é recusado e nada se perde, mas a tela diz que o sistema está ocupado e pede para tentar de novo. Liberado espaço, tudo volta.
- **Efeito no dia a dia:** O atendente tenta várias vezes sem saber que falta espaço.
- **Como repetir:** Biblioteca num disco de 70 MB, encher o disco, emprestar.
- **Onde no código:** `crates/elzevir-store/src/writer.rs` (tradução do erro de gravação)
- **Correção proposta:** Mensagem própria: "Falta espaço no disco do computador. Nada foi gravado." E o aviso na página inicial.
- **Testes necessários:** Disco cheio simulado: mensagem certa, nada gravado, volta ao normal com espaço.

#### D9. Restaurar um backup numa pasta sem biblioteca responde só "file unavailable"

**Melhoria**, gravidade **baixa**.

- **O que observei:** Num computador novo, o comando de restauração exige antes um `init`, e não diz isso.
- **Efeito no dia a dia:** Atrapalha justamente quem perdeu o computador e está restaurando.
- **Como repetir:** `elzevir backup restore` apontando para uma pasta vazia.
- **Onde no código:** `crates/elzevir/src/backup_cli.rs` `restore`
- **Correção proposta:** Criar o que falta ou dizer o passo que falta.
- **Testes necessários:** Restauração em pasta vazia funciona ou explica.

### Velocidade

#### V1. A busca do catálogo público fica lenta conforme o acervo cresce, e arrasta o balcão junto

**Defeito confirmado**, gravidade **alta**.

- **O que observei:** Uma busca de uma palavra leva 0,08 s com 10 mil títulos, 0,8 s com 100 mil e 4,0 s com 500 mil (até 7,4 s). Para cada um dos 25 registros da página, o sistema percorre um índice inteiro à procura de avisos de conteúdo. Numa cópia de teste reescrevi só essa consulta: os tempos caíram para 0,006 s, 0,006 s e 0,008 s, com o mesmo resultado na tela (22 páginas comparadas, com 78 avisos de conteúdo). Com 5 balcões e 20 leitores ao mesmo tempo em 500 mil títulos, a busca passa de 14 s, e um empréstimo, de 3,5 s; com a consulta corrigida, 0,03 s e 0,007 s.
- **Efeito no dia a dia:** Uma biblioteca pequena não percebe. Com 100 mil títulos o leitor espera cerca de 1 segundo por busca e, com vários leitores buscando juntos, abrir uma ficha no balcão pode passar de 2 segundos. Com 500 mil o balcão quase para.
- **Como repetir:** Acervo fictício de 100 mil títulos e `/search?q=historia`. O plano da consulta mostra que ela lê o índice inteiro para cada um dos 25 registros da página.
- **Onde no código:** `crates/elzevir-store/src/catalog.rs:1463` `content_warnings()`, chamada pela lista de resultados (`BesideRows::of`)
- **Correção proposta:** Reescrever a consulta em duas partes, sem mudar o banco. Entrou em 27/12/2026, com os avisos de conteúdo.
- **Testes necessários:** Os avisos de conteúdo aparecem como hoje; teste que confere que a consulta usa o índice; tempos de antes e depois com o mesmo acervo.

#### V2. O relatório do acervo e a página de números da biblioteca ficam lentos em acervos médios

**Defeito confirmado**, gravidade **média**.

- **O que observei:** Relatório do acervo: 0,4 s com 10 mil títulos, 4,5 s com 100 mil e 17,7 s com 500 mil. Página de números: 0,17 s, 1,0 s e de 4 a 6 s. O relatório lê a descrição inteira de cada título só para saber o tipo de conteúdo. Os relatórios de circulação e de leitores são rápidos: até 2 s para três anos de empréstimos em 500 mil títulos.
- **Efeito no dia a dia:** Quem pede o relatório espera, e pode pensar que travou. O balcão continua funcionando enquanto isso.
- **Como repetir:** Abrir `/equipe/relatorios?relatorio=acervo` e `/equipe/relatorios/painel` nos três acervos.
- **Onde no código:** `crates/elzevir-store/src/reports/mod.rs:802` `collection()` (relatório) e `crates/elzevir-web/src/report_studio/panel.rs` (`/equipe/relatorios/painel`)
- **Correção proposta:** No relatório, ler só o tipo de conteúdo, numa consulta para todos os títulos. Na página de números, guardar cada resultado por alguns minutos, com a hora em que foi calculado.
- **Testes necessários:** Números iguais aos de hoje nos três acervos; tempo antes e depois.

#### V3. Algumas telas de administração contam o acervo inteiro ao abrir

**Melhoria**, gravidade **baixa**.

- **O que observei:** Com 500 mil títulos: 1,0 s, 0,7 s, 0,5 s e 0,2 s. Na primeira vez depois de ligar o computador, a conferência levou 4,6 s, a página de administração 5,3 s e a lista de exemplares 6,7 s. Com 100 mil, todas abaixo de 0,15 s.
- **Efeito no dia a dia:** Só administradores de redes grandes percebem.
- **Como repetir:** Abrir as telas no acervo de 500 mil.
- **Onde no código:** `/equipe/admin/visibilidade`, `/equipe/admin/catalogo`, `/equipe/admin/aparencia`, `/equipe/acervo/exemplares/conferencia` (`crates/elzevir-web/src`)
- **Correção proposta:** Reaproveitar a contagem por alguns minutos. Pode esperar.
- **Testes necessários:** Contagem certa depois de uma mudança; tempo antes e depois.

#### V4. A busca de leitor por sobrenome cresce com o número de leitores

**Melhoria**, gravidade **baixa**.

- **O que observei:** 7 ms com 2 mil leitores, 25 ms com 20 mil, 151 ms com 100 mil. Pelo cartão são 2 ms em qualquer tamanho.
- **Efeito no dia a dia:** Ninguém percebe até 100 mil leitores.
- **Como repetir:** `/equipe/leitores?q=Silva` nos três acervos.
- **Onde no código:** `crates/elzevir-store/src` (busca de leitores); medição do projeto em `docs/performance/t-med-05-volume.md`
- **Correção proposta:** Nenhuma agora. O projeto já registrou a saída (índice de nomes), que muda o banco.
- **Testes necessários:** Não se aplica por enquanto.
- **Observação:** Já conhecido pelo projeto.

### Bibliotecas externas e licenças

São 852 bibliotecas no programa. Todas têm licença compatível com a GPL do Elzevir, inclusive as fontes. Comparei a lista com a base pública de falhas de 31/12/2026: há dez avisos, todos já conhecidos e justificados pelo projeto, e nenhum atinge uma parte que o Elzevir usa de forma perigosa. Nas partes em JavaScript, nada.

#### L1. Os pacotes publicados não levam os avisos de licença das bibliotecas incluídas

**Defeito confirmado**, gravidade **média**.

- **O que observei:** Os pacotes das quatro versões publicadas têm só `elzevir`, `README.md` e `LICENSE`. O `LICENSE` traz a GPL e o aviso de uma única biblioteca (x25519-dalek). As outras 851 (MIT, Apache, BSD e outras) pedem que o aviso de cada uma acompanhe o programa. As fontes Liberation, embutidas para imprimir etiquetas, também.
- **Efeito no dia a dia:** Nenhum no uso. É uma obrigação legal de quem distribui, que hoje recai sobre você.
- **Como repetir:** Abrir qualquer pacote publicado.
- **Onde no código:** `.github/workflows/release.yml:93-100` e `dev-build.yml:73-77`
- **Correção proposta:** Gerar o arquivo de avisos na hora de montar o pacote e incluí-lo nos pacotes e nos instaladores, com um link em Sobre.
- **Testes necessários:** A montagem falha se faltar o aviso de alguma biblioteca; o instalador aceita o arquivo a mais.
- **Observação:** Os instaladores conferem que o pacote tem exatamente 3 arquivos. Para não quebrar quem atualiza, os avisos podem ir dentro do próprio `LICENSE`.

#### L2. Bibliotecas sem manutenção

**Risco possível**, gravidade **baixa**.

- **O que observei:** São 852 bibliotecas no programa. Oito estão sem manutenção: `basic-toml` e `proc-macro-error2` (usadas só para montar o programa, por causa da leitura dos backups antigos), e `bincode`, `paste`, `rustybuzz`, `ttf-parser`, `unsafe-libyaml` e `yaml-rust` (todas trazidas pelo Typst, que desenha etiquetas e PDFs). Há duas falhas conhecidas na `quick-xml` 0.38.4 (RUSTSEC-2026-0194 e 0195), também do Typst, e o Elzevir não usa a parte afetada: ela só lê estilos embutidos, nunca um arquivo de fora. No aplicativo de computador, `chrono` está sem manutenção. O projeto já lista e justifica cada uma, e confere a cada mudança.
- **Efeito no dia a dia:** Nenhum hoje.
- **Como repetir:** Comparar as listas de bibliotecas com a base pública OSV, baixada em 31/12/2026.
- **Onde no código:** `deny.toml`, `Cargo.lock`, `desktop/Cargo.lock`
- **Correção proposta:** Manter a lista e rever a cada versão nova do Typst. Nada a trocar agora.
- **Testes necessários:** O `cargo deny` já roda em cada PR.
- **Observação:** Aceito por você em 26/11/2026 (Typst).

#### L3. De onde veio a figura do caranguejo com lupa

**Dúvida para você**, gravidade **baixa**.

- **O que observei:** O arquivo diz que foi redesenhado "a partir da figura que Paulo escolheu (28/12/2026)" e o declara GPL. Se a figura original era de outra pessoa, a licença pode não valer.
- **Efeito no dia a dia:** Só importa se alguém reclamar a autoria.
- **Como repetir:** Leitura.
- **Onde no código:** `crates/elzevir-web/assets/elzevir-searching-crab.svg` e o `README.md` da mesma pasta
- **Correção proposta:** Se foi você quem fez, ou uma ferramenta que cede os direitos, anotar isso no `README.md`. Se veio de um site, trocar o desenho.
- **Testes necessários:** Não se aplica.

#### L4. Arquivos de demonstração no Elzevir-Misc

Gravidade: **baixa**. Detalhes só na conversa do projeto.

## 3. O que fica aberto na rede em uma instalação de fábrica

| O que | De fábrica | Quem alcança | O que mostra sem login |
|---|---|---|---|
| Catálogo público | Ligado | Só o próprio computador (`127.0.0.1`, porta 7390) | Busca, registros, unidades, listas públicas, conferência de nada-consta |
| Busca por programa (API) e mapa do site | Ligados, no mesmo endereço | Só o próprio computador | Os mesmos registros do catálogo |
| Conta do leitor | Ligada, no mesmo endereço | Só o próprio computador | Só a tela de entrada |
| Área da equipe | Ligada, no mesmo endereço | Só o próprio computador | Só a tela de entrada |
| Verificação de funcionamento | Ligada, numa porta sorteada | Só o próprio computador | Se o programa está de pé, sem dado nenhum |
| Canal do painel de controle | Ligado, por um arquivo local | Só o usuário que instalou | Nada |
| Acesso pela rede da biblioteca | Desligado | Ninguém | Ao ligar, dá para abrir só o catálogo, ou o catálogo e a equipe |
| Publicação na internet (HTTPS próprio ou túnel) | Desligada | Ninguém | Ao ligar, a área da equipe continua fechada até ser liberada à parte |
| Autoatendimento (SIP2) | Desligado | Ninguém | Nada sem a senha do terminal |
| Z39.50, SRU e OAI-PMH | Desligados | Ninguém | Ao ligar, só os dados públicos dos registros |
| Troca com bibliotecas parceiras (ISO 18626) | Desligada | Ninguém | Nada sem a chave da parceira |
| Recuperação de senha, cadastro pela internet, sugestões e aviso de problema | Desligados | Ninguém |  |
| Assistente de IA | Desligado e sem chave | Ninguém |  |

O que sai do computador sem ninguém pedir:

- Ao abrir o painel de controle, ele pergunta ao GitHub se há versão nova. Não há como desligar isso; o `PRIVACY` informa.
- Dez minutos depois de iniciar, e a cada hora, o servidor procura capas pelo ISBN (ou por título e autor, quando não há ISBN) na Open Library, no Internet Archive, no Google Books e na Amazon. Nada de leitores.
- As capas do Google Books e da Amazon são carregadas pelo navegador de quem consulta. As outras o próprio servidor guarda e entrega.

## 4. Interrupção, backup, restauração e atualização

Testei de verdade só em **Linux** de 64 bits. Do **Windows** e do **Mac** só li o código do instalador, do atualizador e do aplicativo.

| Teste | O que fiz | Resultado |
|---|---|---|
| Programa fechado à força | 15 vezes, com 4 pessoas emprestando, devolvendo, cobrando e recebendo | 1.231 operações confirmadas, nenhuma perdida nem pela metade. Volta em menos de 1 segundo |
| Pagamento interrompido | 10 cortes no meio do envio | Nada gravado. Enviar de novo grava uma vez só |
| Importação interrompida | 10 mil títulos, cortada 2 vezes | Banco inteiro. Repetir traz o que faltou. Registros sem código de barras podem vir em dobro se a pessoa não ligar a conferência |
| Queda de energia (simulada) | 11 cortes, com um empréstimo por segundo | Banco inteiro, mas de 0 a 25 empréstimos perdidos (**D1**). No modo seguro, 6 cortes e nenhuma perda. Na main atual, 5 cortes e de 0 a 21 perdidos |
| Disco cheio | Disco de 70 MB cheio durante o uso | Nenhum dado perdido, mas a mensagem engana (**D8**). A auditoria de operação achou que a busca pode deixar de mostrar livros mexidos depois (B-1 dela) |
| Banco bloqueado por outro programa | Bloqueio durante o empréstimo | Recusa depois de 5 segundos, nada perdido |
| Banco danificado | Começo do arquivo estragado e arquivo cortado | Não inicia, com mensagem técnica (**D7**), e a restauração da cópia boa é recusada (**D6**). Com o contorno, tudo volta |
| Banco ausente ou vazio | Arquivo renomeado e arquivo de 0 byte | Abre como biblioteca nova (**D2**) |
| Backup com o sistema em uso | 4 pessoas trabalhando; restaurado em outra pasta | Igual, com 171.805 linhas comparadas tabela por tabela |
| Backup em acervo grande e em uso | 100 mil e 500 mil títulos | Recomeça a cada gravação (**D4**) |
| Aviso de que o backup parou | Backup que falha e backup que nunca foi feito | A Saúde do sistema e as pendências da Administração avisam. A página inicial da equipe não (**D3**) |
| Circulação offline | 800 linhas; envio cortado, repetido e feito por um segundo balcão | Tudo gravado uma vez só. Nenhum livro emprestado duas vezes. A tela diz quantas linhas faltam e oferece continuar |
| Instalação do zero | Instalador do Linux, como faria um usuário comum | Funcionou, sem pedir nada técnico |
| Atualização com dados | A partir da alpha.1, da alpha.2, da alpha.5 e de uma versão de testes, com 3 mil títulos | De 3 a 6 segundos, nada perdido |
| Atualização interrompida | 12 cortes durante a mudança do banco e outros durante a troca do programa | Todas continuaram e terminaram iguais |
| Atualização interrompida e recuperada dias depois | 4 cortes no fim, 5 empréstimos e então a recuperação | Em 3 dos 4, os 5 empréstimos somem (**D10**) |
| Atualização com versão defeituosa | Uma que não inicia e uma que muda o banco e para | Volta sozinha à anterior em 11 segundos |
| Atualização sem espaço para a cópia | Disco quase cheio | Dados certos, mas o sistema fica desligado (**D5**) |
| Volta à versão anterior, à mão | Restaurar a cópia de antes da atualização | Recusada na mesma pasta (**D6**). Numa pasta nova funciona |

Onde a documentação diz uma coisa e o sistema faz outra:

- A especificação da distribuição, item 6, diz que, na recuperação, a versão nova fica se responder. Com o sistema desligado, ela nem é ligada para conferir (**D10**).
- A mesma especificação, item 4, diz que, se a atualização falha, volta tudo, inclusive o servidor. Quando falha por falta de espaço, ele fica desligado (**D5**).

## 5. Tempos medidos

Computador de teste na nuvem: 4 núcleos Intel Xeon de 2,1 GHz, 16 GB de memória, disco de rede, Linux de 64 bits. É parecido com um computador de escritório comum, com um disco mais lento que um SSD novo. Todos os dados eram fictícios.

Cada célula traz o tempo mais comum e, entre parênteses, o pior. Tempos em segundos, com uma pessoa por vez. Os três acervos têm 2 mil, 20 mil e 100 mil leitores, e 500, 5 mil e 25 mil empréstimos abertos.

| O que a pessoa faz | 10 mil títulos | 100 mil | 500 mil |
|---|---|---|---|
| **Busca no catálogo público** | 0,08 (0,12) | **0,8 (1,3)** | **4,0 (7,4)** |
| A mesma busca com a correção V1 | 0,006 (0,008) | 0,006 (0,009) | 0,008 (0,014) |
| Abrir um registro no catálogo | 0,006 | 0,007 | 0,007 (0,011) |
| Página inicial do catálogo | 0,003 | 0,004 | 0,003 |
| Leitor pelo cartão | 0,002 (0,006) | 0,002 (0,007) | 0,002 (0,005) |
| Leitor pelo sobrenome | 0,007 (0,010) | 0,025 (0,040) | 0,15 (0,21) |
| Ficha do leitor | 0,018 (0,030) | 0,014 (0,030) | 0,021 (0,036) |
| Empréstimo | 0,005 (0,024) | 0,004 (0,016) | 0,005 (0,018) |
| Devolução, um livro atrás do outro | 0,004 (0,019) | 0,005 (0,017) | 0,004 (0,009) |
| Página inicial da equipe | 0,008 | 0,009 | 0,028 |
| Relatório de circulação, 3 anos | 0,01 | 0,3 | 1,9 |
| **Relatório do acervo** | 0,4 | **4,5** | **17,7 (18,1)** |
| **Página de números da biblioteca** | 0,17 | **1,0** | **4,0 (5,7)** |
| Telas da equipe abertas em menos de 0,1 s | 247 de 249 | 245 de 249 | 240 de 249 |

### Vários balcões e leitores ao mesmo tempo

Cinco balcões atendendo sem parar e 20 leitores buscando, por 45 segundos. Nenhum pedido falhou. Tempo mais comum e, entre parênteses, o tempo que 95 em cada 100 pedidos não passaram.

| Situação | Busca pública | Empréstimo | Devolução | Abrir ficha do leitor | Uso do processador |
|---|---|---|---|---|---|
| 100 mil títulos | 1,2 (3,7) | 0,03 (0,5) | 0,02 (1,4) | 0,06 (2,5) | 83% |
| 100 mil, com relatórios rodando | 1,9 (4,8) | 0,3 (1,3) | 0,02 (1,8) | 2,4 (3,6) | 92% |
| 100 mil, com importação | 1,8 (4,4) | 0,03 (0,4) | 0,3 (1,9) | 0,2 (3,2) | 90% |
| **500 mil** | **13,9 (21,9)** | **3,5 (4,4)** | **4,1 (4,3)** | 0,07 (15,5) | 94% |
| 100 mil, com a correção V1 | 0,02 (0,2) | 0,007 (0,02) | 0,007 (0,05) | 0,05 (0,07) | 15% |
| 100 mil, corrigido, com relatórios | 0,02 (0,07) | 0,01 (0,2) | 0,009 (0,02) | 0,06 (0,08) | 40% |
| 100 mil, corrigido, com importação | 0,03 (0,2) | 0,03 (0,2) | 0,02 (0,1) | 0,07 (0,5) | 39% |
| 500 mil, corrigido | 0,03 (0,7) | 0,007 (0,01) | 0,007 (0,05) | 0,03 (0,06) | 18% |
| 500 mil, corrigido, com relatórios | 0,03 (0,3) | 0,008 (0,01) | 0,008 (0,02) | 0,05 (0,08) | 33% |
| 500 mil, corrigido, com importação | 0,07 (0,8) | 0,04 (0,8) | 0,04 (0,5) | 0,1 (0,5) | 52% |

A conclusão é simples: a busca pública lenta é o que atrasa o balcão. Corrigida só essa consulta, tudo volta a ser imediato, mesmo com 500 mil títulos.

### Tarefas demoradas, memória e espaço

| O que | 10 mil títulos | 100 mil | 500 mil |
|---|---|---|---|
| Iniciar o programa, até a primeira página | 0,7 s | 0,7 s | 2,2 s |
| Memória depois de iniciar e no pico | 259 e 463 MB | 268 e 534 MB | 273 MB e 1 GB |
| Tamanho do banco e do índice de busca | 135 e 28 MB | 1,3 GB e 146 MB | 6,6 GB e 717 MB |
| Backup com o balcão parado | 3 s (arquivo de 14 MB) | 28 s (arquivo de 141 MB) | 170 s (arquivo de 722 MB) |
| Importar 5 mil títulos com o balcão em uso | não medido | de 9 a 11 s | de 11 a 13 s, com a correção V1 |
| Multas da noite | não medido | 0,07 s para 1.270 atrasos | 1 s para 6.518 atrasos |
| Renovações automáticas da noite | não medido | 0,14 s para 435 renovações | 1,4 s para 2.139 renovações |
| Avisos de atraso (só preparar, sem enviar) | não medido | 0,03 s para 330 avisos | 0,11 s para 1.770 avisos |

## 6. O que não foi verificado, e por quê

- **Windows e Mac.** Não tenho essas máquinas aqui. Li o código do instalador, do atualizador e do aplicativo de computador, mas não os rodei.
- **Queda de energia num computador de verdade.** Simulei com um disco virtual no Linux. No Windows, a janela de perda pode ser maior ou menor.
- **Serviços de fora.** E-mail, WhatsApp, SMS, Telegram, túnel da Cloudflare, certificado e backup na nuvem foram só lidos ou simulados, porque você pediu para não enviar nada.
- **Assistente de IA com fornecedor de verdade.** Usei o fornecedor simulado do projeto.
- **Comparação com o Koha.** Não acessei nenhum. O achado do autoatendimento (S12) precisa dela.
- **O que está em construção:** login pela instituição, segundo fator, API da equipe, repositório acadêmico e aplicativo de celular.
- **Mais de 5 balcões e 20 leitores ao mesmo tempo**, e uso contínuo por dias seguidos.
- **Disco antigo (HD).** Os tempos são de um disco de nuvem.

## 7. Lista curta para as outras auditorias

**Código**

- As mensagens da linha de comando só existem em inglês.
- `elzevir init` grava o `elzevir.toml` na pasta em que a pessoa está, e não na da biblioteca.
- Uma atualização cortada antes do primeiro passo gravado deixa uma pasta temporária com o pacote, e `recover-update` responde só "file unavailable".
- A cópia `.age` de antes da atualização pede a chave de recuperação à mão, mesmo com a chave na pasta.
- A lista de resultados do catálogo faz várias consultas por registro. Vale rever as outras, além da V1.

**Telas**

- Enviar um arquivo grande demais derruba a conexão, sem página que explique.
- "O sistema está ocupado" aparece por motivos diferentes, como disco cheio e banco bloqueado.
- A página de números só aparece depois de calcular todos os números.

## 8. Plano de PRs

Um PR por vez, nesta ordem. Antes de abrir cada um, mostro o que vai mudar e espero o seu "aprovo". Os obrigatórios e os importantes não mudam a estrutura do banco. Se um opcional precisar, pergunto antes.

Os PRs 2, 3, 4, 8 e 10 corrigem erros que a auditoria de busca, integrações e operação também achou. As duas conversas já combinaram que eles ficam nesta, se você concordar (pergunta 10).

### Obrigatórios

**PR 1. Gravar no disco antes de confirmar na tela** (D1)

- **Escopo:** Uma linha na abertura do banco e o parágrafo do documento 01 que pede o modo atual.
- **Depende de:** Sua resposta à pergunta 1.
- **Testes:** Conferir o modo na abertura; repetir o corte de energia simulado; tempo do empréstimo antes e depois.
- **Risco:** Cada gravação fica de 1 a 2 milésimos de segundo mais lenta. A importação de 5 mil títulos não mudou (cerca de 7 segundos). Num disco antigo (HD), calculo até uns 40 milésimos por gravação, ainda imperceptível. Não tenho um para medir.
- **Como desfazer:** Reverter o PR. O banco não muda.

**PR 2. Não abrir como biblioteca nova quando o banco some** (D2)

- **Escopo:** A abertura do programa e o rodízio das cópias de backup.
- **Depende de:** Nada.
- **Testes:** Banco ausente, banco de 0 byte, primeira instalação, rodízio com cópia de biblioteca vazia.
- **Risco:** Recusar por engano uma instalação nova de verdade. O teste da primeira instalação cobre isso.
- **Como desfazer:** Reverter o PR.

**PR 3. Restauração que funciona com o banco estragado ou mais novo** (D6)

- **Escopo:** O comando de restauração e uma página do manual.
- **Depende de:** Nada.
- **Testes:** Os cinco estragos e a volta à versão anterior, com os testes que já preparei.
- **Risco:** Seguir com a restauração sem poder voltar atrás. Por isso os arquivos estragados ficam guardados.
- **Como desfazer:** Reverter o PR.

**PR 4. Recuperar uma atualização sem apagar trabalho** (D10)

- **Escopo:** A recuperação de atualização interrompida.
- **Depende de:** Nada.
- **Testes:** Corte em cada etapa, com trabalho depois, com o sistema ligado e desligado.
- **Risco:** O atualizador é delicado. Por isso só este ponto, com teste de cada etapa.
- **Como desfazer:** Reverter o PR.

**PR 5. Busca pública rápida em qualquer tamanho** (V1)

- **Escopo:** Uma consulta do catálogo.
- **Depende de:** Nada.
- **Testes:** Avisos de conteúdo iguais aos de hoje; teste que falha se a consulta voltar a ler o índice inteiro; tempos antes e depois com o mesmo acervo.
- **Risco:** Baixo: muda como se lê, não o que se lê.
- **Como desfazer:** Reverter o PR.

**PR 6. Login da equipe e Regras de senha da equipe** (S1, S6). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

**PR 7. Dados de leitores excluídos** (S2). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

**PR 8. Backup diário ligado de fábrica, com aviso na página inicial** (D3)

- **Escopo:** Instalações novas e a página inicial da equipe. Quem já instalou só ganha o aviso.
- **Depende de:** Sua resposta à pergunta 2.
- **Testes:** Instalação nova agenda; instalação antiga não muda; o aviso aparece e some.
- **Risco:** Ocupa espaço: 7 cópias. Num acervo de 10 mil títulos são uns 100 MB ao todo.
- **Como desfazer:** Desligar na tela Backup, ou reverter o PR.

### Importantes

**PR 9. Atualização que falha volta a ligar o sistema** (D5)

- **Escopo:** O atualizador.
- **Depende de:** Depois do 4.
- **Testes:** Os descritos no achado, com os pacotes de teste que já preparei.
- **Risco:** O mesmo do 4.
- **Como desfazer:** Reverter o PR.

**PR 10. Backup que termina com o balcão em uso** (D4)

- **Escopo:** A cópia do banco.
- **Depende de:** Nada.
- **Testes:** Backup com gravações sem parar termina e a cópia restaurada é igual; tempos antes e depois.
- **Risco:** Durante a cópia, o arquivo de gravações recentes cresce. Medir e limitar.
- **Como desfazer:** Reverter o PR.

**PR 11. Conexões do endereço local** (S4). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

**PR 12. Relatório do acervo e página de números mais rápidos** (V2, V3)

- **Escopo:** As consultas dos relatórios.
- **Depende de:** Depois do 5.
- **Testes:** Números iguais aos de hoje; tempos antes e depois.
- **Risco:** Um número guardado por alguns minutos pode estar atrasado. A tela mostra a hora.
- **Como desfazer:** Reverter o PR.

**PR 13. Avisos de licença nos pacotes** (L1)

- **Escopo:** A montagem dos pacotes.
- **Depende de:** Nada.
- **Testes:** A montagem falha se faltar aviso; os instaladores e a atualização continuam funcionando.
- **Risco:** Os instaladores antigos exigem exatamente 3 arquivos. Os avisos vão dentro do `LICENSE`.
- **Como desfazer:** Reverter o PR; vale na versão seguinte.

**PR 14. Troca da própria senha pela equipe** (S7). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

**PR 15. Área da equipe na rede interna** (S3). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

### Opcionais

**PR 16. Mensagens claras para banco danificado, disco cheio e restauração** (D7, D8, D9)

- **Escopo:** Textos e telas de erro.
- **Depende de:** Depois do 3.
- **Testes:** Os descritos nos três achados.
- **Risco:** Baixo.
- **Como desfazer:** Reverter o PR.

**PR 17. Recuperação de senha do leitor e Bloqueio de entrada do leitor** (S8, S9). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

**PR 18. Pequenas correções de segurança** (S13, S14, S15, S16, S17, S18). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

**PR 19. Permissão de contas da equipe em redes** (S5). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

**PR 20. Proteção das cópias de backup** (S10). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

**PR 21. Assinatura dos pacotes** (S11). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

**PR 22. Autoatendimento** (S12). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

**PR 23. Arquivos de demonstração no Elzevir-Misc** (L4). Correção de segurança. Escopo, testes, riscos e como desfazer estão na conversa.

## 9. Perguntas para você

1. **Posso trocar o modo de gravação do banco, que o documento 01 pede, pelo modo que grava no disco antes de confirmar na tela? (D1)** Recomendo: sim. O custo é imperceptível e evita perder até 30 segundos de trabalho num apagão.
2. **Posso deixar o backup diário ligado de fábrica nas instalações novas, às 20h, com 7 cópias? (D3)** Recomendo: sim. Se o computador estiver desligado às 20h, o sistema já faz a cópia quando ele for ligado.
3. Pergunta sobre segurança, só na conversa.
4. **De onde veio a figura do caranguejo com lupa: você fez, uma ferramenta gerou, ou veio de um site? (L3)** Recomendo: se veio de um site sem licença livre, trocar o desenho. Nos outros casos, só anotar a origem.
5. Pergunta sobre segurança, só na conversa.
6. Pergunta sobre segurança, só na conversa.
7. Pergunta sobre segurança, só na conversa.
8. Pergunta sobre segurança, só na conversa.
9. Pergunta sobre segurança, só na conversa.
10. **Cinco correções aparecem nas duas auditorias (PRs 2, 3, 4, 8 e 10 deste plano). Posso fazer aqui?** Recomendo: sim. Banco, backup e atualização são o assunto desta conversa. As duas já combinaram assim, e a outra não vai abrir PRs para eles.

## Anexo: texto dos testes

Scripts usados nas provas, rodados fora do repositório contra uma cópia própria do programa. `lib.py`, `desk.py` e `mklib.py` são as peças comuns.

### `lib.py`

Inicia uma cópia do Elzevir, só no próprio computador, e entra como uma conta fictícia.

```python
"""Helpers for the audit: a fictional library of its own, always on 127.0.0.1."""
import http.client, json, os, re, shutil, signal, sqlite3, subprocess, sys, time, urllib.parse, html
SRC='/work/src'
BIN=os.environ.get('ELZEVIR_BIN','/work/bin/elzevir')
PW='(senha fictícia)'
CLOSED={n:'http://127.0.0.1:9' for n in ('HTTPS_PROXY','HTTP_PROXY','ALL_PROXY','https_proxy','http_proxy','all_proxy')}
ENV={**os.environ, **CLOSED, 'NO_PROXY':'', 'no_proxy':''}

def permissions():
    text=open(SRC+'/crates/elzevir-app/src/staff.rs').read()
    return re.findall(r'Self::\w+ => "([a-z_]+)"', text)

def run(*args, **kw):
    return subprocess.run([BIN,*args], env={**ENV, **kw.pop('env',{})}, capture_output=True, text=True, timeout=kw.pop('timeout',120), **kw)

def new_library(path, accounts=(), modules=True, screen_sql=True, toml=''):
    if os.path.exists(path): shutil.rmtree(path)
    os.makedirs(path)
    open(path+'/elzevir.lock','w').close()
    open(path+'/elzevir.toml','w').write(toml)
    for login in ('all','terminal','newcomer'):
        r=run('staff','add','--data-dir',path,'--login',login, env={'ELZEVIR_STAFF_PASSWORD':PW}); assert r.returncode==0, r.stderr
    r=run('import','--data-dir',path,SRC+'/crates/elzevir/tests/data/advanced-search-fictional.mrc'); assert r.returncode==0, r.stdout+r.stderr
    db=sqlite3.connect(path+'/elzevir.db')
    names=permissions()
    for n in names: db.execute("INSERT OR IGNORE INTO staff_permissions (staff_id, permission) SELECT id, ? FROM staff_accounts WHERE login='all'",(n,))
    if modules:
        for m in json.load(open(SRC+'/data/elzevir/modules.json'))['modules']:
            db.execute('INSERT INTO module_settings VALUES (?,1,1)',(m['key'],))
    db.commit()
    if screen_sql: db.executescript(open(SRC+'/e2e/screen-library.sql').read())
    # Accounts made as rows: the hash of the first one serves the others.
    (hashed,)=db.execute("SELECT password_hash FROM staff_accounts WHERE login='all'").fetchone()
    cols=[r[1] for r in db.execute('PRAGMA table_info(staff_accounts)')]
    for login,perms in accounts:
        db.execute('INSERT INTO staff_accounts (login,password_hash) VALUES (?,?)',(login,hashed))
        (sid,)=db.execute('SELECT id FROM staff_accounts WHERE login=?',(login,)).fetchone()
        for p in {'staff_interface',*perms}: db.execute('INSERT OR IGNORE INTO staff_permissions (staff_id,permission) VALUES (?,?)',(sid,p))
    db.commit(); db.close()

class Server:
    def __init__(self, path, *more, insecure=True, listen='127.0.0.1:0', env=None):
        self.path=path
        self.log=open(path+'/output.log','w+')
        args=[BIN,'serve','--data-dir',path,'--listen',listen,*(['--insecure-cookies'] if insecure else []),*more]
        self.p=subprocess.Popen(args, stdout=self.log, stderr=self.log, env={**ENV, **(env or {})})
        end=time.time()+90
        while True:
            text=open(path+'/output.log').read()
            m=re.search(r'listening on http://([\d.]+):(\d+)', text)
            if m: self.host,self.port=m.group(1),int(m.group(2)); break
            assert self.p.poll() is None, text
            assert time.time()<end, text
            time.sleep(0.05)
    def stop(self, sig=signal.SIGTERM):
        if self.p.poll() is None:
            self.p.send_signal(sig)
            try: self.p.wait(30)
            except subprocess.TimeoutExpired: self.p.kill(); self.p.wait()
        return self.p.returncode
    def output(self): return open(self.path+'/output.log').read()

class Client:
    """One browser: keeps its cookies."""
    def __init__(self, server, host=None, port=None, ip=None):
        self.host=host or server.host; self.port=port or server.port; self.cookies={}; self.c=None; self.ip=ip; self.csrf=None
    def raw(self, method, path, body=None, headers=None):
        h={'Accept':'text/html'}
        if self.cookies: h['Cookie']='; '.join(f'{k}={v}' for k,v in self.cookies.items())
        if isinstance(body,(list,tuple,dict)):
            body=urllib.parse.urlencode(body, doseq=True); h['Content-Type']='application/x-www-form-urlencoded'
        h.update(headers or {})
        for attempt in (0,1):
            try:
                if self.c is None: self.c=http.client.HTTPConnection(self.host,self.port,timeout=60, source_address=(self.ip,0) if self.ip else None)
                self.c.request(method,path,body=body,headers=h)
                r=self.c.getresponse(); data=r.read(); break
            except (http.client.HTTPException,OSError):
                self.c.close(); self.c=None
                if attempt: raise
        for k,v in r.getheaders():
            if k.lower()=='set-cookie':
                n,val=v.split(';')[0].split('=',1)
                if val=='' or 'max-age=0' in v.lower(): self.cookies.pop(n,None)
                else: self.cookies[n]=val
        r.data=data; r.text=data.decode('utf-8','replace')
        return r
    def get(self,path,**h): return self.raw('GET',path,headers=h or None)
    def post(self,path,fields,**h): return self.raw('POST',path,fields,headers=h or None)
    def staff(self, login, password=PW):
        page=self.get('/equipe/login')
        token=re.search(r'name="csrf" value="([^"]+)"',page.text).group(1)
        r=self.post('/equipe/login',{'login':login,'password':password,'csrf':token})
        assert r.status==303,(r.status,r.text[:600])
        self.home=r.getheader('location')
        m=re.search(r'name="csrf" value="([^"]+)"', self.get('/equipe').text)
        self.csrf=m.group(1) if m else None
        return self
def title(text):
    m=re.search(r'<title>(.*?)</title>',text,re.S); return html.unescape(m.group(1)).strip() if m else ''
```

### `desk.py`

Empresta e devolve pelos formulários do balcão.

```python
"""Loan, return, charge and payment as the desk's forms send them."""
import re, sys, html; sys.path.insert(0,'/work/tests')
import lib
def said(t):
    t=re.sub(r'<(script|style|svg)[^>]*>.*?</\1>','',t,flags=re.S); m=re.findall(r'<(?:p|div|section|li)[^>]*(?:role="(?:alert|status)"|class="[^"]*(?:refus|alert|notice|result|confirm)[^"]*")[^>]*>(.*?)</(?:p|div|section|li)>',t,re.S)
    return re.sub(r'\s+',' ',html.unescape(re.sub('<[^>]+>',' ',' | '.join(m)))).strip()[:400]
def lend(c,patron,barcode,desk=1,**more): return c.post(f'/equipe/leitores/{patron}/circulacao',{'csrf':c.csrf,'op':'lend','barcode':barcode,'desk':desk,**more})
def back(c,barcode,desk=1): return c.post('/equipe/circulacao/devolucao',{'csrf':c.csrf,'barcode':barcode,'desk':desk,'devolvido':'agora','devolvido_dia':'2026-12-31'})
if __name__=='__main__':
    from forms import forms
    import sqlite3
    P=sys.argv[1]; s=lib.Server(P); c=lib.Client(s).staff('admin')
    d=sqlite3.connect('file:%s/elzevir.db?mode=ro'%P,uri=True); free=[r[0] for r in d.execute('select barcode from items where id not in (select item_id from loans) limit 5')]; lent=[r for r in d.execute("select i.barcode,l.patron_id from loans l join items i on i.id=l.item_id where due<'2026-12-30' limit 3")]
    r=lend(c,200,free[0]); print('lend',r.status,r.getheader('location'),said(r.text)); print(d.execute('select item_id,patron_id,due from loans order by id desc limit 1').fetchall())
    r=back(c,free[0]); print('return',r.status,r.getheader('location'),said(r.text)); print(d.execute('select item_id,patron_id,returned_at from returned_loans order by id desc limit 1').fetchall())
    r=back(c,lent[0][0]); print('late return',r.status,said(r.text)); 
    r=c.get('/equipe/leitores/200'); print([a for m,a,f in forms(r.text) if a])
    r=c.get('/equipe/leitores/200?aba=conta'); print([(a,[x[0] for x in f]) for m,a,f in forms(r.text) if a and 'conta' in a])
    print(re.findall(r'href="(/equipe/leitores/200[^"]*)"',r.text)[:20]); s.stop()
```

### `mklib.py`

Cria a biblioteca fictícia.

```python
"""A library made as the program makes a new one, with fictional titles and patrons."""
import sys, os, re, shutil, sqlite3, subprocess, time, random, csv
sys.path.insert(0,'/work/tests')
import lib
def fresh(path, name='Biblioteca Ficticia'):
    shutil.rmtree(path,ignore_errors=True); os.path.exists(path+'.toml') and os.remove(path+'.toml')
    r=subprocess.run([lib.BIN,'init','--name',name,'--data-dir',path,'--config',path+'.toml','--password-stdin','--lang','pt-BR','--listen','127.0.0.1:7399','--insecure-cookies=true'],input=lib.PW+'\n',env=lib.ENV,capture_output=True,text=True,timeout=120); assert r.returncode==0,r.stderr+r.stdout
def permit(path,login='admin'):
    d=sqlite3.connect(path+'/elzevir.db')
    for n in lib.permissions(): d.execute("INSERT OR IGNORE INTO staff_permissions (staff_id, permission) SELECT id, ? FROM staff_accounts WHERE login=?",(n,login))
    d.commit(); d.close()
if __name__=='__main__':
    p='/work/vol/try'; fresh(p); d=sqlite3.connect(p+'/elzevir.db')
    print(open(p+'.toml').read())
    for t in('branches','patron_categories','staff_accounts','staff_profiles','circulation_rules','item_types','circulation_policies','policies'):
        try: print(t,[c[1] for c in d.execute(f'pragma table_info("{t}")')],d.execute(f'select * from "{t}"').fetchall()[:4])
        except Exception as e: print(t,e)
    print([t for (t,) in d.execute("select name from sqlite_master where type='table' and (name like '%rule%' or name like '%polic%')")])
```

### `powercut2.py`

D1. Corta a energia de um disco virtual no meio dos empréstimos.

```python
"""The power goes out while the desk lends one book a second. What reached the disk is what was in the image file at that moment."""
import sys,os,time,shutil,sqlite3,subprocess,signal
sys.path.insert(0,'/work/tests'); import lib,desk
if len(sys.argv)>2: lib.BIN=sys.argv[2]
secs=int(sys.argv[1]); M='/work/pc/mnt'; I='/work/pc/disk.img'; P=M+'/lib'
shutil.rmtree(P,ignore_errors=True); shutil.copytree('/work/vol/desk',P); open(P+'.toml','w').write(open('/work/vol/desk.toml').read().replace('/work/vol/desk',P)); os.sync(); time.sleep(1)
s=lib.Server(P); c=lib.Client(s).staff('admin'); d=sqlite3.connect('file:%s/elzevir.db?mode=ro'%P,uri=True); free=[r[0] for r in d.execute('select barcode from items where id not in (select item_id from loans) limit 400')]; before=d.execute('select count(*) from loans').fetchone()[0]; d.close(); time.sleep(3); os.sync()
log=[]; t0=time.time(); k=0; import threading; shots=[]
def shot():
    n=len(shots); f=f'/work/pc/after{n}.img'; shots.append((f,time.time())); subprocess.run(['cp','--sparse=always',I,f],check=True)
nxt=t0+20
while time.time()-t0<secs:
    a=time.time(); r=desk.lend(c,k%590+1,free[k]); log.append((time.time(),free[k],r.status,time.time()-a)); k+=1
    if time.time()>=nxt: threading.Thread(target=shot).start(); nxt+=7
    time.sleep(max(0,1-(time.time()-a)))
time.sleep(2); s.p.send_signal(signal.SIGKILL); s.p.wait(); os.makedirs('/work/pc/m2',exist_ok=True)
for f,cut in shots:
    subprocess.run(['mount','-o','loop',f,'/work/pc/m2'],check=True)
    try: d=sqlite3.connect('/work/pc/m2/lib/elzevir.db'); have={r[0] for r in d.execute('select barcode from items where id in (select item_id from loans)')}; ok=d.execute('pragma quick_check').fetchone()[0]; d.close()
    finally: subprocess.run(['umount','/work/pc/m2']); os.remove(f)
    done=[x for x in log if x[0]<cut and x[2]==303]; lost=[round(cut-t,1) for t,b_,st,_ in done if b_ not in have]; print('cut at',round(cut-t0),'s: confirmed',len(done),'lost',len(lost),'oldest lost',max(lost) if lost else 0,'s before |',ok)
print('usual time of a loan',sorted(x[3] for x in log)[len(log)//2]*1000//1,'ms; slowest',max(x[3] for x in log)*1000//1)
```

### `lostdb.py`

D2. Tira ou esvazia o banco e faz backups até o rodízio.

```python
import sys,os,shutil,glob,time,json,sqlite3; sys.path.insert(0,'/work/tests')
import lib
def lib_(p): shutil.rmtree(p,ignore_errors=True); shutil.copytree('/work/vol/desk',p); shutil.copy('/work/vol/desk.toml',p+'.toml'); return p
P=lib_('/work/vol/lostdb'); print('policy',lib.run('operations','--data-dir',P,'policy','--help').stdout[:700])
def backup():
    a=time.time(); x=lib.run('backup','now','--data-dir',P); r=json.loads(x.stdout)
    while time.time()-a<60:
        j=[x for x in json.loads(lib.run('operations','--data-dir',P,'list').stdout)['jobs'] if x['id']==r['id']]
        if j and j[0]['state'] in('completed','failed'): return j[0]['state']
        time.sleep(0.1)
def files(): return sorted((os.path.getsize(f)//1024,os.path.basename(f)[8:16]) for f in glob.glob(P+'/backups/*'))
s=lib.Server(P); print(lib.run('operations','--data-dir',P,'policy','--keep','3').stdout[:300]); print([backup() for _ in range(3)],files()); s.stop()
for how in ('empty file','no file'):
    for f in ('elzevir.db','elzevir.db-wal','elzevir.db-shm'):
        if os.path.exists(P+'/'+f): os.remove(P+'/'+f)
    if how=='empty file': open(P+'/elzevir.db','w').close()
    try: s=lib.Server(P)
    except AssertionError as e: print(how,': did not start:',str(e)[-300:]); continue
    c=lib.Client(s); g=c.get('/'); print(how,': started; first page',g.status,'staff sign-in page',c.get('/equipe/login').status, 'accounts',sqlite3.connect(P+'/elzevir.db').execute('select count(*) from staff_accounts').fetchone()); print('  warning in the output:',s.output()[-300:] if hasattr(s,'output') else ''); print('  after 3 more backups:',[backup() for _ in range(3)],files()); s.stop()
```

### `starve.py`

D4. Backup com empréstimos no meio.

```python
"""Does a backup end while the desk goes on lending, one loan every N seconds?"""
import sys, os, re, time, shutil, sqlite3, json, threading, glob
sys.path.insert(0,'/work/tests')
import lib, desk
P=sys.argv[1]; gaps=[float(x) for x in sys.argv[2].split(',')]; most=float(sys.argv[3])
t=time.time(); s=lib.Server(P); print('started in',round(time.time()-t,1),'s; database',os.path.getsize(P+'/elzevir.db')//2**20,'MB',flush=True)
d=sqlite3.connect('file:%s/elzevir.db?mode=ro'%P,uri=True); free=[r[0] for r in d.execute('select barcode from items where id not in (select item_id from loans) limit 4000')]; d.close(); n=[0]
c=lib.Client(s).staff('admin'); time.sleep(8)
def job(most):
    a=time.time(); r=json.loads(lib.run('backup','now','--data-dir',P).stdout)
    while time.time()-a<most:
        j=[x for x in json.loads(lib.run('operations','--data-dir',P,'list').stdout)['jobs'] if x['id']==r['id']][0]
        if j['state'] in('completed','failed','cancelled','interrupted'): return j['state'],round(time.time()-a,1),j
        time.sleep(0.3)
    return 'STILL RUNNING',round(time.time()-a,1),j
for g in gaps:
    stop=threading.Event(); took=[]
    def op():
        while not stop.is_set():
            t=time.time(); r=desk.lend(c,n[0]%1900+1,free[n[0]]); took.append((round(time.time()-t,3),r.status)); n[0]+=1; stop.wait(g)
    th=threading.Thread(target=op)
    if g: th.start()
    st=job(most); stop.set(); 
    if g: th.join()
    print('a loan every',g or 'never','s ->',st[0],'after',st[1],'s; loans meanwhile',len(took),'slowest',max(took)[0] if took else '-',flush=True)
    if st[0]=='STILL RUNNING':
        t=time.time()
        while True:
            j=[x for x in json.loads(lib.run('operations','--data-dir',P,'list').stdout)['jobs'] if x['id']==st[2]['id']][0]
            if j['state'] in('completed','failed','cancelled'): break
            time.sleep(0.3)
        print('   once the loans stopped it ended in',round(time.time()-t,1),'s:',j['state'],flush=True)
    z=sorted(glob.glob(P+'/backups/*'),key=os.path.getmtime); print('   file',os.path.getsize(z[-1])//2**20 if z else None,'MB'); [os.remove(x) for x in z]
s.stop()
```

### `upgrade.py`

Atualização de dados de versões anteriores, com comparação tabela por tabela.

```python
"""Data made by a published version, opened by the audited one: nothing may be lost."""
import os,sys,re,shutil,sqlite3,subprocess,time,random,hashlib,json,glob
sys.path.insert(0,'/work/tests')
import lib
NEW=lib.BIN
def rows(d,t): return [c[1] for c in d.execute(f'pragma table_info("{t}")')]
def tables(d): return [t for (t,) in d.execute("select name from sqlite_master where type='table' and name not like 'sqlite_%' order by 1")]
def build(which,path):
    lib.BIN=f'/work/releases/{which}/elzevir'; shutil.rmtree(path,ignore_errors=True); os.makedirs(path)
    r=lib.run('staff','add','--data-dir',path,'--login','all',env={'ELZEVIR_STAFF_PASSWORD':lib.PW}); assert r.returncode==0,r.stderr
    r=lib.run('import','--data-dir',path,'--create-codes','/work/perf/3k.mrc',timeout=600); assert r.returncode==0,r.stderr[-300:]
    d=sqlite3.connect(path+'/elzevir.db'); T=tables(d); v=d.execute('pragma user_version').fetchone()[0]; print(which,'schema',v,'tables',len(T),'titles',d.execute('select count(*) from instances').fetchone()[0],'items',d.execute('select count(*) from items').fetchone()[0])
    if 'patrons' in T:
        P=set(rows(d,'patrons')); (b,)=d.execute('select id from branches').fetchone(); d.execute("insert into patron_categories (name,enrolment_months) values ('Leitor',24)"); (c,)=d.execute('select id from patron_categories').fetchone()
        for i in range(1,501): d.execute("insert into patrons (cardnumber,surname,first_name,cpf,email,address,branch_id,category_id,enrolled,expires,staff_note) values (?,?,?,?,?,?,?,?,?,?,?)",(f'L{i:06d}',f'Sobrenome{i} Ção',f'Nome{i}',None,f'l{i}@example.org',f'Rua {i}',b,c,'2026-01-10','2028-01-10',f'nota {i}'))
        it=[i for (i,) in d.execute('select id from items limit 400')] if 'loans' in T else []
        for k,i in enumerate(it[:200]): d.execute("insert into loans (item_id,patron_id,branch_id,issued_at,due,on_site) values (?,?,?,?,?,0)",(i,k%500+1,b,'2026-12-10T10:00:00-03:00[America/Sao_Paulo]','2026-12-24T23:59:00-03:00[America/Sao_Paulo]'))
        R=rows(d,'returned_loans')
        for k,i in enumerate(it if 'returned_loans' in T else []): d.execute("insert into returned_loans (item_id,patron_id,branch_id,issued_at,due,on_site,returned_at,return_branch_id) values (?,?,?,?,?,0,?,?)",(i,k%500+1,b,'2026-10-10T10:00:00-03:00[America/Sao_Paulo]','2026-10-24T23:59:00-03:00[America/Sao_Paulo]','2026-10-20T10:00:00-03:00[America/Sao_Paulo]',b))
        if 'account_lines' in T: print('  account_lines',rows(d,'account_lines'))
        if 'holds' in T: print('  holds',[(c[1],c[3],c[4]) for c in d.execute('pragma table_info(holds)')])
        d.commit()
    d.close()
def picture(path):
    d=sqlite3.connect('file:%s/elzevir.db?mode=ro'%path,uri=True); out={}
    for t in tables(d): out[t]=(d.execute(f'select count(*) from "{t}"').fetchone()[0],rows(d,t))
    out['__v']=d.execute('pragma user_version').fetchone()[0]; d.close(); return out
def compare(old,new,oldpic):
    a=sqlite3.connect('file:%s/elzevir.db?mode=ro'%old,uri=True); b=sqlite3.connect('file:%s/elzevir.db?mode=ro'%new,uri=True); gone=[]; fewer=[]; changed=[]
    N=set(tables(b))
    for t in tables(a):
        n=a.execute(f'select count(*) from "{t}"').fetchone()[0]
        if not n: continue
        if t not in N: gone.append((t,n)); continue
        m=b.execute(f'select count(*) from "{t}"').fetchone()[0]
        if m<n: fewer.append((t,n,m))
        common=[c for c in rows(a,t) if c in rows(b,t)]; q='select '+','.join(f'"{c}"' for c in common)+f' from "{t}"'
        A=set(a.execute(q).fetchall()); B=set(b.execute(q).fetchall()); miss=A-B
        lost=[c for c in rows(a,t) if c not in rows(b,t)]
        if miss and 'id' in common:
            cols=[c for c in common if c!='id']; x={r[common.index('id')]:r for r in A}; y={r[common.index('id')]:r for r in B}; dif={common[k]:sum(1 for i in x if i in y and x[i][k]!=y[i][k]) for k in range(len(common))}; lost=lost+[('changed by column',{k:v for k,v in dif.items() if v})]
        if miss or lost: changed.append((t,'rows',n,'different',len(miss),'columns gone',lost, 'sample',(str(sorted(map(repr,miss))[0])[:140] if miss else '')))
    print('  schema',a.execute('pragma user_version').fetchone()[0],'->',b.execute('pragma user_version').fetchone()[0],'integrity',b.execute('pragma integrity_check').fetchone()[0],'broken links',len(b.execute('pragma foreign_key_check').fetchall())); print('  tables gone:',gone); print('  tables with fewer rows:',fewer); print('  tables with a difference:'); [print('    ',*x) for x in changed]
if __name__=='__main__':
    for w in sys.argv[1:]:
        old='/work/vol/old-'+w; build(w,old); s=lib.Server(old); time.sleep(1); s.stop()
        new='/work/vol/new-'+w; shutil.rmtree(new,ignore_errors=True); shutil.copytree(old,new); lib.BIN=NEW; t=time.time()
        try: s=lib.Server(new); print('  the audited version opened it in',round(time.time()-t,1),'s')
        except AssertionError as e: print('  DID NOT START',str(e)[-500:]); continue
        time.sleep(2); c=lib.Client(s).staff('all'); r=c.get('/search?q=historia'); print('  sign-in ok; search',r.status,re.findall(r'(\d+) (?:results|resultados|registros|records)',r.text)[:1]); s.stop(); compare(old,new,None)
```

### `upgrade_kill.py`

Atualização cortada no meio.

```python
"""Kill the audited version while it brings an old database up to date; start again; compare with a run that was not cut."""
import os,sys,shutil,sqlite3,subprocess,time,signal
sys.path.insert(0,'/work/tests')
import lib
from upgrade import tables,rows
def pic(p):
    d=sqlite3.connect('file:%s/elzevir.db?mode=ro'%p,uri=True); o={t:d.execute(f'select count(*) from "{t}"').fetchone()[0] for t in tables(d)}; v=d.execute('pragma user_version').fetchone()[0]; ok=d.execute('pragma integrity_check').fetchone()[0]; fk=len(d.execute('pragma foreign_key_check').fetchall()); d.close(); return v,ok,fk,o
def main():
  for w,cuts in (('a1',(0.15,0.4,0.8,1.3,2.0,3.0,4.0)),('a5',(0.2,0.6,1.2,2.0,3.0))):
      ref=pic('/work/vol/new-'+w)
      for cut in cuts:
          p='/work/vol/cut'; shutil.rmtree(p,ignore_errors=True); shutil.copytree('/work/vol/old-'+w,p)
          q=subprocess.Popen([lib.BIN,'serve','--data-dir',p,'--listen','127.0.0.1:0'],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,env={**os.environ,'ELZEVIR_INSECURE_COOKIES':'true'}); time.sleep(cut); q.send_signal(signal.SIGKILL); q.wait(); mid=pic(p)
          t=time.time()
          try: s=lib.Server(p); took=round(time.time()-t,1); time.sleep(1); c=lib.Client(s).staff('all'); r=c.get('/search?q=historia').status; s.stop(); end=pic(p); print(w,'cut at',cut,'s: schema',mid[0],mid[1],'| again in',took,'s: schema',end[0],end[1],'broken links',end[2],'search',r,'| same as uncut:',{k:(ref[3].get(k),end[3].get(k)) for k in set(ref[3])|set(end[3]) if ref[3].get(k)!=end[3].get(k)} or 'yes')
          except AssertionError as e: print(w,'cut at',cut,mid[:3],'DID NOT START',str(e)[-400:])
```

### `update2.py`

Peças do teste do atualizador.

```python
import os,sys,shutil,subprocess,time,sqlite3,glob,re
sys.path.insert(0,'/work/tests')
import lib
from upgrade import compare
E={**os.environ,'HOME':'/work/upd/home','ELZEVIR_INSECURE_COOKIES':'true'}; os.makedirs('/work/upd/home',exist_ok=True)
AUD=lib.BIN
import re as _re
CONF=_re.sub(r'(?m)^data_dir *=.*$','data_dir = "@@"',open([os.path.join(r,'server.toml') for r,_,f in os.walk('/work/libs/factory-home') if 'server.toml' in f][0]).read())
def setup(old,program,data):
    D='/work/upd/bin-'+old; P='/work/vol/upd-'+old
    if os.path.exists(D+'/elzevir') and os.path.exists(P): subprocess.run([D+'/elzevir','stop','--data-dir',P],capture_output=True,env=E)
    shutil.rmtree(D,ignore_errors=True); os.makedirs(D); shutil.copy(program,D+'/elzevir'); shutil.rmtree(P,ignore_errors=True); shutil.copytree(data,P); open(P+'/server.toml','w').write(CONF.replace('@@',P)); os.chmod(P+'/server.toml',0o600); return D,P
def run(D,*a,t=170):
    q=subprocess.run([D+'/elzevir',*a],capture_output=True,text=True,timeout=t,env=E); return q.returncode,(q.stdout+q.stderr).strip()[-700:]
def shown(D,P):
    print('   program folder:',sorted(os.listdir(D)),'version',run(D,'--version')[1]); print('   status:',run(D,'status','--data-dir',P)[1][:260].replace('\n',' | ')); print('   backups:',[(os.path.basename(f),oct(os.stat(f).st_mode&0o777),os.path.getsize(f)) for f in glob.glob(P+'/backups/*')])
def update(D,P,v): 
    t=time.time(); r=run(D,'update','--data-dir',P,'--version','v'+v,'--package',f'/work/upd/packages/elzevir-v{v}-x86_64-unknown-linux-musl.tar.gz','--checksums','/work/upd/packages/SHA256SUMS','--confirm-update'); print('   update to',v,':',r,round(time.time()-t,1),'s')
def stop(D,P): print('   stop:',run(D,'stop','--data-dir',P))
def main():
    print('A. alpha.2 -> audited (alpha.5)'); D,P=setup('A','/work/releases/a2/elzevir','/work/vol/old-a2'); update(D,P,'0.1.0-alpha.5'); shown(D,P); stop(D,P); compare('/work/vol/old-a2',P,None)
    print('B. alpha.5 -> audited labelled alpha.6'); D,P=setup('B','/work/releases/a5/elzevir','/work/vol/old-a5'); update(D,P,'0.1.0-alpha.6'); shown(D,P); stop(D,P); compare('/work/vol/old-a5',P,None)
    print('C. alpha.5 -> a version that brings the data up to date and then dies'); D,P=setup('C','/work/releases/a5/elzevir','/work/vol/old-a5'); update(D,P,'0.1.0-alpha.8'); shown(D,P); stop(D,P); compare('/work/vol/old-a5',P,None)
    print('D. audited -> a version that does not start'); D,P=setup('D',AUD,'/work/vol/desk'); update(D,P,'0.1.0-alpha.7'); shown(D,P); stop(D,P); compare('/work/vol/desk',P,None)
```

### `update5.py`

D5. Atualização com o disco quase cheio (`/work/small` é um disco virtual pequeno).

```python
import sys; sys.path.insert(0,'/work/tests')
from update2 import *
import update2
def procs(k): return subprocess.run(f"ps -eo pid,args | grep '[u]pd/bin-{k}/elzevir background'",shell=True,capture_output=True,text=True).stdout.split('\n')[0][:120]
print('I. running, and the disk of the library fills up before the update'); D,P=setup('I',AUD,'/work/vol/desk'); S='/work/small/upd-I'; shutil.rmtree('/work/small',ignore_errors=True) if False else None
for f in os.listdir('/work/small'): x='/work/small/'+f; shutil.rmtree(x) if os.path.isdir(x) else os.remove(x)
shutil.copytree(P,S); open(S+'/server.toml','w').write(CONF.replace('@@',S)); print('   start',run(D,'background','--data-dir',S)); print('  ',run(D,'status','--data-dir',S)[1][:80], procs('I'))
free=os.statvfs('/work/small'); n=free.f_bavail*free.f_frsize-2_000_000; open('/work/small/filler','wb').write(b'x'*max(0,n)); free=os.statvfs('/work/small'); print('   free bytes',free.f_bavail*free.f_frsize)
update(D,S,'0.1.0-alpha.6'); print('   after:',run(D,'status','--data-dir',S)[1][:80].replace('\n',' | '),'| process:',procs('I') or 'none'); os.remove('/work/small/filler'); print('   by hand again:',run(D,'background','--data-dir',S),run(D,'status','--data-dir',S)[1][:60]); run(D,'stop','--data-dir',S)
```

### `update6.py`

Atualização cortada durante a troca do programa.

```python
import sys,signal; sys.path.insert(0,'/work/tests')
from update2 import *
from upgrade_kill import pic
def procs(k): return [l[:110] for l in subprocess.run(f"ps -eo pid,args | grep '[u]pd/bin-{k}/'",shell=True,capture_output=True,text=True).stdout.split('\n') if l]
START=os.environ.get('START')=='1'
ref=pic('/work/vol/old-a5')
for cut in [float(x) for x in sys.argv[1:]]:
    D,P=setup('K',AUD,'/work/vol/old-a5'); run(D,'background','--data-dir',P); before=pic(P)
    q=subprocess.Popen([D+'/elzevir','update','--data-dir',P,'--version','v0.1.0-alpha.6','--package','/work/upd/packages/elzevir-v0.1.0-alpha.6-x86_64-unknown-linux-musl.tar.gz','--checksums','/work/upd/packages/SHA256SUMS','--confirm-update'],env=E,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True); time.sleep(cut)
    if q.poll() is not None: print(cut,'had already finished:',q.communicate()[0]); break
    q.kill(); q.wait(); time.sleep(0.5); left=procs('K'); print(f'cut at {cut} s | program folder',[f for f in sorted(os.listdir(D)) if not f.endswith('.lock')],'| still running:',len(left))
    J=[f for f in os.listdir(D) if f.endswith('.json')]; import json; j=json.load(open(D+'/'+J[0])) if J else {}; print('     journal phase:',j.get('phase'),'| versions seen: program',run(D,'--version')[1],'| running exe',[os.readlink(f'/proc/{l.split()[0]}/exe') for l in left]); print('     status:',run(D,'status','--data-dir',P)[1].replace('\n',' | ')[:230])
    r=run(D,'background','--data-dir',P) if START else (None,'(not tried)'); print('     simply starting it:',r[0],r[1][:230].replace('\n',' | '),'->',run(D,'status','--data-dir',P)[1][:60].replace('\n',' '))
    r=run(D,'recover-update','--executable',D+'/elzevir','--confirm-recovery','--wait'); print('     recover-update:',r[0],r[1][:230].replace('\n',' | ')); print('     then: version',run(D,'--version')[1],'|',run(D,'status','--data-dir',P)[1][:60].replace('\n',' '),'| folder',[f for f in sorted(os.listdir(D)) if not f.endswith('.lock')])
    r=run(D,'background','--data-dir',P); run(D,'stop','--data-dir',P); after=pic(P); print('     data:',after[0],after[1],'broken links',after[2],'differences in rows:',{k:(before[3].get(k),after[3].get(k)) for k in set(before[3])|set(after[3]) if before[3].get(k) not in (None,after[3].get(k)) and k not in ('daily_runs','audit_log','task_runs')} or 'none')
```

### `damaged.py`

D6. Restaura a cópia boa sobre um banco estragado de cinco jeitos.

```python
"""The database is damaged and the good copy is restored over it. Then: an update is cut near its end, the library works on, and somebody recovers it later."""
import sys,signal; sys.path.insert(0,'/work/tests')
from update2 import *
import desk
def damage(name,how):
    D,P=setup('DM',AUD,'/work/vol/desk'); r=run(D,'backup','snapshot-zst','--data-dir',P,'--output',P+'/backups/good.elzevir.zst') if os.makedirs(P+'/backups',exist_ok=True) is None else 0
    b=(glob.glob(P+'/backups/*.zst') or [None])[0]
    if not b: print(name,'no copy',r); return
    for x in glob.glob(P+'/elzevir.db-*'): os.remove(x)
    how(P+'/elzevir.db'); a=run(D,'backup','restore','--input',b,'--data-dir',P,'--config',P+'/server.toml','--confirm-restore'); ok=''
    try: d=sqlite3.connect(P+'/elzevir.db'); ok=d.execute('select count(*) from instances').fetchone(); d.close()
    except Exception as e: ok=str(e)
    print(name,'-> restore says',a[0],a[1][-160:].replace('\n',' '),'| titles after:',ok)
def zero(at,n):
    def go(p):
        with open(p,'r+b') as f: f.seek(at); f.write(b'\0'*n)
    return go
damage('start of the file zeroed',zero(0,4096)); damage('three pages in the middle zeroed',zero(4096*900,4096*3)); damage('file cut in half',lambda p: os.truncate(p,os.path.getsize(p)//2)); damage('file empty',lambda p: os.truncate(p,0)); damage('file missing',os.remove)
```

### `damaged_way_out.py`

D6. O contorno.

```python
"""D6, the way out: move the damaged files away, start once, stop, and restore the good copy in the same folder."""
import sys; sys.path.insert(0,'/work/tests')
from update2 import *
def go(name,how):
    D,P=setup('DW',AUD,'/work/vol/desk'); os.makedirs(P+'/backups',exist_ok=True); run(D,'backup','snapshot-zst','--data-dir',P,'--output',P+'/backups/good.elzevir.zst'); b=P+'/backups/good.elzevir.zst'
    n=lambda:(lambda d:(d.execute('select (select count(*) from instances),(select count(*) from loans),(select count(*) from patrons)').fetchone(),d.close())[0])(sqlite3.connect('file:%s/elzevir.db?mode=ro'%P,uri=True)); before=n()
    for x in glob.glob(P+'/elzevir.db-*'): os.remove(x)
    how(P+'/elzevir.db'); r=lambda:run(D,'backup','restore','--input',b,'--data-dir',P,'--config',P+'/server.toml','--confirm-restore')
    first=r(); os.makedirs(P+'-aside',exist_ok=True)
    for x in glob.glob(P+'/elzevir.db*'): os.replace(x,P+'-aside/'+os.path.basename(x))
    run(D,'background','--data-dir',P); time.sleep(3); empty=n(); run(D,'stop','--data-dir',P); second=r(); print(name,'| first restore',first[0],'| empty library',empty,'| second restore',second[0],second[1][-90:].replace('\n',' '),'| before',before,'after',n())
go('start of the file zeroed',lambda p:(lambda f:(f.write(b'\0'*4096),f.close()))(open(p,'r+b'))); go('file missing',os.remove)
```

### `goback2.py`

D6. Volta à versão anterior.

```python
"""The data was opened by a newer program (simulated: schema number one higher). The audited program restores the copy made before."""
import sys; sys.path.insert(0,'/work/tests')
from update2 import *
from upgrade_kill import pic
E['ELZEVIR_STAFF_PASSWORD']=lib.PW
D,P=setup('GC',AUD,'/work/vol/desk'); print('copy before the update',run(D,'update','--prepare-package','--data-dir',P)); b=glob.glob(P+'/backups/*.age')[0]
d=sqlite3.connect(P+'/elzevir.db'); d.execute('create table something_new (id integer primary key)'); d.execute('pragma user_version=490'); d.commit(); d.close()
q=subprocess.run([D+'/elzevir','serve','--data-dir',P,'--listen','127.0.0.1:0'],capture_output=True,text=True,env=E,timeout=20); print('opening it:',q.returncode,(q.stdout+q.stderr).strip()[-200:])
print('restore over it:',run(D,'backup','restore','--input',b,'--data-dir',P,'--config',P+'/server.toml','--confirm-restore')); print('restore over it, with the key:',run(D,'backup','restore','--input',b,'--recovery-key',P+'/backup.key','--data-dir',P,'--config',P+'/server.toml','--confirm-restore')); print('  schema',pic(P)[0:3], [x for x in os.listdir('/work/vol') if 'GC' in x])
N='/work/vol/upd-GC-new'; shutil.rmtree(N,ignore_errors=True); print('new folder:',run(D,'init','--data-dir',N,'--name','Volta')); open(N+'/server.toml','w').write(CONF.replace('@@',N))
print('restore there:',run(D,'backup','restore','--input',b,'--recovery-key',P+'/backup.key','--data-dir',N,'--config',N+'/server.toml','--confirm-restore')); print('  schema',pic(N)[0:3]); compare('/work/vol/desk',N,None)
```

### `late_recovery.py`

D10. Recupera uma atualização interrompida depois de trabalhar.

```python
"""An update is cut at each phase; the library works on with what is there; somebody recovers days later, with the server stopped."""
import sys,signal,json; sys.path.insert(0,'/work/tests')
from update2 import *
import desk
def port(P):
    for f in(P+'/elzevir-runtime.json',):
        if os.path.exists(f): return open(f).read()[:230]
def go(phase_wanted,label):
    D,P=setup('LR',AUD,'/work/vol/desk'); r=run(D,'background','--data-dir',P) ; time.sleep(2)
    q=subprocess.Popen([D+'/elzevir','update','--data-dir',P,'--version',os.environ.get('PKG','v0.1.0-alpha.6'),'--package','/work/upd/packages/elzevir-%s-x86_64-unknown-linux-musl.tar.gz'%os.environ.get('PKG','v0.1.0-alpha.6'),'--checksums','/work/upd/packages/SHA256SUMS','--confirm-update'],env=E,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL); seen=[]
    while q.poll() is None:
        for j in glob.glob(D+'/.elzevir-update-*.json'):
            try: ph=json.load(open(j)).get('phase')
            except Exception: continue
            if ph and (not seen or seen[-1]!=ph): seen.append(ph)
        if phase_wanted in seen: time.sleep(float(sys.argv[1]) if len(sys.argv)>1 else 0); q.send_signal(signal.SIGKILL); q.wait(); break
        time.sleep(0.005)
    print('==',label,'phases seen',seen,'journal left',bool(glob.glob(D+'/.elzevir-update-*.json')))
    st=run(D,'status','--data-dir',P); print('   status',st[1][:150].replace('\n',' | ')); time.sleep(1)
    if 'running' not in st[1].lower(): print('   start by hand',run(D,'background','--data-dir',P)[1][-200:]); time.sleep(3)
    n=lambda:(lambda d:(d.execute('select count(*) from loans').fetchone()[0],d.close())[0])(sqlite3.connect('file:%s/elzevir.db?mode=ro'%P,uri=True)); before=n()
    info=json.load(open(P+'/elzevir-runtime.json')); addr=re.search(r'127\.0\.0\.1:(\d+)',json.dumps(info)); print('   runtime',{k:info[k] for k in list(info)[:6]})
    class S: host='127.0.0.1'
    S.port=int(info['listen'].rsplit(':',1)[1])
    c=lib.Client(S).staff('admin'); d=sqlite3.connect('file:%s/elzevir.db?mode=ro'%P,uri=True); free=[r[0] for r in d.execute('select barcode from items where id not in (select item_id from loans) limit 5')]; d.close()
    print('   5 loans',[desk.lend(c,k+1,free[k]).status for k in range(5)],'loans',before,'to',n()); print('   stop',run(D,'stop','--data-dir',P)[1][-80:] if not os.environ.get('KEEP_ON') else 'no, the server stays on'); 
    if os.environ.get('NEXT'): print('   next update first',run(D,'update','--data-dir',P,'--version','v0.1.0-alpha.7','--package','/work/upd/packages/elzevir-v0.1.0-alpha.7-x86_64-unknown-linux-musl.tar.gz','--checksums','/work/upd/packages/SHA256SUMS','--confirm-update'))
    print('   recover',run(D,'recover-update','--executable',D+'/elzevir','--config',P+'/server.toml','--confirm-recovery','--wait')); print('   loans after the recovery',n(),'schema',sqlite3.connect(P+'/elzevir.db').execute('pragma user_version').fetchone()); print('   program',run(D,'--version')[1],'kept beside:',[x for x in os.listdir('/work/vol') if 'upd-LR' in x], [x for x in os.listdir(P) if 'db' in x]); run(D,'stop','--data-dir',P)
for ph in(sys.argv[2:] or ['Started']): go(ph,'cut at '+ph)
```

### `before_after.py`

V1. A mesma busca com o programa auditado e com a consulta corrigida.

```python
"""The public search with the program as audited and with the query corrected, on the same library."""
import sys,time,json; sys.path.insert(0,'/work/tests')
import lib
def st(v): v=sorted(v); n=len(v); return [round(v[n//2],1),round(v[min(n-1,int(n*.95))],1),round(v[-1],1)]
out={}
for P in sys.argv[1:]:
    for name,b in(('audited','/work/bin/elzevir'),('corrected','/work/bin/elzevir-fixed')):
        lib.BIN=b; s=lib.Server(P); c=lib.Client(s); time.sleep(12); w=['historia','brasil','rio','estudo','leitor','arquitetura']; R={}
        for k in range(6): c.get('/search?q='+w[k])
        for label,f,n in(('one word',lambda k:'/search?q='+w[k%6],24),('most records',lambda k:'/search?q=a+de+o',8),('sorted',lambda k:'/search?q=a+de+o&sort=title',8)):
            v=[]
            for k in range(n):
                a=time.time(); r=c.get(f(k)); v.append((time.time()-a)*1000); assert r.status==200
            R[label]=st(v)
        s.stop(); out[P[-5:]+' '+name]=R; print(P,name,R,flush=True)
json.dump(out,open('/work/out/before_after'+sys.argv[-1][-4:]+'.json','w'))
```

### `imp5.py`

Importação pela tela, até o fim.

```python
"""Import 5,000 records through the screen, to the end, and time it."""
import sys,re,time,shutil,sqlite3; sys.path.insert(0,'/work/tests')
import lib; from imp2 import upload,text
def token(t): return re.search(r'name="csrf" value="([^"]+)"',t).group(1)
def revision(t): return re.search(r'name="revision" value="([^"]+)"',t).group(1)
def run_import(c,path,show=print):
    t=time.time(); st,loc=upload(c,path); show('upload',st,loc,round(time.time()-t,2))
    r=c.get(loc); tok=token(r.text)
    t=time.time(); r=c.post(loc+'/prever',{'csrf':tok,'revision':revision(r.text)}); show('preview',r.status,r.getheader('location'),round(time.time()-t,2),text(r.text)[:250])
    q=c.get(loc) if r.status==303 else r; rev=revision(q.text) if 'name="revision"' in q.text else '1'
    show('actions',sorted(set(re.findall(r'importar/[0-9a-f]+/(\w+)',q.text))),'rev',rev)
    t=time.time(); r=c.post(loc+'/confirmar',{'csrf':tok,'revision':rev}); show('confirm',r.status,r.getheader('location'),round(time.time()-t,2),text(r.text)[:300])
    return loc
if __name__=='__main__':
    P='/work/vol/impx'; s=lib.Server(P); c=lib.Client(s).staff('admin'); d=sqlite3.connect('file:%s/elzevir.db?mode=ro'%P,uri=True); n=lambda: d.execute('select count(*) from instances').fetchone()[0]
    print('before',n()); loc=run_import(c,'/work/perf/imp.mrc'); a=time.time()
    while time.time()-a<60:
        k=n(); T=text(c.get(loc).text); print(round(time.time()-a,1),k,T[60:170]); 
        if k>=8000: break
        time.sleep(2)
    print(T[-400:]); s.stop()
```

### `busy2.py`

V1. Vários balcões e leitores ao mesmo tempo.

```python
"""Several desks and readers at once, alone, with reports running and with an import running."""
import sys,os,re,time,json,sqlite3,threading,random; sys.path.insert(0,'/work/tests')
import lib,desk
P=sys.argv[1]; SECS=int(sys.argv[2]); modes=sys.argv[3].split(','); DESKS=int(sys.argv[4]) if len(sys.argv)>4 else 5; READERS=int(sys.argv[5]) if len(sys.argv)>5 else 20
s=lib.Server(P); d=sqlite3.connect('file:%s/elzevir.db?mode=ro'%P,uri=True); free=[r[0] for r in d.execute('select barcode from items where id not in (select item_id from loans) order by id desc limit 6000')]; pats=[r[0] for r in d.execute('select id from patrons order by id desc limit 5000')]; d.close(); time.sleep(12)
def st(v):
    if not v: return 'none'
    v=sorted(v); n=len(v); return f'{n} times, usual {v[n//2]:.0f} ms, 95% under {v[min(n-1,int(n*.95))]:.0f}, slowest {v[-1]:.0f}'
def rss(): return int(re.search(r'VmRSS:\s+(\d+)',open(f'/proc/{s.p.pid}/status').read()).group(1))//1024
def cpu(): f=open(f'/proc/{s.p.pid}/stat').read().rsplit(')',1)[1].split(); return (int(f[11])+int(f[12]))/100
operators=[lib.Client(s).staff('admin') for _ in range(DESKS)]; readers=[lib.Client(s,ip=f'10.0.0.{i+1}') if False else lib.Client(s) for i in range(READERS)]; boss=lib.Client(s).staff('admin'); used=[0]; lock=threading.Lock()
words=['historia','brasil','rio','estudo','leitor','arquitetura','mar','cidade','poesia','guerra']
for mode in modes:
    stop=threading.Event(); T={}; bad=[]
    def note(k,f,ok=(200,303)):
        a=time.time()
        try: r=f(); T.setdefault(k,[]).append((time.time()-a)*1000); (r.status in ok) or bad.append((k,r.status)); return r
        except Exception as e: bad.append((k,type(e).__name__))
    def op(k):
        c=operators[k]; r=random.Random(k)
        while not stop.is_set():
            with lock: b=free[used[0]]; used[0]+=1
            p=r.choice(pats); note('find patron by surname',lambda:c.get('/equipe/leitores?q='+r.choice(['Silva','Souza','Costa','Ribeiro']))); note('open patron',lambda:c.get(f'/equipe/leitores/{p}')); stop.wait(.5); note('loan',lambda:desk.lend(c,p,b)); stop.wait(1); note('return',lambda:desk.back(c,b)); stop.wait(1)
    def reader(k):
        c=readers[k]; r=random.Random(100+k)
        while not stop.is_set():
            q=r.choice(words); x=note('public search',lambda:c.get('/search?q='+q)); stop.wait(1+r.random()*2); recs=re.findall(r'href="(/record/\d+)"',x.text) if x else []
            if recs: note('public record',lambda:c.get(r.choice(recs))); stop.wait(1+r.random()*3)
    def report():
        k=0
        while not stop.is_set(): note('report',lambda:boss.get(['/equipe/relatorios?relatorio=circulacao&de=2024-01-01&ate=2026-12-31','/equipe/relatorios?relatorio=acervo','/equipe/relatorios?relatorio=leitores&desde=2025-12-31','/equipe/relatorios/painel'][k%4])); k+=1
    def imp():
        import imp5
        for path in os.environ['IMP_FILES'].split(','):
            if stop.is_set(): break
            t0=time.time(); imp5.run_import(boss,path,lambda *a: T.setdefault('import steps',[]).append(' '.join(map(str,a[:4]))[-70:])); T.setdefault('import of 5,000 titles',[]).append((time.time()-t0)*1000)
    th=[threading.Thread(target=op,args=(k,)) for k in range(DESKS)]+[threading.Thread(target=reader,args=(k,)) for k in range(READERS)]
    if mode=='report': th.append(threading.Thread(target=report))
    if mode=='import': th.append(threading.Thread(target=imp))
    a=cpu(); t=time.time(); [x.start() for x in th]; time.sleep(SECS); stop.set(); [x.join() for x in th]; w=time.time()-t
    print(f'== {mode}: {DESKS} desks and {READERS} readers, {w:.0f} s, processor {100*(cpu()-a)/w/4:.0f}% of 4 cores, memory {rss()} MB, refused or failed {len(bad)} {bad[:4]}',flush=True)
    for k,v in T.items(): print('  ',k,':',st(v) if k not in('import answer','import steps') else v,flush=True)
s.stop()
```

### `reports.py`

V2. Tempo de cada relatório.

```python
import sys,time; sys.path.insert(0,'/work/tests')
import lib
P=sys.argv[1]; s=lib.Server(P); c=lib.Client(s).staff('admin'); time.sleep(8)
for a in ['/equipe/relatorios','/equipe/relatorios?relatorio=circulacao&de=2024-01-01&ate=2026-12-31','/equipe/relatorios?relatorio=circulacao&de=2026-12-01&ate=2026-12-31','/equipe/relatorios?relatorio=acervo','/equipe/relatorios?relatorio=leitores&desde=2025-12-31','/equipe/relatorios/painel']:
    v=[]
    for _ in range(3):
        t=time.time(); r=c.get(a); v.append(round(time.time()-t,2))
        if v[-1]>25: break
    print(r.status,a,v,len(r.text)//1024,'KB',lib.title(r.text)[:60],flush=True)
s.stop()
```

