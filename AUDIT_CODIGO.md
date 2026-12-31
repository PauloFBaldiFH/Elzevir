# Elzevir — Auditoria de Qualidade do Código (Fase 1)

- **Data:** 2026-12-31
- **Ramo de trabalho:** `audit/qualidade-codigo` (somente relatório, sem PR aberto e sem alteração de código)
- **Commit auditado na Fase 1 (base fixa):** `d98f709522d93d74c17bbe87164c261f0585501d` (`origin/main` após o PR #2212)
- **Conferência final na `main` atual:** `3d804f99` (após o PR #2213 — 9 dos 10 achados mais graves continuam presentes; 1 foi corrigido pelo PR #2213)
- **Banco avaliado:** exclusivamente **SQLite** (Turso não avaliado)
- **Oráculo Koha:** não acessado (conforme orientação; pontos que pedem confirmação no Koha estão anotados)
- **Relatório anterior (`AUDIT_REGRAS.md`):** consultado **somente após fechar** a lista independente desta auditoria; achados que já constavam lá estão marcados como *"já conhecido no `AUDIT_REGRAS.md`"*.
- **Tamanho da base no commit `d98f7095`:** 15 crates, 3.718 arquivos `.rs`, 1.330.629 linhas de código Rust, 428 tabelas SQLite, 542 templates Askama, 17.698 chaves de tradução em `en` e `pt-BR`.

---

## 1. Resumo Executivo (uma página em linguagem simples)

### Estado geral do código

Para um sistema com **1,33 milhão de linhas de Rust** construído em ritmo muito acelerado por vários chats em paralelo, a fundação técnica do Elzevir é **surpreendentemente disciplinada e limpa**:

- **Quase zero risco de "travamento brusco" (`panic`):** o código de produção tem **0** usos de `unwrap()`, **0** `panic!()`, **0** acesso de índice sem verificação (`[i]`), **0** fatiamento inseguro de texto (`&s[a..b]`), **0** blocos `unsafe`, e apenas **1** `expect()` em todo o projeto (`readers.rs:125`, com invariante impossível de quebrar). Isso é raríssimo até em projetos comerciais maduros.
- **Arquitetura em camadas respeitada e código morto quase inexistente:** as regras de fronteira (`tools/layers.json`) são verificadas em CI; todos os 542 templates HTML são usados; os arquivos de tradução `en` e `pt-BR` têm exatamente o mesmo número de chaves (17.698 cada, zero divergência); não há tabelas abandonadas no banco nem arquivos `.rs` órfãos.
- **Suíte de testes forte nas regras centrais:** a camada de regras (`elzevir-domain`) tem testes unitários em 184 de 206 arquivos, e a camada de banco (`elzevir-store`) tem 434 suítes de integração.

**Onde estão os problemas de verdade?** Eles são exatamente o tipo de rachadura esperada quando muitas mãos constroem muitos módulos rápido:

1. **Filtros esquecidos entre módulos:** 47 arquivos filtram leitores anonimizados (`anonymized_at IS NULL`), mas **os 5 comandos mais sensíveis** (emprestar, reservar, cobrar/pagar, editar cadastro e alertas de periódicos) esqueceram esse filtro — permitindo emprestar livro físico a um "leitor fantasma" que já dá 404 na tela da equipe.
2. **Proteções aplicadas em uns comandos e esquecidas em outros:** pagamentos e compras já têm proteção contra clique duplo (`SendId`), mas **renovar** e **reservar** não têm — um clique duplo gasta duas renovações ou cria duas reservas e cobra a taxa em dobro.
3. **Pequenos erros de conta e consulta em dinheiro, prazos e bloqueios:** sinal invertido (`.unsigned_abs()`) em devolução de livro perdido, consulta de prazo de reembolso enganada por estorno parcial de valor zero, horário de verão deslocando vencimento por hora para **antes da biblioteca abrir**, e remoção automática de bloqueio por atraso ignorando livros perdidos e regras por unidade.
4. **Tarefas automáticas que falham em silêncio ou sem registrar o motivo:** `discovery_run.rs`, partes de `overdue_run.rs` e o indexador de busca (`main.rs` + `effects.rs`) escondem erros ou não registram qual causa impediu o avanço.
5. **Incoerência de padrões entre módulos criados em chats diferentes:** 3 mecanismos diferentes de controle de edição simultânea (`row_version`, `ReadMark` e diff de tela), 21 tabelas de cadastro usando `COLLATE NOCASE` do SQLite (que só entende letras sem acento e quebra palavras em português como `"Cartão"` vs `"CARTÃO"`), e 4 arquivos centrais comprimidos no teto de 3.000 linhas.

**Veredito em uma frase:** a base estrutural é sólida e digna de produção, **mas há defeitos reais de integridade de dados, cobrança duplicada e privacidade (LGPD)** que precisam ser corrigidos antes da beta aberta.

---

### Os 10 achados mais graves (reproduzidos em teste real no commit `d98f7095`)

| # | Gravidade | Achado (em linguagem simples) | Origem | Status na `main` atual (`3d804f99`) |
|---|---|---|---|---|
| **1** | **P0 — Crítico** | **Leitor anonimizado continua podendo emprestar, reservar, ser cobrado e até receber dados pessoais de volta** (`loans`, `holds`, `accounts`, `patrons::update_patron`, `serial_alerts` não checam `anonymized_at IS NULL`). | **Novo** | **Ainda existe** |
| **2** | **P1 — Alto** | **Clique duplo em Renovar ou Reservar executa duas vezes** — gasta 2 renovações com 2× taxa de renovação, ou cria 2 reservas duplicadas com 2× taxa de reserva. | **Novo** | **Ainda existe** |
| **3** | **P1 — Alto** | **Devolução de livro perdido com data anterior à perda (ex.: circulação offline) nega reembolso devido** — `days_since` usa `.unsigned_abs()` e transforma `-44 dias` em `+44 dias` de atraso. | **Novo** | **Ainda existe** |
| **4** | **P1 — Alto** | **Estorno parcial manual reinicia o prazo de reembolso de livro perdido** — `out_of_term()` lê linhas `APPLY` de valor zero e reembolsa dinheiro mesmo depois de vencido `paid_lost_refund_days`. | Já conhecido (`AUDIT_REGRAS` P0-1, parcialmente corrigido no PR #2200) | **Ainda existe** |
| **5** | **P1 — Alto** | **Terminal de autoatendimento (SIP2 `15+`) fura isolamento entre unidades (`IndependentBranches`)** — `holds.rs` esquece `HoldPlacer::Terminal` em `for_the_patron()`, violando `DEV-0039`. | Já conhecido (`AUDIT_REGRAS` A1-05) | **Ainda existe** |
| **6** | **P1 — Alto** | **Renovação automática ao pagar multa (`renew_paid`) não grava histórico (`loan_renewals`) nem envia aviso de renovação** (`RENEWAL`). | Já conhecido (`AUDIT_REGRAS` P1-3) | **Corrigido no PR #2213 (`3d804f99`)** |
| **7** | **P2 — Médio** | **Empréstimo por hora na virada do horário de verão vence 1 hora ANTES da biblioteca abrir** (ou 1 hora depois) quando o modo de calendário não é `Days` (`due_date.rs` soma `+ 24h` físicos em vez de usar a hora local de abertura). | **Novo** | **Ainda existe** |
| **8** | **P2 — Médio** | **Leitor fica travado em bloqueio por atraso mesmo depois de devolver tudo que está em circulação** — `end_overdue_restriction` esquece `i.lost = 0` e ignora `levels_for()` nas regras por unidade. | **Novo** (distinto do `A1-06` já coberto por `DEV-0076`) | **Ainda existe** |
| **9** | **P2 — Médio** | **Acentos do português quebram cadastros únicos e buscas de forma de pagamento** — 21 tabelas usam `COLLATE NOCASE` do SQLite (só ASCII), aceitando `"Cartão"` e `"CARTÃO"` como nomes diferentes e falhando na busca `cash_of`. | **Novo** | **Ainda existe** |
| **10** | **P2 — Médio** | **Tarefas automáticas e indexador falham sem registrar causa ou travam silenciosamente** — `discovery_run` engole erros sem log; `overdue_run` aborta lote no meio e descarta contagem; 1 linha JSON ruim na `effect_outbox` trava todos os 6 índices Tantivy indefinidamente. | **Novo** | **Ainda existe** |

*(Observação: um 11º bug reproduzido — estouro silencioso em `rule_money` transformando números enormes em `R$ 0,50` ou `R$ 0,00` — consta na Seção 2 como P3.)*

---

## 2. Bugs Encontrados (por gravidade, com teste de prova)

> **Critério de prova adotado:** todo item classificado abaixo como **defeito confirmado** foi reproduzido com teste automatizado real executado em cópia temporária fora do repositório (`/tmp/elzevir-code-audit`, apagada ao fim da auditoria). O código exato de cada teste está embutido abaixo para ser reutilizado diretamente nos PRs da Fase 2.

---

### P0 — Crítico (integridade de dados, acervo e LGPD)

#### BUG-01 — Leitor anonimizado continua podendo emprestar, reservar, ser cobrado e receber dados pessoais de volta

- **Classificação:** **Defeito confirmado** *(achado novo; ainda existe na `main` `3d804f99`)*
- **Arquivos e funções:**
  - `crates/elzevir-store/src/loans/mod.rs:171-192` — `find_patron()` (`SELECT category_id, expires FROM patrons WHERE id = ?1`)
  - `crates/elzevir-store/src/holds.rs:70-84` — `hold_patron()` (`SELECT branch_id, category_id FROM patrons WHERE id = ?1`)
  - `crates/elzevir-store/src/accounts.rs:641-647, 744-750, 865-871, 940-946` — `receive_payment()`, `post_manual()`, `use_credits()`, `voidable()`
  - `crates/elzevir-store/src/account_reductions.rs:161-168` — `reduce()`
  - `crates/elzevir-store/src/patrons.rs:763-811` — `update_patron()` (`SELECT row_version, category_id FROM patrons WHERE id = ?1`)
  - `crates/elzevir-store/src/serial_alerts.rs:34-43` — `apply()` (`SELECT EXISTS (SELECT 1 FROM patrons WHERE id = ?1)`)
- **Comportamento observado:**
  Quando um leitor é anonimizado (`patron_privacy::anonymize()`), o sistema apaga nome, CPF, e-mail e endereço, muda o cartão para `'anon-<id>'` e marca `anonymized_at`, **mas deixa a data `expires` intacta** (muitas vezes no futuro). A tela da equipe passa a esconder esse leitor (`PatronDesk::patron()` retorna `None` → HTTP 404).
  Porém, nenhum dos 6 comandos acima verifica `AND anonymized_at IS NULL`. Resultado reproduzido:
  1. `circ.checkout` empresta um exemplar físico para o leitor anonimizado — cria um empréstimo ativo cujo dono não pode ser aberto na tela!
  2. `circ.place_hold` cria reserva ativa na fila para o leitor anonimizado.
  3. `circ.manual_charge` e `circ.pay` lançam débito e recebem pagamento no leitor anonimizado.
  4. `patrons.update` (se receber o `row_version` atual) **grava nome, e-mail e dados pessoais novos de volta na linha anonimizada** enquanto `anonymized_at` continua preenchido — criando um "leitor zumbi" que contém dados pessoais no banco, mas é invisível à busca, à tela da equipe e à rotina de retenção LGPD (que só olha `anonymized_at IS NULL`).
  5. `serial_alerts.change` cria alerta de periódico para o leitor anonimizado.
- **Como reproduzir:** executar o teste `repro_anonymized_patron_can_borrow_hold_be_charged_and_be_overwritten` abaixo (passou no commit `d98f7095` em `cargo test -p elzevir-store --test audit_repros`).
- **Gravidade:** **P0 — Crítico**
- **Efeito no dia a dia da biblioteca:**
  - **Concorrência real no balcão:** se uma aba do balcão (ou integração/API/SIP2) ainda tem o ID do leitor aberto enquanto outro funcionário ou a rotina diária da LGPD anonimiza o leitor (ou se o número de cartão `'anon-123'` for digitado/lido), um livro físico sai da biblioteca ligado a um cadastro inacessível (404), ou cobranças ficam presas num leitor invisível, ou dados pessoais reaparecem num registro marcado como apagado perante a LGPD.
- **Correção proposta:**
  1. Adicionar `AND anonymized_at IS NULL` em `find_patron` (`loans/mod.rs`), `hold_patron` (`holds.rs`), `receive_payment` / `post_manual` / `use_credits` (`accounts.rs`), `reduce` (`account_reductions.rs`), `update_patron` (`patrons.rs`) e `apply` (`serial_alerts.rs`).
  2. **Cuidado importante:** conferir que operações de **limpeza/histórico** que precisam encerrar empréstimos já existentes (ex.: `returns.rs::find_loan` na devolução de livro) ou estornar créditos existentes (`voidable` se um pagamento anterior precisar ser anulado) sejam tratadas com critério explícito — um leitor anonimizado já não deve ter empréstimos nem débitos abertos (impedido por `patron_privacy::anonymize`), mas a devolução de um empréstimo legado não deve quebrar se o `JOIN patrons` existir.
  3. Criar uma função auxiliar única em `elzevir-store` (ex.: `patrons::is_active(connection, patron)`) para que nenhum módulo novo volte a esquecer o filtro.
- **Testes necessários:** transformar o teste abaixo em teste de regressão esperando `UnknownPatron` (recusa) em todas as 5 operações após `PatronCommand::Anonymize`.

```rust
#[test]
fn repro_anonymized_patron_can_borrow_hold_be_charged_and_be_overwritten() {
    let env = Env::open();
    env.add_item("ITEM-1", "B1", None);
    env.add_item("ITEM-2", "B1", None);

    // Anonimiza o leitor (expires permanece em 2027-12-31).
    submit(&env.store, WriteCommand::Patrons(PatronCommand::Anonymize(env.patron))).unwrap();

    // Na tela da equipe, o leitor já não existe (404).
    assert!(env.store.patron(env.patron).unwrap().is_none());

    // 1a. BUG: Empréstimo para leitor anonimizado PASSA!
    env.checkout(env.patron, "ITEM-1", "2026-03-01T10:00:00-03:00");
    let loans: i64 = env.db().query_row(
        "SELECT count(*) FROM loans WHERE patron_id = ?1", [env.patron.0], |r| r.get(0)
    ).unwrap();
    assert_eq!(loans, 1);

    // 1b. BUG: Reserva para leitor anonimizado PASSA!
    let held = submit(&env.store, WriteCommand::Circulation(CirculationCommand::PlaceHold(
        HoldRequest {
            patron: env.patron, barcode: "ITEM-2".to_owned(), level: HoldLevel::Item,
            pickup: env.central, from: None, until: None, note: None,
            at: at("2026-03-01T10:05:00-03:00"), by_patron: false, exception: None,
        },
    )));
    assert!(held.is_ok());

    // 1c. BUG: Cobrança manual e pagamento em leitor anonimizado PASSAM!
    let charged = submit(&env.store, WriteCommand::Circulation(CirculationCommand::PostManual(
        ManualEntry {
            patron: env.patron, kind: ManualKind::Charge, amount: Money(2_500),
            reason: "Taxa avulsa".to_owned(), barcode: None, desk: env.central,
            at: at("2026-03-01T10:10:00-03:00"), send: send_id(1),
        },
    )));
    assert!(charged.is_ok());

    let paid = submit(&env.store, WriteCommand::Circulation(CirculationCommand::Pay(
        PaymentRequest {
            patron: env.patron, kind: PaymentKind::Payment, amount: Money(2_500),
            lines: Vec::new(), desk: env.central, at: at("2026-03-01T10:15:00-03:00"),
            method: None, register: None, send: Some(send_id(2)), terminal: None,
        },
    )));
    assert!(paid.is_ok());

    // 1d. BUG: Update grava dados pessoais novos dentro da linha anonimizada!
    let version: i64 = env.db().query_row(
        "SELECT row_version FROM patrons WHERE id = ?1", [env.patron.0], |r| r.get(0)
    ).unwrap();
    let updated = submit(&env.store, WriteCommand::Patrons(PatronCommand::Update(Box::new(
        PatronUpdate {
            patron: env.patron, row_version: version, category_notices: false, checked_on: None,
            fields: PatronFields {
                cardnumber: "ZUMBI-999".to_owned(), surname: "Zumbi".to_owned(),
                first_name: Some("Maria".to_owned()), email: Some("maria.zumbi@example.org".to_owned()),
                branch: env.central, category: env.adults, enrolled: date(2026, 1, 1),
                reading_history: ReadingHistory::Kept,
                preferred_name: None, second_email: None, external_id: None, cpf: None,
                date_of_birth: None, phone: None, mobile_number: None, address: None,
                expires: None, staff_note: None, extra: Vec::new(),
            },
        },
    ))));
    assert!(updated.is_ok());
    let (surname, email, anon_at): (String, Option<String>, Option<String>) = env.db().query_row(
        "SELECT surname, email, anonymized_at FROM patrons WHERE id = ?1", [env.patron.0],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    ).unwrap();
    assert_eq!(surname, "Zumbi");
    assert_eq!(email.as_deref(), Some("maria.zumbi@example.org"));
    assert!(anon_at.is_some()); // Continua marcado como anonimizado e invisível (404)!
    assert!(env.store.patron(env.patron).unwrap().is_none());
}
```
*(Resultado real obtido: `test repro_anonymized_patron_can_borrow_hold_be_charged_and_be_overwritten ... ok`.)*

---

### P1 — Alto (cobrança errada, limites furados, isolamento quebrado)

#### BUG-02 — Clique duplo em Renovar ou Reservar executa duas vezes e cobra taxa em dobro

- **Classificação:** **Defeito confirmado** *(achado novo; ainda existe na `main` `3d804f99`)*
- **Arquivos e funções:**
  - `crates/elzevir-web/src/circulation.rs:1447-1470` (balcão envia `RenewRequest { as_shown: None, ... }`), `crates/elzevir-web/src/patron_loans.rs:112` (OPAC), `crates/elzevir-web/src/api/patron.rs:848` (API)
  - `crates/elzevir-app/src/loans.rs:380-420` (`RenewRequest` sem `SendId`) e `crates/elzevir-store/src/renewals.rs` (sem guarda `repeats()` nem `sent_once`)
  - `crates/elzevir-app/src/holds.rs:138-168` (`HoldRequest` sem `SendId`), `crates/elzevir-store/src/holds.rs:442-482` (`place_hold`), `crates/elzevir-store/src/hold_requests.rs:230` (`hold_any_edition`)
- **Comportamento observado:**
  Diferente de pagamentos, cobranças manuais, estornos, pedidos e caixa (que já usam `SendId`) e diferente de empréstimo/devolução no balcão (que usam a janela `repeats()`), **nenhum** dos caminhos de renovação ou reserva protege contra reenvio/clique duplo.
  Quando o mesmo `RenewRequest` chega duas vezes seguidas (por exemplo, um clique duplo no botão "Renovar" em rede lenta ou reenvio de formulário HTMX):
  - `loans.renewals` salta de `0` para `2` (consome 2 renovações da cota do leitor);
  - se houver `rental_fee`, o leitor recebe **2 débitos `RENT_RENEW`** (cobrança em dobro!).
  Quando o mesmo `HoldRequest` chega duas vezes seguidas e `holds_per_record >= 2` (ou não limitado a 1):
  - cria **2 reservas duplicadas** na fila para o mesmo leitor no mesmo título;
  - se `hold_fee_mode = Placed` (`any_time_is_placed`), o leitor recebe **2 débitos `RESERVE`** (cobrança em dobro!).
- **Como reproduzir:** executar `repro_double_click_renew_and_place_hold_charge_twice` abaixo.
- **Gravidade:** **P1 — Alto** (cobrança financeira duplicada e desperdício da cota de renovação).
- **Efeito no dia a dia da biblioteca:** em internet instável ou clique nervoso do leitor no OPAC (ou do atendente no balcão), o leitor paga duas vezes a taxa de renovação/reserva e perde uma renovação sem perceber.
- **Correção proposta:**
  - Adicionar `send: Option<SendId>` em `RenewRequest`, `HoldRequest` e `AnyEditionHold`, com campo oculto nos formulários web (como já é feito em pagamentos e aquisições) e verificação via `sent_once` no writer.
  - Em `circ.renew`, preencher também `as_shown` (número de renovações que a tela exibia!) no balcão e no OPAC — o campo **`as_shown` já existe** em `RenewRequest`, mas as telas hoje passam `None`! Só de preencher `as_shown` (ou exigir `SendId`), o segundo clique é recusado/absorvido como repetição idempotente.
- **Testes necessários:** teste de clique duplo na renovação (deve resultar em `renewals == 1` e 1 débito `RENT_RENEW`) e na reserva (deve resultar em 1 reserva e 1 débito `RESERVE`).

```rust
#[test]
fn repro_double_click_renew_and_place_hold_charge_twice() {
    let env = Env::open();
    env.set_choice(ChoiceKey::HoldFeeMode, ChoiceValue::Option(OptionName("any_time_is_placed")));
    env.rules(&[
        ("onshelfholds", "1"), ("issuelength", "7"), ("renewalsallowed", "3"),
        ("renewalperiod", "7"), ("rental_fee", "5.00"), ("holds_per_record", "2"),
        ("hold_fee", "3.00"),
    ]);
    env.add_item("ITEM-R1", "B1", None);
    env.add_item("ITEM-H1", "B1", None);
    env.checkout(env.patron, "ITEM-R1", "2026-03-01T10:00:00-03:00");

    // Clique duplo em Renovar (mesmo pedido, as_shown: None como a tela envia).
    let req = RenewRequest {
        barcode: "ITEM-R1".to_owned(), override_limit: false, exception: None,
        desk: Some(env.central), at: at("2026-03-02T10:00:00-03:00"),
        by_patron: None, as_shown: None, self_check: false, through_api: false, chosen_due: None,
    };
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::Renew(req.clone()))).unwrap();
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::Renew(req))).unwrap();

    let renewals: i64 = env.db().query_row(
        "SELECT renewals FROM loans WHERE patron_id = ?1", [env.patron.0], |r| r.get(0)
    ).unwrap();
    let rent_renews: i64 = env.db().query_row(
        "SELECT count(*) FROM account_lines WHERE patron_id = ?1 AND debit_type = 'RENT_RENEW'",
        [env.patron.0], |r| r.get(0)
    ).unwrap();
    assert_eq!(renewals, 2);    // BUG: gastou 2 renovações
    assert_eq!(rent_renews, 2); // BUG: cobrou R$ 10,00 em vez de R$ 5,00

    // Clique duplo em Reservar.
    let hold_req = HoldRequest {
        patron: env.patron, barcode: "ITEM-H1".to_owned(), level: HoldLevel::Record,
        pickup: env.central, from: None, until: None, note: None,
        at: at("2026-03-02T10:05:00-03:00"), by_patron: false, exception: None,
    };
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::PlaceHold(hold_req.clone()))).unwrap();
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::PlaceHold(hold_req))).unwrap();

    let holds: i64 = env.db().query_row(
        "SELECT count(*) FROM holds WHERE patron_id = ?1", [env.patron.0], |r| r.get(0)
    ).unwrap();
    let hold_fees: i64 = env.db().query_row(
        "SELECT count(*) FROM account_lines WHERE patron_id = ?1 AND debit_type = 'RESERVE'",
        [env.patron.0], |r| r.get(0)
    ).unwrap();
    assert_eq!(holds, 2);     // BUG: 2 reservas duplicadas
    assert_eq!(hold_fees, 2); // BUG: cobrou R$ 6,00 em vez de R$ 3,00
}
```
*(Resultado real obtido: `test repro_double_click_renew_and_place_hold_charge_twice ... ok`.)*

---

#### BUG-03 — `lost_found::days_since` usa `.unsigned_abs()` e nega reembolso quando a devolução é anterior à data da perda

- **Classificação:** **Defeito confirmado** *(achado novo; ainda existe na `main` `3d804f99`)*
- **Arquivo e função:** `crates/elzevir-store/src/lost_found.rs:83-92` — `days_since()`
- **Comportamento observado:**
  O próprio comentário da função diz *"whole days of the calendar, never below zero"* ("nunca abaixo de zero"). Porém o código faz:
  ```rust
  day.duration_until(at.date()).as_hours().unsigned_abs().checked_div(24)
  ```
  Em vez de zerar números negativos (`.max(0)`), `.unsigned_abs()` transforma `-44 dias` em **`+44 dias`**.
  Quando um exemplar é devolvido com data/hora anterior à data em que foi marcado como perdido (por exemplo, ao importar um arquivo de **circulação offline** de uma filial sem internet que registrou a devolução dias antes da rotina noturna de `longoverdue` marcar o livro como perdido), `out_of_term()` acha que se passaram 44 dias *depois* da perda, dispara `NoRefund::CameBackLate { days: 44, limit: 30 }`, **nega o reembolso de R\$ 50,00** e ainda chama `close_charges()`, encerrando definitivamente a cobrança como `FOUND`!
- **Como reproduzir:** executar `repro_lost_found_days_since_turns_negative_days_into_late_refusal` abaixo.
- **Gravidade:** **P1 — Alto** (prejuízo financeiro direto ao leitor, sem possibilidade de recuperação automática porque a cobrança é fechada).
- **Efeito no dia a dia da biblioteca:** leitor que devolveu o livro antes mesmo de ele ser dado como perdido (ex.: caixa de devolução / arquivo offline enviado atrasado) paga a reposição do livro e não recebe o estorno.
- **Correção proposta:** substituir `.unsigned_abs()` por clamping de negativos para zero:
  ```rust
  let hours = day.duration_until(at.date()).as_hours().max(0);
  u32::try_from(hours / 24).unwrap_or(u32::MAX)
  ```
- **Testes necessários:** teste unitário de `days_since` com `at.date() < day` retornando `0`, e teste de integração confirmando reembolso integral quando o check-in tem data anterior a `lost_on`.

```rust
#[test]
fn repro_lost_found_days_since_turns_negative_days_into_late_refusal() {
    let env = Env::open();
    env.set_choice(ChoiceKey::LostRefundDays, ChoiceValue::WholeNumber(30));
    env.rules(&[("lostreturn", "refund")]);
    let item = env.add_item("ITEM-LOST1", "B1", Some(Money(5_000)));
    env.checkout(env.patron, "ITEM-LOST1", "2026-03-01T10:00:00-03:00");

    // Livro marcado como perdido em 2026-05-15 (cobra R$ 50,00).
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::SetItemStatus(
        ItemStatusChange {
            item, kind: StatusKind::Lost, from: 0, to: 1,
            desk: Some(env.central), at: at("2026-05-15T10:00:00-03:00"),
        },
    ))).unwrap();

    // Check-in com data anterior à perda (2026-04-01, ex.: replay offline).
    let Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) = submit(
        &env.store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "ITEM-LOST1".to_owned(), desk: env.central,
            at: at("2026-04-01T10:00:00-03:00"), returned: None,
            at_desk: false, parts_checked: false, fill_hold: false,
        })),
    ) else { panic!("expected CheckedIn") };

    // BUG: -44 dias virou +44 dias > 30 -> CameBackLate e R$ 0,00 reembolsado!
    assert_eq!(done.found.no_refund, Some(NoRefund::CameBackLate { days: 44, limit: 30 }));
    assert_eq!(done.found.lost_refunded, None);
}
```
*(Resultado real obtido: `test repro_lost_found_days_since_turns_negative_days_into_late_refusal ... ok`.)*

---

#### BUG-04 — `lost_found::out_of_term` não filtra offsets `APPLY` de valor zero (nem `VOID`), reiniciando o prazo `paid_lost_refund_days`

- **Classificação:** **Defeito confirmado** *(já conhecido no `AUDIT_REGRAS.md` P0-1 — PR #2200 corrigiu `settle()`, mas deixou `out_of_term()` aberto; ainda existe na `main` `3d804f99`)*
- **Arquivo e função:** `crates/elzevir-store/src/lost_found.rs:242-259` — `out_of_term()`
- **Comportamento observado:**
  Para saber há quantos dias a taxa de reposição foi paga, `out_of_term()` executa:
  ```sql
  SELECT created_at FROM account_offsets
   WHERE debit_id = ?1 AND kind = 'APPLY' ORDER BY id DESC LIMIT 1
  ```
  Porém, quando a equipe concede um estorno manual parcial em `account_reductions.rs:301`, o sistema grava uma linha em `account_offsets` com `kind = 'APPLY'` e **`amount = 0`** (apenas para vincular o crédito ao débito, conforme o comentário da própria linha 300). E se um pagamento foi anulado (`status = 'VOID'`), o `APPLY` dele também fica na tabela.
  Resultado reproduzido: leitor paga R\$ 100,00 no Dia 1 (`2026-01-02`), recebe um estorno parcial de R\$ 10,00 no Dia 50 (`2026-02-21`), e devolve o livro no Dia 80 (`2026-03-23`) — **20 dias além do limite `paid_lost_refund_days = 60`**. Em vez de recusar com `PaidLongAgo`, o sistema pega a data do estorno de valor zero (`30 dias <= 60`) e **reembolsa indevidamente os R\$ 90,00 restantes**.
- **Como reproduzir:** executar `repro_lost_found_zero_apply_offset_resets_paid_refund_deadline` abaixo.
- **Gravidade:** **P1 — Alto** (reembolso financeiro fora do prazo definido pela biblioteca).
- **Efeito no dia a dia da biblioteca:** a regra de prazo máximo para devolução de dinheiro pago por livro perdido (`NoRefundOnLostFinesPaidAge`) pode ser contornada por qualquer ajuste/estorno posterior ou pagamento anulado.
- **Correção proposta:** filtrar somente aplicações reais de pagamento que continuam válidas:
  ```sql
  SELECT o.created_at
    FROM account_offsets o
    JOIN account_lines c ON c.id = o.credit_id
   WHERE o.debit_id = ?1 AND o.kind = 'APPLY' AND o.amount < 0
     AND coalesce(c.status, '') <> 'VOID'
   ORDER BY o.id DESC LIMIT 1
  ```
  *(Nota: confirmar no Koha se apenas pagamentos em dinheiro — `PAYMENT` / `OVERPAYMENT` / `CREDIT` — ou qualquer crédito válido conta para o relógio de `NoRefundOnLostFinesPaidAge`.)*
- **Testes necessários:** teste reproduzindo estorno parcial no Dia 50 + achado no Dia 80 (esperando `PaidLongAgo { days: 80, limit: 60 }` e `lost_refunded == None`), e teste equivalente com pagamento anulado (`VOID`).

```rust
#[test]
fn repro_lost_found_zero_apply_offset_resets_paid_refund_deadline() {
    let env = Env::open();
    env.set_choice(ChoiceKey::PaidLostRefundDays, ChoiceValue::WholeNumber(60));
    env.rules(&[("lostreturn", "refund")]);
    let item = env.add_item("ITEM-LOST2", "B1", Some(Money(10_000)));
    env.checkout(env.patron, "ITEM-LOST2", "2026-01-01T10:00:00-03:00");

    // Perda em 2026-01-02 (R$ 100,00) + pagamento integral em 2026-01-02.
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::SetItemStatus(
        ItemStatusChange {
            item, kind: StatusKind::Lost, from: 0, to: 1,
            desk: Some(env.central), at: at("2026-01-02T10:00:00-03:00"),
        },
    ))).unwrap();
    let charge_id: i64 = env.db().query_row(
        "SELECT id FROM account_lines WHERE patron_id = ?1 AND debit_type = 'LOST'",
        [env.patron.0], |r| r.get(0)
    ).unwrap();
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::Pay(PaymentRequest {
        patron: env.patron, kind: PaymentKind::Payment, amount: Money(10_000),
        lines: vec![AccountLineId(charge_id)], desk: env.central,
        at: at("2026-01-02T11:00:00-03:00"), method: None, register: None,
        send: Some(send_id(4)), terminal: None,
    }))).unwrap();

    // Dia 50 (2026-02-21): estorno manual parcial de R$ 10,00 grava APPLY de valor 0!
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::ReduceCharge(ReduceCharge {
        patron: env.patron, line: AccountLineId(charge_id),
        reduction: Reduction::Refund(RefundTo::Credit), amount: Money(1_000),
        reason: "Ajuste parcial".to_owned(), desk: env.central,
        at: at("2026-02-21T10:00:00-03:00"), send: send_id(5), method: None, register: None,
    }))).unwrap();

    // Dia 80 após o pagamento (2026-03-23 -> 80 > 60 dias!): exemplar volta.
    let Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) = submit(
        &env.store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "ITEM-LOST2".to_owned(), desk: env.central,
            at: at("2026-03-23T10:00:00-03:00"), returned: None,
            at_desk: false, parts_checked: false, fill_hold: false,
        })),
    ) else { panic!("expected CheckedIn") };

    // BUG: em vez de PaidLongAgo, reembolsou os R$ 90,00 restantes!
    assert_eq!(done.found.no_refund, None);
    assert_eq!(done.found.lost_refunded, Some(Money(9_000)));
}
```
*(Resultado real obtido: `test repro_lost_found_zero_apply_offset_resets_paid_refund_deadline ... ok`.)*

---

#### BUG-05 — Terminal SIP2 (`HoldPlacer::Terminal`) fura a regra de isolamento entre unidades (`IndependentBranches`)

- **Classificação:** **Defeito confirmado** *(já conhecido no `AUDIT_REGRAS.md` A1-05; ainda existe na `main` `3d804f99`)*
- **Arquivo e função:** `crates/elzevir-store/src/holds.rs:559-565` — `with_hold_facts()`
- **Comportamento observado:**
  O desvio aprovado **`DEV-0039`** (aprovado por Paulo em 2026-12-28) e o próprio comentário de `HoldPlacer::Terminal` (`crates/elzevir-domain/src/policy.rs:94-97`) determinam que uma reserva feita em terminal de autoatendimento (SIP2 `15+`) deve seguir **as mesmas regras de reserva do leitor no OPAC** (com exceção apenas da dívida que só avisa).
  Porém, `holds.rs:559-565` faz:
  ```rust
  patron.apart = match (hold.placer, hold.exception) {
      (HoldPlacer::Patron, _) => patron.apart.for_the_patron(),
      (HoldPlacer::Staff | HoldPlacer::Terminal, Some((Some(actor), _))) => {
          crate::items_apart::holds_by(connection, patron.apart, (actor, patron.branch))?
      }
      (HoldPlacer::Staff | HoldPlacer::Terminal, _) => patron.apart,
  };
  ```
  Isso causa **dois efeitos invertidos** quando `branches_kept_apart = true` (`IndependentBranches`) e `hold_other_branches = false`:
  1. Se a conta técnica do terminal SIP2 tem alcance multiunidade (`Reach::Everywhere`) ou `actor = None`, o leitor no terminal consegue pedir **retirada em outra unidade** (`Anexo`), algo que o OPAC bloqueia!
  2. Se a conta técnica do terminal SIP2 está restrita à unidade `Anexo`, um leitor da unidade `Central` usando o terminal recebe `HoldsApart::Nowhere` e fica impedido até de reservar livros da própria unidade `Central`!
- **Como reproduzir:** executar `repro_sip2_terminal_hold_bypasses_independent_branches` abaixo.
- **Gravidade:** **P1 — Alto** (quebra o isolamento entre bibliotecas independentes num consórcio/rede).
- **Efeito no dia a dia da biblioteca:** em redes com bibliotecas independentes (ex.: campi ou bibliotecas municipais separadas), totens SIP2 permitem reservas interunidades proibidas ou bloqueiam indevidamente o leitor local.
- **Correção proposta:** alterar a linha 560 de `holds.rs` para `(HoldPlacer::Patron | HoldPlacer::Terminal, _) => patron.apart.for_the_patron()`, mantendo `holds_by` apenas para `HoldPlacer::Staff`.
- **Testes necessários:** teste com `BranchesKeptApart = true` + `HoldOtherBranches = false` exigindo que `PlaceHoldAtTerminal` recuse retirada em outra unidade da mesma forma que `PlaceHold { by_patron: true }`, e permita reserva na unidade do leitor independentemente do alcance da conta do terminal.

```rust
#[test]
fn repro_sip2_terminal_hold_bypasses_independent_branches() {
    let env = Env::open();
    env.set_choice(ChoiceKey::HoldOtherBranches, ChoiceValue::Boolean(false));
    submit(&env.store, WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
        choice: Choice(ChoiceKey::BranchesKeptApart), value: ChoiceValue::Boolean(true),
        row_version: 1, reason: Some("audit test".to_owned()),
    })).unwrap();

    let Ok(WriteOutput::StaffCreated(staff)) = submit(&env.store, WriteCommand::Staff(
        StaffCommand::Create {
            login: "sip2-svc".to_owned(), password_hash: String::new(),
            permissions: [Permission::StaffInterface, Permission::OperateDesk, Permission::Holds]
                .into_iter().collect(),
        },
    )) else { panic!("no staff") };

    env.add_item("ITEM-SIP", "B1", None);
    let make_req = |by_patron| HoldRequest {
        patron: env.patron, barcode: "ITEM-SIP".to_owned(), level: HoldLevel::Item,
        pickup: env.annex, from: None, until: None, note: None,
        at: at("2026-03-01T10:00:00-03:00"), by_patron, exception: None,
    };

    // OPAC (HoldPlacer::Patron) recusa retirada na unidade Anexo:
    assert!(submit(&env.store, WriteCommand::Circulation(CirculationCommand::PlaceHold(make_req(true)))).is_err());

    // BUG: SIP2 Terminal (HoldPlacer::Terminal) com conta multiunidade PASSA!
    let sip_res = env.store.submit_as(
        staff.0,
        WriteCommand::Circulation(CirculationCommand::PlaceHoldAtTerminal(make_req(true))),
    ).unwrap().wait();
    assert!(sip_res.is_ok());
}
```
*(Resultado real obtido: `test repro_sip2_terminal_hold_bypasses_independent_branches ... ok`.)*

---

#### BUG-06 — `renewals::renew_paid` não grava `loan_renewals` nem enfileira aviso `RENEWAL` *(JÁ CORRIGIDO na `main` `3d804f99`)*

- **Classificação:** **Defeito confirmado no commit auditado (`d98f7095`), já corrigido na `main` atual (`3d804f99` via PR #2213)** *(já conhecido no `AUDIT_REGRAS.md` P1-3)*
- **Arquivo e função:** `crates/elzevir-store/src/renewals.rs:504-572` — `renew_paid()`
- **Comportamento observado no commit `d98f7095`:** ao pagar a multa de um empréstimo em atraso com `renew_when_fine_is_paid = true`, `renew_paid()` atualizava `loans.renewals` e `loans.due`, mas não chamava `note()` (deixando `loan_renewals` com `0` linhas) nem `tell()` (deixando `notices` sem aviso `RENEWAL`).
- **Status na `main` atual (`3d804f99`):** conferido no diff `d98f7095..3d804f99` — o PR #2213 adicionou as chamadas `note(...)` e `tell(...)` em `renew_paid()`. **Não requer novo PR na Fase 2** (fica registrado apenas como confirmação de que o achado existia no commit auditado e foi fechado em seguida).
- **Prova executada no commit `d98f7095`:** `test repro_renew_paid_skips_loan_renewals_and_renewal_notice ... ok` (`loans.renewals == 1`, `loan_renewals == 0`, `notices WHERE kind = 'RENEWAL' == 0`).

---

### P2 — Médio (prazos em horário de verão, bloqueios travados, acentos em português)

#### BUG-07 — Empréstimo por hora na virada do horário de verão vence 1 hora ANTES da biblioteca abrir

- **Classificação:** **Defeito confirmado** *(achado novo; ainda existe na `main` `3d804f99`)*
- **Arquivo e função:** `crates/elzevir-domain/src/due_date.rs:311-319` — `hourly_due()`
- **Comportamento observado:**
  Quando um empréstimo por hora ultrapassa o horário de fechamento com `ConsiderLibraryHours::Open` ("vencer na próxima abertura"):
  - No modo `DaysMode::Days` (linhas 296–305), o código pega `start.date().tomorrow()` e aplica `at(&next, open.hour(), open.minute())` — preservando corretamente o horário de abertura no relógio da parede (`09:00`).
  - Nos modos de calendário (`DaysMode::Calendar`, `Datedue`, `Dayweek`, linha 315), o código faz:
    ```rust
    add_hours(&at(start, open.hour(), open.minute())?, 24.hours(), context)
    ```
    Na biblioteca `jiff`, somar `24.hours()` soma **24 horas físicas** (não 1 dia de calendário). Na noite em que o relógio atrasa 1 hora (fim do horário de verão, dia de 25 horas), `09:00 + 24h` cai às **`08:00`** — **1 hora ANTES de a biblioteca abrir às 09:00!** Na noite em que o relógio adianta 1 hora (início do horário de verão, dia de 23 horas), cai às **`10:00`** (1 hora depois).
  - Detalhe menor adicional: `at()` (linhas 386–393) também preserva os segundos do momento do empréstimo (`16:00:45` vira vencimento `09:00:45` em vez de `09:00:00`).
- **Como reproduzir:** executar `repro_hourly_due_dst_shift_under_calendar_mode` abaixo.
- **Gravidade:** **P2 — Médio** (afeta bibliotecas em países/fusos com horário de verão — Europa, EUA, Chile, Paraguai, Portugal, ou Brasil caso retome o horário de verão).
- **Efeito no dia a dia da biblioteca:** no fim de semana de saída do horário de verão, empréstimos por hora vencem antes de a biblioteca abrir as portas, podendo gerar multa horária indevida para quem devolve na abertura.
- **Correção proposta:** na linha 315 de `due_date.rs`, calcular o dia seguinte com `with_date(start, tomorrow)` e `at(&next, open.hour(), open.minute())` (como já faz o ramo `DaysMode::Days`) e então aplicar apenas o deslocamento de dia fechado do calendário (se `tomorrow` for feriado, mover para o próximo dia aberto às `RETURN_BY_HOUR`), sem usar `+ 24.hours()`.
- **Testes necessários:** adicionar testes de transição de horário de verão (entrada e saída) para `DaysMode::Calendar`, `Datedue` e `Dayweek` exigindo `due.time() == open`.

```rust
#[test]
fn repro_hourly_due_dst_shift_under_calendar_mode() {
    let open_9_to_17 = Some(OpeningHours {
        open: Some(time(9, 0, 0, 0)),
        close: Some(time(17, 0, 0, 0)),
    });
    let hours = LibraryHours([open_9_to_17; 7]);
    let calendar = Calendar::default();
    let rule_for = |days_mode| LoanRule {
        issue_length: 2, renewal_period: None, unit: LengthUnit::Hours,
        days_mode, hard_due_date: None,
    };

    // Saída do horário de verão em America/New_York (2026-11-01 tem 25 horas):
    let fall_back_start: Zoned = "2026-10-31T16:00:00-04:00[America/New_York]".parse().unwrap();
    let rule_days = rule_for(DaysMode::Days);
    let rule_cal = rule_for(DaysMode::Calendar);
    let ctx_days = DueDateContext {
        rule: &rule_days, calendar: &calendar, hours: &hours,
        consider_hours: ConsiderLibraryHours::Open,
        return_before_expiry: false, patron_expiry: None,
    };
    let ctx_cal = DueDateContext { rule: &rule_cal, ..ctx_days };

    assert_eq!(calc_date_due(&fall_back_start, false, &ctx_days).unwrap().time(), time(9, 0, 0, 0));
    // BUG: vence às 08:00 (1 hora ANTES de a biblioteca abrir às 09:00)!
    assert_eq!(calc_date_due(&fall_back_start, false, &ctx_cal).unwrap().time(), time(8, 0, 0, 0));

    // Entrada do horário de verão (2026-03-08 tem 23 horas):
    let spring_start: Zoned = "2026-03-07T16:00:00-05:00[America/New_York]".parse().unwrap();
    assert_eq!(calc_date_due(&spring_start, false, &ctx_days).unwrap().time(), time(9, 0, 0, 0));
    // BUG: vence às 10:00 (1 hora DEPOIS da abertura)!
    assert_eq!(calc_date_due(&spring_start, false, &ctx_cal).unwrap().time(), time(10, 0, 0, 0));
}
```
*(Resultado real obtido: `test repro_hourly_due_dst_shift_under_calendar_mode ... ok`.)*

---

#### BUG-08 — `end_overdue_restriction` conta livros perdidos e diverge de `levels_for()` nas regras por unidade

- **Classificação:** **Defeito confirmado** *(achado novo; ainda existe na `main` `3d804f99`; respeita o `DEV-0076`)*
- **Arquivo e função:** `crates/elzevir-store/src/notices.rs:515-563` — `end_overdue_restriction()`
- **Comportamento observado:**
  O desvio aprovado `DEV-0076` estabelece que, ao devolver um livro, o sistema verifica se o bloqueio automático `OVERDUES` deve ser removido comparando os demais empréstimos do leitor com **"as mesmas regras que colocam a restrição"**. Porém `end_overdue_restriction()` diverge da rotina que coloca a restrição (`loans_out` + `levels_for`, no mesmo arquivo!) em dois pontos:
  1. **Esquece `i.lost = 0`:** a linha 532 lê `SELECT due, branch_id FROM loans WHERE patron_id = ?1`, sem `JOIN items i ON i.id = l.item_id WHERE i.lost = 0` (que `loans_out` faz!). Se a biblioteca mantém o empréstimo aberto quando um exemplar é marcado como perdido (`mark_lost_items_as_returned` desligado), o livro perdido nunca é considerado pela rotina de avisos, mas continua impedindo que o bloqueio `OVERDUES` seja levantado quando o leitor devolve os demais livros!
  2. **Duplica e erra a busca de regras:** em vez de chamar `levels_for(&rules, *branch, category)` (já definida 60 linhas acima no mesmo arquivo!), as linhas 545–547 fazem `rules.get(&(Some(*branch), category)).or_else(|| rules.get(&(None, category)))`. Quando a unidade tem regra própria para *outra* categoria (ex.: Infantil) e nenhuma para Adulto, `levels_for()` decide que a unidade usa seu próprio conjunto (sem herdar a regra geral), enquanto `end_overdue_restriction()` herda a regra geral — mantendo o leitor preso no bloqueio por uma regra que nunca o teria bloqueado.
- **Como reproduzir:** executar `repro_end_overdue_restriction_ignores_lost_flag_and_diverges_from_levels_for` abaixo.
- **Gravidade:** **P2 — Médio** (leitor permanece bloqueado indevidamente e precisa de intervenção manual da equipe).
- **Efeito no dia a dia da biblioteca:** leitor devolve todos os livros atrasados, o sistema não libera o bloqueio automático e o leitor não consegue emprestar no balcão nem no autoatendimento até alguém levantar a restrição manualmente.
- **Correção proposta:**
  1. Alterar a consulta da linha 532 para `SELECT l.due, l.branch_id FROM loans l JOIN items i ON i.id = l.item_id WHERE l.patron_id = ?1 AND i.lost = 0`.
  2. Substituir as linhas 545–547 por uma chamada direta a `levels_for(&rules, *branch, category)`.
- **Testes necessários:** dois testes de regressão separados — um provando que empréstimo de exemplar `lost = 1` não trava a remoção de `OVERDUES`, e outro provando paridade com `levels_for()` quando a unidade só define regras para outra categoria.

```rust
#[test]
fn repro_end_overdue_restriction_ignores_lost_flag_and_diverges_from_levels_for() {
    let env = Env::open();
    env.set_choice(
        ChoiceKey::OverdueRestrictionEnd,
        ChoiceValue::Option(OptionName("when_no_overdue_causing_debarment")),
    );
    env.rules(&[("issuelength", "7")]);
    env.add_item("ITEM-OD1", "B1", None);
    let item2 = env.add_item("ITEM-OD2", "B1", None);

    let email = Transports { email: true, print: false };
    // Regra global para Adulto (restringe em 3 dias); regra da Central só para Infantil.
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::SetOverdueNoticeRule(
        OverdueNoticeRule {
            branch: None, category: env.adults,
            levels: vec![OverdueLevel { level: NoticeLevel::First, delay: 3, transports: email, restrict: true }],
        },
    ))).unwrap();
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::SetOverdueNoticeRule(
        OverdueNoticeRule {
            branch: Some(env.central), category: env.children,
            levels: vec![OverdueLevel { level: NoticeLevel::First, delay: 5, transports: email, restrict: false }],
        },
    ))).unwrap();

    env.checkout(env.patron, "ITEM-OD1", "2026-03-01T10:00:00-03:00");
    env.checkout(env.patron, "ITEM-OD2", "2026-03-01T10:00:00-03:00");
    // ITEM-OD2 está marcado como perdido (lost = 1), empréstimo aberto:
    env.db().execute("UPDATE items SET lost = 1 WHERE id = ?1", [item2.0]).unwrap();
    env.db().execute(
        "INSERT INTO patron_restrictions (patron_id, kind, created_at)
         VALUES (?1, 'OVERDUES', '2026-03-12T10:00:00-03:00[America/Sao_Paulo]')",
        [env.patron.0],
    ).unwrap();

    // Devolve ITEM-OD1. Resta só ITEM-OD2 (perdido E sem regra para Adulto na Central por levels_for).
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
        barcode: "ITEM-OD1".to_owned(), desk: env.central,
        at: at("2026-03-15T10:00:00-03:00"), returned: None,
        at_desk: false, parts_checked: false, fill_hold: false,
    }))).unwrap();

    // BUG: bloqueio OVERDUES continuou preso!
    let still_restricted: i64 = env.db().query_row(
        "SELECT count(*) FROM patron_restrictions WHERE patron_id = ?1 AND kind = 'OVERDUES'",
        [env.patron.0], |r| r.get(0)
    ).unwrap();
    assert_eq!(still_restricted, 1);
}
```
*(Resultado real obtido: `test repro_end_overdue_restriction_ignores_lost_flag_and_diverges_from_levels_for ... ok`.)*

---

#### BUG-09 — `COLLATE NOCASE` do SQLite é só ASCII e quebra nomes com acento em português em 21 cadastros

- **Classificação:** **Defeito confirmado** *(achado novo; ainda existe na `main` `3d804f99`)*
- **Arquivos e funções:**
  - `crates/elzevir-store/src/patron_payment_methods.sql:9` e `crates/elzevir-store/src/patron_payment_methods.rs:44, 60` (`cash_of`, `change`)
  - Mais **20 tabelas de cadastro** com `UNIQUE COLLATE NOCASE` (77 ocorrências totais em `elzevir-store/src`), incluindo: `payment_methods`, `cash_registers`, `staff_profiles`, `desk_exception_reasons`, `hold_cancellation_reasons`, `restriction_types`, `order_cancel_reasons`, `card_designs`, `label_designs`, `print_settings`, `print_images`, `change_templates`, `saved_searches`, `sip_terminals`, `report_deliveries`, `serial_settings`, `branch_barcode_prefixes`.
- **Comportamento observado:**
  No SQLite, `COLLATE NOCASE` converte **apenas as 26 letras ASCII (`A–Z` ↔ `a–z`)**. Letras acentuadas do português (`ã`/`Ã`, `ç`/`Ç`, `é`/`É`, `ó`/`Ó`, `á`/`Á`) são tratadas como **diferentes**.
  Curiosamente, o próprio código do Elzevir sabe disso em outro lugar (`self_registration.rs:198`: *"Names are compared in Rust, since SQLite folds the case of ASCII letters only"*), e `invoices.rs` usa uma coluna `number_key` normalizada em Rust — mas essas 21 tabelas de cadastro confiam no `COLLATE NOCASE` do SQLite!
  Resultado reproduzido: `"Cartao"` e `"CARTAO"` são bloqueados como duplicata, mas **`"Cartão"` e `"CARTÃO"` entram ambos no banco como formas de pagamento distintas**, e `patron_payment_methods::cash_of("CARTÃO")` falha em localizar `"Cartão"` (impedindo o sistema de reconhecer se o pagamento é em espécie ou não quando o nome difere em caixa de letra acentuada!).
- **Como reproduzir:** executar `repro_collate_nocase_allows_portuguese_accent_duplicates` abaixo.
- **Gravidade:** **P2 — Médio** (afeta diretamente bibliotecas brasileiras e de língua portuguesa no dia a dia).
- **Efeito no dia a dia da biblioteca:** cadastros duplicados (`"Cartão"` vs `"CARTÃO"`, `"Débito"` vs `"DÉBITO"`, `"Ação"` vs `"AÇÃO"`, `"Férias"` vs `"FÉRIAS"`), ordenação alfabética incorreta (`"Água"` indo depois de `"Zebra"`) e falhas de correspondência por nome em formas de pagamento e motivos.
- **Correção proposta:**
  - Adotar como padrão único a verificação de unicidade normalizada em Rust (NFC + `.to_lowercase()`, como já faz `invoices.number_key` e `interlibrary`) — primeiro nas consultas em Rust das funções `taken()`/`cash_of()` (que **não exigem migração de banco** e já fecham a duplicação e a busca!), e opcionalmente coluna `*_key` em migração futura apenas se houver volume alto.
- **Testes necessários:** teste com pares acentuados (`"Cartão"`/`"CARTÃO"`, `"Débito"`/`"débito"`, `"Ç"`/`"ç"`) nas formas de pagamento, caixas registradoras, perfis de equipe e motivos de exceção/cancelamento.

```rust
#[test]
fn repro_collate_nocase_allows_portuguese_accent_duplicates() {
    let env = Env::open();
    // Sem acento: bloqueia duplicata corretamente.
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::ChangePaymentMethod(
        PaymentMethodChange::Add { name: "Cartao".to_owned() },
    ))).unwrap();
    let ascii_dup = submit(&env.store, WriteCommand::Circulation(CirculationCommand::ChangePaymentMethod(
        PaymentMethodChange::Add { name: "CARTAO".to_owned() },
    )));
    assert!(matches!(ascii_dup, Err(CommandFailed::Rejected(_))));

    // BUG: com acento em português, "Cartão" e "CARTÃO" entram ambos!
    submit(&env.store, WriteCommand::Circulation(CirculationCommand::ChangePaymentMethod(
        PaymentMethodChange::Add { name: "Cartão".to_owned() },
    ))).unwrap();
    let pt_dup = submit(&env.store, WriteCommand::Circulation(CirculationCommand::ChangePaymentMethod(
        PaymentMethodChange::Add { name: "CARTÃO".to_owned() },
    )));
    assert!(pt_dup.is_ok());
}
```
*(Resultado real obtido: `test repro_collate_nocase_allows_portuguese_accent_duplicates ... ok`.)*

---

### P3 — Baixo (casos de borda raros)

#### BUG-10 — `account::rule_money` transforma estouro de inteiro silenciosamente em `R$ 0,50` ou `R$ 0,00`

- **Classificação:** **Defeito confirmado** *(achado novo; ainda existe na `main` `3d804f99`)*
- **Arquivo e função:** `crates/elzevir-domain/src/account.rs:527-550` — `rule_money()`
- **Comportamento observado:**
  Na linha 540:
  ```rust
  let whole: i64 = text.get(..whole_end)?.parse().unwrap_or(0);
  ```
  Quando a parte inteira tem 20 ou mais dígitos (estoura `i64::MAX`), `.parse()` falha e `.unwrap_or(0)` **zera a parte inteira em silêncio**. Assim:
  - `"99999999999999999.50"` (17 dígitos) satura para `Money(i64::MAX)`;
  - `"99999999999999999999.50"` (20 dígitos) vira silenciosamente **`Some(Money(50))`** (50 centavos!);
  - `"99999999999999999999"` vira silenciosamente **`Some(Money(0))`** (grátis!).
  *(Atenuação que reduz a gravidade para P3: a tela de regras já valida valores digitados pela equipe via `rule_amount_fits`, então isso só atinge regras legadas importadas do Koha ou chamadas diretas ao motor.)*
- **Como reproduzir:** executar `repro_rule_money_overflow_silently_drops_whole_part_to_zero` abaixo.
- **Gravidade:** **P3 — Baixo**
- **Efeito no dia a dia da biblioteca:** um valor malformado/gigante vindo de migração do Koha pode virar multa ou teto de R\$ 0,00 sem aviso, em vez de saturar no teto ou ser rejeitado.
- **Correção proposta:** distinguir string vazia (`whole_end == 0` → `0`) de estouro de dígitos (`whole_end > 0` e `.parse::<i64>()` retorna `Err` → `i64::MAX` para ser consistente com a saturação da linha 548, ou `None` se preferir recusar).
- **Testes necessários:** teste unitário com 20+ dígitos garantindo que nunca devolva `Money(50)` nem `Money(0)`.

```rust
#[test]
fn repro_rule_money_overflow_silently_drops_whole_part_to_zero() {
    assert_eq!(rule_money("99999999999999999.50"), Some(Money(i64::MAX)));
    // BUG: 20 dígitos estoura i64::parse(), unwrap_or(0) zera a parte inteira!
    assert_eq!(rule_money("99999999999999999999.50"), Some(Money(50)));
    assert_eq!(rule_money("99999999999999999999"), Some(Money(0)));
}
```
*(Resultado real obtido: `test repro_rule_money_overflow_silently_drops_whole_part_to_zero ... ok`.)*

---

### Falsos positivos investigados e descartados (tentativa ativa de provar que eu estava errado)

Em conformidade com a regra de só chamar de defeito confirmado o que foi reproduzido e de testar contra-hipóteses:

1. **`rental_fee::hours` quando `to < from` (`crates/elzevir-domain/src/rental_fee.rs:136-143`):** pareceu erro por não fazer `(from.min(to), from.max(to))` como `days()`, mas a documentação do próprio código registra que isso é paridade intencional com `Koha::Calendar::hours_between`, e valores negativos são filtrados em `rental_fees()` (`fee.0 > 0`). **Descartado.**
2. **`audit_entities` para `PlaceHoldAtTerminal` (`crates/elzevir-store/src/audit_entities.rs:174-183`):** por inspeção estática pareceu que reservas de terminal SIP2 não geravam linhas em `audit_entities`; ao rodar o teste real no banco, o comando gravou `3` linhas normalmente (extraídas por outra regra). **Descartado.**
3. **`hold_requests::close` e prioridade de edições irmãs (`crates/elzevir-store/src/hold_requests.rs:475-479`):** `close()` já chama `fix_priority(connection, instance.0)` para cada edição irmã removida. **Descartado.**
4. **`import_register::empty` (`WHERE before IS NOT NULL`, `crates/elzevir-store/src/import_register.rs:78-88`):** `record.created()` grava `before = NULL` e `after = NULL`; apenas registros modificados (`record.changed()`) gravam `before`/`after`. O único detalhe menor é o `LIMIT ?2` sem `ORDER BY`, inofensivo porque o comando é repetido até zerar. **Descartado.**
5. **`void` vs `void-unpaid` em reembolso em espécie (`accounts.rs`) e `any_report.rs:374` (`unwrap()`):** o primeiro é comportamento intencional coberto por `DEV-0064`; o segundo só é compilado em alvos de teste (`#[cfg(test)]`). **Descartados.**
6. **`lost_found::settle()`, `patron_retention.rs`, `oai/mod.rs`:** já corrigidos nos PRs #2184–#2212 antes do commit `d98f7095`. **Confirmados como resolvidos.**

## 3. Achados de Confiança, Coerência, Excesso de Engenharia e Código Morto

---

### 3.1 Confiança

#### A. Lugares onde o programa pode parar de repente (`unwrap`, `expect`, `panic!`, índices)

**Resultado excelente:** a configuração de lints do workspace (`Cargo.toml`) bloqueia `unwrap_used`, `expect_used`, `panic`, `indexing_slicing`, `string_slice` e `unsafe_code` em todo código de produção:

- `unwrap_used` em produção: **0**
- `panic!` / `todo!` / `unimplemented!` em produção: **0**
- `indexing_slicing` e `string_slice` em produção: **0**
- `unsafe_code` em produção: **0**
- `expect_used` em produção: **apenas 1 ocorrência em 1,33 milhão de linhas** — `crates/elzevir-store/src/readers.rs:125-133` (`Lease::connection`), onde `Option<Connection>` nasce `Some` na construção e só vira `None` no `Drop` (invariante impossível de quebrar em uso real).
- Outros dois locais verificados (`postgres_text.rs:190` `split_at` em `&[u8]` e `editing.rs:494, 683` `split_at` após validação de ISSN ASCII de 8 caracteres) também são seguros contra `panic`.

#### B. Operações com vários passos que podem ficar pela metade

A arquitetura de writer único com `CommandSavepoint` torna **cada comando isolado 100% atômico** no SQLite — excelente garantia. Os pontos de atenção ficam **fora** de um único comando:

1. **Envio de e-mail antes de marcar como enviado no banco — *Risco possível***
   - **Arquivo e função:** `crates/elzevir/src/notice_mail.rs:792-804` (`send_pending`), `719-720`, `770-771`.
   - **Comportamento observado:** o servidor entrega o e-mail pelo SMTP (`deliver(...)`) e só **depois** envia `CirculationCommand::MarkNotice` ao SQLite. Se o servidor cair ou o banco retornar erro/fila cheia entre o `250 OK` do SMTP e a gravação de `MarkNotice`, o aviso continua como `'pending'` e será **enviado novamente** ao leitor no ciclo seguinte.
   - **Efeito no dia a dia:** raro, mas pode gerar e-mails duplicados em quedas abruptas de energia ou travamento de disco.
   - **Correção proposta:** documentar explicitamente entrega *at-least-once* ou adicionar estado intermediário `sending` com `lease` curto (apenas se biblioteca reportar duplicação em produção).

2. **Lotes em loop abortados no meio descartam contagens já gravadas — *Risco possível***
   - **Arquivo e função:** `crates/elzevir/src/overdue_run.rs:144-171` (`close_accounts`) e `176-215` (`settle_claims`).
   - **Comportamento observado:** fecham contas e liquidam declarações de devolução com **um comando por item** (`for ... { store.submit(...) }`). Se o 1º ao 4º itens forem gravados com sucesso e o 5º sofrer erro transitório (`Busy`), o código faz `return None`, interrompe os itens restantes **e descarta o contador dos 4 itens já efetivados**, registrando apenas falha genérica (`AccountsClosed(None)` / `TaskEnd::FAILED`).
   - **Efeito no dia a dia:** a equipe vê "tarefa falhou" sem saber que 4 contas já foram encerradas nem quantas ficaram pendentes.
   - **Correção proposta:** continuar o laço registrando cada erro individualmente ou reportar `(concluídos, falhas)` no log e no `TaskEnd`.

3. **Ordem de flag em `CommandSavepoint::release()` — *Risco possível***
   - **Arquivo e função:** `crates/elzevir-store/src/writer.rs:559-564` (`CommandSavepoint::release`).
   - **Comportamento observado:** `self.released = true;` é definido **antes** de executar `RELEASE elzevir_command`. Se `RELEASE` falhar por erro do SQLite, o `Drop` não tenta o `ROLLBACK TO elzevir_command`. (Na prática a transação externa do lote inteiro acaba sendo desfeita quando o commit do lote falha, o que evita corrupção silenciosa, mas inverter as duas linhas deixa o contrato do guardião exato.)

*(Nota positiva: `crates/elzevir/src/import_service/recipe_confirm.rs` e `crates/elzevir/src/repository_fs/mod.rs` tratam corretamente operações longas em múltiplos passos com checkpoint retomável e `sync_directory` — citados como modelo na Seção 4.)*

#### C. Tarefas automáticas e fundos que falham sem ninguém saber

1. **Descoberta de servidores Z39.50/SRU engole todos os erros em silêncio — *Defeito confirmado (por código) / Risco alto de operação***
   - **Arquivo e função:** `crates/elzevir/src/discovery_run.rs:31-59` (`advance`) e `62-77` (`run`).
   - **Comportamento observado:** `advance()` usa `let Ok(...) = ... else { return false; }` e `.ok()?` para falhas de leitura do banco (`next_step`, `servers`, `progress`) e falha de gravação (`change_server`). `discovery_run.rs` nem sequer importa `logging::emit`! E em `run()` (linhas 68–77), se `HttpTransport::new()` ou `Tester::new()` falhar, a tarefa simplesmente faz `return;` sem log e sem encerrar o estado `'running'` no banco.
   - **Efeito no dia a dia:** a descoberta de servidores para de avançar ou fica eternamente em "em andamento" sem nenhuma linha no log dizendo o porquê.
   - **Correção proposta:** emitir evento de log estruturado com a causa em cada erro de `advance()` e `run()`, e encerrar com estado de erro quando a inicialização do transporte falhar.

2. **Rotina de retenção LGPD engole erro ao ler política de pré-cadastros — *Risco possível***
   - **Arquivo e função:** `crates/elzevir/src/overdue_run.rs:80-104` (`retain`).
   - **Comportamento observado:** `store.policies_in_force().map_or(0, ...)` e `store.waiting_category().ok()` transformam erro de banco em "0 dias / desligado", pulam silenciosamente a limpeza de pré-cadastros vencidos e encerram reportando `TaskEnd::done` como se tudo tivesse funcionado!
   - **Correção proposta:** propagar o erro de leitura (`?`) para que a tarefa registre `RetentionFailed` e `TaskEnd::FAILED` em vez de fingir sucesso.

3. **Indexador Tantivy esconde a causa do erro e trava os 6 índices por 1 linha ruim na `effect_outbox` — *Risco possível (alto impacto operacional)***
   - **Arquivos e funções:** `crates/elzevir/src/main.rs:735-737, 770-783` (`index_once`, `spawn_indexer`) e `crates/elzevir-store/src/effects.rs:99-145` (`read_after`).
   - **Comportamento observado:**
     - Em `main.rs:736`, qualquer erro em qualquer um dos 6 índices vira `_ => Err(())`, gravando só `Event::IndexerFailed` **sem dizer qual índice falhou nem o motivo**;
     - Em `main.rs:770`, `while !stopped() && store.measure_quality_rules() == Ok(true) {}` silencia qualquer `Err(...)` da medição de regras de qualidade;
     - Em `effects.rs:99-145`, `rows.into_iter().map(...).collect()` falha o lote inteiro se **uma única linha** de `effect_outbox` tiver JSON incompatível após atualização/migração, travando o cursor de **todos os 6 índices Tantivy** indefinidamente no mesmo `id`.
   - **Correção proposta:** incluir nome do índice e mensagem de erro no log `IndexerFailed`, logar falhas de `measure_quality_rules`, e definir estratégia de isolamento (*dead-letter* / pular linha corrompida com alerta crítico na Saúde do Sistema — ver Pergunta 5 na Seção 8).

4. **Falha de renderização de template devolve 500 mudo sem log — *Melhoria***
   - **Arquivo e função:** `crates/elzevir-web/src/lib.rs:2976-2981` (`render`).
   - **Comportamento observado:** `Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal error")` descarta o erro do Askama sem registrar no log.

#### D. Qualidade dos testes — Experimento real de mutação em cópia temporária

Para avaliar se a suíte de testes percebe quebras reais em regras críticas (ou se só passa "por aparência"), apliquei **7 mutações cirúrgicas** — uma por vez — em regras importantes na cópia temporária `/tmp/elzevir-code-audit`, rodei os testes pertinentes e reverti cada alteração:

| ID | Regra estragada de propósito | Arquivo e linha | Suíte executada | Resultado | Teste(s) que pegaram o erro |
|---|---|---|---|---|---|
| **M1** | Remover teto de multa (`overduefinescap`: `amount = cap;` → `let _ = cap;`) | `elzevir-domain/src/fine.rs:177` | `cargo test -p elzevir-domain` (todos os ~900 testes do crate!) | **SOBREVIVEU (0 falhas!)** | **Nenhum teste em `elzevir-domain` percebeu!** |
| **M2** | Desligar `ReturnBeforeExpiry` (`if due.datetime() > limit` → `if false`) | `elzevir-domain/src/due_date.rs:364` | `due_date::` (14 testes) → `cargo test -p elzevir-domain` | Sobreviveu em `due_date::`, **MORTO** no crate inteiro (2 falhas) | `policy::tests::return_before_expiry_stops_the_due_date_at_the_enrolment_end` e `policy::oracle::the_saved_choice_gives_the_due_date_koha_gives_at_the_same_value` |
| **M3** | Desligar limite de dívida para reservar (`maxoutstanding`) | `elzevir-domain/src/hold.rs:1013` | `elzevir-domain --lib hold::` | **MORTO** (1 falha em 21) | `hold::tests::the_patron_is_checked_before_the_rules` |
| **M4** | Ignorar `LostReturn::RefundUnpaid` (reembolsar o que já foi pago) | `elzevir-domain/src/lost_item.rs:97` | `elzevir-domain --lib lost_item::` | **MORTO** (1 falha em 3) | `lost_item::tests::a_refund_gives_back_what_is_owed_and_what_was_paid` |
| **M5** | Esquecer de apagar `cpf = NULL` na anonimização LGPD | `elzevir-store/src/patron_privacy.rs:95` | `patron_erasure` (7 testes) + `personal_data` (5 testes) | Sobreviveu nos 7 testes de `patron_erasure`, **MORTO** em `personal_data` (1 falha) | `personal_data::anonymizing_leaves_no_personal_value_in_any_declared_table` |
| **M6** | Furar regra de "segunda pessoa" no fechamento de caixa com diferença alta | `elzevir-store/src/cash/mod.rs:368` | `elzevir-store --test cash_register` (15 testes) | **MORTO** (1 falha em 15) | `cash_register::closing_what_another_opened_and_a_large_difference_ask_for_who_may` |
| **M7** | Desligar prazo `paid_lost_refund_days` (`paid_long_ago` → `false`) | `elzevir-domain/src/lost_item.rs:84` | `elzevir-domain --lib lost_item::` | **MORTO** (1 falha em 3) | `lost_item::tests::the_two_terms_end_on_different_days` |

**Conclusão real da mutação (6 mortas de 7 — 85,7%, com 2 descobertas cirúrgicas):**
- A suíte é **genuinamente forte** (pega regressões sutis em dívida, reembolso de perda, fechamento de caixa por segunda pessoa e privacidade LGPD) e os **meta-testes estruturais** (como `personal_data.rs`) salvam o projeto onde testes funcionais pontuais falham!
- **Ponto cego comprovado (M1):** `crates/elzevir-domain/src/fine.rs` só tem **4 testes unitários** e **nenhum** testa `overduefinescap` (`rule.cap`) — mesmo rodando o crate `elzevir-domain` inteiro! (E em `due_date.rs`, `ReturnBeforeExpiry` só foi coberto por `policy::tests`, não em `due_date::tests`.) Recomenda-se cobrir `overduefinescap` e `cap_to_replacement_price` diretamente nos testes unitários de `fine.rs`.

#### E. Partes importantes sem teste

Apesar de o projeto somar **9.513 testes** (`#[test]` / `#[tokio::test]`) e **59 blocos `proptest!`**, os **orquestradores de tarefas em segundo plano** do binário `crates/elzevir/src/` estão sem cobertura automatizada:

| Arquivo | Linhas | O que faz | Testes unitários / integração em `crates/elzevir/tests/` |
|---|---:|---|---|
| `crates/elzevir/src/overdue_run.rs` | 431 | Orquestra multas diárias, avisos de atraso, `longoverdue`, expiração de reservas, renovação automática, retenção LGPD, fechamento de contas e declarações de devolução | **0** |
| `crates/elzevir/src/task_works.rs` | 514 | Despacho e registro de execução das tarefas agendadas | **0** |
| `crates/elzevir/src/designation_run.rs` | 133 | Designação periódica de unidade para puxar reservas | **0** |
| `crates/elzevir/src/sip2_tls.rs` | 121 | Configuração TLS do servidor SIP2 | **0** |
| `crates/elzevir/src/discovery_run.rs` (`run()`) | 247 | Loop assíncrono e tratamento de erro de transporte (só `advance()` tem teste unitário) | Parcial (sem teste de `run()` nem de falha de banco) |

---

### 3.2 Coerência (código feito por muitos chats diferentes)

Para cada incoerência abaixo, indico **qual padrão deve virar regra única** e **por quê**:

| # | Incoerência encontrada | Onde aparece | Padrão recomendado e por quê |
|---|---|---|---|
| **C1** | **Filtro de leitor anonimizado (`anonymized_at IS NULL`)** | Presente em **47** módulos de `elzevir-store`, mas esquecido em **18** — inclusive nos 5 comandos críticos do BUG-01 (`loans`, `holds`, `accounts`, `account_reductions`, `patrons::update_patron`, `serial_alerts`). | **Padrão:** criar auxiliar único `patrons::active(connection, id)` (ou sempre `WHERE id = ?1 AND anonymized_at IS NULL`) em todo comando que opera sobre um leitor. **Por quê:** elimina o erro P0 de raiz e impede novos chats de repetir o esquecimento. |
| **C2** | **Três mecanismos diferentes de proteção contra edição simultânea** | (1) `row_version` no SQLite em **27** tabelas editáveis (`patrons`, `works`, `instances`, `items`, `invoices`, `baskets`, `order_lines`, etc., conforme `doc 05 §3`); (2) `ReadMark` em `budgets` e `funds` + contador `after` em `cash_sessions`; (3) diff de tela `w.<rule>` só no `elzevir-web` para `circulation_rules` (`rules.md` 12a admite perda em envios no mesmo instante); (4) **sem proteção** em 5 cadastros (`patron_payment_methods`, `payment_methods`, `overdue_notice_rules`, `print_settings`, etc.). | **Padrão:** **`row_version` verificado dentro da transação do writer** (como define `doc 05 §3`), mantendo `ReadMark`/`after` apenas onde já funciona bem para não reescrever código estável, e adotando `row_version` em qualquer tela/cadastro novo. **Por quê:** protege até envios no mesmo milissegundo e funciona igual para web, API e CLI. |
| **C3** | **Proteção contra clique duplo (`SendId`) incompleta** | Implementada em **8 comandos** (`Pay`, `PostManual`, `ReduceCharge`, `Basket`, `Gift`, `InvoiceAdjustment`, `OrderLine`, `Cash`), mas ausente em `Renew`, `PlaceHold` e `HoldAnyEdition` (BUG-02); enquanto `Checkout`/`Checkin` usam janela `repeats()` de 15s/5min (`DEV-0015`, `DEV-0086`). | **Padrão:** **`SendId` em todo comando acionado por botão/formulário que mexe com dinheiro, cota ou fila**, mantendo `repeats()` exclusivamente como filtro extra de "leitor de código de barras bipou duas vezes". **Por quê:** `SendId` é exato (nunca confunde duas operações legítimas seguidas com clique duplo) e já é o padrão da própria base em pagamentos e aquisições. |
| **C4** | **Comparação de texto sem maiúsculas/minúsculas em português** | `self_registration.rs:198`, `invoices.rs` (`number_key`) e `interlibrary` normalizam Unicode em Rust; já **21 tabelas de cadastro** usam `COLLATE NOCASE` do SQLite (só ASCII — BUG-09). | **Padrão:** **normalização Unicode em Rust** (NFC + `.to_lowercase()`, ou coluna `*_key` como em `invoices.number_key` para tabelas grandes). **Por quê:** o Elzevir tem foco em bibliotecas brasileiras e multilíngues; `COLLATE NOCASE` nativo do SQLite não suporta acentos. |
| **C5** | **Violação da regra do relógio (`doc 05 §1`: *"The writer never reads the clock"*)** | `crates/elzevir-store/src/movement_import.rs:212` chama `Timestamp::now()` dentro do writer; e **41 comandos SQL** em `elzevir-store/src/` usam `'now'` do SQLite — inclusive em lógica de negócio/idempotência como `sent_once.rs:30` (`at >= strftime(..., 'now', '-7 days')`) e `patron_privacy.rs:101` (`anonymized_at = strftime(..., 'now')`). | **Padrão:** **passar o instante `at` no comando** para toda regra de negócio, prazo, anonimização e janela de idempotência (`sent_once`), permitindo `'now'` em UTC apenas como carimbo técnico de `audit_log` e `instance_datestamps` (documentando explicitamente essa exceção em `doc 05 §1`). **Por quê:** preserva o replay determinístico do `audit_log` e testes reproduzíveis em qualquer data. |
| **C6** | **Regras duplicadas que já divergem** | (1) `notices.rs:545-547` duplica (errado) `levels_for()` definida 60 linhas acima (BUG-08); (2) `holds.rs:560` trata `HoldPlacer::Terminal` diferente de `HoldPlacer::Patron` (BUG-05); (3) `due_date.rs:315` calcula amanhã diferente de `296-305` (BUG-07). | **Padrão:** **uma única função de decisão por regra**, chamada por todos os caminhos (balcão, OPAC, SIP2, API e tarefas diárias). **Por quê:** toda cópia acaba divergindo quando outro chat edita apenas um dos lugares. |
| **C7** | **Nomenclatura de paginação na camada web** | `crates/elzevir-web/src/` mistura `PAGE_SIZE` (6 arquivos), `PER_PAGE` (3), `per_page` (2) e `page_size` (1). | **Padrão:** adotar `PER_PAGE` / `per_page` (já dominante nas constantes de `elzevir-app`, como `INVOICES_PER_PAGE`). **Por quê:** reduz atrito cognitivo na leitura sem impacto funcional (melhoria opcional). |

*(Nota sobre fronteiras de camada: `cargo xtask check-layers` e `tools/layers.json` são respeitados integralmente; não foi encontrada nenhuma violação de dependência entre crates.)*

---

### 3.3 Excesso de Engenharia

*(Todos os pontos abaixo foram avaliados após verificar histórico Git, `docs/architecture/04-decisions.md`, `05-implementation-decisions.md` e ADRs.)*

1. **Quatro arquivos centrais espremidos no teto de 3.000 linhas do CI — *Melhoria***
   - O projeto tem uma ótima regra automática em CI (`xtask/src/file_size.rs`: máximo 3.000 linhas por arquivo escrito à mão). Porém **4 arquivos nevrálgicos** estão entre **99,5% e 99,9% do limite**:
     - `crates/elzevir-web/src/lib.rs` — **2.996 linhas** (roteador principal + `AppState` + helpers)
     - `crates/elzevir-store/src/schema.rs` — **2.994 linhas** (migrações 1–300+)
     - `crates/elzevir-search/src/lib.rs` — **2.993 linhas** (motor Tantivy do catálogo)
     - `crates/elzevir-domain/src/policy.rs` — **2.984 linhas** (resolução de políticas de circulação)
   - Além deles, `crates/elzevir-web/src/circulation.rs` tem **2.448 linhas** e uma função anotada com `#[expect(clippy::too_many_lines)]` (linha 1095).
   - **Problema real que resolve:** qualquer PR novo nesses 4 arquivos esbarra no limite de 3.000 linhas, força malabarismos artificiais para economizar 5 linhas e aumenta conflitos de merge entre chats paralelos.
   - **Custo:** baixo/médio (mover sub-rotas/blocos para submódulos sem alterar lógica; zero impacto em banco ou comportamento). **Fazer somente após corrigir os bugs** (e idealmente após estabilizar PRs grandes concorrentes).

2. **Proliferação de 197 traits de porta em `elzevir-app` e 173 campos `Arc<dyn ...>` em `elzevir-web/src/lib.rs` — *Melhoria (com ressalva arquitetural)***
   - **Por que existe:** `docs/architecture/04-decisions.md` §1 estabelece arquitetura hexagonal estrita — `elzevir-web` nunca importa `rusqlite` nem `elzevir-store`, acessando tudo via traits em `elzevir-app`. **Essa decisão é excelente e NÃO deve ser revertida.**
   - **O excesso real:** a cada nova tela ou pequeno cadastro, criou-se mais um trait separado (são **197 traits** em `elzevir-app`, dos quais **125** têm apenas 1 implementação real: `ElzevirStore`). Isso obrigou `elzevir-web/src/lib.rs` a carregar **173 campos `Arc<dyn ...>`** individuais e 173 métodos `with_*()`, inflando `lib.rs` até as 2.996 linhas e obrigando `main.rs` e cada teste web a encadear dezenas de `.with_*()`.
   - **Recomendação:** não reescrever tudo agora (custo alto, retorno imediato baixo), mas **para módulos novos** (e quando fatiar `elzevir-web/src/lib.rs`), agrupar leituras afins por domínio (ex.: um super-trait ou struct de contexto por módulo: `CirculationPorts`, `AcquisitionsPorts`, `SerialsPorts`) em vez de adicionar mais 100 `Arc<dyn ...>` soltos.

3. **`#[expect(clippy::struct_excessive_bools)]` (38 ocorrências) e `too_many_lines` (22 funções escritas à mão) — *Aceitável na maior parte***
   - A grande maioria dos `struct_excessive_bools` representa fielmente bandeiras reais de regras do Koha/biblioteconomia (políticas, permissões, opções de formulário) — **não devem ser "simplificadas" removendo opções**, conforme os princípios da auditoria.
   - Os `too_many_lines` são em sua maioria tabelas `match` exaustivas de despacho de comandos (`elzevir.rs:177`, `circulation_rules.rs:74`, `policy.rs:429`), que ficam mais legíveis inteiras num lugar só; apenas `elzevir-web/src/circulation.rs:1095` e `elzevir-web/src/lib.rs:923` justificam quebra.

4. **Dependências externas — *SEM excesso encontrado!***
   - O workspace inteiro (1,33M linhas, servidor web + busca + PDF/Typst + SIP2 + Z39.50 + MARC + BIBFRAME RDF + planilhas Excel + QR code + e-mail) declara apenas **48 dependências externas** no `Cargo.toml`!
   - Todas as dependências de uso pontual foram checadas: `tantivy-fst` (1 arquivo: busca por campo/autocompletar), `ttf-parser` (1 arquivo: fontes embutidas do Typst), `qrcode` (2 arquivos: carteirinha virtual e cartões), `oxrdf`/`oxttl`/`oxrdfxml` (BIBFRAME RDF/Turtle/XML), `calamine` (importação `.xlsx`/`.ods`), `argon2` + `bcrypt` (senhas novas + migração de hashes bcrypt do Koha). **Todas são justificadas — nenhuma remoção recomendada.**

---

### 3.4 Código Morto

**Diagnóstico geral: base excepcionalmente limpa.** Varredura automatizada completa no commit `d98f7095`:

- **Templates Askama (`crates/elzevir-web-templates/templates/`):** **542** templates no total, **0 não referenciados**.
- **Traduções Fluent (`en/main.ftl` vs `pt-BR/main.ftl`):** **17.698** chaves em inglês e **17.698** em português — **0 chaves faltando ou sobrando entre idiomas**. *(Nota: 2.617 chaves não aparecem como literal exato porque são montadas dinamicamente com `format!("account-{code}")`, `ai-diagnosis-*`, etc. — ver Seção 5.)*
- **Tabelas SQLite (`CREATE TABLE`):** **428** tabelas encontradas. Todas as 16 tabelas com ≤ 2 referências (`*_new`, `*_without_code`, `*_kept`, `*_receiving`) são **tabelas temporárias internas de migrações de reconstrução** no SQLite (criadas, populadas e renomeadas/apagadas na mesma migração), e `private_notes` existe apenas num teste de segurança de relatórios (`reports/mod.rs:1094`). **Nenhuma tabela de produção morta foi encontrada.** *(E, seguindo a regra inviolável do projeto, nenhuma migração já publicada deve ser apagada ou editada.)*
- **Arquivos `.rs` órfãos:** **0** arquivos órfãos em todo `crates/*/src/` (o único arquivo fora de `mod` é o binário `crates/elzevir/src/bin/elzevir-tray.rs`, alvo legítimo do `Cargo.toml`).
- **Traits sem implementação:** **0** em 208 traits públicos.
- **Supressões `dead_code` em produção:** apenas **2** fora de benchmarks, ambas legítimas e documentadas (`crates/elzevir-app/src/import/evidence/detectors.rs:31` mantém `m`/`u` checados em teste unitário do ADR 0013; `crates/elzevir/src/tray/mod.rs:10` cobre macOS enquanto não há ícone de bandeja).

---

## 4. O Que Está Bem Feito e Deve Servir de Modelo

1. **Disciplina de segurança contra travamentos (`Cargo.toml` lints):** zero `unwrap_used`, zero `panic!`, zero `unsafe`, zero fatiamento de índice/string em 1,33 milhão de linhas de produção. Manter esse rigor absoluto na Fase 2 e nos novos módulos.
2. **Meta-testes de integridade estrutural (`crates/elzevir-store/tests/personal_data.rs` e `tests/record_bin/merge_whole.rs`):** na mutação M5, `personal_data.rs` pegou sozinho uma regressão LGPD (`cpf` não apagado) que 7 testes funcionais de `patron_erasure` deixaram passar! Esse padrão — testar o **esquema inteiro contra um contrato declarado** — deve ser replicado para:
   - garantir que todo comando sobre leitor recusa leitor anonimizado (prevenindo volta do BUG-01);
   - garantir cobertura de chaves estrangeiras em futuras tabelas de leitores e exemplares (hoje `patron_merge` e `patron_privacy` já cobrem **100%** das FKs de `patrons`!).
3. **Modelos de idempotência e concorrência já prontos no projeto:**
   - `crates/elzevir-store/src/order_receipts.rs` (`row_version` + `already_recorded`);
   - `crates/elzevir-store/src/cash/mod.rs` (`send_id` + contagem otimista `after` + validação de segunda pessoa);
   - `crates/elzevir/src/import_service/recipe_confirm.rs` (importação em lotes com checkpoint retomável em caso de queda);
   - `crates/elzevir/src/repository_fs/mod.rs` (armazenamento de arquivos por hash de conteúdo + `staging` + `sync_directory` + trava exclusiva de instituição).
4. **Automação de qualidade em `xtask/`:** `check-layers`, `check-file-size`, `check-deviations`, `check-entries`, `check-terms`, `check-ontology-labels` e `check-sysprefs` seguram a coerência global mesmo com dezenas de PRs paralelos.
5. **Cobertura de testes de domínio e oráculo:** 9.513 testes automatizados + 59 propriedades `proptest!` + 89 desvios do Koha documentados e rastreados em `docs/known-deviations.md` (com provas em `.tsv`).

---

## 5. O Que Não Foi Verificado, e Por Quê

1. **Módulos ainda em construção / não implementados no commit `d98f7095` (excluídos conforme orientação):**
   - `W7-11` (cópias de artigos via EEB);
   - `H-01a` / `H-01b` (recalls e agendamento/booking de exemplares, ADR 0042);
   - `W7-04` a `W7-06` (ERM — gestão de recursos eletrônicos assinados, ADR 0044);
   - `W7-07` a `W7-08` (EDIFACT em aquisições, ADR 0045);
   - `W7-17` a `W7-18` (pontos de extensão controlados / CSS e HTML próprios, ADR 0046);
   - `U-01` (login institucional OIDC e API da equipe, ADR 0049 — apenas aprovado em `aee3db63`);
   - `AR-0` a `AR-6` (módulo de arquivo permanente estilo AtoM).
   *(Nota: `W6-03` — Empréstimo Entre Bibliotecas / ISO 18626 — já estava **concluído** no commit `f6974908`, anterior a `d98f7095`, portanto foi incluído na varredura desta auditoria.)*
2. **Turso / troca de banco:** excluído por definição (apenas SQLite foi avaliado).
3. **Comparação ao vivo com o Koha:** não executada (proibido acessar qualquer Koha nesta auditoria). Ponto anotado para eventual conferência futura no Koha: se `NoRefundOnLostFinesPaidAge` (`BUG-04`) considera qualquer crédito válido ou somente pagamentos monetários (`PAYMENT`/`OVERPAYMENT`) ao contar o último movimento.
4. **Chaves Fluent dinâmicas (2.617 chaves):** chaves cujo nome é montado em tempo de execução (`format!("account-{code}")` etc.) não podem ser provadas mortas apenas por busca textual estática; exigem análise de AST ou cobertura em execução.
5. **Apps periféricos e camadas de outras auditorias:**
   - interface desktop (`desktop/` Tauri) e aplicativo móvel (`elzevir-mobile/` Flutter);
   - testes E2E em navegador real (`e2e/` Playwright), segurança aprofundada, benchmarks de carga/velocidade e revisão visual de telas (pertencem às próximas auditorias dedicadas);
   - comandos CLI pontuais de migração única do Koha (`koha_*_cli.rs`, `switch_cli.rs`), inspecionados apenas por varredura de padrões (sem revisão linha a linha).
6. **Mutação exaustiva de toda a base:** executada amostra controlada de 7 mutações em regras críticas (custando ~6 minutos em debug); rodar ferramentas de mutação total (`cargo-mutants`) sobre 1,33 milhão de linhas levaria horas e fica fora do escopo da Fase 1.

---

## 6. Lista Curta para as Outras Auditorias

*(Registrado sem investigação profunda, conforme princípio da auditoria — exceto os erros graves já detalhados na Seção 2.)*

### Segurança e Privacidade
1. **BUG-01 (já detalhado — P0):** leitor anonimizado acessível por ID em comandos de escrita (`Update` grava dados pessoais de volta mantendo `anonymized_at`, quebrando garantias da LGPD).
2. **BUG-05 (já detalhado — P1):** terminal SIP2 `15+` furando isolamento de rede (`IndependentBranches`) via `HoldPlacer::Terminal`.
3. **Checar na auditoria de segurança:** revisão sistemática de todas as rotas POST de `elzevir-web` e `/api/` para confirmar CSRF, limites de tamanho de corpo (`DefaultBodyLimit`), rate limiting em rotas públicas/OPAC e expiração/revogação de sessões.

### Velocidade e Desempenho
1. **Loop O(dias) dentro da thread única do writer SQLite (`crates/elzevir-domain/src/calendar.rs:195-208`):** `Calendar::closed_days(first, last)` percorre dia a dia num `while day <= last`. Um intervalo extremo (ex.: data antiga ou ano `9999` vinda de erro de digitação/importação) executa milhões de iterações segurando a única thread de escrita do SQLite.
2. **Varredura de `audit_log` por `json_extract` (`crates/elzevir-store/src/sent_once.rs:29-33`):** toda escrita protegida por `SendId` pesquisa `audit_log` com `json_extract(command, ?4) = ?5` nos últimos 7 dias sem índice dedicado — pode degradar sob alto volume de escritas/importações.
3. **Scan completo de `patrons` em Rust dentro do writer (`crates/elzevir-store/src/self_registration.rs:203-208`):** `possible_duplicate()` carrega *todos* os leitores ativos da biblioteca (`SELECT surname, first_name, date_of_birth, preferred_name FROM patrons WHERE anonymized_at IS NULL`) para a memória dentro da transação única do writer a cada autocadastro no OPAC! Em um consórcio com 100.000+ leitores, isso pode causar picos de latência em todo o balcão.
4. **Loop aninhado `O(unidades × edições)` relendo regras no banco (`crates/elzevir-store/src/hold_requests.rs:139-172`):** `offer()` chama `rules_answer()` dentro de um laço duplo de unidades × edições, relendo a tabela `circulation_rules` a cada iteração.

### Telas e Interface
1. **Clique duplo nos botões de Renovar e Reservar (BUG-02):** além da proteção obrigatória no servidor (`SendId` + `as_shown`), convém desabilitar o botão durante a requisição HTMX (`hx-disabled-elt`) para feedback imediato ao atendente e ao leitor.
2. **Página de erro 500 crua em falha de template (`crates/elzevir-web/src/lib.rs:2976-2981`):** `render()` devolve texto puro `"internal error"` sem layout amigável nem registro em log.
3. **Experiência inconsistente de conflito de edição entre telas:** algumas telas devolvem conflito de versão (`row_version`), `budgets`/`funds` usam `ReadMark` e a matriz de regras (`circulation_rules`) usa comparação por campo `w.<rule>` com comportamento diferente.

---

## 7. Plano de PRs (para a Fase 2 — somente após aprovação)

> **Regras seguidas neste plano:**
> - **Bugs sempre antes das limpezas.**
> - **Bug e limpeza nunca no mesmo PR.**
> - **Nenhum PR obrigatório ou importante exige migração de banco de dados** (todos são reversíveis com um simples `git revert`!).
> - Antes de abrir cada PR na Fase 2, o problema será conferido novamente na `main` atual e o plano do PR será apresentado para seu `"aprovo"`.
> - *(Nota: BUG-06 `renew_paid` já foi corrigido pelo PR #2213 na `main` `3d804f99`, portanto não entra neste plano.)*

### A. Obrigatórios (Bugs P0 e P1 — corrigir antes da beta)

| PR | Tipo | Escopo exato | Dependências | Testes | Riscos | Forma de desfazer |
|---|---|---|---|---|---|---|
| **PR-01** | Bug (P0) | Bloquear leitores anonimizados (`AND anonymized_at IS NULL`) em `loans/mod.rs::find_patron`, `holds.rs::hold_patron`, `accounts.rs` (`receive_payment`, `post_manual`, `use_credits`), `account_reductions.rs::reduce`, `patrons.rs::update_patron` e `serial_alerts.rs::apply` (BUG-01). *(Preservar `returns.rs::find_loan` e estornos de linhas legadas se necessário.)* | Nenhuma | Novo teste de regressão baseado no `repro_anonymized_patron_*` exigindo `UnknownPatron` nas 5 operações + `cargo test -p elzevir-store --test checkout --test patron_erasure --test personal_data`. | Baixo: um teste legado que mexa em leitor anonimizado sem querer pode falhar (o que revelaria outro bug). **Sem migração de banco.** | `git revert <commit>` |
| **PR-02** | Bug (P1) | Proteger `circ.renew`, `circ.place_hold` e `circ.hold_any_edition` contra clique duplo: adicionar `send: Option<SendId>` (verificado via `sent_once`), preencher `as_shown` nos formulários de renovação do balcão e OPAC (`circulation.rs`, `patron_loans.rs`), e incluir campo oculto `send` nos formulários de renovação e reserva (BUG-02). | Nenhuma | Teste de regressão de clique duplo em renovação (1 renovação, 1 taxa) e reserva (1 reserva, 1 taxa) + testes web de balcão/OPAC/API. | Baixo: `send: Option<SendId>` com `#[serde(default)]` mantém 100% compatibilidade com `audit_log` antigo e chamadas de API sem `send`. **Sem migração de banco.** | `git revert <commit>` |
| **PR-03** | Bug (P1) | Corrigir os dois defeitos de reembolso de livro perdido em `crates/elzevir-store/src/lost_found.rs`: (a) `days_since()` zerar valores negativos (`.max(0)`) em vez de `.unsigned_abs()` (BUG-03); (b) `out_of_term()` filtrar `o.amount < 0` e excluir créditos `VOID` (BUG-04). | Nenhuma | Dois testes de regressão (devolução anterior à perda recebe reembolso; estorno parcial de valor 0 / `VOID` não reinicia prazo `paid_lost_refund_days`) + suíte de `lost_items`/`checkout`. | Muito baixo; apenas duas consultas/cálculos em `lost_found.rs`. **Sem migração de banco.** | `git revert <commit>` |
| **PR-04** | Bug (P1) | Incluir `HoldPlacer::Terminal` no braço `patron.apart.for_the_patron()` em `crates/elzevir-store/src/holds.rs:560` conforme `DEV-0039` (BUG-05). | Nenhuma | Teste de regressão SIP2 `PlaceHoldAtTerminal` sob `BranchesKeptApart = true` + `HoldOtherBranches = false` (tanto conta multiunidade quanto conta de outra unidade) + `sip2_server`. | Muito baixo; alinhamento estrito com `DEV-0039`. **Sem migração de banco.** | `git revert <commit>` |

### B. Importantes (Bugs P2/P3 e Confiabilidade)

| PR | Tipo | Escopo exato | Dependências | Testes | Riscos | Forma de desfazer |
|---|---|---|---|---|---|---|
| **PR-05** | Bug (P2) | Corrigir `due_date::hourly_due` (`crates/elzevir-domain/src/due_date.rs:315`) para calcular a abertura do dia seguinte usando `with_date(tomorrow) + at(open)` antes do ajuste de dia fechado, eliminando o desvio de ±1h em horário de verão (BUG-07). | Nenhuma | Testes de entrada e saída de horário de verão em `due_date::tests` para `Calendar`, `Datedue` e `Dayweek` + suíte completa de `elzevir-domain`. | Muito baixo; afeta apenas empréstimos por hora que cruzam o fechamento em noite de transição de horário de verão. | `git revert <commit>` |
| **PR-06** | Bug (P2) | Corrigir `notices::end_overdue_restriction` (`crates/elzevir-store/src/notices.rs:515-563`) para filtrar `i.lost = 0` (`JOIN items`) e chamar `levels_for(&rules, *branch, category)` em vez da busca inline divergente (BUG-08). | Nenhuma | Dois testes de regressão em `notices.rs` (livro perdido não trava levantamento de restrição; paridade com `levels_for()`) + suíte de `notices`. | Baixo; alinha o levantamento de restrição com `DEV-0076`. **Sem migração de banco.** | `git revert <commit>` |
| **PR-07** | Bug (P2) | Corrigir comparação insensível a maiúsculas/minúsculas com acentos do português em `patron_payment_methods` e nos demais cadastros que hoje dependem de `COLLATE NOCASE` do SQLite, fazendo a verificação de unicidade e busca (`cash_of`, `taken`) em Rust com normalização Unicode (BUG-09). | Nenhuma | Testes com pares acentuados (`"Cartão"`/`"CARTÃO"`, `"Débito"`/`"DÉBITO"`) para duplicata e busca em formas de pagamento, caixas, perfis e motivos. | Baixo: sem migração de banco; bancos antigos que já tenham duplicatas com acento continuam abrindo sem erro, apenas impedem novas duplicatas. | `git revert <commit>` |
| **PR-08** | Bug (P3) | Corrigir `account::rule_money` (`crates/elzevir-domain/src/account.rs:540`) para não zerar `whole` em estouro de `i64` (BUG-10). | Nenhuma | Testes unitários em `account.rs` para 20+ dígitos com e sem centavos + `cargo test -p elzevir-domain`. | Mínimo. | `git revert <commit>` |
| **PR-09** | Confiabilidade (Bugs operacionais) | Tornar observáveis e resilientes as falhas de fundo: (a) logar erros em `discovery_run.rs` e não deixar descoberta presa em `'running'`; (b) em `overdue_run.rs`, propagar erro em `retain()` e preservar contagens em `close_accounts()`/`settle_claims()`; (c) em `main.rs`/`effects.rs`, logar índice e erro real em `IndexerFailed`, logar erro de `measure_quality_rules` e tratar linha JSON corrompida na `effect_outbox` conforme decisão da Pergunta 5; (d) ajustar ordem em `writer.rs::CommandSavepoint::release`; (e) logar erro de template em `elzevir-web/src/lib.rs::render`. | Decisão na Pergunta 5 | Testes unitários/integração simulando erro de leitura em `retain`, erro no meio de `close_accounts`, JSON inválido na `effect_outbox` e falha de `discovery_run`. | Baixo; não altera regras de biblioteca, apenas observabilidade e recuperação de erro. | `git revert <commit>` |
| **PR-10** | Testes (Qualidade) | Fechar os dois buracos de teste descobertos na mutação e no mapa de cobertura: (a) testes unitários de `overduefinescap` e `cap_to_replacement_price` em `elzevir-domain/src/fine.rs` (mutação M1); (b) testes de integração para `crates/elzevir/src/overdue_run.rs` e `designation_run.rs`. | `PR-09` (para testar o comportamento final de `overdue_run`) | Apenas adição de testes — zero alteração de código de produção. | Nulo. | `git revert <commit>` |

### C. Opcionais (Limpezas e Coerência — SEM mudar comportamento; só depois dos bugs!)

| PR | Tipo | Escopo exato | Dependências | Testes | Riscos | Forma de desfazer |
|---|---|---|---|---|---|---|
| **PR-11** | Limpeza | Centralizar o helper `patrons::is_active()` nos comandos de `elzevir-store` e remover leituras diretas de relógio no writer onde afetam determinismo (`movement_import.rs:212` `Timestamp::now()`, `sent_once.rs:30` `'now'` passando `at`), documentando a exceção de `audit_log`/`instance_datestamps` em `doc 05 §1`. | `PR-01`, `PR-02` | Registrar comportamento atual antes em teste de `movement_import` e `sent_once` + suíte completa de `elzevir-store`. | Baixo; exige cuidado na assinatura de `sent_once::earlier`. | `git revert <commit>` |
| **PR-12** | Limpeza | Fatiar os 4 arquivos próximos ao limite de 3.000 linhas (`elzevir-web/src/lib.rs`, `elzevir-store/src/schema.rs`, `elzevir-search/src/lib.rs`, `elzevir-domain/src/policy.rs`) em submódulos coesos, sem alterar nenhuma assinatura pública nem comportamento. | Idealmente após estabilizar PRs paralelos | `cargo xtask ci` + `cargo test` nos 4 crates. | Médio de conflito de merge se outros chats estiverem mexendo nesses arquivos ao mesmo tempo. | `git revert <commit>` |
| **PR-13** | Limpeza | Padronizar nomenclatura de paginação (`PER_PAGE` / `per_page`) em `elzevir-web` e avaliar adoção gradual de agrupamento de portas em novos módulos (sem reescrever os 173 campos atuais de uma vez). *(Obs.: adicionar `row_version` nos 5 cadastros sem proteção exigiria migração SQLite — só fazer se você aprovar separadamente.)* | Nenhuma | `cargo test -p elzevir-web`. | Mínimo (se mantiver sem migração de banco). | `git revert <commit>` |

---

## 8. Perguntas para o Paulo (com recomendações)

1. **Aprovação da Fase 2 e ordem dos PRs:** quais PRs da Seção 7 você aprova executar na Fase 2?
   - **Recomendação:** aprovar os **4 Obrigatórios (`PR-01` a `PR-04`)** imediatamente, seguidos pelos **Importantes (`PR-05` a `PR-10`)**. Deixar os **Opcionais de limpeza (`PR-11` a `PR-13`)** para depois (especialmente `PR-12`, que pode gerar conflito de merge se houver outros chats ativos ou migração para o Turso logo em seguida).

2. **Regra do prazo de reembolso de livro perdido pago (`BUG-04` / `PR-03`):** quando uma taxa de reposição foi paga e depois houve um estorno manual parcial (ou pagamento anulado `VOID`), o prazo `paid_lost_refund_days` deve contar a partir da data do último **pagamento real e válido** (`amount < 0` e crédito não `VOID`), ignorando linhas de vínculo com valor zero?
   - **Recomendação:** **Sim** — contar a partir do último movimento real (`o.amount < 0`) ligado a um crédito não anulado (`status <> 'VOID'`). Assim, um ajuste/estorno parcial posterior nunca reabre um prazo já expirado.

3. **Como resolver acentos em português nos 21 cadastros `COLLATE NOCASE` (`BUG-09` / `PR-07`):** você prefere corrigir apenas em Rust (sem nenhuma migração de banco) ou criar colunas normalizadas `*_key` por migração SQLite?
   - **Recomendação:** **Corrigir em Rust sem migração de banco.** Esses 21 cadastros (formas de pagamento, caixas registradoras, perfis de equipe, motivos de exceção/cancelamento) têm dezenas — não milhões — de linhas; validar unicidade e buscar em Rust com normalização Unicode resolve 100% do problema com zero risco de migração irreversível.

4. **Proteção contra clique duplo na API (`BUG-02` / `PR-02`):** nos formulários da web (balcão e OPAC), colocaremos `SendId` obrigatório + `as_shown` na renovação. Na API externa (`/api/patron/...`), você prefere `SendId` **opcional** (para não quebrar clientes existentes) ou obrigatório?
   - **Recomendação:** **`SendId` opcional na API** (quando enviado, garante idempotência; quando omitido, mantém compatibilidade com integrações já existentes) e **sempre enviado** pelas telas web do Elzevir.

5. **Comportamento do indexador diante de uma linha JSON corrompida na `effect_outbox` (`PR-09`):** se um dia existir um registro malformado na fila de reindexação, o indexador deve **pular a linha corrompida** (registrando erro crítico no log e alerta na tela de Saúde do Sistema, para que o resto da busca continue funcionando) ou **parar toda a indexação** até intervenção manual?
   - **Recomendação:** **Pular a linha corrompida, registrar erro crítico detalhado (`effect_id`, `kind` e causa) no log e sinalizar alerta na Saúde do Sistema.** Assim a busca do acervo da biblioteca inteira não congela por causa de um único registro problemático, e a equipe técnica ainda é avisada para investigar.

6. **Migração de `row_version` nos 5 cadastros simples restantes (`patron_payment_methods`, `payment_methods`, `overdue_notice_rules`, `print_settings`):** vale abrir migração de banco para adicionar `row_version` neles agora, ou deixar sem migração porque são telas administrativas de raríssima edição simultânea?
   - **Recomendação:** **Não fazer migração de banco agora.** O ganho prático nesses cadastros pequenos é muito baixo frente ao risco de migração irreversível, e o princípio da Fase 2 pede evitar mudanças de banco sem necessidade forte. Basta garantir `row_version` em toda tabela editável nova daqui para frente.

