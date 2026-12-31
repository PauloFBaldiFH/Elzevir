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

---
*(Parte 2 — Seções 3 a 8 — em finalização na sequência.)*
