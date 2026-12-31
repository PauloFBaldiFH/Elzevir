# Auditoria de qualidade do código do Elzevir

> Fase 1, só leitura. Feita para o Paulo, em linguagem simples. Nada no código foi alterado.
>
> **Versão auditada:** commit `d98f709522d93d74c17bbe87164c261f0585501d` da `main` (31/12/2026, 07h36, PR #2212).
> **Situação deste documento:** em construção. Pronta: parte 1 (bugs). Faltam: confiança, coerência, excesso de engenharia, código morto, conferência na `main` atual e plano de PRs.

## 2. Bugs, por gravidade

Como ler: **defeito confirmado** é o que eu vi acontecer no sistema ou num teste. **Risco possível** é o que o código permite, mas eu não reproduzi. **Melhoria** é o que funciona como planejado e pode ficar melhor. Os textos dos testes estão no [anexo A](#anexo-a-textos-dos-testes).

### Graves

#### B1. Ler o mesmo código duas vezes em Renovação renova duas vezes e cobra duas taxas

- **Classificação:** defeito confirmado, grave (cobrança errada). Avisado na hora, em 31/12.
- **O que acontece:** se o leitor de código de barras "gagueja", ou se a pessoa lê o mesmo livro de novo, a segunda leitura vale como outra renovação. A data avança duas vezes, o leitor perde duas das renovações a que tem direito e, onde a biblioteca cobra taxa por empréstimo, a taxa de renovação é cobrada duas vezes.
- **Como reproduzir:** com uma regra de taxa de R$ 3,00, ler o código 000142 duas vezes seguidas em Renovação. No meu teste, com o navegador de verdade: devolução de 22/01 para 29/01, contador em 2 renovações e duas cobranças de R$ 3,00 com 25 milésimos de segundo entre elas. Teste T1.
- **No dia a dia:** a pessoa do balcão vê "renovado" e não percebe. O leitor descobre depois, na conta. Sem taxa, o prejuízo é só a data e a renovação perdida.
- **Onde fica:** `crates/elzevir-store/src/renewals.rs` (aplicação do comando `Renew`) e `crates/elzevir-store/src/rental_fees.rs`, função `charge_renewal`. O empréstimo e a devolução já têm a proteção "mesma leitura em até 5 minutos" (`crates/elzevir-domain/src/repeated_reading.rs`, item 30 de `barcode-scan.md`). A renovação ficou de fora.
- **Correção proposta:** usar a mesma regra dos 5 minutos na renovação feita no balcão: a segunda leitura responde "já tinha sido renovado às 10:32, até 22/01; nada foi gravado de novo". O dado necessário já existe (`loans.renewed_at`), então não precisa mudar o banco.
- **Testes necessários:** T1 ao contrário (uma renovação, uma taxa); segunda leitura depois de 5 minutos continua renovando; leitura repetida com exceção do balcão; renovação automática e autoatendimento sem mudança.

#### B2. Um único e-mail com problema trava a fila inteira de avisos

- **Classificação:** defeito confirmado, grave (aviso que não chega).
- **O que acontece:** o Elzevir manda os avisos em fila, do mais antigo para o mais novo. Quando o servidor de e-mail responde "não consigo agora" para **um** destinatário, o programa para a rodada ali. Quinze minutos depois começa de novo pelo mesmo aviso, recebe a mesma resposta e para de novo. Ninguém depois dele recebe nada.
- **Como reproduzir:** com um servidor de e-mail de mentira que responde `450 4.1.2` só para o primeiro endereço, depois de três rodadas os 4 avisos continuavam "pendentes". Sem esse endereço, os 4 saíram na primeira rodada. Teste T2.
- **No dia a dia:** a resposta 450 é a que muitos servidores dão para endereço com domínio digitado errado (por exemplo, `gmial.con`). Se o aviso travado for de atraso, ele continua valendo enquanto o livro não volta, o que pode levar semanas. Nesse tempo os avisos de "vence hoje" dos outros leitores passam do dia e nunca saem, e os de reserva pronta podem passar do prazo de retirada. Também param os relatórios por e-mail, as respostas de sugestão e os outros envios da mesma rodada.
- **Onde fica:** `crates/elzevir/src/notice_mail.rs`, função `send_pending`, linha `Delivery::Later => return None`. O mesmo desenho está em `crates/elzevir/src/notice_phone.rs` (WhatsApp e SMS).
- **Está na especificação:** sim, de propósito (`notices.md`, item 21, e `message-preferences.md`, item 20): a ideia era não insistir quando o servidor está fora. O problema é tratar "este endereço não" como "o servidor inteiro não". Por isso a mudança precisa da sua aprovação (pergunta P1).
- **Correção proposta:** quando a recusa temporária é do destinatário, pular esse aviso e seguir com os outros. Parar a rodada só quando o problema é do servidor, da conta ou da conexão. Depois de um número de dias tentando (sugiro 5), marcar o aviso como não entregue, com o motivo, para a equipe ver na central de avisos.
- **Testes necessários:** T2 ao contrário (3 de 4 enviados, 1 pendente); servidor fora continua parando a rodada; aviso marcado como não entregue depois do limite; o mesmo para celular.

#### B3. Quando algo falha por dentro, a tela diz "sistema ocupado" e nada fica registrado

- **Classificação:** defeito confirmado, importante. Não estraga dados, mas esconde todos os outros defeitos.
- **O que acontece:** qualquer erro interno (banco recusou, disco cheio, índice de busca com problema) vira a mesma página: "O sistema está ocupado. Tente de novo. Se continuar, avise quem cuida do servidor". E quem cuida do servidor não tem onde olhar: o registro do sistema não ganha nenhuma linha.
- **Como reproduzir:** provoquei quatro falhas reais (veja B9). As quatro telas mandaram tentar de novo, o que nunca adiantaria, e o arquivo de registro do dia só tinha o início e o fim do programa. Teste T3.
- **No dia a dia:** um defeito pode acontecer por semanas e só aparecer como "às vezes dá ocupado". Ninguém consegue descobrir a causa depois.
- **Onde fica:** a parte web (`crates/elzevir-web`) não escreve nenhuma linha de registro. Contei 701 lugares que respondem "indisponível" sem dizer a causa e 111 que recebem a causa e a jogam fora. As tarefas automáticas registram que falharam, mas também não dizem por quê.
- **Por que é assim:** o registro foi desenhado para nunca guardar dado pessoal (`operational-logs.md`). Isso deve continuar.
- **Correção proposta:** um evento novo no registro com três dados sem nada pessoal: qual tela (o modelo do endereço, sem números), qual resposta e a família do erro (regra do banco, disco cheio, banco ocupado, índice de busca, outro). A mesma família nos eventos das tarefas. A tela passa a mostrar um código curto que a pessoa pode informar.
- **Testes necessários:** falha provocada gera uma linha; a linha não contém endereço completo, nome, cartão nem texto digitado; a página mostra o código.

### Médios

#### B4. Segundo clique em Salvar cria registro repetido em 27 formulários

- **Classificação:** defeito confirmado, médio.
- **O que acontece:** quando o sistema demora um pouco e a pessoa clica outra vez, o segundo envio grava de novo. Os formulários de dinheiro (pagamento, débito, crédito, caixa) já têm proteção. Outros 27 não têm.
- **Como reproduzir:** no navegador de verdade, com a resposta atrasada, dois cliques criaram dois fornecedores iguais, **duas restrições no mesmo leitor** e duas cópias do mesmo orçamento, com 61 fundos cada uma. Depois enviei os 379 formulários da equipe duas vezes seguidas: 27 gravaram na segunda. Teste T4.
- **Os 27** (o repositório conta duas vezes): renovação (B1); curso novo; oferta nova e cópia de oferta; pedido e comentário do empréstimo entre bibliotecas; inventário de estante; lote de etiquetas e de carteirinhas; mensagem ao leitor; troca de senha do leitor; restrição nova; quitação em turma; conteúdo; mural; chave de relatório; doação nova; fornecedor novo, contrato e grupo de cestas; cópia de orçamento; fascículos; tarefas; separação do autoatendimento; capas; arquivos do repositório.
- **No dia a dia:** a restrição repetida é a pior: a equipe tira uma, e o leitor continua bloqueado pela outra sem ninguém entender.
- **Onde fica:** falta uma proteção comum. A que existe (`crates/elzevir-store/src/sent_once.rs`, regra W2-07) foi feita formulário por formulário.
- **Correção proposta:** duas camadas. No navegador, um bloqueio único para todos os formulários enquanto o envio está em andamento (`crates/elzevir-web/assets/elzevir-staff.js`). No servidor, estender a proteção que já existe aos que bloqueiam leitor ou mexem com dinheiro: restrição, cópia de orçamento e doação.
- **Testes necessários:** dois cliques com resposta lenta em três formulários de tipos diferentes; botão volta a funcionar se o envio falhar; reenvio do mesmo formulário de restrição não cria a segunda.

#### B5. Data de planilha do Excel vira um número na importação, sem aviso

- **Classificação:** defeito confirmado, médio (dado errado gravado em silêncio).
- **O que acontece:** o Excel guarda datas como números por dentro. O Elzevir lê esse número e o grava como texto. 31/12/2027 vira `46752`.
- **Como reproduzir:** importei pela tela uma planilha `.xlsx` com a data 31/12/2027 numa célula de data. O registro ficou com data de copyright "46752". A prévia só mostra os títulos, então nada chama a atenção. Teste T5.
- **No dia a dia:** na importação do acervo, datas erradas entram sem ninguém ver. Na de leitores, a linha inteira é recusada com "não é data", embora no Excel pareça uma data normal.
- **Onde fica:** `crates/elzevir-app/src/import/containers/book.rs`, função `xlsx`. A planilha do balcão sem internet já tem a conversão certa (`crates/elzevir-app/src/offline_file/sheet.rs`, função `serial`), feita só para ela. Planilhas do LibreOffice (`.ods`) saem certas.
- **Correção proposta:** converter no lugar comum (`book.rs`), escrevendo a data como AAAA-MM-DD, com a hora quando houver.
- **Testes necessários:** célula de data, de data e hora e de número comum; importação de acervo e de leitores com a mesma planilha.

#### B6. Planilha com colchetes, como manda a catalogação, é recusada inteira

- **Classificação:** defeito confirmado, médio.
- **O que acontece:** se uma célula de título, edição ou parecida começa com `[`, a importação para com "Row 3, column 5: the value is not valid JSON". Basta uma célula para recusar a planilha toda.
- **Como reproduzir:** planilha com a edição `[2. ed.]`. Teste T6.
- **No dia a dia:** colchete é a forma normal de registrar dado que o catalogador deduziu: "[2. ed.]", "[S.l.]", "[Cartas]". A pessoa recebe uma mensagem técnica e não tem como adivinhar que o problema é o colchete.
- **Onde fica:** `crates/elzevir-app/src/import/sheet.rs`, linhas 596, 705, 736 a 773 e 890. O programa usa `[` como sinal de "valor estruturado". A especificação diz que esses campos aceitam texto comum.
- **Correção proposta:** tratar como estruturado só o que for de fato estruturado (JSON válido); o resto é texto.
- **Testes necessários:** T6 ao contrário, com os três exemplos; valor estruturado válido continua funcionando.

#### B7. Exemplar que recebe baixa depois de separado prende a reserva do leitor

- **Classificação:** defeito confirmado, médio.
- **O que acontece:** um livro está separado para um leitor. A equipe percebe que está estragado e dá baixa. A reserva continua "esperando" naquele exemplar baixado. Quando outro exemplar do mesmo livro volta, o sistema não oferece a reserva.
- **Como reproduzir:** T7. Se em vez de baixa a pessoa marca "perdido", a reserva volta para a fila, como deve ser (`holds.md`, item 16b).
- **No dia a dia:** o leitor recebeu o aviso "seu livro chegou", vem buscar e não há livro. E perde a vez para os próximos exemplares.
- **Onde fica:** `crates/elzevir-store/src/item_status.rs`, função `lose`: trata só o "perdido".
- **Correção proposta:** a baixa segue o mesmo caminho do "perdido": a reserva volta ao lugar dela na fila. Preciso confirmar com você se vale também para "não emprestável" (pergunta P2).
- **Testes necessários:** T7 ao contrário; baixa em lote; baixa de exemplar em trânsito para a reserva.

#### B8. Duas pessoas no mesmo cadastro: a segunda apaga a mudança da primeira, em 13 telas

- **Classificação:** defeito confirmado, médio (raro numa equipe pequena, mas silencioso).
- **O que acontece:** A abre o cadastro, B abre o mesmo cadastro. A muda o nome e salva. B muda outro campo e salva. O nome volta ao antigo e ninguém é avisado.
- **Como reproduzir:** simulei duas pessoas em todos os formulários de edição que consegui medir (44). Em 27 o sistema avisa "mudou desde que você abriu", e em um (regras de circulação) ele junta as duas mudanças. Em 13 ele perde a primeira, e em três o segundo envio foi recusado por outro motivo. Teste T8.
- **As 13:** categorias de leitor (nome, prazo do cadastro, garantia e limites), idades e renovação da categoria; preferências de aviso do leitor; visão do fiador; listas; destinos de relatório; sugestões de compra; histórico da assinatura; bibliotecas (endereço e contato); textos de aviso; preferências de vencimento; **perfis de permissão da equipe**.
- **No dia a dia:** o caso dos perfis merece atenção: se A tira uma permissão e B salva a página velha, a permissão volta.
- **Onde fica:** faltam a marca de versão no formulário e a conferência ao gravar. O projeto já tem duas peças prontas para isso: `row_version` e `ReadMark` (`crates/elzevir-app/src/read_mark.rs`, usado nos orçamentos).
- **Correção proposta:** usar `ReadMark` nessas 13 telas. Não precisa mudar o banco.
- **Testes necessários:** T8 para cada uma. E corrigir a medida automática das telas, que hoje responde "sim" quando o formulário não tem versão (veja C-testes).

#### B9. Apagar biblioteca ou política em uso responde "ocupado, tente de novo"

- **Classificação:** defeito confirmado, médio.
- **O que acontece:** o sistema não deixa apagar uma biblioteca que já teve empréstimo ou caixa, e isso está certo. Mas a resposta deveria ser "está em uso". Em vez disso, aparece "sistema ocupado", e tentar de novo nunca resolve.
- **Como reproduzir:** T9. Três casos reproduzidos: biblioteca com empréstimo já devolvido, biblioteca com caixa e política citada num limite de transferência. Pela leitura do banco, o mesmo vale para localização e coleção citadas numa assinatura de periódico.
- **O contrário também existe (T9b, reproduzido):** uma biblioteca que só aparece em lançamentos da conta de leitores **é apagada**, e os lançamentos ficam apontando para uma biblioteca que não existe mais.
- **Onde fica:** `crates/elzevir-store/src/registries.rs`: a conferência de "quem usa" olha 12 tabelas, mas o banco tem 33 tabelas que impedem apagar uma biblioteca.
- **Correção proposta:** transformar a recusa do banco em "em uso" (cobre todas as tabelas, também as futuras) e incluir os lançamentos da conta na conferência.
- **Testes necessários:** T9 ao contrário; um teste que percorra todas as tabelas que apontam para bibliotecas.

#### B10. Registro novo recebe o número do apagado e, com ele, o Histórico

- **Classificação:** defeito confirmado, baixo a médio.
- **O que acontece:** se o último fornecedor cadastrado é apagado, o próximo recebe o mesmo número. O Histórico é guardado por número, então o fornecedor novo aparece com a história do antigo.
- **Como reproduzir:** T10. O Histórico da "Livraria Nova" mostrou: cadastrado, apagado, cadastrado.
- **Onde acontece:** fornecedores, cestas, notas fiscais, linhas de pedido, fundos, orçamentos, assinaturas, perfis da equipe, bibliotecas, categorias, políticas, autoridades e assuntos. Leitores, exemplares e obras já são protegidos.
- **Correção proposta:** usar nesses cadastros a mesma função que os leitores usam (`crates/elzevir-store/src/patrons.rs`, `next_id`), que olha também o Histórico. Não muda o banco.
- **Testes necessários:** T10 ao contrário, por tipo de cadastro.

### Baixos

#### B11. Falha de disco no meio de um lote: o sistema responde "erro" para coisas que gravou

- **Classificação:** defeito confirmado em teste, probabilidade baixa, efeito alto.
- **O que acontece:** para ser rápido, o sistema grava vários pedidos juntos. Se o disco enche no meio, os pedidos seguintes do mesmo lote respondem "erro" mas alguns ficam gravados. A pessoa refaz e duplica.
- **Como reproduzir:** T11: de 4 pedidos juntos, com falha simulada no segundo, os 4 responderam erro e os 2 últimos ficaram gravados.
- **Onde fica:** `crates/elzevir-store/src/writer.rs`, funções `commit_batch` e `apply_one`. Em falha de disco o SQLite desfaz tudo sozinho, e o código segue como se o lote ainda estivesse aberto.
- **Correção proposta:** depois de uma falha, conferir se o lote ainda está aberto; se não estiver, encerrar e começar outro com os pedidos que faltam.
- **Testes necessários:** T11 ao contrário.

#### B12. Multa antiga "ainda crescendo", vinda do Koha, faz a devolução fechar a multa errada

- **Classificação:** defeito confirmado em teste, baixo.
- **O que acontece:** se o leitor tem uma multa velha sem empréstimo ligado, do mesmo exemplar, a devolução fecha a velha e a nova fica marcada como "crescendo" para sempre. O valor cobrado não muda.
- **Como reproduzir:** T12. O Koha faz igual, segundo a leitura da regra; falta comparar.
- **Onde fica:** `crates/elzevir-store/src/accounts.rs` (`close_overdue`), `lost_credits.rs` (`forgive_growing_fine`) e `renewals.rs` (`renew_paid`): procuram por leitor e exemplar, e não pelo empréstimo.
- **Correção proposta:** procurar primeiro a multa do próprio empréstimo.

#### B13. Página de confirmação antiga separa um exemplar que já não pode ser separado

- **Classificação:** defeito confirmado no comando, baixo.
- **O que acontece:** se a pessoa deixa aberta a pergunta "separar para a reserva?" e confirma mais tarde, o sistema aceita mesmo que o exemplar já esteja separado para outro leitor, com baixa ou perdido. Fica um exemplar prometido a duas pessoas.
- **Onde fica:** `crates/elzevir-store/src/holds.rs`, função `set_item_aside`: confere só empréstimo e edição. O banco também não impede.
- **Correção proposta:** conferir de novo o estado do exemplar na hora de gravar e responder o que mudou.

#### B14. Com a opção "bloquear devolução de perdido" ligada, exemplar perdido circula pela metade

- **Classificação:** defeito confirmado no balcão simulado, baixo (só com essa opção, que vem desligada).
- **O que acontece:** transferir um exemplar perdido que está emprestado deixa o exemplar emprestado e em trânsito ao mesmo tempo. Separar um perdido e depois desmarcar "perdido" cancela a transferência e deixa a reserva "a caminho" sem nada a caminho.
- **Onde fica:** `crates/elzevir-store/src/transfers.rs` (`transfer`) e a devolução em `returns.rs`.

#### B15. Desfazer um empréstimo não devolve tudo ao que era

- **Classificação:** defeito confirmado no balcão simulado, baixo.
- **Dois casos raros:** (a) o exemplar estava "perdido" e a cobrança já tinha sido marcada como "encontrado": desfazer volta o exemplar a "perdido", mas não a cobrança; (b) o empréstimo tinha substituído uma consulta no local: desfazer não traz a consulta de volta.
- **Onde fica:** `crates/elzevir-store/src/undo_checkout.rs`. A especificação (`checkout.md`, item 40) não fala do caso (b).

### Risco possível

#### B16. Juntar dois registros pode mudar o local de retirada de uma reserva já separada

- **O que o código permite:** quando dois registros ou dois leitores são juntados e havia duas reservas "de qualquer edição", o sistema une as duas e troca o local de retirada. Não confere se uma delas já estava com o exemplar separado em outra biblioteca.
- **Não reproduzi.** Lido em `crates/elzevir-store/src/hold_requests_follow.rs`, função `unite`.
- **Proposta:** escrever o teste primeiro; corrigir só se ele mostrar o problema.

### Melhoria

#### B17. Importar o mesmo arquivo duas vezes duplica o acervo sem perguntar

- **O que acontece:** o mesmo arquivo MARC importado duas vezes com as opções de fábrica passou o catálogo de 160 para 320 registros. A prévia não diz nada. O Koha faz igual, e existe "desfazer importação", então não é defeito.
- **Proposta:** guardar a impressão digital do arquivo e avisar na prévia: "este arquivo já entrou em 12/12, na importação 7".

## Anexo A. Textos dos testes

Todos rodaram numa cópia temporária, com dados fictícios. Cada um **falha hoje**, e é isso que mostra o defeito. Na Fase 2, cada um vira o teste que precisa passar. Nos testes em Rust, `quiet_world` monta uma biblioteca fictícia com três unidades, leitores e exemplares; `circ` manda um comando de circulação e `rows` lê o banco. Nos testes em Python, `Server` liga o programa de verdade e `Browser` faz o papel do navegador. Os arquivos completos estão na Biblioteca do projeto, em `auditoria-codigo/testes/`.

### T1. Renovação repetida (B1)

```rust
#[test]
fn the_same_reading_renews_and_charges_twice() {
    let mut world = quiet_world(&dir);
    circ(&world, SetRules(/* rental_fee = 3.00, renewalsallowed = 5 */)).unwrap();
    circ(&world, Checkout(/* leitor 1, exemplar T0C0 */)).unwrap();
    for _ in 0..2 {
        world.now = world.now.checked_add(1.second()).unwrap();
        circ(&world, Renew(RenewRequest { barcode: "T0C0".into(), desk: Some(central), at: world.now.clone(), ..sem_excecao })).unwrap();
    }
    assert_eq!(rows(&world.db, "SELECT renewals FROM loans"), [["1"]]);
}
```

Resultado: `renewals = 2`; devolução em 10/01 e depois em 13/01; cobranças `RENT 300, RENT_RENEW 300, RENT_RENEW 300`.

### T2. Fila de avisos travada (B2)

```python
# Servidor de e-mail de mentira: responde "450 4.1.2 Domain not found" para typo.example e aceita os outros.
# 4 avisos pendentes: ana@typo.example, bia@example.org, caio@example.org, davi@example.org
for rodada in (1, 2, 3):
    s = Server(d); time.sleep(6); s.stop()
    print(rows(d, "SELECT id, status FROM notices ORDER BY id"))
```

Resultado nas três rodadas: `pending, pending, pending, pending`. Com `ana@example.org` no lugar do primeiro: os quatro `sent` na primeira rodada.

### T3. Falha sem rastro (B3)

As quatro respostas do T9 pela tela: `503`, "The system is busy". Conteúdo de `logs/elzevir.2026-12-31.jsonl` depois delas: só os eventos de início, fim e das tarefas automáticas.

### T4. Segundo clique (B4)

```js
// Cada envio demora 1,2 s para chegar ao servidor; a pessoa clica de novo meio segundo depois.
await page.goto(base + "/equipe/aquisicao/fornecedores/novo");
await page.locator('main form [name="name"]').fill("Livraria Duplo Clique");
await clicar(botao); await esperar(500); await clicar(botao);
// SELECT count(*) FROM vendors WHERE name = 'Livraria Duplo Clique'  ->  2
```

O mesmo com restrição de leitor (2 iguais) e cópia de orçamento (2 cópias, 61 fundos cada). O roteiro `twice.mjs` envia os 379 formulários duas vezes e conta as linhas novas da segunda.

### T5. Data do Excel (B5)

```python
ws.append(['', '', 'Dom Casmurro', 'Dom Casmurro', datetime.date(2027, 12, 31)])   # Instance.copyrightDate
ws['E2'].number_format = 'dd/mm/yyyy'
# importar pela página, conferir e confirmar
rows(d, "SELECT literal FROM statements ... WHERE property = 'copyrightDate'")   # -> '46752'
```

### T6. Colchetes na planilha (B6)

```
Work.title,Instance.title,Instance.editionStatement
Dom Casmurro,Dom Casmurro,2. ed.
Memórias,Memórias,[2. ed.]
[Cartas],[Cartas],
```

Resultado: `Row 3, column 5: the value is not valid JSON (expected value at line 1 column 2)`; nada é importado.

### T7. Baixa de exemplar separado (B7)

```rust
let hold = hold_on(&world, 1, "T0C0", HoldLevel::Record, 0);
circ(&world, SetHoldAside(HoldAside { hold, barcode: "T0C0".into(), .. })).unwrap();
circ(&world, SetItemStatus(ItemStatusChange { item, kind: StatusKind::Withdrawn, from: 0, to: 1, .. })).unwrap();
let back = read_in(&world, "T0C1", 0).unwrap();      // outro exemplar volta: back.hold == None
assert_eq!(rows(&world.db, "SELECT coalesce(found, 'fila') FROM holds"), [["fila"]]);   // hoje: 'W'
```

### T8. Duas pessoas no mesmo cadastro (B8)

```python
velho = pairs(formulario)                      # B abriu a página antes
A.open(acao, {**velho, 'name': 'Adulto novo'}) # A muda o nome e salva: 303
B.open(acao, {**velho, 'months': '24'})        # B muda o prazo e salva: 303, sem aviso
# o nome voltou para 'Adulto'
```

`lost_update.py` faz isso em todos os formulários da equipe com dois campos ou mais.

### T9. Apagar o que está em uso (B9)

```rust
// Biblioteca nova, um empréstimo nela, já devolvido.
let answer = submit(&store, ChangeRegistry(RegistryChange::Delete(RegistryEntry::Branch(nova))));
assert!(matches!(answer, Err(CommandFailed::Rejected(_))));
// hoje: Err(Storage(Sqlite("FOREIGN KEY constraint failed")))
```

T9b: biblioteca citada só em `account_lines.branch_id`: a resposta é `Ok`, e a linha da conta fica apontando para uma biblioteca que não existe.

### T10. Número dado de novo (B10)

```rust
let (old, version) = add("Livraria Antiga");
submit(&store, Vendors(Delete { id: old, row_version: version })).unwrap();
let (new, _) = add("Livraria Nova");
assert_ne!(old, new);   // hoje: os dois são VendorId(1); Histórico do novo: add_vendor, delete_vendor, add_vendor
```

### T11. Disco cheio no meio do lote (B11)

```rust
// O gravador recebe juntos: "antes", um registro de 4 MB que não cabe no disco, "pagamento", "devolucao".
let answers = [before.wait(), huge.wait(), after.wait(), after2.wait()];
assert!(falhas < 4 || gravado.is_empty());
// hoje: as 4 respostas são erro e o banco guardou ["pagamento", "devolucao"]
```

### T12. Multa antiga do Koha (B12)

```rust
// Linha antiga: OVERDUE, UNRETURNED, sem empréstimo, do mesmo exemplar e leitor.
circ(&world, Checkout(..)); avançar 40 dias; circ(&world, ChargeOverdues { .. }); read_in(&world, "T0C0", 0);
assert_eq!(status_da_multa_do_emprestimo, "RETURNED");   // hoje: a antiga fecha, a nova fica UNRETURNED
```
