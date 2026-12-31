# Elzevir — Auditoria de Segurança, Dados e Velocidade (Fase 1)

> **Data:** 2026-12-31  
> **Commit auditado (Fase 1):** `b44639de2d8ae9a7fbc6038734d20eb88a7de281` (esquema SQLite `v489`)  
> **Conferência final na `origin/main`:** `4c4ee4ab` (+70 commits; esquema `v492` — **todos os 10 achados mais graves continuam presentes na `main` atual**)  
> **Ramo deste relatório:** `audit/seguranca-dados-velocidade` (somente leitura na Fase 1; nenhum código, configuração, dependência ou migração foi alterado; nenhum PR aberto)  
> **Banco avaliado:** exclusivamente SQLite (sem Turso, sem acesso a nenhum Koha)

> **Aviso importante sobre divulgação responsável (repositório público):**  
> O repositório `PauloFBaldiFH/Elzevir` é **público**. Seguindo a regra desta auditoria, **nenhum detalhe técnico, rota afetada, passo de reprodução ou forma de exploração das falhas de segurança foi incluído neste arquivo**. Aqui constam apenas o **título neutro, a classificação e a gravidade** de cada item de segurança. A análise completa (arquivos, funções, quem conseguiria explorar e de onde, causa raiz e correção técnica) foi entregue **exclusivamente em privado na conversa**.

---

## 1. Resumo de uma página (em linguagem simples)

### Uma biblioteca pequena já poderia usar o Elzevir com segurança?

**Resposta direta:** **Em rede local fechada (somente dentro da biblioteca, sem abrir para a internet), quase sim — faltam ajustes pontuais de proteção contra corrupção silenciosa, aviso de falha de backup e conformidade de licenças antes da distribuição pública. Para publicar na internet (seja direto com HTTPS, atrás de proxy reverso ou usando o Túnel Cloudflare embutido), ainda NÃO — antes disso é obrigatório corrigir os achados de prioridade Alta listados abaixo.**

O que mais impressiona positivamente nesta auditoria é a **qualidade estrutural da base**:
- **Instalação de fábrica fechada:** por padrão, o Elzevir abre apenas em `127.0.0.1:7390` (só o próprio computador). Protocolos externos (SIP2, Z39.50, SRU, OAI-PMH, ISO 18626 e IA) começam todos desligados.
- **Zero vazamento de senhas ou chaves no repositório** (nem no histórico completo do Git) e **zero vulnerabilidades conhecidas exploráveis (CVEs)** nas dependências de terceiros.
- **Proteção forte nas áreas mais perigosas:** o Assistente de IA nunca envia dados pessoais dos leitores (nome, CPF, e-mail, dívidas ou histórico) para o fornecedor externo; o Modo SQL de relatórios roda isolado em cópia temporária somente leitura sem acesso a extensões nem tabelas ocultas; não foram encontradas brechas de injeção de SQL, XSS, CSRF nem acesso cruzado entre contas de leitores.
- **Resistência excelente a quedas bruscas:** interromper o programa à força (`kill -9`) no meio de empréstimos, pagamentos de multas, importação MARC21, backup ou migração de 448 versões de banco **não corrompeu dados, não perdeu nenhum centavo no livro-razão e não quebrou chaves estrangeiras**.
- **Velocidade surpreendente mesmo com 500 mil títulos e 750 mil exemplares:** empréstimo e devolução em **~4 ms** (30 leituras de código de barras em **0,17 s**), busca no catálogo público em **~8 ms**, inicialização abaixo de **1 segundo** e zero erros com múltiplos balcões, leitores e relatório SQL pesado ao mesmo tempo.

### Os 10 achados mais graves (todos confirmados presentes na `origin/main` `4c4ee4ab`)

| # | ID | Área | Resumo | Gravidade | Classificação |
|---|---|---|---|---|---|
| 1 | `SEC-01` | Segurança (Atualização) | Verificação criptográfica ausente no atualizador de linha de comando e nos instaladores *(detalhes só na conversa)* | **Alta** | Defeito confirmado |
| 2 | `SEC-02` | Segurança (Disponibilidade / Rede) | Bloqueio compartilhado por origem em rotas públicas quando o sistema está atrás de proxy reverso ou túnel *(detalhes só na conversa)* | **Alta** | Defeito confirmado |
| 3 | `DAT-01` | Dados (Integridade) | Corrupção no meio do arquivo do banco SQLite passa silenciosa na inicialização e o servidor sobe servindo normalmente | **Alta** | Defeito confirmado |
| 4 | `DAT-02` | Dados (Backup) | Falha no backup automático não envia aviso por e-mail para os responsáveis, mesmo com SMTP configurado | **Alta** | Defeito confirmado |
| 5 | `DEP-01` | Licenças / Distribuição | Pacotes de lançamento omitindo avisos obrigatórios de terceiros e conflito prático de embutir fontes SIL OFL 1.1 num binário GPLv3 | **Alta** | Defeito confirmado |
| 6 | `SEC-03` | Segurança (Rede / Proxy) | Confiança ampla em cabeçalhos de encaminhamento oriundos de redes privadas *(detalhes só na conversa)* | **Média-Alta** | Defeito confirmado |
| 7 | `DAT-03` | Dados (Recuperação) | `elzevir backup restore` falha com mensagem obscura ao tentar restaurar numa pasta vazia (máquina nova após desastre) | **Média-Alta** | Defeito confirmado |
| 8 | `DAT-04` | Dados (Backup ao vivo) | Backup ao vivo em bases grandes (500k títulos) sofre reinícios repetidos sob escrita contínua no balcão | **Média-Alta** | Defeito confirmado |
| 9 | `PERF-01` | Velocidade (Escala / LGPD) | Varreduras completas de `patrons` e `audit_log` rodando dentro da fila única de escrita do SQLite *(item de `patrons` já apontado na Auditoria 2; agora medido ao vivo)* | **Média-Alta** | Defeito confirmado |
| 10 | `SEC-04` | Segurança (Sessões / Memória) | Armazenamento de sessões e tokens em memória sem limite por conta ou limite global *(detalhes só na conversa)* | **Média** | Defeito confirmado |

*(Nota: o achado de privacidade LGPD em backups na nuvem sem criptografia padrão — `SEC-07` — é uma decisão registrada em especificação e foi destacado na Seção 9 como pergunta prioritária para você decidir.)*

---

## 2. Achados por área e gravidade

### 2.1 Área A — Segurança e privacidade *(redigida para repositório público)*

> Por ser um repositório público, os itens `SEC-01` a `SEC-10` abaixo trazem **apenas título neutro, classificação e gravidade**. Quem conseguiria explorar, de onde (desconhecido na internet / leitor / funcionário / terminal), arquivos afetados, causa raiz e correção técnica estão **somente na conversa privada**.

| ID | Título | Gravidade | Classificação | Ainda na `main` (`4c4ee4ab`)? |
|---|---|---|---|---|
| `SEC-01` | Verificação criptográfica de assinatura ausente no auto-atualizador CLI e nos instaladores | **Alta** | Defeito confirmado | Sim |
| `SEC-02` | Bloqueio por tentativas repetidas compartilhado atrás de proxy reverso ou túnel | **Alta** | Defeito confirmado | Sim |
| `SEC-03` | Confiança ampla em cabeçalhos de encaminhamento vindos de redes privadas | **Média-Alta** | Defeito confirmado | Sim |
| `SEC-04` | Armazenamento de sessões e tokens em memória sem limite por conta ou limite global | **Média** | Defeito confirmado | Sim |
| `SEC-05` | Ausência de cabeçalho de proteção de transporte estrito (HSTS) na publicação HTTPS direta | **Média** | Defeito confirmado | Sim |
| `SEC-06` | Busca automática de capas sem filtro de destinos privados em redirecionamentos | **Média** | Risco possível | Sim |
| `SEC-07` | Backups em nuvem (Google Drive / S3 / WebDAV) sem criptografia ativada por padrão *(decisão registrada; reavaliar para LGPD)* | **Média** | Dúvida para Paulo | Sim |
| `SEC-08` | Falta de limitação por carteira na validação de senha de leitor em protocolo de autoatendimento | **Baixa-Média** | Defeito confirmado | Sim |
| `SEC-09` | Autenticação de retornos de parceiros externos baseada apenas no identificador aleatório da solicitação *(decisão registrada por compatibilidade com o padrão/Koha)* | **Baixa** | Risco possível | Sim |
| `SEC-10` | Rascunho do aplicativo móvel sem exigência de transporte cifrado ao enviar credencial *(módulo em rascunho, fora da beta)* | **Baixa** | Melhoria (WIP) | Sim |

#### Pontos de segurança verificados e aprovados (sem falhas encontradas)
- **Segredos e histórico Git:** nenhuma senha, chave de API ou credencial real no repositório nem no histórico completo do Git; permissões de arquivo em disco restritas (`0700` na pasta de dados, `0600` no `elzevir.toml` e arquivos de chave/backup).
- **Assistente de IA:** não envia dados pessoais de leitores (nome, CPF, e-mail, carteira, histórico ou valores) ao provedor externo; valida permissões ao vivo no banco a cada ferramenta; saída renderizada com escape seguro.
- **Modo SQL de relatórios:** execução isolada em cópia temporária somente leitura (`query_only = ON`), sem tabelas virtuais (`SQLITE_PREPARE_NO_VTAB`), sem `ATTACH`, autorizador por lista branca, limite de concorrência e permissão separada desligada até para o administrador inicial.
- **Ataques web comuns:** proteção CSRF consistente nos formulários de escrita; zero injeção de SQL nas consultas verificadas; renderização segura em templates e Markdown; entregas de anexos protegidas contra execução indevida no navegador; cabeçalho interno de transporte cifrado limpo contra falsificação; encerramento de sessão limpa cache sensível (`Clear-Site-Data`).
- **Aplicativo de computador (Desktop/Tauri):** IPC restrito exclusivamente à barra local, diário offline cifrado com AEAD moderno (`XChaCha20-Poly1305`) e chave guardada no cofre do sistema operacional.
- **Cruzamento com auditorias anteriores *(lido apenas após fechar a lista independente)*:** já registrados anteriormente `[A2-01]`/`[BUG-01]` (anonimização LGPD), `[A1-05]`/`[BUG-05]` (isolamento entre unidades em terminal SIP2) e `[A4-01]` (notas internas no OAI-PMH BIBFRAME). Nenhum item `SEC-01` a `SEC-10` acima havia sido registrado antes.

---

### 2.2 Área B — Dados que não se perdem, backup, restauração e circulação offline

#### `DAT-01` — Corrupção no meio do banco SQLite passa silenciosa na inicialização e durante o uso
- **Classificação:** **Defeito confirmado** *(reproduzido ao vivo; presente na `main` `4c4ee4ab`)*
- **Gravidade:** **Alta**
- **Arquivo e função:** `crates/elzevir/src/health.rs:172` (`quick_check`), `crates/elzevir/src/diagnostics.rs:86`, inicialização do `elzevir serve` em `crates/elzevir/src/serve/`
- **Comportamento observado:** ao corromper deliberadamente a página 10 (deslocamento `40.960` bytes) do arquivo `elzevir.db`, o comando `elzevir serve` **subiu sem nenhum erro ou aviso e respondeu `HTTP 200`** na página inicial e no login da equipe. Somente quando a página 1 (cabeçalho do arquivo) foi danificada o servidor recusou iniciar (`sqlite: database disk image is malformed`). O `PRAGMA quick_check(1)` só roda se alguém executar manualmente `elzevir diagnose`.
- **Como reproduzir:** em uma cópia temporária, sobrescrever 512 bytes no deslocamento `40960` de `elzevir.db` com `0xFF`, iniciar `elzevir serve` e acessar `/` e `/equipe/login` (ambos devolvem `200 OK`; rodar `sqlite3 elzevir.db "PRAGMA quick_check"` confirma banco corrompido).
- **Efeito no dia a dia da biblioteca:** um setor defeituoso no HD/SSD ou queda brusca de energia pode corromper silenciosamente páginas internas do banco; a biblioteca continua trabalhando por semanas sobrescrevendo backups bons com cópias já corrompidas até a falha explodir de vez.
- **Correção proposta:** rodar `PRAGMA quick_check(1)` automaticamente na inicialização (para bases pequenas/médias) e numa tarefa diária em segundo plano antes do backup automático; se detectar erro, bloquear o backup de sobrescrever cópias boas, exibir alerta vermelho crítico na tela de saúde e enviar aviso imediato por e-mail.
- **Testes necessários:** teste de integração com cópia temporária tendo corrupção em página interna verificando recusa/alerta imediato na inicialização e interrupção segura da rotina de backup.

#### `DAT-02` — Falha no backup automático não avisa ninguém por e-mail
- **Classificação:** **Defeito confirmado** *(verificado no código; presente na `main` `4c4ee4ab`)*
- **Gravidade:** **Alta**
- **Arquivo e função:** `crates/elzevir/src/backup_retries.rs`, `crates/elzevir/src/operations.rs:609-611`, `crates/elzevir-web/src/system_health.rs`
- **Comportamento observado:** quando o backup automático falha, o Elzevir tenta novamente 3 vezes (+10 min, +60 min, +240 min) e registra o estado na tela `/equipe/admin/saude` e no painel operacional local. Porém, **não envia nenhum e-mail de alerta** aos administradores mesmo quando o servidor SMTP da biblioteca já está configurado e funcionando para avisos de leitores.
- **Efeito no dia a dia da biblioteca:** numa biblioteca pequena sem técnico de TI olhando o painel de saúde todo dia, um disco externo desconectado, uma senha de nuvem vencida ou disco cheio pode deixar a biblioteca **meses sem backup** sem ninguém perceber até o computador queimar.
- **Correção proposta:** quando as tentativas automáticas esgotarem (ou após `N` horas sem backup válido), disparar um alerta por e-mail usando o SMTP configurado (com limitação para não inundar a caixa de entrada, ex.: 1 aviso por dia enquanto persistir) e exibir banner visível no topo da área da equipe para contas com permissão de sistema.
- **Testes necessários:** teste simulando destino de backup sem permissão de escrita com SMTP falso verificando geração do e-mail de alerta após esgotamento das tentativas.

#### `DAT-03` — `elzevir backup restore` falha com erro obscuro ao restaurar em pasta vazia (recuperação de desastre)
- **Classificação:** **Defeito confirmado** *(reproduzido ao vivo; presente na `main` `4c4ee4ab`)*
- **Gravidade:** **Média-Alta**
- **Arquivo e função:** `crates/elzevir/src/backup_archive.rs:130`
- **Comportamento observado:** restaurar um backup válido (`.elzevir.zst`) sobre uma instalação já inicializada (com servidor parado) funcionou perfeitamente em `1,08 s`, conferiu `integrity_check = ok`, zero erros de chave estrangeira e reconstruiu a busca automaticamente. Porém, ao tentar restaurar o **mesmo arquivo válido** apontando para uma pasta nova/vazia (cenário clássico de computador novo após perda do antigo), o comando falhou imediatamente com a mensagem vaga `elzevir: file unavailable`, sem explicar o que faltou.
- **Como reproduzir:** executar `elzevir backup restore --input <backup.elzevir.zst> --config /tmp/nova-pasta/elzevir.toml` apontando para uma pasta vazia sem `elzevir.toml`/`data_dir` pré-existentes.
- **Efeito no dia a dia da biblioteca:** no momento de maior estresse (computador pifou, precisa subir o backup numa máquina nova), quem não é técnico trava numa mensagem incompreensível e acha que o backup está quebrado.
- **Correção proposta:** permitir `--into <pasta>` (ou criar automaticamente o diretório de dados e extrair o `server.toml` incluído no arquivo `.elzevir.zst` quando o destino estiver vazio), ou, se exigir arquivo de destino explícito, dar uma mensagem clara em português dizendo exatamente qual comando executar.
- **Testes necessários:** teste de ponta a ponta restaurando um `.elzevir.zst` em pasta completamente vazia e iniciando `elzevir serve` com todos os dados intactos.

#### `DAT-04` — Backup ao vivo em bases grandes sofre reinícios repetidos sob escrita contínua no balcão
- **Classificação:** **Defeito confirmado** *(reproduzido ao vivo na base de 500 mil títulos; presente na `main` `4c4ee4ab`)*
- **Gravidade:** **Média-Alta**
- **Arquivo e função:** `crates/elzevir-store/src/backup.rs:117` (`ReadPool::snapshot` usando `Backup::step(128)`)
- **Comportamento observado:** na base de 500 mil títulos (`338,7 MB` de banco; `399 MB` com 200 mil linhas em `audit_log`):
  - backup parado (`snapshot-zst`): concluiu em **`10,93 s`** (`57,4 MB`);
  - backup ao vivo (`backup now`) com servidor ocioso: concluiu em **`~12 s`** (`63,6 MB`);
  - backup ao vivo (`backup now`) enquanto o balcão fazia escrita contínua (~27 empréstimos/devoluções por segundo durante 45 segundos, total de 1.226 operações): o backup **não conseguiu terminar durante todos os 45 segundos de escrita** porque a API `sqlite3_backup_step` do SQLite reinicia a cópia a cada commit concorrente no WAL, terminando somente **`6 segundos` depois que as escritas cessaram** (`51,06 s` no total).
- **Efeito no dia a dia da biblioteca:** em uma rede grande com vários balcões ativos ou durante uma importação demorada, um backup agendado no horário de expediente pode ficar reiniciando até estourar o prazo de 15 minutos (`snapshot deadline exceeded`) e falhar.
- **Correção proposta:** avaliar troca do loop `Backup::step(128)` por `VACUUM INTO ?` (que tira um instantâneo consistente na transação de leitura WAL sem reiniciar quando há novas escritas, e ainda produz um arquivo desfragmentado menor) ou aumentar o bloco de cópia e agendar backups preferencialmente fora do horário de pico com aviso claro.
- **Testes necessários:** benchmark de backup ao vivo sob carga contínua de 25 ops/s numa base de 300+ MB comprovando conclusão em tempo previsível (< 20 s) sem reiniciar.

#### `DAT-05` — Modo `PRAGMA synchronous = NORMAL` no SQLite (queda brusca de energia elétrica)
- **Classificação:** **Risco possível** *(confirmado no código; presente na `main` `4c4ee4ab`)*
- **Gravidade:** **Média**
- **Arquivo e função:** `crates/elzevir-store/src/schema.rs:2334` (`2340` na `main` atual)
- **Comportamento observado:** o banco usa modo WAL com `PRAGMA synchronous = NORMAL`. Como provado nos testes ao vivo, isso é **100% seguro contra encerramento brusco do processo (`SIGKILL`)** — o banco não corrompe. Porém, pela documentação oficial do SQLite, em **queda súbita de energia elétrica (falta de luz sem nobreak)** ou travamento do sistema operacional, transações recém-confirmadas que ainda não passaram por `fsync` num checkpoint WAL podem sumir após o computador religar.
- **Efeito no dia a dia da biblioteca:** se faltar luz logo após um leitor pagar uma multa ou emprestar livros numa biblioteca sem nobreak, os últimos segundos/minutos de atendimento podem desaparecer (sem corromper o banco, mas perdendo registros já confirmados na tela).
- **Correção proposta:** oferecer opção configurável (ou usar `synchronous = FULL` por padrão, medindo o impacto em SSD/HD — em WAL com SSD o custo costuma ser de ~1–3 ms por escrita). Veja Pergunta #3 na Seção 9.
- **Testes necessários:** medir latência p50/p95 de empréstimo/devolução com `FULL` vs `NORMAL` antes de alterar o padrão.

#### `DAT-06` — Erro no indexador em segundo plano (`indexer.failed`) sem detalhe no log e em laço contínuo
- **Classificação:** **Defeito confirmado** *(observado ao vivo durante os ensaios; presente na `main` `4c4ee4ab`)*
- **Gravidade:** **Baixa-Média**
- **Arquivo e função:** `crates/elzevir/src/logging.rs` e laço do indexador de efeitos (`effect_outbox`)
- **Comportamento observado:** quando um registro malformado na fila de efeitos provoca falha no indexador em segundo plano, o log registra repetidamente `indexer.failed` sem detalhar a causa/ID problemático e tenta novamente em ritmo acelerado, consumindo CPU até ser interrompido.
- **Efeito no dia a dia da biblioteca:** se uma falha pontual travar a fila do índice de busca, a máquina fica lenta com CPU alta e o diagnóstico pelo log não aponta qual registro causou o problema.
- **Correção proposta:** incluir o motivo técnico sanitizado (sem dados pessoais) e o ID do efeito no log, além de aplicar espera exponencial (backoff) entre tentativas falhas e sinalizar na tela de saúde do sistema.
- **Testes necessários:** teste unitário simulando falha recorrente no indexador verificando backoff crescente e mensagem de erro diagnóstica.

*(Observação sobre Circulação Offline — comportamento conferido contra especificação: quando dois balcões offline enviam empréstimos conflitantes do mesmo exemplar em horários distintos, o segundo empréstimo encerra automaticamente o primeiro e entrega ao segundo leitor. Isso foi conferido em `docs/specs/circulation/offline.md:108` e é uma decisão intencional de paridade com o Koha `ProcessOfflineIssue`, portanto não é registrado como defeito.)*

---

### 2.3 Área C — Velocidade, escalabilidade e memória

#### `PERF-01` — Varreduras completas de `patrons` e `audit_log` dentro da fila única de escrita do SQLite
- **Classificação:** **Defeito confirmado** *(reproduzido e medido ao vivo em 50 mil leitores / 200 mil linhas de auditoria; presente na `main` `4c4ee4ab`)*  
  *(Nota de cruzamento: a varredura de `patrons` em `possible_duplicate` já havia sido sinalizada na Auditoria 2 `AUDIT_CODIGO.md` §6; aqui ela foi medida ao vivo no cadastro de balcão e somada ao achado novo de `scrub_audit_log` + `ApplyRetention`.)*
- **Gravidade:** **Média-Alta**
- **Arquivo e função:**
  - `crates/elzevir-store/src/self_registration.rs:191,199-243` (`possible_duplicate`, `desk_duplicates`, `email_taken`)
  - `crates/elzevir-store/src/patron_privacy.rs:176-178` (`scrub_audit_log`) e `crates/elzevir-store/src/patron_retention.rs:204-217` (`ApplyRetention`)
- **Comportamento observado:**
  1. Ao cadastrar **1 novo leitor** na base de 500k títulos / 50 mil leitores (`POST /equipe/leitores/novo`), a requisição levou **`102,1 a 106,5 ms`** (~25 vezes mais lenta que um empréstimo de `4,3 ms`), pois percorre todos os leitores ativos sem índice apropriado para detectar duplicatas (`desk_duplicates`) dentro da transação de escrita.
  2. Ao anonimizar **1 leitor** com `200.498` linhas em `audit_log` (`POST /equipe/leitores/{id}/anonimizar`), a varredura `WHERE instr(command, ?1) > 0` para cada identificador do leitor levou **`46,8 ms`**. O risco real aparece na tarefa automática de retenção LGPD (`ApplyRetention`), que percorre **todos os leitores expirados em laço dentro de uma única transação de escrita** — numa escola/universidade virando o ano letivo com 1.000 leitores expirados e um histórico de 500 mil+ eventos no `audit_log`, isso trava **todas as escritas do sistema (empréstimos, devoluções, pagamentos)** por cerca de **1 a 2 minutos seguidos**, devolvendo `503` nos balcões.
- **Efeito no dia a dia da biblioteca:** cadastro de novos alunos em início de semestre fica visivelmente travado; limpeza anual LGPD pode derrubar temporariamente o atendimento nos balcões em redes médias/grandes.
- **Correção proposta:**
  - Criar índice normalizado/colunas auxiliares (ex.: `lower(email)`, chave fonética/normalizada de sobrenome + nascimento) para busca de duplicatas em tempo `O(log N)` em vez de varredura total.
  - Em `ApplyRetention`, processar leitores expirados em lotes pequenos (ex.: 10 a 25 leitores por transação com pausa curta entre lotes) e indexar `patron_id` em `audit_log` (ou tabela auxiliar de vínculo evento ↔ leitor) para eliminar o `instr(command, ?1)` em texto completo.
- **Testes necessários:** benchmark antes/depois com 50 mil leitores e 200 mil linhas em `audit_log` provando cadastro de leitor `< 15 ms` e retenção em lote sem travar empréstimos concorrentes.

#### `PERF-02` — Cobrança diária de multas (`charge_overdues`) processa todos os atrasos em uma única transação com consultas N+1
- **Classificação:** **Risco possível** *(verificado no código; presente na `main` `4c4ee4ab`)*
- **Gravidade:** **Média**
- **Arquivo e função:** `crates/elzevir-store/src/overdue_fines.rs:201-230`
- **Comportamento observado:** na base de 500k títulos (5.000 atrasos sem multa configurada), a tarefa diária rodou em `68,5 ms`. Porém, no código, quando há multa configurada, `charge_overdues` abre uma única transação exclusiva de escrita e, para cada empréstimo atrasado, chama individualmente `policy_exceptions::at`, `read_calendar` e `find_patron` (padrão N+1).
- **Efeito no dia a dia da biblioteca:** em uma rede grande com milhares de empréstimos atrasados gerando multas no início do expediente (caso o servidor ligue na hora da abertura), a fila única de escrita pode pausar brevemente o balcão até todas as multas serem gravadas.
- **Correção proposta:** carregar em cache de memória os calendários e políticas das unidades antes do laço e processar em lotes (ou com transações parciais idempotentes por dia).
- **Testes necessários:** benchmark com 5.000 empréstimos atrasados com multa diária ativa e calendário com feriados medindo tempo de bloqueio do escritor antes e depois.

#### `PERF-03` — Uso de memória RAM ociosa (~263–293 MB; pico ~511 MB) e tamanho do binário (257 MB)
- **Classificação:** **Melhoria** *(medido ao vivo em 10k, 100k e 500k títulos)*
- **Gravidade:** **Média (para hardware modesto)**
- **Comportamento observado:**
  - Com apenas 10 mil títulos, o servidor ocioso já ocupa **`262,6 MB` de RAM (RSS)** e chega a **`467,8 MB` de pico (HWM)** sob carga leve — subindo apenas um pouco até **`282,3 MB` ocioso / `511,2 MB` pico** em 500 mil títulos (ótima estabilidade de escala, mas piso inicial alto).
  - O executável `release` (sem LTO) pesa **`257 MB`** (com LTO e strip de lançamento oficial tende a ser menor, mas ainda pesado por embutir fontes Typst, ativos web e 6 índices Tantivy abertos simultaneamente na inicialização).
- **Efeito no dia a dia da biblioteca:** em servidores modernos ou PCs com 4–8 GB de RAM funciona com folga. Porém, em bibliotecas comunitárias/escolares rodando PCs antigos de 2 GB de RAM (Windows + navegador aberto na mesma máquina) ou VPS barato de 512 MB–1 GB, o consumo base de ~300–500 MB pode causar lentidão por troca em disco (swap) ou encerramento por falta de memória (OOM).
- **Correção proposta:** abrir sob demanda os índices Tantivy de módulos pouco usados ou desligados (ex.: aquisições, periódicos, autoridades quando vazios) e revisar buffers de leitura/escrita do Tantivy para perfis de baixa memória.
- **Testes necessários:** medir RSS ocioso e pico com um perfil de baixa memória em 10k títulos comparando antes e depois.

#### `PERF-04` — Modo SQL de relatórios em consultas muito largas sobre 750 mil+ exemplares (observação de limite)
- **Classificação:** **Melhoria (monitorar)** *(medido ao vivo em 500 mil títulos / 750 mil exemplares)*
- **Arquivo e função:** `crates/elzevir-store/src/reports/sql.rs:143` (`Copied::new`)
- **Comportamento observado:** a nossa hipótese inicial era que copiar colunas para o banco temporário do Modo SQL estouraria o tempo limite de 5 s em 500k títulos. O teste ao vivo **refutou o pessimismo para consultas comuns**:
  - `COUNT` sobre 50 mil leitores: **`34,8 ms`**;
  - agregação de 750 mil exemplares por unidade: **`550,5 ms`**;
  - `JOIN` de 4 tabelas (Obra + Instância + Exemplar + Unidade, 750 mil exemplares): **`1.304,7 ms`** (1,3 s, `200 OK`).
- **Ressalva:** em discos mecânicos (HD antigo) ou consultas `SELECT *` puxando dezenas de colunas de texto longo sobre 750 mil+ exemplares, o limite de 5 s da prévia pode ser atingido. Vale documentar isso na ajuda do Modo SQL (preferir selecionar apenas as colunas necessárias).

---

### 2.4 Área D — Bibliotecas externas, CVEs, projetos abandonados e licenças

#### `DEP-01` — Pacotes de lançamento omitem avisos obrigatórios de terceiros e há atrito legal ao embutir fontes SIL OFL 1.1 no binário GPLv3
- **Classificação:** **Defeito confirmado** *(verificado em `.github/workflows/release.yml` e `crates/elzevir-print/`; presente na `main` `4c4ee4ab`)*
- **Gravidade:** **Alta (conformidade legal antes da distribuição ampla / Microsoft Store)**
- **Arquivos:** `.github/workflows/release.yml:93-95,112-114`, `LICENSE`, `crates/elzevir-print/src/fonts.rs`, `crates/elzevir-print/fonts/`, `desktop/ui/vendor/`, `crates/elzevir-web/assets/`, `deny.toml`
- **Comportamento observado:**
  1. Os pacotes oficiais de lançamento (`.tar.gz` e `.zip`) incluem apenas `elzevir`, `README.md` e `LICENSE` (que traz a GPL-3.0 e o aviso apenas de `x25519-dalek`), **omitindo avisos de direitos autorais e licenças exigidos na redistribuição binária** por componentes embutidos no executável:
     - fontes **Liberation** (`SIL OFL 1.1` + copyright Red Hat/Liberation 2.1.5);
     - fontes embutidas via **`typst-assets`** (Libertinus, DejaVu, New Computer Modern);
     - **Blockly** (`Apache-2.0`, NOTICE obrigatório);
     - **`xterm.js`** (`MIT`) e componentes Tauri (`Apache-2.0`/`MIT`) no app Desktop;
     - **`webpki-root-certs`** (`CDLA-Permissive-2.0`, cujo texto exige acompanhamento caso os dados sejam redistribuídos em builds aplicáveis — atualmente usado apenas em alvo `wasm32`, conforme `deny.toml`);
     - avisos dos crates Rust MIT/BSD/Apache-2.0 compilados estaticamente (geráveis automaticamente via `cargo-about`).
  2. Além dos avisos, as fontes **SIL OFL 1.1** são embutidas diretamente no binário GPL-3.0 via `include_bytes!`. Pela interpretação tradicional da FSF/SIL, a cláusula da OFL 1.1 que proíbe vender a fonte sozinha e exige reserva de nome não pode ser absorvida como "obra derivada GPLv3" sem uma **exceção de licença explícita (GPLv3 §7 / Font Exception)** ou sem carregar as fontes como arquivos separados ao lado do executável (mero agregado).
- **Efeito no dia a dia da biblioteca / projeto:** impede distribuição tranquila em lojas oficiais (Microsoft Store, repositórios Linux/Debian/Fedora) e expõe o projeto a notificações de conformidade de licença logo que ganhar visibilidade.
- **Correção proposta:** (a) gerar e empacotar automaticamente `THIRD_PARTY_NOTICES.txt` (incluindo `OFL.txt`, NOTICE do Blockly e avisos Rust/JS) em todo release e no instalador Desktop; (b) adicionar exceção explícita de fontes conforme GPLv3 §7 (ou carregar os arquivos `.ttf`/`.otf` fora do binário como recursos separados).
- **Testes necessários:** verificação automática no CI de release confirmando presença do arquivo de avisos e das licenças OFL/Apache nos artefatos empacotados.

#### `DEP-02` — Situação de segurança (CVEs) e projetos abandonados/sem manutenção nas dependências
- **Classificação:** **Melhoria (acompanhamento contínuo — sem emergência imediata)**
- **Gravidade:** **Baixa**
- **Verificação realizada:** inspecionados os três `Cargo.lock` do repositório (`Cargo.lock` com 869 crates, `desktop/Cargo.lock` com 535 crates, `elzevir-mobile/Cargo.lock` com 591 crates) e `deny.toml`.
- **CVEs conhecidas:** **zero vulnerabilidades exploráveis em aberto.** Os dois avisos de `quick-xml 0.38` ignorados em `deny.toml` vêm do `typst 0.15.1` (`citationberg`/`hayagriva`) e **não são atingíveis por entrada externa**: o `World` do `elzevir-print` recusa qualquer acesso a arquivo e lê apenas estilos CSL internos embutidos no `hayagriva`.
- **Projetos sem manutenção / descontinuados presentes apenas como dependências indiretas (transitivas):**
  - Via **`typst 0.15.1`** (`elzevir-print`, decisão aceita por você em 2026-11-26): `yaml-rust 0.4.5` + `linked-hash-map 0.5.6` + `bincode` (via `syntect`), `serde_yaml 0.9.34+deprecated` / `unsafe-libyaml` (via `typst-library`/`hayagriva`), `paste 1.0.15` (via `biblatex`/`hayagriva`), `rustybuzz`/`ttf-parser` (avisos de manutenção). **O que fazer:** acompanhar a próxima versão estável do `typst` (`0.16+`) e atualizar quando o upstream remover essas transitivas — nenhuma delas processa entrada vinda de leitores ou internet.
  - Via **`age 0.11.5`** (criptografia de backups): `i18n-config 0.4.8` (usado apenas em tempo de compilação para traduções de macro; não lê arquivos de backup). O `deny.toml` registra corretamente que `age 0.12.1` foi rejeitado por trazer `crypto-bigint 0.5.5` vulnerável. **O que fazer:** revisitar quando `age` atualizar suas dependências.
  - Via **`elzevir-mobile`** (em rascunho): `fxhash 0.2.1` e `paste 1.0.15`. **O que fazer:** revisar antes de promover o aplicativo móvel de rascunho para beta.
- **Ativos de dados e mídia incluídos:** arquivos `data/loc/` (domínio público — governo dos EUA/Library of Congress), `data/iso/iso4217.json`, referências `data/koha-26.05/` (GPL-3.0-or-later, mesma licença do Elzevir), ícones SVG próprios. Compatíveis com GPL-3.0-or-later (ressalvada a questão de avisos e OFL 1.1 em `DEP-01`).

---

## 3. Tabela do que fica aberto na rede em uma instalação de fábrica

*Verificado diretamente em `crates/elzevir/src/server_config.rs`, `crates/elzevir/src/config/mod.rs`, `install.sh`, `install.ps1` e ao vivo com `ss -tulpn` durante a execução do servidor.*

| Serviço / Porta | Ligado de fábrica? | Endereço padrão | Acessível da rede / internet de fábrica? | O que responde sem login |
|---|---|---|---|---|
| **Web principal (OPAC + Equipe + API REST)** | **Sim** | `127.0.0.1:7390` (somente local) | **Não** (apenas a própria máquina, até o gestor abrir `listen`, usar proxy reverso ou ativar Túnel/HTTPS) | Catálogo público (`/`, `/search`, `/record/{id}`), API pública de busca e saúde (`/api/v1/search`, `/api/v1/records/{id}`, `/api/v1/health`), verificação de Nada Consta (`/nada-consta`), telas de login (`/equipe/login`, `/conta/entrar`). Toda rota de equipe (`/equipe/*`) exige login (`303`) e toda conta de leitor (`/conta/*`, `/api/v1/patron/*`) exige login (`303`/`401`). |
| **Sonda interna de saúde (`/health`)** | **Sim** | `127.0.0.1:<porta efêmera>` | **Não** (loopback apenas) | Apenas `GET /health` (estado mínimo do processo). |
| **Soquete local de administração (`admin.sock` / Named Pipe)** | **Sim** | `/tmp/elzevir-admin-<hash>/admin.sock` (`0600`) ou Windows Named Pipe (dono apenas) | **Não** (local apenas, restrito ao usuário dono do processo) | Comandos administrativos CLI locais (ex.: `elzevir backup now`). |
| **Servidor SIP2 (totens de autoatendimento)** | **Não** | Desligado (opt-in via `[sip2]`) | **Não** | Nada (não abre porta). Quando ligado, exige login de terminal configurado. |
| **Servidor Z39.50** | **Não** | Desligado (opt-in via `[z3950]`) | **Não** | Nada. Quando ligado, expõe somente catálogo público visível (sem dados de leitores). |
| **Servidor SRU** | **Não** | Desligado (opt-in via `[sru]`) | **Não** | Nada (`404`). Quando ligado, expõe somente catálogo público visível. |
| **Repositório OAI-PMH** | **Não** | Desligado (opt-in via `[oai]`) | **Não** | Nada (`404`). *(Atenção ao `[A4-01]` da Auditoria 1 sobre notas internas no formato BIBFRAME.)* |
| **Retorno ISO 18626 (empréstimo entre bibliotecas)** | **Não** | Desligado (`404`) | **Não** | Nada (`404`) enquanto o módulo EEB estiver desligado ou sem parceira com sistema cadastrado. |
| **Assistente de IA** | **Não** | Desligado (sem provedor/chave) | **Não** | Nada. Requer configuração explícita e permissão de equipe `assistant`. |
| **Túnel Cloudflare / HTTPS direto** | **Não** | Desligado | **Não** | Só liga quando o gestor ativa explicitamente a publicação externa. |

---

## 4. Resultado dos testes de interrupção, backup, restauração, circulação offline e atualização

Todos os testes abaixo foram executados **ao vivo em Linux x86_64** usando o binário compilado em modo `release` do commit `b44639de` e os binários oficiais do GitHub Releases (verificados por SHA-256), em pastas temporárias fora do repositório.

| Cenário testado ao vivo | Como foi testado | Resultado observado | Veredito |
|---|---|---|---|
| **Interrupção à força (`SIGKILL`) no meio de importação MARC21** | `elzevir import` de 2.500 registros MARC21 morto com `kill -9` aos 885 registros | `PRAGMA integrity_check = ok`, `0` erros de chave estrangeira, `0` obras/exemplares órfãos; ao reiniciar `elzevir serve`, o Tantivy sincronizou automaticamente os 885 títulos. | **PASSOU** |
| **Interrupção à força (`SIGKILL`) no meio de empréstimos/devoluções** | 2 fluxos simultâneos fazendo empréstimos e devoluções enquanto `elzevir serve` recebeu `kill -9` | 72 operações concluídas, 11 abortadas no ar; `0` empréstimos duplicados, `integrity_check = ok`, `0` erros de chave estrangeira, reinício limpo. | **PASSOU** |
| **Interrupção à força (`SIGKILL`) no meio de pagamentos de multas** | 30 débitos (`R$ 150,00`), 2 fluxos simultâneos pagando parcelas de `R$ 1,00` mortos com `kill -9` | 45 pagamentos concluídos (`R$ 45,00`), 2 abortados no ar; saldo devedor exato de `R$ 105,00`, `0` saldos negativos, livro-razão 100% fechado (`sum_amt == sum_out`), `integrity_check = ok`, `0` erros de FK. | **PASSOU** |
| **Interrupção à força (`SIGKILL`) no meio de migração do banco** | Banco da `v0.1.0-alpha.1` (`v41`) atualizando para HEAD (`v489`, 448 migrações) morto com `kill -9` a 1,4 s (no meio, em `v131`) | Imediatamente após `kill -9`: `v131`, `integrity_check = ok`, `0` erros de FK. Ao religar o servidor, retomou de `v131` até `v489` em `3,85 s`, respondeu `HTTP 200`, `integrity_check = ok`, `0` erros de FK. | **PASSOU** |
| **Banco bloqueado por outro processo** | Sessão externa abriu `BEGIN EXCLUSIVE` no `elzevir.db` durante tentativa de empréstimo | Servidor aguardou o `busy_timeout` (`5,02 s`), devolveu `HTTP 503` limpo sem travar nem corromper, e voltou a atender imediatamente ao liberar o bloqueio. | **PASSOU** |
| **Disco cheio / limite de arquivo atingido** | Backup executado com limite de escrita `ulimit -f 16` (8 KB) | Processo encerrado (`SIGXFSZ`), banco original intacto (`integrity_check = ok`). | **PASSOU** |
| **Destino de backup sem permissão de escrita** | Pasta de destino com `chmod 0500` | Falha limpa (`rc=1`, `elzevir: cannot prepare backup output`), sem deixar lixo parcial. | **PASSOU** |
| **Backup interrompido à força (`SIGKILL`)** | `elzevir backup snapshot-zst` morto no meio | Escrita atômica preservada: nenhum arquivo final corrompido nem restos temporários deixados para trás. | **PASSOU** |
| **Banco danificado — página 1 (cabeçalho)** | Sobrescrita de bytes no deslocamento `100` de `elzevir.db` | `elzevir serve` recusou iniciar (`rc=1`, `sqlite: database disk image is malformed`). | **PASSOU** |
| **Banco danificado — página interna (página 10)** | Sobrescrita de bytes no deslocamento `40.960` de `elzevir.db` | `elzevir serve` **iniciou sem avisar e respondeu `HTTP 200`** (`PRAGMA quick_check` só roda manualmente no `elzevir diagnose`). | **FALHOU (`DAT-01`)** |
| **Backup ao vivo sob uso + verificação + restauração (base pequena, 885 títulos)** | `elzevir backup now` rodando junto com 31 escritas concorrentes; verificação `backup verify`; restauração em outra pasta já inicializada e comparação tabela a tabela | Backup concluído em `0,55 s` (`500 KB`), `backup verify` OK, restaurado em `1,08 s`, contagem exata (`25` empréstimos ativos, `21` devolvidos, `885` títulos reindexados e buscáveis), `integrity_check = ok`, `0` FK. | **PASSOU** |
| **Backup ao vivo em base grande (500k títulos / 399 MB) sob escrita contínua** | `elzevir backup now` disparado enquanto balcão fazia ~27 empréstimos/devoluções por segundo durante 45 s (1.226 escritas) | Backup ficou sendo reiniciado durante todos os 45 s de escrita e só concluiu `6 s` após a pausa (`51,06 s` vs `10,93 s` parado). O arquivo gerado passou em `backup verify`. | **DEGRADADO (`DAT-04`)** |
| **Restauração de backup em pasta vazia (máquina nova)** | `elzevir backup restore` apontando para diretório vazio sem `elzevir.toml` prévio | Falhou imediatamente com `elzevir: file unavailable`. | **FALHOU (`DAT-03`)** |
| **Aviso quando backup automático falha** | Inspeção de `backup_retries.rs`, `operations.rs` e `system_health.rs` | Faz 3 retentativas e registra no painel local `/equipe/admin/saude`, mas **não envia e-mail** mesmo com SMTP configurado. | **FALHOU (`DAT-02`)** |
| **Circulação offline (`.koc`): prévia, aplicação, reenvio duplicado e dois balcões** | Módulo `Offline` ligado; testados: (1) prévia sem confirmar; (2) confirmação limpa; (3) reenvio idêntico do arquivo; (4) conflito com ação online mais recente; (5) conflito de empréstimo em dois balcões offline | (1) `0` alterações; (2) `+2` empréstimos aplicados; (3) `+0` duplicatas (100% idempotente por hash SHA-256); (4) retido com segurança em `waiting` (`seen_since`) para revisão da equipe; (5) segundo balcão encerra o primeiro empréstimo conforme spec `offline.md:108` (paridade Koha). | **PASSOU** |
| **Atualização a partir de versões publicadas no GitHub Releases** | Binários oficiais `v0.1.0-alpha.1` (`v41`), `v0.1.0-alpha.2` (`v46`, 100 títulos) e `v0.1.0-alpha.5` (`v215`, 100 títulos) atualizados direto para HEAD (`v489`) | `alpha.1 -> HEAD` (448 migrações): **`3,82 s`**; `alpha.2 -> HEAD` (443 migrações): **`4,08 s`**; `alpha.5 -> HEAD` (274 migrações): **`3,43 s`**. Todos com `integrity_check = ok`, `0` FK e todos os 100 títulos intactos e buscáveis! | **PASSOU** |
| **Volta para versão anterior (downgrade)** | Binário `v0.1.0-alpha.5` (`v215`) tentando abrir banco já atualizado para `v489` | Recusado imediatamente com mensagem clara (`database schema version 489 is newer than this build supports (215)`), sem tocar no banco (`integrity_check = ok`). | **PASSOU** |

---

## 5. Tabela de tempos medidos por tamanho de acervo

### Máquina usada nos testes
- **Sistema operacional:** Linux `x86_64` (kernel `6.18.65`, Ubuntu 24.04)
- **Processador:** 4 núcleos de CPU
- **Memória:** 15 GiB de RAM (+ 8 GiB de swap)
- **Armazenamento:** SSD local
- **Binário testado:** compilação `release` (`opt-level = 3`, `LTO = off`, `codegen-units = 4`, `257 MB`, commit `b44639de`)

### O que o atendente ou o leitor perceberia primeiro

1. **No dia a dia normal (mesmo com 500 mil títulos e 750 mil exemplares), ninguém perceberia lentidão no balcão nem na busca:** empréstimo e devolução ficam na casa de **4 a 9 ms** (30 leituras seguidas de código de barras em **0,17 segundo**), e a busca no catálogo público responde em **5 a 17 ms**, inclusive sob estresse simultâneo com relatório SQL pesado rodando ao lado.
2. **O primeiro engasgo perceptível pelo atendente em bibliotecas grandes (50 mil+ leitores)** aparece ao **cadastrar um novo leitor** (`~105 ms` e crescendo linearmente com o número de leitores — `PERF-01`) e, em **virada de semestre/ano com limpeza LGPD em massa**, onde o sistema pode travar novas gravações no balcão por dezenas de segundos (`PERF-01`).
3. **O segundo ponto perceptível em computadores antigos com pouca RAM (2 GB ou menos)** é a **memória base de ~263–293 MB (pico ~511 MB)** mesmo em acervos pequenos (`PERF-03`), podendo causar lentidão geral na máquina se o navegador e outros programas dividirem o mesmo computador.
4. **O terceiro ponto perceptível em redes grandes** é o **backup ao vivo demorar ou falhar se rodar em horário de pico contínuo no balcão** (`DAT-04`: `51 s` vs `11 s` parado na base de 500k títulos).

### Tabela comparativa medida ao vivo (`10 mil`, `100 mil` e `500 mil` títulos)

| Métrica | 10 mil títulos *(15k ex. · 2k leitores · 800 empr.)* | 100 mil títulos *(150k ex. · 20k leitores · 8k empr.)* | 500 mil títulos *(750k ex. · 50k leitores · 20k empr.)* |
|---|---|---|---|
| **Indexação inicial (Tantivy)** | `4,93 s` | `43,72 s` | `~208 s` *(carga + índice)* |
| **Tempo para iniciar (cold boot)** | `525,6 ms` | `461,9 ms` | `874,0 ms` |
| **Tamanho do banco SQLite** | `10,6 MB` | `74,5 MB` | `338,7 MB` *(399 MB c/ 200k `audit_log`)* |
| **Tamanho do índice de busca** | `5,8 MB` | `54,0 MB` | `271,2 MB` |
| **Backup compactado (`.elzevir.zst`)** | `1,4 MB` (`0,38 s`) | `12,5 MB` (`2,02 s`) | `57,4 MB` (`10,93 s` parado / `51,06 s` sob escrita contínua) |
| **Memória RAM (ocioso / carga / pico)** | `262,6 / 367,3 / 467,8 MB` | `292,7 / 397,9 / 497,6 MB` | `282,3 / 450,8 / 511,2 MB` |
| **Busca OPAC — fria (1ª consulta)** | `10,3 ms` | `13,7 ms` | `92,3 ms` |
| **Busca OPAC — quente (p50 / p95 / máx)** | `5,5 / 7,2 / 8,9 ms` | `6,1 / 7,9 / 8,3 ms` | `8,0 / 16,8 / 19,8 ms` |
| **OPAC página profunda (`page=50`)** | `4,4 ms` | `5,7 ms` | `6,6 ms` |
| **Acervo da equipe página profunda (`pagina=50`)** | — | — | `16,6 ms` |
| **Ficha de obra no OPAC / API busca** | — | — | `5,5 ms` / `4,6 ms` |
| **Busca de leitor (p50 / p95 / máx)** | `4,6 / 5,1 / 7,8 ms` | `5,5 / 7,0 / 7,5 ms` | `7,6 / 9,2 / 19,1 ms` |
| **Ficha de leitor / pág. 20 leitores** | — | — | `17,4 ms` / `4,0 ms` |
| **Empréstimo no balcão (p50 / p95 / máx)** | `4,6 / 10,1 / 70,2 ms` | `4,4 / 5,3 / 21,7 ms` | `4,3 / 9,1 / 24,8 ms` |
| **30 leituras seguidas de empréstimo** | `0,22 s` | `0,16 s` | `0,17 s` |
| **Devolução no balcão (p50 / p95 / máx)** | `4,5 / 9,1 / 22,3 ms` | `4,0 / 5,6 / 11,3 ms` | `4,3 / 4,7 / 5,6 ms` |
| **Cadastro de novo leitor (`desk_duplicates`)** | — | — | **`102,1–106,5 ms`** *(varredura completa)* |
| **Anonimização de 1 leitor (200k `audit_log`)** | — | — | **`46,8 ms`** *(perigo em lote anual)* |
| **Relatório de empréstimos / Modo SQL** | — | — | `8,4 ms` / `34,8 ms` (50k leit.) / `550,5 ms` (750k ex.) / `1.304,7 ms` (JOIN 4 tabelas) |
| **Estresse simultâneo (2 balcões + 4 OPAC + SQL pesado, 8s) — Balcão** | 320 ops (`13,9 / 49,2 / 901,5 ms`) | 320 ops (`13,2 / 35,2 / 76,9 ms`) | 320 ops (`13,6 / 29,5 / 74,6 ms`) |
| **Estresse simultâneo (8s) — OPAC** | 2.413 buscas (`11,8 / 22,0 / 196,6 ms`) | 2.522 buscas (`11,3 / 21,5 / 61,5 ms`) | 2.114 buscas (`14,1 / 23,6 / 67,9 ms`) |
| **Erros durante estresse simultâneo** | **`0`** | **`0`** | **`0`** |

---

## 6. O que não foi verificado, e por quê

1. **Sistemas operacionais testados ao vivo vs. somente lidos no código:**
   - **Linux (`x86_64`):** testado **ao vivo** (instalação, inicialização, segurança básica, interrupções `SIGKILL`, backup/restauração, atualizações desde `v0.1.0-alpha.1` e benchmarks até 500k títulos).
   - **Windows (`install.ps1`, serviço `crates/elzevir/src/service/windows.rs`, aplicativo `desktop/`):** verificado **apenas por leitura de código** (este ambiente é Linux).
   - **macOS (`desktop/`):** verificado **apenas por leitura de código** (nota: não existe módulo de serviço `launchd` em `crates/elzevir/src/service/`, apenas `systemd`, `openrc` e `windows`).
2. **Módulos ainda em rascunho ou não construídos (deixados de fora por regra):**
   - **`elzevir-mobile`:** marcado explicitamente como `State: a draft` (`elzevir-mobile/README.md:9`), com rotas de servidor ainda não existentes. Foi feita apenas inspeção rápida de segurança estática (`SEC-10`).
   - **Módulo de arquivos históricos (estilo AtoM):** apenas em planejamento/documentação, não implementado no código.
   - **Nota sobre Empréstimo Entre Bibliotecas (EEB / ISO 18626):** ao contrário da expectativa inicial, o módulo já consta como concluído (`docs/specs/circulation/interlibrary-loan.md:374` — todos os 16 PRs entregues) e **foi incluído** nesta auditoria.
3. **Serviços externos reais (proibidos pelas regras desta auditoria):**
   - Nenhum servidor SMTP real, Google Drive/S3/WebDAV real, provedor de IA externo, Túnel Cloudflare real ou instância Koha foi contactado; a segurança dessas integrações foi verificada por leitura de código e testes locais controlados.
4. **Troca de banco de dados (Turso):** deixada completamente de fora conforme escopo ("o banco é só SQLite").
5. **Testes em disco mecânico (HD giratório) e em PC físico com 1–2 GB de RAM:** todos os tempos da Seção 5 foram medidos em SSD local com 15 GiB de RAM; em HD mecânico, tempos de indexação, backup e consultas SQL largas tendem a ser maiores.

---

## 7. Lista curta para as outras auditorias (código e telas)

### Para a Auditoria de Qualidade de Código
1. **Unificar a extração de origem do cliente HTTP em um único módulo** para eliminar divergências entre rotas que leem `ConnectInfo` diretamente e rotas com lógica própria de cabeçalhos encaminhados.
2. **Exibir detalhes diagnósticos em falhas do indexador (`indexer.failed`)** com backoff exponencial em vez de laço contínuo sem contexto (`DAT-06`).
3. **Extrair em módulo compartilhado o cache de calendário/políticas de `charge_overdues`** para remover consultas N+1 dentro da transação de escrita (`PERF-02`).

### Para a Auditoria de Telas e Interface
1. **Banner persistente de alerta crítico de backup/saúde na área da equipe:** hoje falhas de backup automático só aparecem se o funcionário visitar `/equipe/admin/saude`; administradores precisam de aviso chamativo logo ao entrar.
2. **Mensagem orientativa de restauração de backup:** tanto na linha de comando (`DAT-03`) quanto na tela de backup, explicar passo a passo como restaurar em um computador novo após perda total.
3. **Nota explicativa no Modo SQL:** orientar o usuário a selecionar apenas as colunas necessárias em consultas sobre acervos muito grandes (evitando `SELECT *` desnecessário).

---

## 8. Plano de PRs (para a Fase 2 — somente após sua aprovação explícita)

> **Atenção:** os PRs de segurança abaixo usam nomes e descrições neutros, sem descrever formas de exploração, conforme a regra para repositórios públicos. Nenhum PR será aberto sem a sua aprovação prévia.

### A. Obrigatórios (antes de abrir o Elzevir para a internet ou distribuir a Beta publicamente)

1. **PR-S1 — Endurecimento da verificação de integridade nas atualizações e instalações (`SEC-01`)**
   - **Escopo:** adicionar verificação criptográfica ponta a ponta no fluxo de distribuição e atualização *(detalhes técnicos e arquivos entregues somente na conversa)*.
   - **Dependências:** nenhuma (requer configuração de chave de assinatura no fluxo de lançamento).
   - **Testes:** testes automatizados recusando pacotes sem verificação válida e aceitando pacotes íntegros.
   - **Riscos:** exige cuidado na rotação futura de chaves públicas.
   - **Como desfazer:** reverter o PR; não altera o banco de dados.

2. **PR-S2 — Tratamento unificado de origem de rede e limites de acesso atrás de proxy ou túnel (`SEC-02`, `SEC-03`)**
   - **Escopo:** centralizar a resolução confiável da origem das requisições para todos os limitadores de taxa do servidor *(detalhes técnicos e arquivos entregues somente na conversa)*.
   - **Dependências:** nenhuma.
   - **Testes:** testes de integração validando isolamento por cliente atrás de proxy confiável ou túnel e rejeição de cabeçalhos não confiáveis.
   - **Riscos:** instalações atrás de proxy reverso próprio precisarão declarar o endereço do proxy na configuração.
   - **Como desfazer:** reverter o PR (não altera o banco de dados).

3. **PR-D1 — Verificação automática de integridade do banco na inicialização e antes do backup (`DAT-01`)**
   - **Escopo:** rodar `PRAGMA quick_check(1)` na partida do servidor (com proteção de tempo para bases enormes) e antes de cada backup automático; impedir sobrescrita de backups bons caso detecte corrupção e exibir alerta crítico.
   - **Dependências:** nenhuma.
   - **Testes:** teste com cópia temporária corrompida em página interna provando detecção imediata.
   - **Riscos:** pequeno acréscimo de tempo na inicialização em discos muito lentos (mitigável com `quick_check(1)` e checagem periódica).
   - **Como desfazer:** reverter o PR (sem migração de banco).

4. **PR-D2 — Alerta proativo por e-mail e banner quando o backup automático falhar (`DAT-02`)**
   - **Escopo:** enviar e-mail aos administradores (quando SMTP estiver configurado, no máximo 1x por dia enquanto durar a falha) após esgotamento das retentativas de backup e destacar alerta no painel da equipe.
   - **Dependências:** nenhuma.
   - **Testes:** teste com destino de backup somente-leitura e cliente SMTP simulado confirmando disparo do alerta.
   - **Riscos:** baixo (cuidar de limitação para não gerar excesso de e-mails).
   - **Como desfazer:** reverter o PR (sem migração de banco).

5. **PR-L1 — Avisos de terceiros nos pacotes de lançamento e regularização legal das fontes OFL 1.1 (`DEP-01`)**
   - **Escopo:** gerar e incluir `THIRD_PARTY_NOTICES.txt` (OFL, Apache NOTICE do Blockly, MIT/BSD/Apache de crates e JS) em todos os pacotes de release e no instalador Desktop; definir exceção de fontes GPLv3 §7 ou carregamento externo dos arquivos `.ttf`/`.otf`.
   - **Dependências:** decisão do Paulo na Pergunta #2.
   - **Testes:** etapa de verificação no workflow de release checando presença dos arquivos de licença obrigatórios.
   - **Riscos:** baixo (se mover fontes para fora do binário, garantir empacotamento junto nos instaladores).
   - **Como desfazer:** reverter o PR.

### B. Importantes (muito recomendados para a Beta)

6. **PR-S3 — Endurecimento complementar de sessões, transporte HTTPS e requisições externas (`SEC-04`, `SEC-05`, `SEC-06`)**
   - **Escopo:** aplicar limites defensivos em memória para sessões, reforço de cabeçalho de transporte HTTPS na publicação direta e política homogênea de filtragem nas chamadas HTTP de saída *(detalhes técnicos e arquivos entregues somente na conversa)*.
   - **Dependências:** nenhuma.
   - **Testes:** testes unitários cobrindo limites de memória, cabeçalhos em HTTPS vs. HTTP local e filtragem de destinos de saída.
   - **Riscos:** habilitar proteção estrita de HTTPS exige que a biblioteca publique com certificado válido; adotar prazo conservador inicialmente.
   - **Como desfazer:** reverter o PR (sem migração de banco).

7. **PR-D3 — Restauração de backup em pasta vazia e backup ao vivo sem reinícios (`DAT-03`, `DAT-04`)**
   - **Escopo:** suportar `elzevir backup restore` em diretório limpo (recuperação de desastre em máquina nova) e otimizar o instantâneo ao vivo (`VACUUM INTO` ou equivalente validado) para não sofrer reinícios sob escrita contínua.
   - **Dependências:** nenhuma.
   - **Testes:** teste de restauração em pasta vazia seguido de boot completo; benchmark de backup ao vivo sob 25 ops/s contínuas.
   - **Riscos:** `VACUUM INTO` precisa de espaço livre temporário igual ao tamanho do banco no disco (conferir espaço disponível antes).
   - **Como desfazer:** reverter o PR (sem alteração de esquema do banco).

8. **PR-P1 — Eliminar varreduras completas dentro da fila única de escrita (`PERF-01`, `PERF-02`)**
   - **Escopo:** dividir `ApplyRetention` em lotes pequenos com pausa curta; indexar busca de duplicatas de leitores e referências de `audit_log`; colocar calendários/políticas em cache local dentro de `charge_overdues`.
   - **Dependências:** atenção especial — **adicionar índice no banco requer nova migração SQLite** (somente com sua aprovação explícita).
   - **Testes:** benchmark antes e depois com 50 mil leitores e 200 mil linhas em `audit_log` provando latência baixa e zero travamento do balcão.
   - **Riscos:** envolve migração de esquema (não se desfaz apenas revertendo o PR; porém criar índices novos é operação segura e aditiva).
   - **Como desfazer:** o código pode ser revertido; índices adicionados são inofensivos se removidos numa migração futura.

### C. Opcionais (qualidade operacional e futuras etapas)

9. **PR-S4 — Alinhamento de proteção contra tentativas repetidas em integração de autoatendimento (`SEC-08`)**
   - **Escopo:** alinhar a proteção de tentativas de senha de leitores na integração de terminais com a regra já aplicada no acesso web *(detalhes técnicos entregues somente na conversa)*.
   - **Dependências:** nenhuma.
   - **Testes:** teste automatizado confirmando bloqueio temporário após excesso de falhas repetidas.
   - **Riscos:** muito baixo.
   - **Como desfazer:** reverter o PR.

10. **PR-O1 — Diagnóstico com backoff no indexador (`DAT-06`) e perfil de memória reduzida (`PERF-03`)**
    - **Escopo:** melhorar registro e backoff em `indexer.failed` e abrir índices Tantivy secundários sob demanda para reduzir o piso de RAM em computadores antigos.
    - **Dependências:** nenhuma.
    - **Testes:** teste unitário de falha/backoff no indexador e medição de RSS antes/depois em acervo de 10 mil títulos.
    - **Riscos:** primeiro acesso a um módulo secundário (ex.: aquisições) pode levar ~50 ms extras para abrir o índice sob demanda.
    - **Como desfazer:** reverter o PR.

---

## 9. Perguntas para você (Paulo), com recomendação

1. **Backups em nuvem (Google Drive / S3 / WebDAV) sem criptografia padrão (`SEC-07`):**  
   A especificação atual decide deixar o backup sem senha/criptografia por padrão para evitar que uma biblioteca perca tudo caso esqueça a chave. Porém, o `elzevir.db` dentro do arquivo enviado à nuvem contém **todos os dados pessoais dos leitores (LGPD: nome, CPF, e-mail, telefone, endereço, histórico e dívidas)**.  
   - **Minha recomendação:** manter o backup local simples como está, mas **oferecer criptografia guiada e fortemente recomendada (ou ativada por padrão com passo obrigatório de salvar/imprimir a chave de recuperação em papel)** sempre que a biblioteca ativar envio para nuvem de terceiros (Google Drive, S3, WebDAV). O que você prefere?

2. **Fontes SIL OFL 1.1 dentro do binário GPLv3 (`DEP-01`):**  
   Como prefere resolver a compatibilidade legal das fontes embutidas no executável antes de publicar na Microsoft Store e pacotes oficiais?  
   - **Minha recomendação:** adicionar uma **exceção de fontes explícita sob a GPLv3 §7** no arquivo `LICENSE` (padrão consagrado no ecossistema GNU/GPL) **e** empacotar `THIRD_PARTY_NOTICES.txt` com `OFL.txt` gerado automaticamente no CI de release — assim você preserva a grande vantagem do **executável único** sem risco jurídico. Você aprova essa abordagem?

3. **Segurança em queda súbita de luz vs. velocidade (`DAT-05` — `PRAGMA synchronous`):**  
   Hoje o SQLite usa `synchronous = NORMAL` (100% seguro contra `kill -9`, mas em falta de energia súbita sem nobreak os últimos segundos de empréstimos/pagamentos podem sumir sem corromper o banco).  
   - **Minha recomendação:** medir primeiro o impacto real de `synchronous = FULL` no SSD e, se ficar abaixo de 10 ms por empréstimo, **tornar `FULL` o padrão de fábrica** (com opção em `elzevir.toml` para quem usar HD muito lento com nobreak), porque uma biblioteca pequena raramente tem nobreak. Quer testar essa medição na Fase 2?

4. **Serviço gerenciado no macOS (`launchd`):**  
   Hoje o comando de serviço do sistema suporta Linux (`systemd`/`openrc`) e Windows, mas não macOS (`launchd`).  
   - **Minha recomendação:** manter fora da Beta se o foco de servidores for Linux e Windows (deixando macOS apenas para o app Desktop), e documentar isso explicitamente na página de instalação. Concorda?

5. **Migração de banco no PR-P1 (índices de escala em `patrons` e `audit_log`):**  
   Como envolve uma nova migração SQLite (que não se desfaz apenas revertendo o PR), você autoriza incluirmos a criação desses índices aditivos no plano da Fase 2, ou prefere primeiro executar os PRs obrigatórios (`PR-S1`, `PR-S2`, `PR-D1`, `PR-D2`, `PR-L1`) que não tocam no esquema do banco?  
   - **Minha recomendação:** executar **primeiro os 5 PRs obrigatórios** (zero alteração de banco), depois `PR-S3` e `PR-D3`, e por último o `PR-P1` com sua aprovação específica para a migração de índices.
