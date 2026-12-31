# Auditoria de qualidade do código do Elzevir

> Fase 1, só leitura. Feita para o Paulo, em linguagem simples. Nada no código foi alterado.
>
> **Versão auditada:** commit `d98f709522d93d74c17bbe87164c261f0585501d` da `main` (31/12/2026, 07h36, PR #2212).
> **Situação deste documento:** em construção. Prontas: bugs, confiança e coerência. Faltam: excesso de engenharia, código morto, conferência na `main` atual e plano de PRs.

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

#### B18. Se o horário de verão voltar, os livros que já estavam emprestados não podem ser devolvidos

- **Classificação:** defeito confirmado, grave no efeito. **Não é urgente:** só acontece se a regra do relógio mudar, e o governo decidiu não adotar o horário de verão em 2026/2027 ([DCI, 18/12/2026](https://www.dci.com.br/economia/vai-ter-horario-de-verao-em-2027-ou-nao-relembre-como-funciona/)). O mesmo governo diz que reavalia o assunto periodicamente ([Jornal do Brasil, 05/10/2026](https://www.jb.com.br/editorias/2026/10/05/horario-de-verao-2026.html)).
- **O que acontece:** cada prazo é guardado junto com a diferença de horário daquele dia, assim: `2027-01-14T23:59:00-03:00[America/Sao_Paulo]`. Se o horário de verão voltar, a diferença daquele dia passa a ser `-02:00`. O programa vê que o texto guardado não combina com a regra nova e se recusa a ler o empréstimo.
- **Como reproduzir:** fiz empréstimos numa cópia, troquei a tabela de horários do computador por uma em que o horário de verão volta e abri de novo. A devolução, a renovação, um novo empréstimo ao mesmo leitor, a ficha dele e a busca que encontra o exemplar responderam "sistema ocupado". A rodada de multas falhou para a **biblioteca inteira**, de hora em hora, sem dizer a causa. Não se resolve sozinho. Com a tabela de hoje, tudo funciona. Teste T13.
- **No dia a dia:** o balcão pararia para todos os livros emprestados antes da mudança e com prazo depois dela. No Linux a tabela chega com a atualização do sistema; no Windows ela vem dentro do próprio Elzevir.
- **Onde fica:** cerca de 20 lugares de `crates/elzevir-store/src` leem o texto guardado, cada um do seu jeito, com a leitura mais rígida que a biblioteca de datas oferece. Entre eles: `returns.rs` (`moment`), `overdue_fines.rs` (`loans_out`), `patron_desk.rs`, `loan_desk.rs`, `catalog.rs`, `item_status.rs`, `due_notices.rs`, `long_overdue.rs`, `notices.rs`, `lost_found.rs`, `transfers.rs`, `receipt_numbers.rs`.
- **Correção proposta:** uma função única para ler momentos guardados, usada em todos esses lugares. Para prazos, vale a hora do relógio (23:59 continua 23:59). Para o que já aconteceu, vale o instante. Não muda o banco.
- **Testes necessários:** T13 ao contrário; os dois sentidos (horário de verão que entra e que sai); uma linha ilegível não para a rodada dos outros (veja C2).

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
- **Testes necessários:** T8 para cada uma. E corrigir a medida automática das telas, que hoje responde "sim" quando o formulário não tem versão (veja C1).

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

#### B19. Na importação MARC, preço escrito "R$ 45,90" ou "1.234,56" some sem aviso

- **Classificação:** defeito confirmado, médio.
- **O que acontece:** o preço do exemplar (campo 952, subcampos `g` e `v`) só é entendido como `45.90`, `45,90` ou `45`. Escrito como "R$ 45,90", "1.234,56" ou "45,900", o exemplar entra **sem preço**. Nem a prévia nem o resultado da importação dizem isso.
- **Como reproduzir:** importei pela tela oito exemplares com o preço escrito de jeitos diferentes: quatro ficaram com preço, três perderam e um já vinha vazio. Teste T14.
- **No dia a dia:** o preço de reposição é o que o sistema cobra quando o livro se perde e, conforme a regra, o teto da multa. Sem ele, a cobrança sai errada ou não sai, meses depois, e ninguém liga o problema à importação.
- **Onde fica:** `crates/elzevir-app/src/marc_mapping/items.rs`, função `cents`. A especificação (`marc21-mapping.md`, §4) só diz que texto como "doação" é ignorado.
- **É também um caso de incoerência:** o mesmo valor é lido certo no arquivo de pedidos (`order_file.rs`, `munged_price`) e no balcão (`patron_account.rs`, `typed_amount`), e é recusado **com** aviso na planilha e na grade de exemplares (veja K2).
- **Correção proposta:** um leitor de preço só, que aceite o sinal da moeda e o ponto de milhar, e um aviso na prévia para cada preço que não foi entendido.
- **Testes necessários:** T14 ao contrário; "doação" continua ignorado, agora com aviso; preço em outra moeda.

#### B20. Nas listas em ordem alfabética, nomes com acento vão para depois do Z

- **Classificação:** defeito confirmado, baixo a médio.
- **O que acontece:** Ávila, Élcio e Óliver aparecem depois de Zanetti. "da Costa", com letra minúscula, também.
- **Como reproduzir:** busca de leitores com oito nomes fictícios. Ordem mostrada: Alves, Barros, Moura, Zanetti, da Costa, Ávila, Élcio, Óliver. Teste T15.
- **No dia a dia:** quem procura "Ávila" na letra A de uma lista de matrículas a vencer, de fiadores ou de um lote de leitores conclui que a pessoa não está lá. O mesmo acontece com nomes de bibliotecas ("Águas Claras"), localizações e políticas nas caixas de escolha.
- **Onde fica:** a ordem é pedida ao banco sem regra de acentos: `patron_desk.rs`, `enrolments_ending.rs`, `guarantors.rs`, `patron_batches.rs`, `self_registration.rs`, `items.rs`. Outras cerca de 50 consultas ignoram maiúsculas, mas só nas letras sem acento. Os títulos do acervo já estão certos: usam uma chave de ordenação sem acentos (`sort_key`).
- **Correção proposta:** ensinar ao banco uma ordem única, sem acentos e sem diferença de maiúscula, e usá-la nessas consultas. A ordem é registrada quando o programa abre o banco e não muda nada do que está guardado.
- **Testes necessários:** T15 ao contrário, nas listas de leitores e nas caixas de escolha.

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

## 3. Confiança, coerência, excesso e código morto

### 3.1 Confiança

**Resumo:** é a parte mais forte do projeto. Não encontrei nenhum jeito de derrubar o programa pela tela, os testes percebem quase tudo o que estraguei de propósito e as tarefas automáticas têm histórico, aviso e botão de repetir. Os pontos fracos são três: erro que não deixa rastro (B3), rodada que para inteira por causa de uma linha ruim (C2) e tipos de situação que nenhum teste experimenta (C3).

#### O que eu testei

| Pergunta | O que fiz | Resultado |
|---|---|---|
| O programa pode parar de repente? | Procurei os comandos que derrubam programas em Rust e enviei 13.147 formulários e buscas com valores absurdos (números negativos e enormes, 20.000 letras, datas impossíveis, emojis) em 393 telas | Nenhuma queda e nenhum erro interno. O projeto proíbe esses comandos por regra, e o gravador se protege se um pedido falhar |
| O balcão aguenta uso intenso? | Um balcão simulado fez cerca de 92.500 operações ao acaso, conferindo a conta dos leitores depois de cada uma | A conta sempre fechou. Apareceram B7, B14 e B15 |
| Os testes percebem erro? | Estraguei 81 regras de propósito, uma por vez, numa cópia | 80 percebidas (veja abaixo) |
| Os testes passam pelas partes importantes? | Medi quais linhas os testes executam | Reservas 97%, devolução 96%, perdidos 95%, renovação 94%, empréstimo 93%, transferência 93%, conta 92%, caixa 92%. O que falta é quase todo resposta a erro do banco |
| Os testes falham de vez em quando? | Li o histórico: 500 rodadas de PR e 200 da `main` | Só 5 PRs precisaram repetir. Os testes instáveis de 25 a 28/12 já foram corrigidos, e a `main` não falha desde 29/12 |

**Regras estragadas de propósito.** A primeira leva teve 60 regras de circulação e dinheiro: prazo que cai em feriado, limite de empréstimos, multa por dia, fila de reservas, suspensão, preço cobrado do livro perdido, arredondamento. **As 60 foram percebidas**: 39 pelos testes das regras puras, em menos de um segundo; 2 pelos casos gravados do Koha; 19 pelos testes com banco. A segunda leva teve 21 regras de vinda do Koha, importação MARC, permissões, histórico, privacidade, terminal SIP2 e catálogo público: **20 foram percebidas**. A que passou despercebida: quando a pessoa chega do Koha com duas suspensões, vale a que termina depois. Troquei para a que termina antes e nenhum teste acusou, porque o arquivo de exemplo só tem uma suspensão por pessoa. A regra está certa hoje; falta só o exemplo (entrou no achado C3).

#### C1. A medida automática das telas diz "sim" onde a tela perde a mudança de alguém

- **Classificação:** defeito confirmado (no teste, não no sistema), importante. É por causa dele que o B8 passou despercebido.
- **O que acontece:** o projeto tem um relatório que responde dez perguntas para cada uma das 392 telas. A pergunta 8 é "o formulário lida com duas pessoas editando ao mesmo tempo?". Quando o formulário **não tem** a marca de versão, a resposta sai "sim", quando deveria sair "não". Hoje o relatório não tem nenhum "não", e as 13 telas do B8 estão como "sim".
- **Onde fica:** `docs/specs/interface/screen-conformance.md`, linha da pergunta 8, e `e2e/screen-conformance.mjs`.
- **Correção proposta:** formulário que edita um cadastro existente e não tem marca de versão responde "não". Isso vem junto com a correção do B8, senão a conferência automática passa a barrar todos os PRs.
- **Testes necessários:** a própria medida, rodada sobre uma tela sem marca.

#### C2. Uma linha ruim para a rodada automática de todo mundo

- **Classificação:** risco possível; o caso do B18 foi reproduzido.
- **O que acontece:** as rodadas de multas, renovação automática, reservas, avisos e livros há muito atrasados trabalham em "tudo ou nada". Se um único empréstimo não puder ser lido, ninguém recebe multa, renovação nem aviso naquele dia, e a rodada seguinte para no mesmo lugar.
- **No dia a dia:** a tela de tarefas mostra que falhou, mas não diz por quê (B3) nem qual registro atrapalhou.
- **Onde fica:** `overdue_fines.rs`, `auto_renewals`, `due_notices.rs`, `long_overdue.rs`, em `crates/elzevir-store/src`.
- **O jeito certo já existe no projeto:** a rodada de fascículos atrasados (`late_issues_run.rs`) trata cada assinatura em separado, pula a que falha e conta quantas ficaram de fora. É o modelo a seguir. Um cuidado: ela também não diz **qual** assinatura falha sempre.
- **Correção proposta:** pular e contar o registro que não pôde ser lido, mostrar o número na tela de tarefas e o código do registro na central de administração.
- **Testes necessários:** um empréstimo ilegível no meio de três; os outros dois são tratados, e a tarefa fica marcada como "terminou com pendências".

#### C3. Quatro tipos de situação que nenhum teste experimenta

- **Classificação:** melhoria importante. Não falta teste em nenhuma parte: de 733 comandos do sistema, só 63 não são citados pelo nome em algum teste, e quase todos esses são usados pelos testes das telas. O que falta são **situações**, e quase todos os defeitos deste relatório nasceram nelas:
  1. **horário de verão** em empréstimo, multa e aviso (há três testes, todos do agendamento de backup);
  2. **duas pessoas ao mesmo tempo** e **envio repetido** fora dos formulários de dinheiro;
  3. **valores no formato de outros programas**: preço "R$ 1.234,56", data de célula do Excel, colchetes da catalogação;
  4. **nomes com acento** em listas em ordem alfabética.

  Falta também um exemplo pequeno: uma pessoa que chega do Koha com duas suspensões (veja acima). Basta uma linha a mais no arquivo de exemplo `koha-patrons.sql`.
- **Correção proposta:** em vez de um teste por tela, quatro testes que percorrem todas: enviar cada formulário duas vezes, enviar cada formulário de duas pessoas, abrir a biblioteca fictícia com as duas tabelas de horário e conferir a ordem de todas as listas de nomes. Os meus scripts já fazem isso e podem ser aproveitados.

#### C4. Os testes gastam metade do tempo num detalhe de configuração

- **Classificação:** melhoria. Sua decisão de 24/12 está envolvida (pergunta P3).
- **O que acontece:** o SQLite é compilado sem otimização nos testes. O motivo escrito no `Cargo.toml` é "o SQLite será trocado um dia" (24/12), e hoje a decisão é ficar só com SQLite. Medi o mesmo teste: 6,0 segundos do jeito atual, 3,3 a 3,7 com otimização. A rodada completa da `main` gasta cerca de 7.000 segundos de teste em cada máquina.
- **Correção proposta:** mudar um número no `Cargo.toml` e apagar o comentário. Compilar o SQLite uma vez demora um pouco mais, e o resultado fica guardado.
- **Risco:** nenhum para a biblioteca, porque só vale nos testes.

#### Itens pequenos

| Código | O que é | Classificação |
|---|---|---|
| C5 | Quem baixa o projeto e roda os testes recebe falhas "arquivo não encontrado", porque os arquivos de amostra moram no outro repositório. O comando que os busca (`tools/import-test-fixtures.sh`) só é explicado em `reference/elzevir-misc.md`, não no `CLAUDE.md`, no `AGENTS.md` nem no `README`. Cada chat novo pode perder tempo nisso | Melhoria |
| C6 | As tarefas automáticas ficam em laços que ninguém vigia. Se um laço morrer, a tela de tarefas mostra o atraso só depois de um dia. Não vi acontecer, e o trabalho em si roda protegido | Risco possível, baixo |
| C7 | A limpeza de arquivos soltos do repositório digital só roda pela linha de comando (`repository_cli.rs`). Quem usa só as telas nunca a roda, e o disco cresce devagar | Melhoria, baixa |
| C8 | Os avisos de vencimento de cadastro e os lembretes de reserva têm um segundo passo depois da rodada do dia. Se esse passo falhar, a falha só aparece no registro do servidor, não na tela | Risco possível, baixo |
| C9 | 42 arquivos de teste usam o relógio de verdade e há 170 esperas fixas. É a causa mais comum de teste que falha às vezes. Hoje está controlado | Melhoria, baixa |

### 3.2 Coerência

**Resumo:** para um código escrito por tantos chats, é muito coerente. As camadas da arquitetura são respeitadas, os nomes no banco seguem um padrão só e a mesma conta com uma só permissão recebe a mesma recusa em todas as telas. O problema se repete num ponto: **peças pequenas de uso geral** (ler um preço, tirar acentos, ler uma data guardada, avisar um erro) foram escritas de novo a cada módulo, e as cópias já discordam. Vários defeitos da seção 2 vêm daí.

#### K1. Datas guardadas são lidas em 20 lugares, cada um do seu jeito

- **Classificação:** melhoria que resolve um defeito confirmado (B18).
- **Hoje:** cada arquivo tem a sua pequena função para ler prazo e momento. Todas têm a mesma fraqueza do B18, e a correção teria de ser feita 20 vezes. Além disso há 29 leitores de data em texto, em 25 arquivos, e dois leitores de data do Excel, um certo e um errado (B5).
- **Padrão que recomendo:** uma função para prazo, uma para momento e uma para data de planilha, num lugar só. **Por quê:** a regra fica testada uma vez, e o próximo chat encontra a peça pronta.

#### K2. O mesmo preço é aceito numa tela e recusado em outra

- **Classificação:** defeito confirmado na importação MARC (B19); nas outras telas, melhoria.

| Onde se digita ou se importa | `45,90` | `R$ 45,90` | `1.234,56` | Quando não entende |
|---|---|---|---|---|
| Balcão: pagamento, débito, caixa (`typed_amount`) | aceita | recusa | aceita | avisa |
| Exemplar: grade, lote e planilha (`cents`) | aceita | recusa | **recusa** | avisa |
| Importação MARC (`cents`, a mesma função) | aceita | **some** | **some** | **não diz nada** |
| Aquisição: pedido e orçamento (`Amount::parse`) | conforme o idioma | recusa | conforme o idioma | avisa |
| Arquivo de pedidos do fornecedor (`munged_price`) | aceita | aceita | aceita | mostra "preço incerto" |

- **Está também no lugar errado:** a grade de exemplares, a planilha e o balcão sem internet pedem a leitura do preço a um módulo do MARC (`marc_mapping/items.rs`). Pela arquitetura, o MARC fica só na fronteira.
- **Padrão que recomendo:** um leitor só, no domínio, que aceite o sinal da moeda e o ponto de milhar e **recuse** o que for ambíguo, como `1.234` (mil duzentos e trinta e quatro ou um e vinte e três?). É o que o balcão já faz. Ficam de fora duas leituras que copiam o Koha de propósito: as regras de circulação (`rule_money`) e o SIP2.

#### K3. "Tirar os acentos" está escrito 14 vezes

- **Classificação:** melhoria.
- **Hoje:** 14 arquivos têm a sua versão, com diferenças pequenas: umas tiram espaços das pontas, outras trocam pontuação por espaço. O efeito que se vê é na conferência de nome repetido: alguns cadastros recusam "Público" quando já existe "publico" (listas, motivos de ajuste); outros só ignoram maiúsculas, e nem todas, porque "Ú" e "ú" contam como letras diferentes (tipos de restrição, formas de pagamento, etiquetas, perfis); e outros só recusam o nome exatamente igual (bibliotecas, localizações, coleções, políticas e categorias).
- **Padrão que recomendo:** uma função no domínio, e a mesma regra ensinada ao banco. É a mesma peça que corrige a ordem alfabética (B20). Para nomes repetidos, o padrão deveria ser "sem acento e sem maiúscula", que é como uma pessoa lê.
- **Cuidado:** cadastros que já têm dois nomes parecidos continuam como estão; só o próximo nome repetido é recusado.

#### K4. A regra do prazo do "já devolvi" existe em duas cópias que discordam

- **Classificação:** defeito confirmado no código; **sem efeito hoje**, porque o programa usa só uma delas.
- **O que acontece:** quando o leitor diz que devolveu e o livro não aparece, a biblioteca pode escolher em quantos dias ele é dado por perdido. Há duas funções para isso no mesmo arquivo. Com 30 dias e reclamação em 01/12, a que o programa usa (`term_over`) dá o livro por perdido em 31/12. A outra (`term_passed`), que só um teste usa, diz 01/01.
- **Por que importa:** o teste "aprova" uma regra que não é a que roda. Quem for mexer nisso pode consertar a cópia errada.
- **Onde fica:** `crates/elzevir-domain/src/return_claim.rs`, linhas 96 e 181.
- **Correção proposta:** apagar `term_passed` e passar o teste dela para `term_over`.

#### K5. O aviso de erro interno é refeito em cada módulo

- **Classificação:** melhoria; é a raiz do B3.
- **Hoje:** contei 53 cópias da função "indisponível", 92 cópias da que embrulha um erro do banco, 47 da que diz "o gravador respondeu outra coisa" e 62 tipos de erro com a mesma opção "indisponível". Em quase todas, a causa se perde no caminho.
- **Padrão que recomendo:** registrar a causa nos **dois** lugares por onde tudo passa (a leitura do banco e o gravador). Isso resolve o B3 sem tocar nas cópias. Trocar as cópias por uma função comum pode ser feito aos poucos, quando cada arquivo for mexido por outro motivo. **Não recomendo** um PR grande só para isso.

#### K6. Cada módulo decidiu sozinho como se proteger de clique duplo, edição ao mesmo tempo e número repetido

- **Classificação:** melhoria; é a raiz de B1, B4, B8 e B10.

| Problema | Jeitos que existem hoje | Padrão que recomendo |
|---|---|---|
| Clique duplo e reenvio | Marca de envio único em dinheiro e em alguns cadastros; regra dos 5 minutos no empréstimo e na devolução; nada em 27 formulários | Trava única no navegador para todos, e marca de envio único onde há dinheiro ou bloqueio de leitor |
| Duas pessoas editando | `row_version` em 27 formulários; `ReadMark` em 2; nada em 13 | `row_version` onde a tabela já tem; `ReadMark` onde não tem, porque não muda o banco |
| Número do cadastro novo | O banco nunca repete em 34 tabelas; leitores e acervo olham o histórico; 13 cadastros repetem | A função dos leitores, para todos os que têm Histórico |

#### K7. O estado do exemplar segue três ordens diferentes

- **Classificação:** melhoria, baixa. Lido no código.
- **Hoje:** quando um exemplar tem dois estados ao mesmo tempo (por exemplo, perdido **e** com baixa), o texto da tela diz "perdido", a cor é a de "baixa", e a API segue uma terceira ordem. Além disso, um exemplar encomendado e ainda não recebido aparece como "encomendado" no catálogo público e como "não emprestável" na API.
- **Onde fica:** `web/src/opac.rs` (`status_key`), `app/src/catalog.rs` (`signal`), `web/src/api/mod.rs` (`item_status`).
- **Padrão que recomendo:** uma função só decide o estado; texto, cor e API leem dela. A API ganha o valor `on_order`, o que é uma mudança de contrato e precisa do seu "aprovo".

#### K8. Especificações com endereços velhos

- **Classificação:** melhoria, baixa. Quase tudo o que as especificações citam existe. As exceções:

| Documento | Cita | O que há hoje |
|---|---|---|
| `code-tables.md`, linha 67 | `elzevir-app/src/koha_codes.rs` | o arquivo mudou de lugar |
| `complete-bibframe.md`, linha 23 | `bibframe-model-missing.txt` | não existe mais |
| `linking-entries.md`, linha 105 | `elzevir/tests/title_history.rs` | não existe mais |
| `universal-import.md`, linhas 640 e 641 | `docs/magic-import.md` e `docs/field-mapping.md` | não existem mais |
| ADR 0015, linha 29 | `import-header-aliases.tsv` | não existe mais |
| `notices.md` | item "17a" | aparece duas vezes, com textos diferentes |
| `Cargo.toml`, linha 136 | "o SQLite será trocado um dia" | contradiz a decisão de ficar só com SQLite (P3) |

#### Itens pequenos

| Código | O que é | Classificação |
|---|---|---|
| K9 | De 422 formulários da equipe, 261 conferem a permissão antes de ler o que foi digitado, e cerca de 141 depois. A recusa funciona nos dois casos. O padrão deveria ser "antes", porque a pessoa sem permissão recebe a resposta certa em vez de "campo inválido" | Melhoria, baixa |
| K10 | Etiquetas e carteirinhas são módulos gêmeos (cerca de 460 linhas quase iguais só na gravação dos lotes, com 61 linhas de diferença). **Não recomendo juntar agora:** funcionam, têm testes e as permissões são diferentes. Só vale se surgir um terceiro tipo de lote | Melhoria opcional |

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

### T13. O horário de verão volta (B18)

```rust
// Empréstimo feito hoje; depois a tabela de fusos muda e o mesmo dia passa a ter -02:00.
circ(&world, Checkout(.. "T0C0" ..)).unwrap();   // due = 2027-01-14T23:59:00-03:00[America/Sao_Paulo]
world.db.execute("UPDATE loans SET due = replace(due, '-03:00[', '-02:00[') WHERE item_id = ..", []);
assert!(read_in(&world, "T0C0", 0).is_ok());                       // hoje: erro, não devolve
assert!(circ(&world, ChargeOverdues { at: em_40_dias }).is_ok());  // hoje: erro, multa de ninguém
```

O teste curto troca a diferença no texto guardado, que é o mesmo desencontro visto pelo outro lado. `dst_returns.py` faz a prova completa: um servidor de verdade, com a tabela de hoje (`before`) e depois com a tabela em que o horário de verão volta (`act dst`), e a mesma sequência com a tabela de hoje como controle (`act normal`).

### T14. Preço na importação MARC (B19)

```python
prices = ['45.90', '45,90', 'R$ 45,90', '1.234,56', '1234,56', '45,9', '45,900', '']   # 952 $g e $v
# importar pela página, ver a prévia e confirmar
# gravado em items.price_cents: 4590, 4590, None, None, 123456, 4590, None, None
```

### T15. Ordem dos nomes (B20)

```python
nomes = ['Alves', 'Ávila', 'Élcio', 'Barros', 'Zanetti', 'da Costa', 'Óliver', 'Moura']
b.open('/equipe/leitores?q=Teste')
# ordem na página: Alves, Barros, Moura, Zanetti, da Costa, Ávila, Élcio, Óliver
```

### T16. As 81 regras estragadas de propósito (3.1)

Cada uma foi estragada sozinha, numa cópia, e os testes do projeto rodaram contra ela. Só a que está marcada passou despercebida.

- **Multa:** a carência deixa de valer; o teto da multa deixa de valer; cobra no começo do período em vez do fim (e o contrário); a multa passa do preço do exemplar; dias fechados contam na multa; o limite de multas por leitor (MaxFine) deixa de valer; a rodada diária cobra também com a biblioteca fechada; a rodada diária multa também exemplar perdido; a devolução atrasada não calcula a multa; a multa continua aberta (crescendo) depois da devolução.
- **Prazo:** o prazo cai em dia fechado; a renovação usa o prazo do empréstimo; o prazo passa do fim da matrícula; a data fixa 'no máximo' deixa de valer.
- **Calendário:** feriado anual deixa de ser fechado; dia aberto por exceção conta como fechado.
- **Empréstimo:** dívida igual ao limite já bloqueia; leitor suspenso leva emprestado; leitor com matrícula vencida leva emprestado; exemplar baixado é emprestado; exemplar reservado para outro é emprestado sem aviso; a idade mínima da obra deixa de valer; a dívida da família deixa de contar; matrícula que termina hoje já conta como vencida; a leitura repetida em 5 minutos deixa de ser percebida.
- **Renovação:** permite uma renovação a mais; renova antes da hora permitida; renova mesmo com reserva de outro leitor; renova mesmo com atraso, quando a regra bloqueia; renova mesmo com dívida acima do limite; o fim da renovação automática (dias) deixa de valer; a taxa de empréstimo não é cobrada na renovação.
- **Suspensão:** a carência não é descontada dos dias de suspensão; o máximo de dias deixa de valer; a devolução atrasada não suspende.
- **Dinheiro:** o pagamento quita as dívidas na ordem contrária; aceita pagamento maior que a dívida; estornar um pagamento não devolve a dívida; o mesmo pagamento enviado duas vezes não é reconhecido; achar o exemplar perdido não devolve a cobrança; a taxa por dia cobra um dia a mais; o desconto da categoria deixa de valer; o pagamento não fica ligado à sessão aberta do caixa.
- **Reservas:** a fila atende do último para o primeiro; permite uma reserva a mais que o limite; o último dia de retirada fica um dia depois; o limite de transferência entre unidades deixa de valer; reserva suspensa recebe o exemplar; a fila não é renumerada quando alguém sai; a reserva nova entra na frente da fila; o leitor não é avisado de que a reserva chegou; a taxa de reserva não retirada não é cobrada.
- **Devolução:** aceita devolução numa unidade que a rede não permite; o exemplar de outra unidade não é mandado de volta; a transferência continua aberta depois de o exemplar chegar; a transferência continua aberta depois de o exemplar ser emprestado.
- **Perdidos:** o atraso longo vira 'perdido' um dia depois.
- **Avisos:** o aviso antes do prazo sai fora do dia; os avisos do dia saem de novo a cada hora.
- **Privacidade:** quem não guarda histórico fica ligado ao livro devolvido; apagar os dados deixa o CPF.
- **Vinda do Koha:** o empréstimo chega sem o número de renovações; o empréstimo chega com o prazo igual ao dia do empréstimo; a reserva suspensa chega ativa; a reserva que espera na prateleira volta para a fila; quem não quis guardar histórico passa a guardar; a restrição já vencida volta a valer; **de duas suspensões fica a que acaba antes (ninguém percebeu)**; a dívida chega com o valor inteiro, sem o que já foi pago; a matrícula chega sem validade; a consulta local chega como empréstimo comum.
- **Importação MARC:** o exemplar perdido chega disponível; 12,50 vira 1250,00; código de barras repetido dentro do arquivo é aceito; código de barras que já existe no acervo é aceito; ISBN com dígito errado é aceito como certo.
- **Permissões:** o gravador deixa de conferir a permissão; a conta desligada continua gravando.
- **Histórico:** o que foi feito não aparece no histórico da pessoa ou do exemplar.
- **Catálogo público:** o exemplar escondido aparece na lista do OPAC.
- **Autoatendimento (SIP2):** o terminal aceita senha errada do leitor.
