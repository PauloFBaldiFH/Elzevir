# Elzevir — Auditoria 4: Busca, Interoperabilidade, Negócio, Integrações e Operação (Fase 1)

- **Commit auditado (fixo durante toda a Fase 1):** `553b1f710ad22262f02242cb0e76a3d415a93a60` (versão `0.1.0-alpha.5`)
- **Conferência na `origin/main` ao encerrar a Fase 1:** `origin/main` permanece em `553b1f710ad22262f02242cb0e76a3d415a93a60` (**todos os 10 achados mais graves continuam presentes na `main` atual**).
- **Escopo da Fase 1:** somente leitura no repositório (nenhum código, configuração, dependência ou migração foi alterado). Todos os testes ao vivo rodaram em uma cópia isolada do binário compilado em `/tmp`, com dados fictícios e servidores locais simulados (sem acessar nenhum Koha nem serviço externo real).
- **Política de independência:** a lista completa de achados desta Auditoria 4 foi fechada **antes** de consultar os relatórios das Auditorias 1, 2 e 3. Apenas depois foi feito o cruzamento para marcar itens já conhecidos.

> **Aviso imediato de defeitos graves reproduzidos ao vivo:** dois problemas de impacto imediato em produção foram comprovados em execução real:
> 1. **Perda silenciosa na busca para acervos MARC-8 (`OP-01`):** registros importados em MARC-8 (padrão ainda comum em catálogos legados e Z39.50) são gravados em Unicode decomposto (NFD) e ficam **100% invisíveis na busca do Tantivy** para qualquer palavra acentuada em português (`História`, `São Paulo`, `ação`, `coração`, `educação`).
> 2. **Congelamento geral por SMTP travado (`OP-02`):** quando o servidor SMTP local (`security = "none"`) para de responder sem derrubar a conexão, o envio síncrono de e-mail não tem timeout, esgota o pool compartilhado `spawn_blocking`, **congela o OPAC e o balcão** e impede o desligamento limpo (`SIGTERM`), obrigando o sistema operacional a matar o processo (`SIGKILL`).

---

## 1. Resumo Executivo (uma página em linguagem simples)

### Veredito honesto: o Elzevir está pronto para uso real hoje?

**Ainda não para produção sem supervisão — mas está muito mais perto do que parece, e a base estrutural é surpreendentemente sólida.**

O que vimos na prática foi uma engenharia muito cuidadosa nas partes mais difíceis de um sistema de biblioteca:

- **Finanças, multas e caixa:** zero aritmética de ponto flutuante em todo o projeto (`clippy::float_arithmetic` proibido no workspace inteiro), contabilidade de partida dobrada (`account_lines` + `account_offsets`), proteção contra clique duplo (`send_id`) e cálculo exato de aquisições em milionésimos com inteiros de 128 bits.
- **Privacidade na IA (ponto de excelência):** o assistente de IA foi construído de forma exemplar para a LGPD — **nenhum dado pessoal de leitor** (nome, CPF, e-mail, matrícula, valor devido ou livros emprestados) sai para provedores externos de IA; o modelo só recebe uma referência opaca (`p1`) e contagens/datas, enquanto os dados reais aparecem direto em um cartão montado no próprio servidor.
- **Interoperabilidade, nuvem e atualizações:** o cliente de busca em catálogos externos (`draft-search`) resistiu perfeitamente a 8 servidores simulados quebrados (travado, queda no meio da resposta, HTTP 500, HTTP 429, lixo HTML/TCP) sem travar nem derrubar nada; o backup em nuvem (OpenDAL S3/WebDAV/Google Drive) usa envio atômico/multipart e não desperdiça retentativas em erros definitivos de permissão ou disco cheio; o atualizador tem journal de recuperação; e a instalação funcionou normalmente até dentro de pasta com espaços e acentos (`Biblioteca São João/dados da árvore`).

**O que bloqueia o uso real hoje** são **7 defeitos concretos** (2 críticos e 5 altos) que atingem exatamente o dia a dia de uma biblioteca brasileira sem técnico: busca quebrada para acervos MARC-8 e para plural de palavras em `-ção`/`-ções`, travamento geral se o servidor de e-mail interno parar de responder, servidor que se recusa a ligar se um arquivo do índice Tantivy corromper (sem comando `elzevir reindex`), paginação embaralhada entre segmentos e perdas silenciosas de subcampos/pontuação ao editar um registro MARC21 importado.

**Resumo do veredito:** corrigindo os **6 PRs obrigatórios** da Seção 7 (todos bem delimitados e sem mexer no coração das regras de circulação), o Elzevir fica em um nível muito confiável para **piloto real (beta controlada)** em bibliotecas pequenas e médias.

### Os 10 achados mais graves (todos confirmados na `origin/main` `553b1f71`)

| # | ID | Área | Resumo em linguagem simples | Gravidade | Classificação |
|---:|---|---|---|---|---|
| 1 | **`OP-01`** | Busca + Interop | Registros importados em MARC-8 ficam em Unicode NFD e somem 100% da busca para qualquer palavra com acento ou cedilha em PT-BR | **Crítica** | Defeito confirmado |
| 2 | **`OP-02`** | Integrações + Operação | SMTP lento ou travado (`security = "none"` sem timeout; TLS/STARTTLS com 60 s) esgota o pool `spawn_blocking`, congela OPAC/balcão e trava o `SIGTERM` | **Crítica** | Defeito confirmado |
| 3 | **`OP-03`** | Busca (PT-BR) | `AsciiFoldingFilter` antes do stemmer português quebra singular/plural em `-ção`/`-ções` (`ação`/`ações`, `coração`/`corações`, `coleção`/`coleções`) até em UTF-8 limpo | **Alta** | Defeito confirmado |
| 4 | **`OP-04`** | Interop (MARC-8) | Registro MARC-8 só com bytes ASCII + escapes `ESC` (`H₂O`, grego, CJK) é tratado como UTF-8, grava `\x1b` corrompido e sai com `Leader[9]='a'` | **Alta** | Defeito confirmado |
| 5 | **`OP-05`** | Busca + Operação | Qualquer corrupção em um dos 6 índices Tantivy impede `elzevir serve` de ligar, e não existe comando `elzevir reindex` | **Alta** | Defeito confirmado |
| 6 | **`OP-06`** | Busca (Paginação) | Paginação por relevância (`Sort::Relevance`) com empate de escore embaralha resultados entre segmentos Tantivy ao avançar páginas | **Alta** | Defeito confirmado |
| 7 | **`OP-07`** | Interop (MARC21) | Editar registro MARC21 importado apaga subcampos auxiliares (`020 $c`, `500 $3`), perde separador ISBD `/` em `245 $a` e pode limpar `505` ao salvar notas | **Alta** | Defeito confirmado |
| 8 | **`OP-08`** | Interop (SIP2) | 5 ou mais terminais/sessões SIP2 autenticando ao mesmo tempo pelo mesmo login/IP sofrem bloqueio `940` por 30 s mesmo com a senha certa | **Média** | Defeito confirmado |
| 9 | **`OP-09`** | Negócio (CSV) | CSVs clássicos (relatórios, inventário, histórico de leitura) saem sem UTF-8 BOM (quebram acentos no Excel do Windows) e neutralizam fórmulas só pela metade | **Média** | Defeito confirmado |
| 10 | **`OP-10`** | Operação (Logs) | Logs JSONL de falha não registram o motivo do erro (dificultando diagnóstico) e não têm limite de tamanho por arquivo *(parcialmente em `DAT-06` da Auditoria 3)* | **Média** | Defeito confirmado |

---

## 2. Achados por Área e Gravidade

Legenda de classificação:
- **Defeito confirmado:** reproduzido ao vivo no binário compilado `elzevir` em cópia isolada.
- **Risco possível:** confirmado por leitura de código, mas depende de condição de borda ou interface ainda não ligada.
- **Melhoria:** o sistema já funciona com segurança, mas um ajuste melhora a operação no mundo real.
- **Dúvida para mim:** decisão de produto/escopo que precisa da palavra do Paulo.

---

### 2.1 Área 1 — Busca, indexação e relevância (Tantivy)

#### `OP-01` — Registros importados em MARC-8 ficam em Unicode NFD e ficam invisíveis na busca para palavras acentuadas
- **Gravidade:** **Crítica** · **Classificação:** **Defeito confirmado** *(inédito nas Auditorias 1–3)*
- **Arquivo e função:**
  - `crates/elzevir-marc/src/charset/marc8.rs:152-154` (`marc8_to_utf8`)
  - `crates/elzevir-marc/src/charset/mod.rs:29-58` (`marc21_to_utf8`)
  - `crates/elzevir-sources/src/z3950_client.rs:441` (decodificação de registros vindos por Z39.50)
  - `crates/elzevir-search/src/schema.rs:286-294` (`register_analyzers`)
- **Comportamento observado:** a conversão MARC-8 → UTF-8 converte diacríticos ANSEL em marcas combinantes Unicode **decompostas (NFD)** — por exemplo, `"História"` vira `H-i-s-t-o-\u{0301}-r-i-a` e `"ação"` vira `a-c-\u{0327}-a-\u{0303}-o`. A especificação `docs/specs/marc/character-conversion.md:82` delegou a normalização NFC para a importação/exportação, mas **nenhum código de produção chama `.nfc()`** (apenas o teste `crates/elzevir-marc/tests/koha_export.rs:44`). No Tantivy, `SimpleTokenizer` quebra palavras sempre que `!c.is_alphanumeric()`, e as marcas combinantes (`U+0300..U+036F`) não são alfanuméricas: `"Histo\u{0301}ria"` vira `["histo", "ria"]`, `"Sa\u{0303}o"` vira `["sa", "o"]` e `"ac\u{0327}a\u{0303}o"` vira `["ac", "a", "o"]`. O mesmo problema afeta qualquer texto colado em NFD (comum em macOS).
- **Como reproduzir:** importar um arquivo ISO 2709 com `Leader[9] = ' '` (MARC-8) contendo `245 $a Hist\xe2oria de S\xe4ao Paulo : $b a\xf0c\xe4ao e cora\xf0c\xe4ao /` e `650 $a Educa\xf0c\xe4ao p\xe2ublica.`, subir o servidor e consultar `GET /api/v1/search?q=Historia`, `q=História`, `q=Sao+Paulo`, `q=Acao`, `q=Coracao`, `q=Educacao+publica`. Resultado real observado: `is_NFC=False` no SQLite e **0 ocorrências do registro em todas as 6 buscas**, enquanto a busca pela palavra ASCII pura `q=Paulo` o encontrou imediatamente.
- **Efeito no dia a dia:** bibliotecas brasileiras que importam catálogos legados em MARC-8 (ou copiam registros via Z39.50 em MARC-8, como Library of Congress ou catálogos antigos) veem os títulos aparentemente "certos" na tela, mas **leitores e bibliotecários não conseguem achar os livros pela busca** se digitarem qualquer palavra que tenha acento ou cedilha.
- **Correção proposta:**
  1. Normalizar para **NFC** na saída de `marc8_to_utf8()` (e em `iso5426`/UNIMARC se aplicável), garantindo que o banco de dados nunca receba strings NFD da importação MARC ou Z39.50.
  2. Adicionar também um filtro de normalização NFC (ou preservar caracteres combinantes antes de `AsciiFoldingFilter`) no analisador do Tantivy em `crates/elzevir-search/src/schema.rs`, para proteger buscas contra texto NFD colado manualmente (macOS/PDFs).
- **Testes necessários:** teste de regressão importando registro MARC-8 com acentos PT-BR (`á é í ó ú ã õ ç â ê ô`), verificando `is_nfc()` no banco e busca positiva com e sem acento no Tantivy; teste unitário de indexação direta de string NFD no `TantivyIndex`.

---

#### `OP-03` — `AsciiFoldingFilter` antes do stemmer português quebra singular/plural de palavras em `-ção`/`-ções`
- **Gravidade:** **Alta** · **Classificação:** **Defeito confirmado** *(inédito nas Auditorias 1–3)*
- **Arquivo e função:** `crates/elzevir-search/src/schema.rs:286-294` (`register_analyzers`)
- **Comportamento observado:** o analisador `"pt"` do Tantivy aplica os filtros nesta ordem: `SimpleTokenizer` → `LowerCaser` → `AsciiFoldingFilter` → `Stemmer::new(Language::Portuguese)`. Ao remover acentos e cedilha **antes** do stemmer Snowball português, `"ação"` vira `"acao"` e `"ações"` vira `"acoes"`. O algoritmo Snowball para português depende dos acentos (`-ção`/`-ções` → `-ç`) para unificar o radical; sem o acento, `"acao"` e `"acoes"` viram radicais diferentes e **não se encontram**.
- **Como reproduzir:** em registros UTF-8 NFC limpos contendo `"Ação educativa no coração da nação"` (id 4) e `"Ações e informações sobre coleções"` (id 5), consultar `GET /api/v1/search`:
  - `q=ação` retornou só `[4]` (perdeu `Ações`);
  - `q=ações` retornou só `[5]` (perdeu `Ação`);
  - `q=corações` retornou **0 resultados** (perdeu `coração`);
  - `q=coleção` retornou **0 resultados** (perdeu `coleções`).
- **Efeito no dia a dia:** palavras em `-ção`/`-ções` estão entre as mais comuns em catálogos de bibliotecas no Brasil (`educação`, `informação`, `coleção`, `administração`, `comunicação`, `avaliação`, `constituição`, `classificação`). Um leitor que busca `"coleção de contos"` perde livros catalogados como `"Coleções de contos"`, e vice-versa.
- **Correção proposta:** inverter a ordem para `SimpleTokenizer` → `LowerCaser` → `Stemmer::new(Language::Portuguese)` → `AsciiFoldingFilter` **e** avaliar o impacto para buscas digitadas sem acento (ex.: se o usuário digita `acoes` sem acento, o Snowball também não reduz `acoes` para `ac`; uma solução completa e simples é aplicar uma regra leve de unificação PT-BR `coes$/cao$` após o folding ou usar analisador que reduza ambos `cao`/`coes` → `ca` depois do `AsciiFoldingFilter`, mantendo 100% de compatibilidade entre `ação`, `ações`, `acao` e `acoes`!). *Atenção:* qualquer mudança no analisador exige incrementar a versão do schema do índice para disparar reconstrução automática limpa.
- **Testes necessários:** matriz de testes PT-BR provando equivalência mútua entre os 4 formatos (`ação`, `ações`, `acao`, `acoes`) e pares (`coração`/`corações`, `coleção`/`coleções`, `informação`/`informações`, `educação`/`educações`, `história`/`histórias`, `nação`/`nações`).

---

#### `OP-05` — Corrupção no índice Tantivy impede o servidor de iniciar e não há comando `elzevir reindex`
- **Gravidade:** **Alta** · **Classificação:** **Defeito confirmado** *(inédito nas Auditorias 1–3)*
- **Arquivo e função:**
  - `crates/elzevir-search/src/lib.rs:124-144` (`TantivyIndex::open`)
  - `crates/elzevir/src/main.rs:214-317,589-644` (`Command`, `open_index`, `open_acquisitions_index`, etc.)
- **Comportamento observado:** `TantivyIndex::open` reconstrói o diretório automaticamente apenas quando detecta diferença de schema (`existing.schema() != schema`), mas se `meta.json` ou um segmento em qualquer um dos 6 índices derivados (`index/`, `acquisitions/`, `subscriptions/`, `authorities/`, `pages/`, `lone_works/`) ficar corrompido (por exemplo após queda de energia ou disco cheio), `Index::open_in_dir` devolve erro e `elzevir serve` encerra imediatamente com código de saída `1`. Além disso, embora `docs/architecture/04-decisions.md:108` preveja o comando `reindex`, **não existe `elzevir reindex`** no binário — o operador precisa descobrir manualmente qual pasta apagar (`rm -rf <data_dir>/index`) e reiniciar.
- **Como reproduzir:** sobrescrever `<data_dir>/index/meta.json` com `{CORRUPTED_JSON` e executar `elzevir serve --config elzevir.toml`. O servidor abortou em `0,07 s` com `rc=1` e erro `Data corrupted: Meta file cannot be deserialized`. Ao apagar manualmente `<data_dir>/index` e reiniciar, o Elzevir reconstruiu tudo do zero pelo `effect_outbox` do SQLite e voltou saudável (`status rc=0`, `Dom Casmurro` = 2 hits).
- **Efeito no dia a dia:** em uma biblioteca sem técnico de TI, uma queda de energia que corrompa um arquivo de índice (que é 100% derivado do SQLite e pode ser recriado sem perder nenhum dado!) deixa o sistema inteiro fora do ar — inclusive empréstimos e devoluções no balcão — sem instrução simples de recuperação.
- **Correção proposta:**
  1. Como os 6 índices Tantivy são caches derivados do SQLite, ao detectar erro de corrupção (`TantivyError::DataCorruption` / falha ao abrir índice existente), registrar aviso claro no log/stderr, mover/limpar automaticamente o diretório do índice corrompido e recriá-lo vazio para o indexador reconstruir em segundo plano (ou oferecer `--rebuild-indexes`).
  2. Implementar `elzevir reindex --data-dir <pasta>` (com opção de reconstruir todos os índices ou um específico) com saída legível para operadores.
- **Testes necessários:** teste de integração corrompendo `meta.json` em cada índice e verificando recuperação automática ou via `elzevir reindex` sem perda de registros.

---

#### `OP-06` — Paginação por relevância (`Sort::Relevance`) embaralha resultados entre segmentos em empates de escore
- **Gravidade:** **Alta** · **Classificação:** **Defeito confirmado** *(inédito nas Auditorias 1–3)*
- **Arquivo e função:** `crates/elzevir-search/src/lib.rs:711-713,772-778` (`TantivyIndex::search`)
- **Comportamento observado:** enquanto `Sort::Title`, `Sort::Date` e `Sort::CallNumber` passam `(chave, instance)` ao coletor `TopDocs::order_by_fast_field` (garantindo desempate determinístico global), o modo padrão `Sort::Relevance` usa `TopDocs::with_limit(limit).and_offset(offset)` com `order_by_score()`, que desempata escores iguais pela ordem interna `(segment_ord, doc_id)` do Tantivy **antes** do fatiamento de página, e só ordena por `instance.0` os 20 itens daquela página isolada. Em buscas só por faceta (`AllQuery`, onde todos têm escore `1.0`) ou termos com empate, registros de lotes mais recentes aparecem antes de registros antigos na Página 1 e embaralham os IDs entre páginas; além disso, mesclagens de segmentos em segundo plano (ou edições) alteram a posição relativa de registros empatados entre páginas.
- **Como reproduzir:** importar 35 livros em espanhol (lote 1, IDs 20–54) e mais 15 livros em espanhol (lote 2, IDs 55–69, criando um 2º segmento Tantivy), e consultar `GET /api/v1/search?q=&f=language:spa&page=1` e `page=2`. Resultado observado: Página 1 retornou `[55..69, 20..24]` (`min=20, max=69`), Página 2 retornou `[25..44]` e Página 3 `[45..54]` (`interleaved=True`).
- **Efeito no dia a dia:** ao navegar por páginas de uma faceta (ex.: todos os livros de um assunto ou idioma) ou resultados com mesma relevância, a ordem muda de maneira imprevisível quando o catálogo recebe novas importações ou quando o Tantivy compacta segmentos, podendo repetir ou pular títulos durante a navegação.
- **Correção proposta:** em `Sort::Relevance`, usar coletor com desempate determinístico global `(Reverse(score_bits), instance_id)` (por exemplo, `TopDocs::with_limit(...).and_offset(...).tweak_score` ou coletor customizado leve usando o fast field `instance` que já existe no schema!).
- **Testes necessários:** teste com múltiplos segmentos Tantivy (múltiplos commits + edições) consultando páginas 1, 2 e 3 em `AllQuery` e consulta com empate de escore, comprovando ordem global estável e interseção vazia entre páginas.

---

#### `OP-11` — "Você quis dizer" perde aspa de fechamento em buscas entre aspas e ignora distância de edição 1 vs 2
- **Gravidade:** **Média** · **Classificação:** **Defeito confirmado** *(aspa quebrada reproduzida ao vivo; viés de distância 1 vs 2 confirmado em código — inédito nas Auditorias 1–3)*
- **Arquivo e função:**
  - `crates/elzevir-app/src/spelling.rs:56-64` (`replace_word` / montagem da sugestão)
  - `crates/elzevir-search/src/spelling.rs:115-117` (`nearest_word`)
  - `crates/elzevir-search/src/fields.rs:212-235` (`approximate`)
- **Comportamento observado:**
  1. Ao consultar `/search?q="dom casmuro"` (com erro de digitação dentro de aspas), a sugestão exibida na página do OPAC sai quebrada: **`Você quis dizer: "dom casmurro`** (perdeu a aspa de fechamento `"`), porque `spelling.rs` substitui o token `"casmuro"` inteiro pela palavra limpa `casmurro`.
  2. Em `crates/elzevir-search/src/spelling.rs:115-117`, `nearest_word()` coleta todos os candidatos dentro da distância de edição (até 2 para palavras com 8+ letras) e escolhe o vencedor **unicamente por maior `doc_freq`**, sem priorizar distância 1 sobre distância 2.
  3. Em `crates/elzevir-search/src/fields.rs:212-235`, `approximate()` calcula `edits = typing_errors(word)` pelo tamanho da palavra **antes** do stemmer, mas aplica `FuzzyTermQuery` sobre o radical já encurtado (podendo ampliar falsos positivos em radicais curtos).
- **Como reproduzir:** abrir `GET /search?q=%22dom+casmuro%22` no OPAC; o link gerado aponta para `/search?q="dom+casmurro` (confirmado ao vivo; já `dom casmuro`, `machdo assis` e `bibliotecnomia` sem aspas sugeriram corretamente `dom casmurro`, `machado assis` e `biblioteconomia`).
- **Efeito no dia a dia:** leitor que busca um título exato entre aspas com um pequeno erro de digitação clica na sugestão com aspas quebradas; e em acervos maiores, palavras longas digitadas com 1 erro podem receber sugestão de uma palavra mais frequente a 2 erros de distância.
- **Correção proposta:** preservar prefixo/sufixo de pontuação (como `"`) ao substituir o termo em `elzevir-app/src/spelling.rs`; em `nearest_word()`, calcular a distância Damerau-Levenshtein exata dos candidatos e ordenar por `(distância ASC, doc_freq DESC)`; e calcular `typing_errors` sobre o tamanho do token já normalizado/radicalizado em `approximate()`.
- **Testes necessários:** testes unitários e HTTP para `"dom casmuro"` → `"dom casmurro"`, e teste com 1 candidato a distância 1 (freq=1) contra 1 candidato a distância 2 (freq=10) em palavra de 8+ letras.

---

#### `OP-17` — Deduplicação de família multi-edição no scroll infinito da equipe olha apenas a página atual
- **Gravidade:** **Baixa** · **Classificação:** **Risco possível** *(confirmado em código — inédito nas Auditorias 1–3)*
- **Arquivo e função:** `crates/elzevir-app/src/listing.rs:845-866` (`search_page`)
- **Comportamento observado:** `search_page` busca uma fatia `from..from+HITS_PER_PAGE` de `Instance`s no Tantivy e deduplica `FamilyHead` (Hub/Work) apenas dentro dessa fatia (`!heads.contains(&head)`). Se uma mesma obra tiver duas edições e a primeira cair na página 1 enquanto a segunda cair na página 2, a página 2 exibirá novamente o mesmo cartão de família já mostrado na página 1.
- **Como reproduzir:** criar uma Obra/Matriz com 2 edições que empatam ou caem separadas por mais de `PAGE_SIZE` resultados em `/equipe/acervo?q=...` e carregar a próxima página (`from=...`).
- **Efeito no dia a dia:** confusão visual para o catalogador ao rolar listas longas no catálogo da equipe, achando que uma obra está duplicada no acervo.
- **Correção proposta:** agrupar por `FamilyHead` no índice/coletor ou enviar ao cliente/paginação a lista de `FamilyHead`s já exibidos (ou um cursor baseado no conjunto único de famílias).
- **Testes necessários:** teste de integração em `elzevir-app` com família de 2 edições separadas por 25 registros intermediários, validando que a página 2 não repete a família da página 1.

#### Pontos fortes verificados na Área 1
- **Ranking básico:** `"Dom Casmurro"` colocou o livro exato (`id=3`) em 1º lugar acima do distrator que só mencionava o título no resumo (`id=10`); `"Machado de Assis"` colocou os dois livros de autoria dele (`id=1, 3`) acima do distrator (`id=10`).
- **Hífen, caixa, acentos NFC e ISBN:** `pós-graduação` ↔ `pos graduacao`, `guarda-chuva` ↔ `guarda chuva`, `São Paulo` ↔ `sao paulo`, `história` ↔ `histórias`, e **ISBN-13 com hífen ↔ ISBN-13 sem hífen ↔ ISBN-10 equivalente (`8535902775`)** funcionaram com 100% de acerto.
- **Consistência transacional e ocultação imediata:** o indexador consome a `effect_outbox` do SQLite e grava o `cursor` atomicamente no commit do Tantivy; e ao marcar `OpacHidden = true`, o livro sumiu **instantaneamente** do OPAC (`before=2`, `instant_after=1`, antes mesmo do commit do Tantivy!) graças ao filtro `hidden_after`.
- **Facetas:** combinação AND entre facetas distintas (`language:spa` + `subject:Catalogação` = 50/50) e OR dentro da mesma faceta (`language:spa` + `language:por` = 54/54) funcionaram com exatidão.

---

### 2.2 Área 2 — Interoperabilidade e protocolos (MARC21, Z39.50/SRU, OAI-PMH, SIP2, APIs)

#### `OP-04` — Registros MARC-8 puramente ASCII com escapes `0x1B` (`ESC`) são classificados como UTF-8 e corrompidos
- **Gravidade:** **Alta** · **Classificação:** **Defeito confirmado** *(inédito nas Auditorias 1–3)*
- **Arquivo e função:** `crates/elzevir-marc/src/charset/mod.rs:29-58` (`marc21_to_utf8`)
- **Comportamento observado:** `marc21_to_utf8()` decide se o registro é UTF-8 testando apenas `std::str::from_utf8(bytes).is_ok()`, **ignorando `Leader[9] == ' '` e ignorando sequências de escape MARC-8 iniciadas por `0x1B` (`ESC`)**. Como `0x1B` e caracteres ASCII são UTF-8 sintaticamente válidos, um registro MARC-8 contendo fórmulas químicas (`H\x1bb2\x1bsO` = `H₂O`), letras gregas (`ESC g`) ou CJK (`ESC $ 1`) passa como `DetectedEncoding::Utf8`, grava bytes de controle `\x1b` no banco e ainda sai na exportação carimbado com `Leader[9] = 'a'` (UTF-8).
- **Como reproduzir:** importar um registro ISO 2709 com `Leader[9] = ' '` e `245 $a Quimica da H\x1bb2\x1bsO e CO\x1bb2\x1bs.`. Resultado observado ao vivo: SQLite armazenou `'Quimica da H\x1bb2\x1bsO e CO\x1bb2\x1bs'` (`has_ESC=True`) e `elzevir export` gravou `Leader[9]='a'` com os bytes `\x1b` intactos.
- **Efeito no dia a dia:** títulos científicos/técnicos (química, física, matemática) ou obras com caracteres gregos/asiáticos importados de fontes MARC-8 ficam ilegíveis no catálogo (`H[ESC]b2[ESC]sO`) e contaminam exportações MARC21 futuras como se fossem UTF-8 válido.
- **Correção proposta:** em `marc21_to_utf8()`, respeitar `Leader[9] == ' '` quando houver byte `0x1B` no registro (ou quando `Leader[9] == ' '` e todos os bytes forem ASCII/MARC-8 válidos, encaminhar para o decodificador MARC-8 sempre que `bytes.contains(&0x1B)`).
- **Testes necessários:** teste unitário e de importação com `Leader[9] == ' '` contendo `ESC b 2 ESC s` (`₂`), `ESC p 2 ESC s` (`²`) e escape grego, garantindo conversão para UTF-8 NFC sem nenhum `\x1b` residual.

---

#### `OP-07` — Edição de registro MARC21 importado remove subcampos auxiliares, perde pontuação ISBD em `245` e pode apagar `505`
- **Gravidade:** **Alta** · **Classificação:** **Defeito confirmado** *(inédito nas Auditorias 1–3; considerando os desvios já aprovados `DEV-0096`, `DEV-0097` e `DEV-0098`)*
- **Arquivo e função:**
  - `crates/elzevir-app/src/marc_mapping/export/mod.rs:432-454,670-677` (`write_245`, `write_identifiers`, `write_notes`)
  - `crates/elzevir-web/src/editing.rs:398-421` (`edit_instance`)
- **Comportamento observado:**
  - Quando o registro importado **não é editado**, o round-trip é **100% byte a byte idêntico** (reproduzido ao vivo em `RICH-RT-03`), preservando inclusive tags locais (`900`), segundas ocorrências (`250`, `490`, `520`) e `264 ind2=4` (copyright), e o importador avisa honestamente o que ficou só no original (`DEV-0096`).
  - **Porém, ao editar** campos de um registro importado (`POST /equipe/acervo/instancia/{id}`), três perdas silenciosas ocorreram ao vivo:
    1. **`245` (Título):** `245 10 $a Dom Casmurro : $b edição crítica / $c Machado de Assis.` virou `245 10 $a Dom Casmurro (Edição Revisada) $c Machado de Assis.` — desapareceu `$b` (por não haver campo separado de subtítulo na edição simples) **e** `write_245` gravou `$a` sem recolocar o separador ISBD `/` antes do `$c` preservado!
    2. **`020` (ISBN):** `020 $a 9788535902778 $c R$ 59,90 $q (brochura)` virou `020 $a 9788535902778` — `$c` (preço/condições de aquisição) foi apagado porque `write_identifiers` substitui toda a tag `020` sem reaproveitar subcampos não modelados (`left`) do campo original correspondente.
    3. **`500` e `505` (Notas):** `500 $3 Capa $a Inclui bibliografia.` + `505 0  $a Cap. 1 -- Cap. 2.` viraram `500 $a Inclui bibliografia atualizada.` com **`505` totalmente apagado (`[]`)** e `$3 Capa` perdido, pois `InstanceChange::Notes` substitui todas as notas de todos os tipos em bloco e descarta os subcampos `left` da tag original.
- **Como reproduzir:** importar `RICH-RT-03` (UTF-8), confirmar exportação idêntica antes da edição, enviar `POST /equipe/acervo/instancia/3` alterando `Title`, `Identifiers` e `Notes` (`kind: "general"`), rodar `elzevir export` e comparar as tags `020`, `245`, `500`, `505`.
- **Efeito no dia a dia:** catalogadores em redes/consórcios que trocam registros MARC21 com outras bibliotecas (ou mantêm exportação contínua) podem degradar silenciosamente a pontuação ISBD (`245`), perder preços/qualificadores em `020 $c` ou materiais especificados em `500 $3` toda vez que corrigirem um simples erro de digitação no título ou numa nota.
- **Correção proposta:**
  1. Em `write_245`, quando `$c` (ou `$b`) do original for mantido após a edição de `$a`, preservar/reaplicar a pontuação ISBD de junção (` /` ou ` :`) coerentemente com `DEV-0098`.
  2. Ao regravar `020` e `500` editados, casar por valor normalizado (ex.: mesmo ISBN) ou posição para preservar subcampos `left` não editáveis (`020 $c`, `500 $3`) quando o item continuar existindo.
  3. Validar na interface de edição que o formulário de notas sempre reenvia todos os tipos de nota (inclusive `505`) ou oferece patch por tipo de nota, evitando limpeza acidental por clientes/API.
- **Testes necessários:** teste de round-trip pós-edição para `245` (com `$b` e `$c`), `020` (com `$c`/`$q`) e `500`/`505` (com `$3`), verificando preservação dos subcampos auxiliares e pontuação ISBD.

---

#### `OP-08` — Reconexão simultânea de 5+ terminais/sessões SIP2 com o mesmo login/IP causa bloqueio `940` por 30 s
- **Gravidade:** **Média** · **Classificação:** **Defeito confirmado** *(inédito nas Auditorias 1–3; diferente de `DEV-0054`, que aprova espera apenas após senhas **erradas**)*
- **Arquivo e função:**
  - `crates/elzevir-sip2/src/server/mod.rs:355-365` (`check_login`)
  - `crates/elzevir-app/src/sign_in_guard.rs:18,166-178` (`FREE_FOR_PAIR = 4`, `SignInGuard::attempt`)
- **Comportamento observado:** para impedir rajadas paralelas de força bruta, `SignInGuard::attempt()` incrementa preventivamente o contador `refusals` **antes** da verificação Argon2id terminar (~230 ms) e só desfaz se `signed_in()` for chamado depois. Como `FREE_FOR_PAIR = 4`, se um gateway/multiplexador SIP2 (ou múltiplos terminais de autoatendimento atrás do mesmo IP/NAT compartilhando credencial) abrir **5 ou mais conexões ao mesmo tempo** com a **senha correta**, as conexões 5 em diante atingem o limite enquanto as 4 primeiras ainda estão calculando o Argon2id e recebem `940` (login recusado) com bloqueio de 30 segundos.
- **Como reproduzir:** abrir 10 sockets simultâneos em `127.0.0.1:<porta_sip2>` enviando `9300CNadmin|CO<senha_correta>|CPCENTRAL|` ao mesmo tempo. Resultado reproduzido ao vivo: apenas **5/10** receberam `941` (ok) e **5/10** receberam `940AY0AZFDFE` (recusado) em `0,23 s`.
- **Efeito no dia a dia:** após uma queda rápida de energia ou Wi-Fi em uma biblioteca universitária/rede com vários totens de autoatendimento ou sistemas de cancela RFID/sorteadores (ou um concentrador SIP2), metade dos equipamentos falha ao reconectar mesmo com credenciais corretas, gerando fila no autoatendimento até vencer a penalidade de 30 s.
- **Correção proposta:** separar **limite de concorrência em andamento** (ex.: fila curta ou semáforo de verificação Argon2id) do **contador de senhas erradas** em `SignInGuard`, ou só aplicar o bloqueio de 30 s depois de pelo menos 1 falha efetiva confirmada (mantendo `DEV-0054` intacto contra força bruta real!).
- **Testes necessários:** teste concorrente com 10 logins SIP2 simultâneos usando a senha correta (todos 10 devem receber `941`), acompanhado de teste com 10 senhas erradas (deve bloquear após o limite configurado).

---

#### `OP-15` — Coleta OAI-PMH aborta completamente diante de erro transitório de rede na página N
- **Gravidade:** **Baixa** · **Classificação:** **Melhoria** *(confirmado em código — inédito nas Auditorias 1–3)*
- **Arquivo e função:** `crates/elzevir-sources/src/oai/mod.rs:54-71`, `crates/elzevir-app/src/import/harvest/mod.rs`
- **Comportamento observado:** o coletor OAI-PMH já é muito bem protegido em quase tudo: respeita `HTTP 429`/`503` + `Retry-After` (até 3 tentativas, teto de 2 min), detecta laço infinito de `resumptionToken` e grava de forma atômica (sem deixar lote quebrado pela metade). Porém, se ocorrer um timeout ou queda momentânea de TCP na página 40 de um repositório grande, a função retorna erro imediato sem tentar novamente a mesma página nem guardar ponto de retomada.
- **Como reproduzir:** simular servidor OAI-PMH que entrega 5 páginas válidas com `resumptionToken` e derruba o socket na 6ª página.
- **Efeito no dia a dia:** ao coletar repositórios universitários lentos/instáveis com milhares de registros via OAI-PMH, um único soluço de rede obriga a recomeçar a coleta inteira do zero.
- **Correção proposta:** aplicar a mesma política de até 3 retentativas com backoff exponencial curto (ex.: 2 s, 5 s, 10 s) também para erros transitórios de transporte (`Timeout`, `ConnectionReset`, `Io`) na página atual antes de abortar.
- **Testes necessários:** teste com servidor HTTP mock local que derruba a conexão 1 vez na 2ª página e responde `200 OK` na tentativa seguinte, validando coleta completa.

#### Pontos fortes verificados na Área 2
- **Provedores SRU e Z39.50 instáveis (`elzevir draft-search`):** todos os 8 cenários simulados (hang 20 s, queda no meio do corpo, HTTP 500, HTTP 429, lixo HTML, Z39.50 hang, Z39.50 RST e Z39.50 lixo BER) terminaram de forma limpa em **4,06 s**, com respeito rigoroso ao timeout de 2 s e mensagens claras por servidor — além da proteção SSRF nativa (`own_network`) que bloqueia endereços privados por padrão!
- **SIP2 robusto contra malformados:** checksum errado retornou `96` (Request ACS Resend) mantendo a sessão saudável; mensagem lixo retornou `96`; quadro maior que `MAX_MESSAGE_BYTES` (8 KiB, testado com 9.000 bytes) fechou a conexão de forma limpa sem consumir memória; e `MAX_CONNECTIONS = 64` limita uso de threads.
- **OAI-PMH, SRU e `/api/v1`:** `Identify`, `ListRecords` (`oai_dc`), `BadVerb`, token inválido, `explain`, CQL malformado, `/api/v1/instances/999999` (`404 {"error":"not_found"}`), `/api/v1/does-not-exist` (`404`), `page=abc` (cai para página 1) e `page=99999` (teto seguro na página 500 com lista vazia) responderam dentro do contrato esperado.
- **MARC21 truncado/malformado:** `elzevir import --preview` sobre um arquivo com 1 registro bom + 1 truncado + 1 bom não travou nem gravou nada corrompido: reportou exatamente `record 2 (byte 205): leader declares 99 bytes but the record has 244` e exigiu revisão (`rc=1`).

---

### 2.3 Área 3 — Aquisições, patrimônio, multas e relatórios

#### `OP-09` — Exportações CSV clássicas omitem UTF-8 BOM e neutralizam fórmulas de forma incompleta
- **Gravidade:** **Média** · **Classificação:** **Defeito confirmado** *(inédito nas Auditorias 1–3)*
- **Arquivo e função:**
  - `crates/elzevir-web/src/reports.rs:657-695` (`csv`)
  - `crates/elzevir-web/src/inventory.rs:400-411` (`cell`)
  - `crates/elzevir-web/src/opac_reading_history.rs:115-154` (`csv`)
  - `crates/elzevir-app/src/label_printing/csv.rs:41-52` (`neutralize`)
  - *(Em contraste com o Estúdio de Relatórios `crates/elzevir-app/src/reports/file.rs`, que já faz BOM + `.trim_start()` + `\t`/`\r`/`\n` corretamente!)*
- **Comportamento observado:**
  1. Ao baixar `GET /equipe/relatorios?relatorio=acervo&formato=csv` (reproduzido ao vivo!), o arquivo devolvido **não tem UTF-8 BOM (`\xef\xbb\xbf`)** (`has_UTF8_BOM=False`), começando diretamente em `Classe,Conteúdo,Exemplares`. No Microsoft Excel em Windows (padrão esmagador nas bibliotecas brasileiras), abrir um `.csv` UTF-8 sem BOM com duplo clique exibe acentos quebrados (`ConteÃºdo`, `000â€“099`). O mesmo vale para o CSV de inventário e o histórico de leitura do leitor.
  2. Os CSVs clássicos e de etiquetas verificam `value.starts_with(['=', '+', '-', '@'])` **sem** `.trim_start()` e sem cobrir `\t`, `\r`, `\n` iniciais — enquanto o Estúdio de Relatórios já corrige ambos (`value.trim_start().starts_with(['=', '+', '-', '@']) || value.starts_with(['\t', '\r', '\n'])`).
- **Como reproduzir:** autenticar em `/equipe/login`, requisitar `GET /equipe/relatorios?relatorio=acervo&formato=csv` e inspecionar os 3 primeiros bytes (`b'Cla'`, sem `b'\xef\xbb\xbf'`).
- **Efeito no dia a dia:** bibliotecários que exportam relatórios ou listas de inventário e abrem no Excel do Windows veem palavras acentuadas e travessões (`000–099`) corrompidos; e valores começando com espaço + `=` (ex.: `" =1+1"`) escapam da neutralização de fórmula nos relatórios clássicos.
- **Correção proposta:** extrair um único auxiliar compartilhado de escrita CSV (reaproveitando o padrão já excelente do Estúdio de Relatórios em `crates/elzevir-app/src/reports/file.rs`) com UTF-8 BOM e neutralização completa de fórmulas, aplicando-o a `reports.rs`, `inventory.rs`, `opac_reading_history.rs` e `label_printing/csv.rs`.
- **Testes necessários:** testes unitários/HTTP verificando presença do BOM `\u{feff}`, preservação de vírgulas/aspas/acentos PT-BR e neutralização de `"=1+1"`, `" =1+1"` e `"\t=1+1"` nos 4 exportadores CSV.

---

#### `OP-12` — Regra de Tombo Único (`unique_inventory_number`) não é validada no store de Aquisições e Periódicos
- **Gravidade:** **Média** · **Classificação:** **Risco possível** *(confirmado em código; tentativa de refutação via web mostrou que a UI atual envia `None` — inédito nas Auditorias 1–3)*
- **Arquivo e função:**
  - `crates/elzevir-store/src/order_line_items/mod.rs:347-357` (`make_copy`)
  - `crates/elzevir-store/src/serial_item_making.rs:238-280` (`make_copy`)
  - `crates/elzevir-store/src/cataloging_rules.rs:23-125` (`check_inventory_number`)
  - `crates/elzevir-web/src/order_line_items.rs:124` (atualmente envia `inventory_number: None`)
- **Comportamento observado:** no SQLite, `items.barcode` possui índice `UNIQUE`, mas `items.inventory_number` tem apenas índice comum (porque a unicidade é configurável via `technical_settings.unique_inventory_number`). O catálogo valida a regra corretamente em `cataloging_rules.rs`, porém as rotinas de criação de exemplares em Aquisições (`order_line_items/mod.rs`) e Periódicos (`serial_item_making.rs`) **nunca chamam `cataloging_rules`** — e, se `quantity > 1`, ainda clonam o mesmo `fields.inventory_number` em todas as cópias criadas! Hoje o risco está dormente na interface web porque `order_line_items.rs:124` fixa `inventory_number: None`, mas qualquer tela futura, API ou teste de domínio que preencher `inventory_number` nesse comando violará silenciosamente a regra de Tombo Único.
- **Como reproduzir:** habilitar `unique_inventory_number = 1` e invocar o comando de criação de exemplares de pedido/fascículo em `elzevir-store` passando `inventory_number: Some("TOMBO-0001")` (com `quantity = 2`).
- **Efeito no dia a dia:** hoje sem impacto pela tela web atual; risco alto de regressão silenciosa (tombos patrimoniais duplicados no patrimônio público) assim que o campo de tombo for exposto no recebimento de compras ou periódicos.
- **Correção proposta:** chamar `cataloging_rules::check_inventory_number` dentro de `order_line_items/mod.rs` e `serial_item_making.rs`, e recusar `inventory_number: Some(...)` quando `quantity > 1` com `unique_inventory_number = true` (ou exigir um tombo por cópia, exatamente como já é feito para códigos de barras).
- **Testes necessários:** testes em `elzevir-store` tentando criar 1 cópia com tombo repetido e 2 cópias com o mesmo tombo em Aquisições e Periódicos sob `unique_inventory_number = true`, verificando recusa limpa.

---

#### `OP-16` — Trilha de auditoria (`audit_log`) sem trava anti-exclusão e sem registro de origem/IP em mutações
- **Gravidade:** **Baixa** · **Classificação:** **Melhoria** *(confirmado em código — inédito nas Auditorias 1–3)*
- **Arquivo e função:** `crates/elzevir-store/src/writer.rs`, `crates/elzevir-store/src/schema.rs`, `crates/elzevir-web/src/staff.rs`
- **Comportamento observado:** a trilha `audit_log` grava de forma atômica, dentro da mesma transação da escrita, quem fez (`actor`), o que fez (`kind` + JSON do comando, incluindo estornos, perdões, permissões, revelação de CPF e exportações) e quando (`created_at` UTC). Contudo: (a) não existe gatilho (`TRIGGER`) no SQLite bloqueando `DELETE FROM audit_log` (qualquer acesso acidental ou indevido ao arquivo SQLite apaga o histórico sem rastro; *observação:* `UPDATE` precisa continuar permitido de forma controlada por causa da anonimização LGPD de dados pessoais); (b) o endereço IP de origem (`origin`) só é registrado no login (`SignInRefused` e `SignedIn`, sendo `SignedIn` desligado por padrão), não nas ações financeiras sensíveis (estorno, perdão de multa, exclusão, mudança de permissão).
- **Efeito no dia a dia:** em bibliotecas públicas/universitárias sujeitas a auditoria contábil ou controladoria (estorno de caixa / perdão de multa), saber o terminal/IP de onde veio a operação e garantir imutabilidade contra `DELETE` aumenta muito a confiabilidade probatória.
- **Correção proposta:** adicionar `origin` (IP/terminal da sessão) nos metadados dos eventos sensíveis de `audit_log` (ou vincular `session_id` ao evento de login) e criar trigger `BEFORE DELETE ON audit_log` no SQLite (ou mecanismo opcional de selo/encadeamento por lote compatível com a redação LGPD).
- **Testes necessários:** teste verificando que estorno/perdão/permissão registra ator + timestamp + origem e que `DELETE` direto em `audit_log` é bloqueado pelo gatilho.

---

#### `OP-18` — Moedas sem centavos ou com 3 casas decimais na conta do leitor (`Money(i64)`)
- **Gravidade:** **Baixa** · **Classificação:** **Dúvida para mim** *(confirmado em código — inédito nas Auditorias 1–3)*
- **Arquivo e função:** `crates/elzevir-domain/src/catalog.rs:438` (`Money(i64)`), `crates/elzevir-domain/src/acquisitions/amount.rs:3-127` (`millionths`)
- **Comportamento observado:** enquanto Aquisições armazena preços em milionésimos (`decimal(28,6)`, idêntico ao Koha), a conta do leitor e as multas usam `Money(i64)` fixado em 2 casas decimais (centavos). Para BRL, USD, EUR e INR (Índia) isso é perfeito e exato; porém para bibliotecas em países de moeda sem centavos (como Chile CLP, Paraguai PYG, Japão JPY) ou 3 casas decimais (KWD/BHD/TND), 2 casas decimais fixas exigiriam atenção na exibição/conversão.
- **Recomendação:** ver Pergunta 4 na Seção 8 (manter `Money(i64)` em centavos para a 1.0 visando Brasil/Américas/Europa/Índia e documentar essa limitação de escopo).

#### Pontos fortes verificados na Área 3 *(e cruzamento com Auditorias 1–2)*
- **Cálculo de multas, perdões, descontos, estornos e aquisições:** aritmética 100% inteira (zero `f64`), quitação parcial com `account_offsets` (`CREATE`/`APPLY`), proteção contra reenvio duplo (`send_id` em pagamentos, descontos e estornos), devolução de dinheiro via sessão de caixa (`RefundTo::Patron`) ou crédito em conta (`RefundTo::Credit`), e aquisições com aritmética racional exata `i128`, recebimento parcial idempotente e cancelamento seguro.
- **Nota de cruzamento:** casos de borda pontuais em finanças já foram registrados anteriormente na Auditoria 2 (`BUG-02` clique duplo em renovar/reservar, `BUG-03`/`BUG-04` prazos de reembolso de item perdido encontrado e `BUG-10` saturação de `rule_money`) e na Auditoria 1 (`A4-01` notas internas em OAI-PMH BIBFRAME); não foram duplicados aqui.

---

### 2.4 Área 4 — Integrações de armazenamento e nuvem (backups/OpenDAL, e-mail, IA)

#### `OP-02` — Envio síncrono de e-mail SMTP trava o pool `spawn_blocking`, congela OPAC/balcão e impede `SIGTERM`
- **Gravidade:** **Crítica** · **Classificação:** **Defeito confirmado** *(inédito nas Auditorias 1–3)*
- **Arquivo e função:**
  - `crates/elzevir/src/notice_mail.rs:113-127,161-175` (`MailSettings::transport`, `MailAtOnce::send_now`)
  - `crates/elzevir-web/src/patron_recovery.rs:99,127-130` (`ask` / `send_link`)
  - `crates/elzevir-web/src/patron_registration.rs:434` (verificação de autocadastro)
  - `crates/elzevir/src/main.rs:1760` (encerramento do runtime Tokio `drop(runtime)`)
- **Comportamento observado:**
  1. Em `MailSettings::transport()`, o ramo `Security::None` usa `SmtpTransport::builder_dangerous(&self.host)` **sem chamar `.timeout(...)`** — ou seja, timeout **infinito** (espera eterna se o servidor SMTP local aceitar TCP e não responder o banner `220`). Já `Security::StartTls` e `Security::Tls` herdam o padrão de **60 segundos** da crate `lettre` (acima inclusive dos 45 s do `TimeoutStopSec` do systemd!).
  2. As rotas web de recuperação de senha (`POST /conta/senha`, aberta ao público no OPAC) e autocadastro executam `send_now()` dentro do pool compartilhado `tokio::task::spawn_blocking` (que por padrão tem apenas **4 a 16 threads** — compartilhado com todas as consultas ao SQLite e buscas no Tantivy!).
  3. Ao disparar 4 envios simultâneos contra um servidor SMTP local travado (`--blocking-threads 4`), **todas as threads `spawn_blocking` ficaram presas**: uma busca comum no OPAC (`GET /api/v1/search?q=Dom`) deu **timeout total em 4,00 s**, e o envio de `SIGTERM` para desligar o servidor **não encerrou em 6,0 s** (contra `0,215 s` no desligamento normal), exigindo `SIGKILL`.
- **Como reproduzir:** configurar `[notices.email]` com `security = "none"` apontando para um socket TCP local que aceita conexões sem responder, habilitar `[opac] password_reset = true`, iniciar `elzevir serve --blocking-threads 4`, disparar 4 requisições simultâneas `POST /conta/senha` para leitores cadastrados, testar `GET /api/v1/search?q=Dom` (congela até timeout) e enviar `SIGTERM` (processo não encerra).
- **Efeito no dia a dia:** se o servidor de e-mail da instituição/prefeitura ficar lento ou travado (problema corriqueiro em redes corporativas e universidades), **o OPAC e o balcão de empréstimos inteiros congelam para toda a biblioteca**, e reiniciar o serviço trava até o sistema matar o processo à força.
- **Correção proposta:**
  1. Definir timeout explícito e curto em **todos** os modos de `MailSettings::transport()` (inclusive `Security::None`), por exemplo **10 a 15 segundos** (configurável em `[notices.email]`, teto de 30 s).
  2. **Isolar envios de e-mail fora do pool principal `spawn_blocking`:** enfileirar e-mails de recuperação/verificação/pedidos em um canal dedicado com concorrência limitada (ex.: 2 workers próprios ou `AsyncSmtpTransport` com `tokio::time::timeout` e semáforo dedicado), para que mesmo com o SMTP 100% fora do ar o balcão e o OPAC continuem respondendo em milissegundos e o `SIGTERM` encerre em menos de 1 segundo!
- **Testes necessários:** teste de integração contra socket TCP blackhole (em `none`, `starttls` e `tls`) provando que (a) o envio falha dentro do timeout configurado, (b) 10 envios simultâneos travados **não** atrasam `GET /api/v1/search` nem empréstimos, e (c) `SIGTERM` encerra em `< 2 s`.

#### Pontos fortes verificados na Área 4
- **Privacidade da IA (`elzevir-ai` + `elzevir-app/src/assistant/`):** auditamos todos os prompts e ferramentas (`capture.rs`, `subjects.rs`, `suggestions.rs`, `instructions.txt`, `patron.rs`, `item.rs`, `renewal.rs`, `record.rs`, `report.rs`, `audit.rs`). **Nenhum dado pessoal de leitor, nota interna de exemplar nem linha de relatório é enviado a provedores externos de IA.** O cliente `elzevir-ai` também impõe timeout máximo de 2 min, `.retry(never())` (não duplica cobrança de API) e classifica claramente erros de credencial (`401` → `AiCause::Key`), limite/crédito (`429`/`402` → `AiCause::Limit`) e rede.
- **Backups e armazenamento em nuvem (OpenDAL S3/WebDAV/GDrive):** `crates/elzevir/src/object_storage/` faz envio atômico e multipart (`.parts-v1`) sem sobrescrever backup íntegro pela metade; protege tokens na memória com `Zeroizing`; e `backup_retries.rs` diferencia falhas transitórias de recusas definitivas (`RemoteDenied`, `RemoteFull`), evitando loops inúteis quando credenciais expiram ou a nuvem enche. *(Nota: a falta de alerta por e-mail quando o backup falha já foi registrada em `DAT-02` da Auditoria 3.)*

---

### 2.5 Área 5 — Observabilidade, operação e deploy

#### `OP-10` — Logs estruturados omitem a causa/categoria das falhas e não possuem limite de tamanho por arquivo
- **Gravidade:** **Média** · **Classificação:** **Defeito confirmado** *(parcialmente registrado em `DAT-06` da Auditoria 3 para `indexer.failed`; ampliado aqui para todos os eventos de falha + risco de disco cheio por falta de limite de bytes por arquivo)*
- **Arquivo e função:** `crates/elzevir/src/logging.rs:588-722` (`Event`, `init_file_logging`)
- **Comportamento observado:** os logs JSONL em `<data_dir>/logs/elzevir.YYYY-MM-DD.jsonl` têm formato limpo, rotação diária (`Rotation::DAILY`), retenção de 7 arquivos (`max_log_files(7)`) e **zero vazamento de PII ou segredos** (confirmado ao vivo na inspeção do arquivo gerado!). Porém:
  1. Quase todos os eventos de falha (`NoticesSendFailed`, `RecoveryMailFailed`, `OverdueFinesFailed`, `IndexerFailed`, `CertificateFailed`, `ClaimMailFailed`, `OrderMailFailed`, `PartnerMailFailed`) registram apenas o nome do evento sem nenhuma categoria de erro — um operador não consegue saber pelo log se o e-mail falhou por senha errada (`535`), DNS, certificado TLS expirado ou timeout.
  2. Como a rotação é apenas **diária** (`Rotation::DAILY`) sem teto de bytes por arquivo, uma falha repetida em loop dentro do mesmo dia (ex.: erro permanente no indexador ou tempestade de conexões recusadas) pode crescer indefinidamente e encher o disco antes da meia-noite.
- **Como reproduzir:** inspecionar `dados da árvore/logs/elzevir.2026-12-31.jsonl` e as variantes de `Event` em `crates/elzevir/src/logging.rs:588-722`.
- **Efeito no dia a dia:** sem técnico experiente lendo o código-fonte, descobrir por que e-mails, certificados HTTPS ou tarefas pararam de funcionar exige tentativa e erro; e um erro em loop pode lotar o disco de um servidor pequeno em horas.
- **Correção proposta:** incluir um campo `reason` / `category` seguro (enum fechado sem PII nem senhas, ex.: `auth_failed`, `tls_error`, `timeout`, `dns_error`, `disk_full`, `corrupt_index`) em todos os eventos `*Failed`; e adicionar rotação por tamanho (ex.: 20–50 MB por arquivo com teto de arquivos) além da retenção por dias, junto com limitação de taxa (rate-limit) para erros repetitivos em loop.
- **Testes necessários:** testes unitários verificando presença da categoria segura sem vazar credenciais/PII e teste de rotação/teto de tamanho em log sob emissão intensa.

---

#### `OP-13` — Atritos operacionais nos instaladores de serviço (`systemd`, `OpenRC` e Windows SCM)
- **Gravidade:** **Média** · **Classificação:** **Risco possível** *(unidade `systemd` reproduzida ao vivo via `--dry-run`; OpenRC e Windows confirmados em código — inédito nas Auditorias 1–3)*
- **Arquivo e função:**
  - `crates/elzevir/src/service/systemd.rs:45-60`
  - `crates/elzevir/src/service/openrc.rs:31`
  - `crates/elzevir/src/service/mod.rs:125-134`
  - `crates/elzevir/src/service/windows.rs:100`
- **Comportamento observado:**
  1. **`systemd` (reproduzido ao vivo em `service install --dry-run`):** gera corretamente `Restart=on-failure`, `KillSignal=SIGTERM`, `TimeoutStopSec=45s` e **escapa corretamente caminhos com espaços e acentos** (`"Biblioteca São João/dados da árvore"`). Porém aplica `ProtectSystem=strict` + `ProtectHome=true` + `ReadWritePaths` restrito **somente** a `data_dir`. Se o administrador configurar backup local para um HD externo/pasta dedicada (ex.: `/mnt/usb`, `/var/backups/elzevir`) ou um caminho de logs/config fora de `data_dir`, o systemd bloqueia a escrita com `EROFS` (Read-only file system).
  2. **`OpenRC` (Alpine/Gentoo/Devuan):** o script gerado usa `start-stop-daemon` sem `supervise-daemon`, ou seja, **não reinicia o Elzevir automaticamente se o processo cair** (diferente de `systemd` e Windows).
  3. **`Windows`:** `service/mod.rs:125-134` chama `std::fs::canonicalize()`, que no Windows devolve caminhos no formato verbatim `\\?\C:\...`, passados diretamente ao `CreateServiceW` em `windows.rs:100` (alguns cenários do Windows SCM/atalhos têm atrito com `\\?\` na linha de comando de serviço).
- **Efeito no dia a dia:** administrador Linux que configura destino de backup em disco secundário descobre só na falha que o `systemd` bloqueou a pasta; servidores Alpine/OpenRC ficam fora do ar após um crash; e no Windows o comando do serviço pode ficar com prefixo `\\?\` inesperado.
- **Correção proposta:** (a) no `systemd`, ler destinos locais de backup configurados em `elzevir.toml` e incluí-los em `ReadWritePaths` (ou documentar/oferecer flag `--extra-rw-path`); (b) no OpenRC, usar `supervisor="supervise-daemon"`; (c) no Windows, remover o prefixo verbatim `\\?\` (quando for caminho local padrão `\\?\C:\...`) antes de passar ao `CreateServiceW`.
- **Testes necessários:** testes unitários dos geradores de unidade (`systemd`, `openrc`, `windows`) validando `ReadWritePaths` extra, `supervise-daemon` e ausência de `\\?\` em caminhos normais do Windows.

---

#### `OP-14` — Endpoint `/health` usa apenas porta efêmera aleatória (`127.0.0.1:0`), dificultando monitoramento externo
- **Gravidade:** **Baixa** · **Classificação:** **Melhoria** *(reproduzido ao vivo: subiu em `http://127.0.0.1:40969/health` — inédito nas Auditorias 1–3)*
- **Arquivo e função:** `crates/elzevir/src/main.rs:1835-1856`, `crates/elzevir/src/health.rs`
- **Comportamento observado:** o endpoint `/health` é excelente por dentro (verifica banco + indexador com semáforo limitado e retorna `200`/`503` sem vazar caminhos nem dados), mas escuta exclusivamente em `127.0.0.1:0` (porta aleatória gravada em `runtime.json` para `elzevir status`). Quem coloca o Elzevir atrás de Nginx/Caddy, Docker, Kubernetes ou Uptime Kuma não tem uma URL fixa de readiness (precisa chamar `elzevir status` localmente ou sondar `/`, que não checa saúde do indexador nem do SQLite).
- **Correção proposta:** oferecer opção opcional em `[server]` (desligada por padrão, mantendo o padrão fechado) como `health_listen = "127.0.0.1:7391"` ou rota fixa `/healthz` enxuta (retornando apenas `200 ok` / `503 unavailable`, sem `pid`/`instance`/`version`).
- **Testes necessários:** teste HTTP validando resposta `200`/`503` na porta fixa quando configurada e mantendo porta efêmera quando omitida.

#### Pontos fortes verificados na Área 5
- **Desligamento limpo (sem SMTP travado):** `SIGTERM` encerrou o servidor em **`0,215 s`** com código de saída `0` e sem corrupção.
- **Caminhos com espaços e acentos em PT-BR:** `Biblioteca São João/dados da árvore` funcionou de ponta a ponta em `init`, `import`, `export`, `serve`, `status`, `diagnose` e `service install --dry-run`!
- **Recuperação de atualização interrompida:** `crates/elzevir/src/update_recovery.rs` possui journal persistente com reversão automática de binário e backup se a máquina desligar no meio de um `elzevir update`.
- **Painel `/equipe/admin/saude`:** mostra tarefas automáticas, backups, busca, índices, fila de avisos, fila de escrita, espaço em disco e desvio de relógio em linguagem acessível para quem não é de TI.

---

## 3. Tabela de Campos MARC21 / BIBFRAME que se Perdem ou Sofrem Alteração no Round-Trip

Os dados abaixo combinam o mapeamento oficial em `data/elzevir/marc-coverage.json` (**254 tags catalogadas**: `104` `read`, `84` `source_only`, `64` `not_converted`, `2` `system`), o código de exportação (`crates/elzevir-app/src/marc_mapping/export/mod.rs`) e o **teste real ao vivo** (importação → exportação sem edição → edição via `/equipe/acervo/instancia/3` → reexportação).

### 3.1 Resumo do comportamento geral

| Cenário | Comportamento real observado | Perda silenciosa? |
|---|---|---|
| **UTF-8 importado → exportado SEM edição** | **Byte a byte idêntico** (comprovado em `RICH-RT-03`: preserva `082`, `100`, `245`, `250` 1º e 2º, `264 ind2=1` e `4`, `300`, `490` 1º e 2º, `500 $3`, `505`, `520` 1º e 2º, `650`, `700`, `900`). Na importação, o Elzevir emite relatório explícito *"What stayed only in the original record"* (`DEV-0096`). | **Não** (apenas o que não entrou no modelo BIBFRAME fica invisível na tela/busca até ser suportado) |
| **MARC-8 (com diacríticos) → importado/exportado** | Convertido para UTF-8 **NFD (decomposto)** e exportado com `Leader[9]='a'` em NFD. | **Sim (`OP-01`)** — quebra 100% a busca em PT-BR e exporta UTF-8 NFD não canônico |
| **MARC-8 (ASCII + `0x1B` ESC) → importado/exportado** | Classificado erroneamente como UTF-8; mantém bytes `\x1b` brutos e exporta com `Leader[9]='a'`. | **Sim (`OP-04`)** — corrupção silenciosa do texto |
| **UTF-8 importado → EDITADO → exportado** | Campos **não editados** continuam preservados do original; campos **editados** são reescritos a partir do modelo BIBFRAME e perdem subcampos auxiliares (`left`) e parte da pontuação ISBD. | **Sim (`OP-07`)** — ver tabela detalhada abaixo |

### 3.2 Tabela detalhada por campo/tag MARC21

| Campo MARC21 | Status (`marc-coverage.json`) | Sem editar (round-trip) | Após editar o campo no Elzevir | Observação / Desvio aprovado |
|---|---|---|---|---|
| **`Leader[9]` + texto MARC-8** | Conversão na entrada | **Altera para UTF-8 NFD** (diacríticos) ou **corrompe `\x1b` como UTF-8** (escapes ASCII) | Mantém NFD / `\x1b` corrompido | **Defeitos confirmados (`OP-01`, `OP-04`)** |
| **`001` / `003`** | `read` | Preservado | Preservado (ou gera número próprio se inexistente) | Comportamento aprovado em `DEV-0084` / `DEV-0012` |
| **`020`** (ISBN) | `read`, `left: c` | **Preservado** (`$a`, `$c`, `$q`); import avisa `$c` | **Perde `$c`** (preço/condições, ex.: `R$ 59,90`) e `$q` se não reenviado | **Defeito confirmado ao vivo (`OP-07`)** |
| **`022`** (ISSN) | `read`, `left: lm` | Preservado | Perde `$l` (ISSN-L) e `$m` se identificadores editados | Risco equivalente ao `020` |
| **`040`** | `read`, `quiet: c` | Preservado | `$c` omitido silenciosamente do aviso de importação | Registrado como `quiet` em `marc-coverage.json` |
| **`050` / `080` / `082`** | `read`, `left: d3` / `x` / `mq` | **Preservado** | Se classificação editada, perde subcampos `left` (`$d`, `$3`, `$x`, `$m`, `$q`) | *(Nota: fallback de nº chamada `080`/`050` está em `A4-02` da Auditoria 1)* |
| **`100` / `110` / `111` / `700` / `710`** | `read`, `left: fgjklnptu` (e outros) | **Preservado** (incl. `$d`, `$e`) | Se contribuidores editados, subcampos `left` (título de obra ligada, idioma, versão etc.) não voltam do modelo | Autoridades vinculadas usam `$0` em vez de `$9` (`DEV-0011`, `DEV-0013`, `DEV-0014`) |
| **`245`** (Título) | `read`, `left: defghksz` | **Preservado** (`$a`, `$b`, `$c`, ISBD) | **Perde pontuação ISBD de junção (`/`) em `$a` antes de `$c`** e perde `$b` se não separado na edição | **Defeito confirmado ao vivo (`OP-07`)**; criação nova coberta parcialmente por `DEV-0098` |
| **`250`** (Edição) | `read`, `left: b3`, `occurrences: first` | **Preservado** (1ª e 2ª+ ocorrências) | 2ª+ ocorrência e `$b`/`$3` ficam só no original; editar edição substitui a 1ª | Import avisa `250 from the second one on` |
| **`260` / `264`** (Imprenta) | `read`, `left: dkl3` / `3`, `occurrences: first` (`ind2=1`) | **Preservado** (incl. `264 ind2=4` copyright) | Apenas o 1º `264 ind2=1` (ou `260`) entra no modelo; `264 ind2=4` (copyright) e demais imprentas não são editáveis no formulário padrão | Preservados no original enquanto não sobrescritos |
| **`300`** (Descrição física) | `read`, `left: dkmn3`, `occurrences: first` | **Preservado** | Apenas a 1ª ocorrência entra no modelo; subcampos `left` (`$d`, `$k`, `$m`, `$n`, `$3`) ficam no original | — |
| **`440` / `490`** (Série) | `read`, `left: lxyz3`, `occurrences: first` | **Preservado** (1ª e 2ª+ `490`) | Apenas a 1ª `490` entra no modelo; séries ligadas nativamente no Elzevir saem em **`440`** | Desvio aprovado em `DEV-0097` |
| **`500`** (Nota geral) | `read`, `left: lnxz3` | **Preservado** (incl. `$3 Capa`) | **Perde `$3`** (material especificado) e demais subcampos `left` ao editar notas | **Defeito confirmado ao vivo (`OP-07`)** |
| **`505`** (Nota de conteúdo) | `read`, `left: u` | **Preservado** | **Apagado (`[]`) se `InstanceChange::Notes` for enviado sem reenviar as notas `Contents`**; perde `$u` se editado | **Defeito confirmado ao vivo (`OP-07`)** |
| **`520` / `521`** (Resumo / Público) | `read`, `left: 3`/`b3`, `occurrences: first` | **Preservado** (incl. 2º resumo) | Apenas o 1º resumo (sem `ind1=4`) e 1º público entram no modelo | Import avisa `from the second one on` |
| **`600` / `610` / `650` / `651` / `655`** | `read`, vários `left` | **Preservado** (incl. `$x`, `$y`) | Subcampos não modelados (`left`) se perdem apenas se o assunto for reescrito | — |
| **`852`** (Localização / Holdings MARC) | **`not_converted`** | Mantido apenas como campo bruto se presente, **não cria exemplares** | Não gera exemplares nem é atualizado pelas mudanças de exemplar | Bibliotecas que usam `852` (e não `952` do Koha) precisam mapear na receita de importação |
| **`856`** (Acesso eletrônico) | `read`, 26 subcampos em `left` | Preservado | Apenas URL/texto principal entram no modelo; subcampos técnicos avançados ficam em `left` | Depósitos digitais publicados geram `856` com `--public-address` |
| **`952`** (Exemplares Koha) | `read`, `left: efju`, `quiet: lmnqrs` | **Convertido em exemplares** | Exportação reflete exemplares atuais (campos internos da equipe omitidos para outros catálogos) | Desvio aprovado em `DEV-0032` |
| **84 tags `source_only` + campos `9XX` locais (ex.: `900`)** | `source_only` / local | **Preservados** no round-trip | **Preservados** mesmo após editar outros campos (comprovado em `900` ao vivo!) | Não são buscáveis nem editáveis na ficha BIBFRAME (esperado) |

---

## 4. Resultado dos Testes ao Vivo (Busca/PT-BR, Falhas Simuladas e Recuperação)

Todos os testes abaixo foram executados contra o binário release real (`/tmp/elzevir-op-audit/target/release/elzevir`, `260 MB`), em diretório com espaços e acentos (`/tmp/elzevir-op-audit/live_run/Biblioteca São João/dados da árvore/`), sem acesso externo à internet.

### 4.1 Busca, PT-BR, Ranking, Typos, Facetas e Paginação

| Teste executado | Entrada / Condição | Resultado observado | Situação |
|---|---|---|---|
| **MARC-8 NFD (PT-BR)** | Registro MARC-8 `"História de São Paulo : ação e coração"` + assunto `"Educação pública"` | SQLite gravou `is_NFC=False`; buscas `Historia`, `História`, `Sao Paulo`, `Acao`, `Coracao`, `Educacao publica` = **0 hits** do registro; só `Paulo` (ASCII) achou | **FALHOU (`OP-01` Crítico)** |
| **MARC-8 ASCII + `ESC`** | Registro MARC-8 `"Quimica da H\x1bb2\x1bsO e CO\x1bb2\x1bs."` | SQLite gravou `\x1b` literal; exportou `Leader[9]='a'` com `\x1b` | **FALHOU (`OP-04` Alto)** |
| **PT-BR `-ção`/`-ções` (UTF-8 NFC)** | Busca `ação` vs `ações`, `coração` vs `corações`, `coleção` vs `coleções` | `ação` achou só `Ação` (1); `ações` achou só `Ações` (1); `corações` = **0**; `coleção` = **0** | **FALHOU (`OP-03` Alto)** |
| **PT-BR `-ia`/`-ias`, acento, hífen, caixa** | `história`↔`histórias`, `São Paulo`↔`sao paulo`, `pós-graduação`↔`pos graduacao`, `guarda-chuva`↔`guarda chuva` | Todos retornaram os registros exatos esperados (100%) | **PASSOU** |
| **ISBN-13 e ISBN-10** | `978-85-359-0277-8`, `9788535902778`, `8535902775` | Todos os 3 encontraram `Dom Casmurro` (1/1) | **PASSOU** |
| **Ranking título/autor vs resumo** | `Dom Casmurro` e `Machado de Assis` contra distrator que cita ambos no resumo | Título exato (`id=3`) em 1º; livros de autoria de Machado (`id=1, 3`) acima do distrator (`id=10`) | **PASSOU** |
| **Typo sem aspas** | `/search?q=dom+casmuro`, `machdo+assis`, `bibliotecnomia` | Sugeriu corretamente `dom casmurro`, `machado assis`, `biblioteconomia` | **PASSOU** |
| **Typo COM aspas** | `/search?q="dom+casmuro"` | Sugeriu `"dom casmurro` (**sem aspa de fechamento**) | **FALHOU (`OP-11` Médio)** |
| **Facetas AND / OR + `OpacHidden`** | `f=language:spa` + `f=subject:Catalogação`; `spa` + `por`; `OpacHidden=true` | AND = 50/50; OR = 54/54; `OpacHidden=true` ocultou **instantaneamente** (`2 → 1`) antes do commit Tantivy | **PASSOU** |
| **Paginação multi-segmento (`Sort::Relevance`)** | 50 livros em espanhol (2 lotes = 2 segmentos), páginas 1, 2 e 3 | Página 1 trouxe `[55..69, 20..24]` (`min=20, max=69`), embaralhando IDs entre segmentos (`interleaved=True`) | **FALHOU (`OP-06` Alto)** |

### 4.2 Falhas Simuladas de Rede, Provedores Externos, SIP2 e APIs

| Teste simulado (100% local) | Cenário simulado | Resultado observado | Situação |
|---|---|---|---|
| **SRU / Z39.50 SSRF padrão** | 8 servidores em `127.0.0.1` sem `own_network` | Todos bloqueados por segurança (`its address is inside a private network`) em `0,03 s` | **PASSOU** |
| **SRU / Z39.50 instáveis (`own_network=true`)** | 5 SRU (hang 20 s, queda no meio, HTTP 500, HTTP 429+`Retry-After`, lixo HTML) + 3 Z39.50 (hang, RST, lixo BER), timeout 2 s | Todos os 8 encerraram com diagnóstico limpo em **`4,06 s`**, zero travamento, zero panic | **PASSOU** |
| **SIP2 protocolo e malformados** | Login `93`, Status `99`, Leitor `23`, checksum errado, lixo, frame `9.000 B` (`> 8 KiB`) | Login `941`, Status `98Y`, Leitor `24`; checksum/lixo retornaram `96` e sessão seguiu viva; `9.000 B` fechou conexão limpa (`b''`) | **PASSOU** |
| **SIP2 concorrência (10 logins simultâneos)** | 10 conexões paralelas autenticando com a mesma credencial válida | Apenas **5/10** aceitas (`941`); **5/10** recusadas (`940`) em `0,23 s` por `SignInGuard` | **FALHOU (`OP-08` Médio)** |
| **OAI-PMH, SRU e `/api/v1`** | `Identify`, `ListRecords`, `BadVerb`, token inválido, CQL inválido, `404`, `page=abc`, `page=99999` | Todos responderam com códigos HTTP e XML/JSON coerentes (teto seguro na página 500) | **PASSOU** |
| **SMTP blackhole (`security="none"`)** | 4 envios simultâneos via `POST /conta/senha` com `--blocking-threads 4` contra socket TCP que não responde | **`GET /api/v1/search` travou (timeout 4,0 s)** e **`SIGTERM` não encerrou em 6,0 s** (exigiu `SIGKILL`) | **FALHOU (`OP-02` Crítico)** |

### 4.3 Operação, Caminhos com Acentos/Espaços e Recuperação Pós-Falha

| Teste operacional | Cenário | Resultado observado | Situação |
|---|---|---|---|
| **Caminho com espaços e acentos** | `Biblioteca São João/dados da árvore/` em `init`, `import`, `export`, `serve`, `status`, `diagnose`, `service install --dry-run` | Todos executaram com `rc=0`; unidade `systemd` gerou aspas válidas em `ExecStart` e `ReadWritePaths` | **PASSOU** *(com alerta `OP-13` sobre `ProtectSystem=strict` para destinos externos)* |
| **Desligamento limpo (baseline)** | `SIGTERM` durante operação normal (sem SMTP travado) | Encerrou com `exit_code=0` em **`0,215 s`**; log JSONL íntegro (34 linhas, zero PII) | **PASSOU** |
| **Índice Tantivy corrompido** | Corromper `dados da árvore/index/meta.json` e subir `elzevir serve` | Servidor recusou iniciar (`rc=1`, `Data corrupted`); sem comando `elzevir reindex` | **FALHOU (`OP-05` Alto)** |
| **Recuperação manual do índice** | Apagar `dados da árvore/index` e reiniciar `elzevir serve` | Reconstruiu automaticamente a partir do SQLite (`Dom Casmurro` = 2 hits, `status` = ready) | **PASSOU** |
| **CSV clássico (`relatorio=acervo`)** | `GET /equipe/relatorios?relatorio=acervo&formato=csv` | Retornou UTF-8 **sem BOM** (`has_UTF8_BOM=False`) | **FALHOU (`OP-09` Médio)** |

---

## 5. O Que Não Foi Verificado, e Por Quê

1. **Módulos em construção ou fora do escopo do workspace atual:**
   - **`elzevir-mobile/`** e **`desktop/` (shell Tauri):** ambos estão explicitamente excluídos de `members` no `Cargo.toml` raiz (`exclude = ["desktop", "elzevir-mobile", "fuzz", ...]`). Não foram compilados nem testados.
   - **Módulos apenas planejados / futuros** (acervo arquivístico estilo AtoM, museu, eventos, migração para Turso): não estão implementados neste commit.
2. **Sistemas operacionais reais além de Linux x86_64:**
   - A instalação real de serviço no **Windows (SCM / Microsoft Store / `.exe`)**, **macOS** e **Alpine/OpenRC** foi verificada apenas por leitura do código gerador em `crates/elzevir/src/service/`, pois este ambiente de auditoria é Ubuntu Linux 24.04 sem `systemd` ativo nem Windows.
3. **Serviços externos reais (proibidos pelo escopo da auditoria):**
   - Nenhum Koha real, servidor Z39.50/SRU/OAI-PMH externo, provedor de nuvem real (S3/Backblaze/Google Drive/WebDAV), servidor SMTP real ou API real de IA (OpenAI/Anthropic) foi acessado; a resiliência foi validada por leitura de código e servidores locais simulados.
4. **Falhas físicas de infraestrutura em tempo real:**
   - Queda física súbita de energia (corte de tomada durante fsync) e partição com 0 bytes livres em disco (`ENOSPC`) durante escrita de SQLite + Tantivy não foram simuladas a nível de kernel/bloco; os mecanismos de recuperação foram avaliados por leitura do código (`update_recovery.rs`, WAL, `effect_outbox`) e pelo teste de corrupção de `meta.json`.
   - Os testes de desempenho extremo com 500 mil títulos e backup ao vivo sob carga já foram executados na Auditoria 3 (`AUDIT_SEGURANCA.md`) e não foram repetidos aqui.
5. **Provas de interface gráfica / acessibilidade / layout:**
   - As telas HTML foram exercitadas apenas via requisições HTTP automatizadas; revisão visual, usabilidade e acessibilidade ficam para a auditoria de telas/UI.

---

## 6. Lista Curta para as Outras Auditorias

### Para a Auditoria de Código
- Unificar o serializador CSV espalhado em 4 lugares (`reports.rs`, `inventory.rs`, `opac_reading_history.rs`, `label_printing/csv.rs`) usando o mesmo núcleo seguro de `crates/elzevir-app/src/reports/file.rs` (`OP-09`).
- Garantir que `order_line_items/mod.rs` e `serial_item_making.rs` chamem `cataloging_rules` de forma centralizada ao criar exemplares, evitando duplicação da regra de validação (`OP-12`).
- Revisar `InstanceChange::Notes` para não depender de substituição total implícita de todos os tipos de nota (que apagou `505` ao enviar só nota `general` no teste HTTP de `OP-07`).

### Para a Auditoria de Segurança
- **Resiliência contra esgotamento de threads via SMTP (`OP-02`):** embora já classificado como Crítico operacional aqui, o fato de `POST /conta/senha` (endpoint público sem autenticação) disparar SMTP síncrono em `spawn_blocking` sem timeout (no modo `none`) ou com 60 s (TLS/STARTTLS) também constitui um vetor de negação de serviço (indisponibilidade do OPAC/balcão com pouquíssimas requisições simultâneas).
- **Neutralização incompleta de fórmulas CSV (`OP-09`):** os CSVs clássicos e de etiquetas não tratam espaços iniciais (`" =..."`) nem `\t`/`\r`/`\n` iniciais antes de `=`, `+`, `-`, `@`.
- **Integridade da `audit_log` (`OP-16`):** considerar proteção contra `DELETE` direto no SQLite e registro de IP/origem em mutações financeiras.

### Para a Auditoria de Telas e Interface
- **Tela de edição de registro importado (`OP-07`):** quando um registro MARC21 possui subcampos não exibidos (`020 $c`, `500 $3`) ou múltiplas ocorrências (`250`, `490`, `520`), avisar visualmente o catalogador se a edição daquele bloco puder sobrescrever detalhes do original; e oferecer separação clara de subtítulo (`$b`) no formulário de título.
- **Sugestão "Você quis dizer" (`OP-11`):** conferir renderização visual do link quando a consulta tem aspas ou filtros ativos.
- **Tela de Saúde (`/equipe/admin/saude`) e alertas (`OP-05`, `OP-10`):** exibir a categoria legível da última falha de e-mail/indexador (sem termos técnicos crípticos) e um botão/orientação simples para reconstruir índices quando houver falha no Tantivy.

---

## 7. Plano de PRs (para a Fase 2 — somente após aprovação explícita)

### A. Obrigatórios (corrigir antes da beta em bibliotecas reais)

#### PR 1 — Normalização NFC no MARC-8/Z39.50 + correção de escapes `ESC` + proteção NFD no Tantivy (`OP-01` + `OP-04`)
- **Escopo:**
  - Aplicar `.nfc()` em `crates/elzevir-marc/src/charset/marc8.rs` (e verificar `iso5426`/UNIMARC).
  - Corrigir detecção em `crates/elzevir-marc/src/charset/mod.rs`: quando `Leader[9] == ' '` e o registro contém `0x1B` (ESC), decodificar como MARC-8 em vez de classificar como UTF-8.
  - Garantir normalização NFC antes da tokenização em `crates/elzevir-search/src/schema.rs` (protegendo também contra textos NFD colados manualmente).
- **Dependências:** nenhuma (pode ser o 1º PR; coordenar versão do schema Tantivy com o PR 3 se ambos mexerem em `schema.rs`).
- **Testes:** testes de regressão com MARC-8 PT-BR (`História`, `São Paulo`, `ação`, `coração`, `Educação pública`), MARC-8 ASCII+ESC (`H₂O`, grego) e busca direta de strings NFD no Tantivy.
- **Riscos:** muito baixo; registros MARC-8 já importados em bancos antigos só se beneficiam após reindexação (e limpeza opcional NFC na leitura/migração).
- **Como desfazer:** `git revert` simples (sem mudança no schema do SQLite; mudança no schema do Tantivy apenas dispara recriação automática do índice derivado).

#### PR 2 — Timeout obrigatório no SMTP + isolamento fora do pool `spawn_blocking` (`OP-02`)
- **Escopo:**
  - Configurar `.timeout(Some(Duration::from_secs(15)))` (configurável em `[notices.email]`, teto 30 s) em **todos** os ramos de `MailSettings::transport()` (incluindo `Security::None`).
  - Tirar `send_now()` (recuperação de senha, verificação de cadastro e e-mails de fornecedores/parceiros) do pool compartilhado `spawn_blocking`, usando executor/semáforo isolado e cancelável no shutdown (`SIGTERM`), com degradação graciosa imediata para OPAC e balcão.
- **Dependências:** nenhuma.
- **Testes:** teste de integração contra socket TCP blackhole local comprovando timeout <= 15 s, OPAC/balcão respondendo normalmente durante 10 envios travados e `SIGTERM` encerrando em `< 2 s`.
- **Riscos:** baixo; servidores SMTP corporativos absurdamente lentos (> 15 s para responder banner) podem precisar aumentar o timeout via configuração.
- **Como desfazer:** `git revert` simples (sem mudança em banco nem índice).

#### PR 3 — Correção do stemmer PT-BR para `-ção`/`-ções` no Tantivy (`OP-03`)
- **Escopo:** ajustar a cadeia do analisador `"pt"` em `crates/elzevir-search/src/schema.rs` para que `ação`, `ações`, `acao` e `acoes` (e todos os pares `-ção`/`-ções`) gerem o mesmo token indexado, incrementando o identificador/schema do índice para reconstrução automática limpa.
- **Dependências:** preferencialmente logo após (ou junto com) a mudança de `schema.rs` do PR 1 para evitar duas reconstruções de índice seguidas.
- **Testes:** suíte de pares PT-BR (`ação`/`ações`/`acao`/`acoes`, `coração`/`corações`, `coleção`/`coleções`, `informação`/`informações`, `educação`/`educações`, `história`/`histórias`, `nação`/`nações`, `pós-graduação`, `guarda-chuva`).
- **Riscos:** médio-baixo — **muda o formato do índice Tantivy**, disparando reconstrução automática única na primeira inicialização após a atualização (em bases de 500k registros leva alguns minutos em segundo plano; não altera o SQLite).
- **Como desfazer:** `git revert` do PR; na reinicialização seguinte o Tantivy detecta o schema anterior e reconstrói automaticamente a partir do SQLite.

#### PR 4 — Recuperação automática de índice Tantivy corrompido + comando `elzevir reindex` (`OP-05`)
- **Escopo:**
  - Tratar `DataCorruption` / erro de abertura nos 6 índices derivados em `crates/elzevir/src/main.rs` e `crates/elzevir-search/src/lib.rs` (registrar evento de log claro, limpar o diretório corrompido e recriar vazio para reconstrução imediata a partir do SQLite).
  - Adicionar subcomando `elzevir reindex --data-dir <pasta>` (alinhado com `docs/architecture/04-decisions.md:108`).
- **Dependências:** nenhuma.
- **Testes:** testes corrompendo `meta.json` e arquivos de segmento em `index/` e nos demais índices, validando boot limpo + reconstrução completa + CLI `elzevir reindex`.
- **Riscos:** baixo; garantir que só apaga arquivos dentro do subdiretório de índice conhecido (nunca toca `elzevir.db` nem `repository/`).
- **Como desfazer:** `git revert` simples.

#### PR 5 — Desempate determinístico global em `Sort::Relevance` (`OP-06`)
- **Escopo:** substituir `TopDocs::order_by_score()` simples em `crates/elzevir-search/src/lib.rs` por ordenação com desempate global determinístico `(score DESC, instance_id ASC)` usando o fast field `instance`.
- **Dependências:** nenhuma.
- **Testes:** teste multi-segmento com 50+ registros empatados (incluindo `AllQuery` por faceta e edições intermediárias), garantindo ordem global monotônica e zero embaralhamento/duplicação entre páginas.
- **Riscos:** baixo (custo de CPU insignificante; não muda formato do índice nem do banco).
- **Como desfazer:** `git revert` simples.

#### PR 6 — Preservação de ISBD (`245`) e subcampos `left` (`020`, `500`) na edição de registros MARC21 (`OP-07`)
- **Escopo:**
  - Ajustar `write_245` em `crates/elzevir-app/src/marc_mapping/export/mod.rs` para manter/reaplicar o separador ISBD (` /` ou ` :`) antes de `$c`/`$b` preservados quando `$a` é editado.
  - Preservar subcampos `left` (`020 $c`, `500 $3`) quando identificadores/notas correspondentes forem atualizados.
  - Garantir salvaguarda na rota de edição para evitar exclusão acidental de notas de outro tipo (`505`) quando não enviadas.
- **Dependências:** confirmar decisão do Paulo na Pergunta 2 da Seção 8 sobre o nível de fidelidade desejado para ISBD/subcampos em edição.
- **Testes:** testes de round-trip pós-edição cobrindo `245` (`$a/$b/$c`), `020` (`$a/$c/$q`), `500` (`$3/$a`) e `505`.
- **Riscos:** baixo-médio (toca regras delicadas de sobreposição MARC; requer cuidado para não violar os testes existentes em `marc_round_trip.rs` e `DEV-0098`).
- **Como desfazer:** `git revert` simples (os registros originais permanecem intactos em `source_records`).

---

### B. Importantes (recomendados logo após os obrigatórios)

#### PR 7 — Corrigir falso bloqueio `940` em logins SIP2 simultâneos válidos (`OP-08`)
- **Escopo:** separar concorrência em andamento de falhas reais em `SignInGuard` (`crates/elzevir-app/src/sign_in_guard.rs`) para não bloquear 5+ terminais/sessões SIP2 reconectando ao mesmo tempo com a senha correta, mantendo a proteção `DEV-0054` contra senhas erradas.
- **Dependências:** nenhuma.
- **Testes:** 10 logins SIP2 simultâneos válidos (10/10 `941`) + rajada de senhas erradas (bloqueio mantido).
- **Riscos:** baixo (atenção para não enfraquecer proteção anti-força-bruta).
- **Como desfazer:** `git revert` simples.

#### PR 8 — Padronizar todos os CSVs com UTF-8 BOM e neutralização completa de fórmulas (`OP-09`)
- **Escopo:** reutilizar o gerador CSV seguro de `crates/elzevir-app/src/reports/file.rs` em `reports.rs`, `inventory.rs`, `opac_reading_history.rs` e `label_printing/csv.rs`.
- **Dependências:** nenhuma.
- **Testes:** verificação de BOM `\u{feff}`, acentos PT-BR e neutralização de `"=..."`, `" =..."`, `"\t=..."` nos 4 endpoints/exportadores.
- **Riscos:** muito baixo (verificar apenas se algum script/teste existente lê CSV sem esperar BOM).
- **Como desfazer:** `git revert` simples.

#### PR 9 — Categoria de erro nos logs JSONL + limite de tamanho por arquivo (`OP-10`)
- **Escopo:** adicionar campo `reason` (enum seguro sem PII/segredos) em todos os eventos `*Failed` de `crates/elzevir/src/logging.rs`, acrescentar teto de bytes por arquivo (ex.: 25 MB) + rate-limit de erros em loop.
- **Dependências:** coordenar com `DAT-06` da Auditoria 3 para não fazer trabalho em dobro.
- **Testes:** testes de serialização de logs sem PII + teste de rotação por tamanho.
- **Riscos:** baixo.
- **Como desfazer:** `git revert` simples.

#### PR 10 — Corrigir "Você quis dizer" com aspas + prioridade distância 1 vs 2 (`OP-11`)
- **Escopo:** preservar pontuação envolvente (`"`) em `elzevir-app/src/spelling.rs`, ordenar candidatos em `nearest_word()` por `(distância ASC, doc_freq DESC)` e calcular `edits` após normalização em `approximate()`.
- **Dependências:** nenhuma.
- **Testes:** `"dom casmuro"` → `"dom casmurro"`; candidato distância 1 (freq=1) vencendo candidato distância 2 (freq=10).
- **Riscos:** muito baixo.
- **Como desfazer:** `git revert` simples.

#### PR 11 — Aplicar `cataloging_rules` (Tombo Único) em Aquisições e Periódicos (`OP-12`)
- **Escopo:** validar `unique_inventory_number` em `order_line_items/mod.rs` e `serial_item_making.rs` e impedir clonagem do mesmo tombo em `quantity > 1`.
- **Dependências:** nenhuma.
- **Testes:** testes de store para compra/recebimento e fascículo com tombo duplicado sob `unique_inventory_number = true`.
- **Riscos:** muito baixo.
- **Como desfazer:** `git revert` simples.

#### PR 12 — Ajustes nos serviços `systemd`, `OpenRC` e Windows SCM (`OP-13`)
- **Escopo:** incluir destinos locais de backup em `ReadWritePaths` do `systemd`, usar `supervise-daemon` no `OpenRC` e normalizar prefixo `\\?\` no Windows SCM.
- **Dependências:** nenhuma.
- **Testes:** testes unitários dos templates de serviço para Linux (`systemd`/`OpenRC`) e Windows.
- **Riscos:** baixo.
- **Como desfazer:** `git revert` simples.

---

### C. Opcionais (melhorias de qualidade de vida e operação avançada)

#### PR 13 — Porta fixa opcional para `/health` (`OP-14`) + retentativa de rede no coletor OAI-PMH (`OP-15`)
- **Escopo:** permitir configurar `health_listen` (ou `/healthz` enxuto) para proxies/Docker/Kubernetes; adicionar até 3 retentativas com backoff para erros transitórios de rede na paginação OAI-PMH.
- **Dependências:** nenhuma.
- **Testes:** teste HTTP da sonda fixa + teste OAI-PMH simulando queda de conexão na página 2.
- **Riscos:** muito baixo.
- **Como desfazer:** `git revert` simples.

#### PR 14 — Hardening da `audit_log` (trigger anti-`DELETE` + origem/IP) (`OP-16`) + deduplicação de família no scroll da equipe (`OP-17`)
- **Escopo:** adicionar `BEFORE DELETE` trigger na `audit_log` (preservando `UPDATE` da anonimização LGPD), incluir origem/IP em mutações sensíveis e corrigir repetição de família multi-edição entre páginas em `listing.rs`.
- **Dependências:** **atenção:** adicionar trigger no SQLite exige migração de esquema (não se desfaz apenas revertendo o PR; requer migração reversa se quiser remover).
- **Testes:** testes de store para bloqueio de `DELETE` + redação LGPD funcionando + teste de paginação multi-edição em `listing.rs`.
- **Riscos:** baixo-médio (por envolver migração SQLite).
- **Como desfazer:** `listing.rs` via `git revert`; trigger SQLite exige `DROP TRIGGER` em migração posterior.

---

## 8. Perguntas para o Paulo (com recomendações)

1. **Reconstrução automática do índice Tantivy corrompido (`OP-05`):** quando `elzevir serve` encontrar um arquivo de índice Tantivy corrompido na inicialização, você prefere que ele **reconstrua automaticamente** na hora (logando um aviso) ou que **pare com mensagem orientando rodar `elzevir reindex`**?
   - **Minha recomendação:** **reconstrução automática no boot + comando `elzevir reindex` disponível**. Como os índices são 100% derivados do SQLite (zero perda de dados) e o Elzevir mira bibliotecas sem técnico de TI, auto-recuperação evita deixar o balcão parado depois de uma queda de energia.

2. **Fidelidade de subcampos auxiliares e ISBD ao editar registros MARC21 importados (`OP-07`):** ao editar título (`245`), ISBN (`020`) ou notas (`500`) de um registro que veio em MARC21, você quer que o Elzevir tente **preservar ao máximo os subcampos auxiliares (`020 $c`, `500 $3`) e a pontuação ISBD (`/`, `:`)** na exportação de volta, ou prefere que a exportação reflita estritamente o modelo BIBFRAME (assumindo que quem editou no Elzevir passou a manter o registro em BIBFRAME)?
   - **Minha recomendação:** **preservar pontuação ISBD de junção em `245`, preservar `020 $c` / `500 $3` quando o item continuar igual, e corrigir a proteção de `505`**. O custo de código é pequeno e evita reclamações de bibliotecários acostumados à troca de registros MARC21 com outras redes.

3. **Unificação PT-BR `-ção`/`-ções` no Tantivy (`OP-03`):** o PR 3 altera o analisador de busca do Tantivy, o que dispara uma reconstrução automática única dos índices ao atualizar (sem tocar no SQLite). Você aprova fazer a mudança do analisador junto com o PR 1 (normalização NFC) para causar uma única reindexação?
   - **Minha recomendação:** **sim, agrupar a alteração do analisador em `schema.rs` (NFC + `-ção`/`-ções`) para exigir apenas uma reconstrução do índice.**

4. **Moedas sem centavos / 3 casas decimais na conta do leitor (`OP-18`):** você pretende suportar já na 1.0 países com moeda sem centavos (como Chile/Paraguai/Japão) ou 3 casas decimais, ou manter `Money(i64)` fixo em 2 casas decimais (perfeito para Brasil BRL, EUA USD, Europa EUR e Índia INR)?
   - **Minha recomendação:** **manter 2 casas decimais fixas para a 1.0** e apenas documentar essa premissa claramente; mudar `Money` agora geraria risco desnecessário em toda a circulação e caixa.

5. **Endpoint `/health` em porta fixa (`OP-14`):** você quer manter `/health` apenas na porta aleatória local (`127.0.0.1:0`) ou adicionar uma configuração opcional `[server] health_listen` para quem rodar o Elzevir em Docker, Kubernetes ou atrás de Nginx/Caddy?
   - **Minha recomendação:** **adicionar `[server] health_listen` opcional (desligado por padrão)** — não abre nenhuma porta extra na instalação de fábrica e facilita muito o deploy em servidores/consórcios.

6. **Aprovação para a Fase 2:** quais PRs do plano da Seção 7 você aprova que eu comece a preparar (lembrando que seguirei rigorosamente 1 PR por vez, mostrando a mudança exata antes de abrir cada PR)?
   - **Minha recomendação:** aprovar primeiro os **6 PRs Obrigatórios (PR 1 a PR 6)** na ordem listada, começando pelo **PR 1 (`OP-01` + `OP-04`, MARC-8 NFD/ESC)** e **PR 2 (`OP-02`, timeout + isolamento de SMTP)**.
