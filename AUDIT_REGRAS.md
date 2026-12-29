# Auditoria de regras, configurações e biblioteconomia do Elzevir (Fase 1)

- **Versão auditada:** `ee13a561964982adfde553d70798a923efc58940` (main de 27/12/2026, 22h19). Toda a Fase 1 usou só ela.
- **Koha de comparação:** 26.05.06, o mesmo que o projeto usa como referência.
- **Fora do escopo:** o empréstimo entre bibliotecas, ainda em construção, e a troca do SQLite pelo Turso. Os problemas de tela estão só listados, para o chat 2.
- **Nada foi alterado** no programa, nas configurações nem no banco. O único arquivo novo é este.
- **Como foi testado:** uma cópia própria do Elzevir, com pessoas, livros e valores inventados. "Sonda" é um teste pequeno que escrevi para provocar um caso e mostrar o resultado. As sondas não estão neste ramo.

Este relatório tem oito partes:

1. [Resumo em uma página](#1-resumo-em-uma-página)
2. [Achados por área e gravidade](#2-achados-por-área-e-gravidade)
3. [Mapa das configurações](#3-mapa-das-configurações)
4. [Comparação com o Koha](#4-comparação-com-o-koha)
5. [O que não foi verificado, e por quê](#5-o-que-não-foi-verificado-e-por-quê)
6. [Problemas de tela, para o chat 2](#6-problemas-de-tela-para-o-chat-2)
7. [Plano de PRs](#7-plano-de-prs)
8. [Perguntas para o Paulo](#8-perguntas-para-o-paulo)

No fim há dois apêndices: a conferência dos achados de outras auditorias e o roteiro usado no Koha de teste.

---

## 1. Resumo em uma página

**O básico do balcão está certo.** Emprestar, devolver, renovar, reservar, calcular prazo e multa dão o resultado do Koha nos casos comuns. A multa somada dia a dia, a multa de uma rodada só depois de dias parada e a multa calculada na devolução deram o mesmo total em 22 combinações. Nenhuma das 307 escolhas da tela é enfeite: todas mudam alguma coisa.

**Os erros estão nas combinações, no tempo e na chegada do Koha.** Achei 125 pontos: 4 críticos, 36 altos, 56 médios e 29 baixos. Muitos são silenciosos: o resultado sai errado e ninguém no balcão é avisado.

**Os 10 mais graves**, do pior para o menos pior:

1. **A pessoa paga a multa, a multa diminui depois, e o dinheiro some.** Acontece com a caixa de devolução: paga-se R$ 2,00 no balcão e depois se descobre que o livro voltou no prazo. A multa vira zero, sem crédito, sem aviso e sem como reembolsar. (DIN-1)
2. **Livro perdido e depois achado pode devolver o dobro.** Se o pagamento foi anulado e lançado de novo, o Elzevir conta os dois. Um livro de R$ 45,00 gerou R$ 90,00 de crédito. (DIN-2)
3. **Informação que é só da equipe chega ao público.** Recado interno e dados de quem doou o livro saem em algumas cópias públicas do registro. (BIB-12)
4. **A troca do Koha pode apagar leitores vencidos que o Koha manteria.** Só atinge quem preencheu uma preferência que vem vazia, mas não tem volta. (KOH-1)
5. **Livro que sai do balcão já atrasado.** Se a data-limite do semestre passou e ninguém a trocou, o empréstimo vence no passado, sem pergunta. No teste, R$ 142,00 de multa na mesma hora. (EMP-2)
6. **Renovação automática que não anda e cobra de novo toda noite.** Com um teto de data alcançado, dez dias de atraso viraram R$ 55,00 em vez de R$ 10,00. (EMP-3)
7. **A página de regras aceita qualquer palavra e entende outra coisa.** "4 horas" virou 4 dias, "não" ligou a renovação automática e "diário" fez a multa nunca ser cobrada. A tela responde "Gravado". (CFG-1)
8. **Livro separado para uma pessoa é emprestado a outra, e a primeira perde a vez.** A reserva dela fica como "aguardando", vence, e ela pode ser cobrada por não ter buscado. (RES-1)
9. **Obra de consulta passa a sair emprestada depois da troca do Koha.** A marca "não emprestar" do tipo de material não vem, e o relatório da troca não diz. (KOH-3)
10. **Multa que deveria cair para zero continua inteira.** Se a biblioteca ficou fechada e isso foi lançado depois, a multa diminui, menos quando a conta certa é exatamente zero. (DIN-3)

**Logo atrás deles:** a limpeza automática pode apagar o responsável de uma criança ativa (AUT-5); cancelar um pedido já recebido tira os livros da estante e o gasto do fundo (ACQ-1); "dar por perdido" com zero dias, que também pode vir do Koha, cobra todos os atrasados na primeira hora (CFG-13); o desconto dado pela equipe vira crédito em dinheiro quando o livro perdido aparece (DIN-10); se o computador estiver desligado no dia exato, o aviso de atraso nunca sai (RES-3); avisos antigos saem semanas depois, para livro já devolvido (RES-4); uma mudança na lei do horário de verão pode travar as devoluções (EMP-1).

**Os 10 ainda existem na main atual?** Sim, os 10. Em 28/12/2026 a main estava em `b1ad5efc` (depois do PR 2188). Montei essa versão, repeti os 10 casos e os 10 erros aconteceram igual.

**Andamento:** o plano da parte 7 foi aprovado em 28/12/2026, com uma ordem nova, e as perguntas 1, 2, 5, 8 e 10 foram respondidas. No mesmo dia, os PRs 12, 21 e 16 passaram para o Codex. **O que recomendo:** começar pelos PRs obrigatórios, que tratam de dinheiro, dados pessoais e segurança, e não fazer nenhuma troca de verdade do Koha antes dos PRs 5, 9, 10, 16 e 17.

---

## 2. Achados por área e gravidade

### 2.1. Índice de todos os achados

São 125: 90 defeitos confirmados, 7 riscos possíveis, 21 melhorias e 7 dúvidas. O texto completo de cada um vem depois, por área e do mais grave para o menos grave.

**Como ler.** "Defeito confirmado" quer dizer que eu fiz o erro acontecer, ou que o código inteiro do caminho não deixa outra saída; quando foi só por leitura, o texto diz. "Onde" traz o arquivo, a linha e a função. Os nomes curtos em "Como reproduzir" (`p02`, `C01`, `a.py`) são as sondas: guardei todas fora deste ramo, para virarem os testes da Fase 2. Valores como `14200` estão em centavos. As pessoas e os livros são inventados. "Diante do Koha": *difere* é erro só do Elzevir; *igual ao Koha* é erro ou limite que o Koha também tem; *chega diferente* é o que muda na troca do Koha para o Elzevir. Salvo aviso, isso vem da leitura do código do Koha (veja a parte 4.5).

| Achado | Gravidade | Classe | Em uma frase | Diante do Koha | PR |
|---|---|---|---|---|---|
| DIN-1 | crítica | defeito confirmado | Quem pagou a multa e depois teve a multa diminuída perde o dinheiro, sem nenhum aviso | difere | 1 |
| DIN-2 | crítica | defeito confirmado | Livro perdido e achado devolve também o pagamento que tinha sido anulado | difere | 3 |
| BIB-12 | crítica | defeito confirmado | Informação que é só da equipe chega ao público por algumas saídas do registro | difere | 4 |
| KOH-1 | crítica | defeito confirmado | A primeira ligação do Elzevir apaga os dados de leitores vencidos que o Koha manteria | chega diferente | 5 |
| EMP-2 | alta | defeito confirmado | Data-limite vencida faz o livro sair já atrasado, com multa cheia, sem perguntar nada | difere | 7 |
| EMP-3 | alta | defeito confirmado | Renovação automática que não consegue estender o prazo se repete toda noite e cobra os mesmos dias várias vezes | igual ao Koha | 8 |
| CFG-1 | alta | defeito confirmado | A tela de regras de circulação aceita qualquer texto e troca o sentido sem avisar | difere | 12 |
| RES-1 | alta | defeito confirmado | Livro separado para um leitor é emprestado a outro, e a reserva do primeiro continua "aguardando retirada", vence e é cobrada | difere | 11 |
| KOH-3 | alta | defeito confirmado | Tipo de item "não emprestável" no Koha passa a ser emprestado | chega diferente | 9 |
| DIN-3 | alta | defeito confirmado | Na devolução de hoje, a multa que passou a valer zero continua sendo cobrada | difere | 2 |
| EMP-1 | alta | defeito confirmado | Quando o governo muda o horário de verão, livros emprestados não podem mais ser devolvidos e as multas da biblioteca inteira param | difere | 20 |
| EMP-6 | alta | defeito confirmado | Um prazo enorme digitado numa regra derruba o programa inteiro | não conferido | 21 |
| DIN-4 | alta | defeito confirmado | Depois de uma alegação de devolução cobrada por engano e retirada, o livro nunca mais é cobrado se se perder de verdade | só do Elzevir | 15 |
| DIN-5 | alta | defeito confirmado | Retirar a alegação de uma pessoa pode devolver a cobrança de outra | só do Elzevir | 15 |
| DIN-10 | alta | defeito confirmado | Reembolso ou desconto dado pela equipe não conta quando o livro é achado: a pessoa recebe duas vezes | igual ao Koha | 3 |
| RES-2 | alta | defeito confirmado | Reserva cancelada ou vencida durante a viagem: o livro chega, e o sistema manda guardá-lo na biblioteca errada | difere | 25 |
| RES-3 | alta | defeito confirmado | Se o computador estiver desligado no dia exato, o aviso de atraso nunca sai e o bloqueio nunca é aplicado | igual ao Koha | 23 |
| RES-4 | alta | defeito confirmado | Avisos velhos nunca caducam: saem semanas depois, para livro já devolvido e reserva já retirada | difere | 24 |
| RES-5 | alta | defeito confirmado | Na rede em que uma biblioteca separa cada reserva, a lista esconde reservas com mais de 2 dias | difere | 26 |
| AUT-1 | alta | defeito confirmado | Quem para de guardar o histórico de leitura continua com os livros antigos ligados ao nome, e a tela diz o contrário | igual ao Koha | 27 |
| AUT-3 | alta | defeito confirmado | Os avisos enviados formam um segundo histórico de leitura, sem prazo, até para quem não guarda histórico | difere | 27 |
| AUT-5 | alta | defeito confirmado | A limpeza automática apaga o responsável de uma criança ativa | difere | 6 |
| AUT-8 | alta | risco possível | Mudar em lote a data de fim da inscrição para o passado pode apagar muitos leitores no dia seguinte | igual ao Koha | 44 |
| CFG-6 | alta | defeito confirmado | Trocar o nome de uma categoria na tela impede o servidor de ligar de novo | difere | 34a |
| CFG-7 | alta | risco possível | No arquivo, zero dias quer dizer "apagar já"; na tela, zero quer dizer "nunca" | igual ao Koha | 6 |
| CFG-13 | alta | defeito confirmado | "Dar por perdido" com zero dias tira o livro da pessoa e cobra já no dia seguinte ao vencimento | igual ao Koha | 6 |
| KOH-2 | alta | defeito confirmado | Duas categorias de leitor com a mesma descrição viram uma só, e o prazo e o limite saem errados | chega diferente | 16 |
| KOH-4 | alta | defeito confirmado | Um exemplar com problema de tipo ou unidade faz a obra inteira ficar para trás, com todos os outros exemplares, empréstimos e reservas | chega diferente | 17 |
| KOH-5 | alta | defeito confirmado | A segunda reserva do mesmo leitor na mesma obra some, contada como "já migrada" | chega diferente | 16 |
| KOH-6 | alta | defeito confirmado | Leitor com "cartão perdido" ou "endereço incorreto" no Koha volta a poder pegar livros | chega diferente | 10 |
| KOH-7 | alta | defeito confirmado | Conta da equipe bloqueada no Koha chega liberada | chega diferente | 10 |
| KOH-8 | alta | defeito confirmado | O relatório que a direção aceita não mostra quase nenhuma das perdas acima, e a conferência não enxerga o que a troca não lê | chega diferente | 18 |
| BIB-1 | alta | defeito confirmado | Corrigir o nome de um autor apaga, no registro exportado, o segundo papel dele e o título da obra contida | difere | 31 |
| BIB-2 | alta | defeito confirmado | Campos comuns ficam guardados, mas o catálogo não mostra nem encontra, e a importação não avisa | difere | 33 |
| BIB-3 | alta | defeito confirmado | Um artigo copiado de outra biblioteca aparece "dentro" de um livro que não tem nada a ver | difere | 32 |
| BIB-4 | alta | defeito confirmado | O ISBN da coleção faz o volume 2 entrar no registro do volume 1 | igual ao Koha | 32 |
| ACQ-1 | alta | defeito confirmado | Dá para cancelar um pedido que já foi recebido, e isso apaga da estante os exemplares e o gasto | difere | 14 |
| ACQ-2 | alta | defeito confirmado | Apagar a cesta apaga também os livros já recebidos, e o aviso não diz isso | difere | 14 |
| ACQ-3 | alta | defeito confirmado | No fechamento do ano, reenviar a página soma a sobra do fundo de novo | igual ao Koha | 30 |
| ACQ-4 | alta | defeito confirmado | Cópias canceladas voltam a ser "pedidas" quando se desfaz um recebimento parcial | difere | 30 |
| EMP-7 | média | dúvida para o Paulo | Renovar um livro muito atrasado cobra duas vezes os mesmos dias | igual ao Koha | 40 |
| EMP-8 | média | risco possível | Servidor desligado por dias: a renovação automática não recupera os dias perdidos e cobra o período todo | igual ao Koha | 40 |
| EMP-9 | média | defeito confirmado | À noite, as multas rodam antes das renovações automáticas; no Koha é o contrário | difere | 22 |
| EMP-10 | média | dúvida para o Paulo | Renovação automática com "antes de" em branco sempre custa um dia de multa | igual ao Koha | 40 |
| EMP-14 | média | melhoria | Renovar pode encurtar o prazo ou não mudar nada, e a tela diz "renovado" | igual ao Koha | 8 |
| EMP-16 | média | defeito confirmado | A renovação feita quando a pessoa paga a multa não fica no histórico nem avisa ninguém | difere | 22 |
| DIN-6 | média | defeito confirmado | Com o teto de multas atingido, a devolução em dia (caixa) não tira a multa | igual ao Koha | 29 |
| DIN-7 | média | defeito confirmado | Exemplar sem preço: a taxa de processamento é cobrada duas vezes | igual ao Koha | 29 |
| DIN-8 | média | defeito confirmado | Com a regra "cobrar a multa ao achar", os dias antes da perda são cobrados duas vezes | igual ao Koha | 29 |
| DIN-9 | média | defeito confirmado | O prazo para devolver o dinheiro do livro perdido deixa de valer se o exemplar sumir da estante e aparecer | igual ao Koha | 29 |
| DIN-11 | média | defeito confirmado | Empréstimo por hora nunca suspende, e nenhuma tela diz isso | difere | 41 |
| DIN-14 | média | dúvida para o Paulo | Quem repôs o livro perdido com outro exemplar ganha crédito em dinheiro quando o original aparece | só do Elzevir | 41 |
| RES-6 | média | defeito confirmado | Senha do e-mail vencida ou cota diária esgotada: os avisos do dia são dados como falhos, e a tela culpa o endereço do leitor | igual ao Koha | 24 |
| RES-7 | média | defeito confirmado | Livro em viagem que é emprestado continua "a caminho" da outra biblioteca durante todo o empréstimo | difere | 25 |
| RES-8 | média | defeito confirmado | O livro atende a uma reserva daqui, mas o próximo passo diz para enviá-lo a outra biblioteca | difere | 25 |
| RES-9 | média | melhoria | Num servidor ligado dia e noite, avisos por WhatsApp e SMS saem de madrugada | difere | 42 |
| RES-10 | média | melhoria | Depois que a rotina cancela a reserva vencida, ninguém é avisado de tirar o livro da estante de reservas | igual ao Koha | 42 |
| RES-11 | média | melhoria | Ao separar o livro, a equipe não fica sabendo que o leitor não será avisado | igual ao Koha | 42 |
| RES-13 | média | dúvida para o Paulo | A reserva feita no autoatendimento passa por travas que valem para o leitor no site | igual ao Koha | 42 |
| AUT-2 | média | defeito confirmado | Juntar cadastros dá histórico de leitura a quem escolheu não ter | igual ao Koha | 28 |
| AUT-4 | média | defeito confirmado | Quatro ações do registro ainda guardam o leitor depois que o empréstimo ou a reserva acabou | só do Elzevir | 27 |
| AUT-7 | média | dúvida para o Paulo | Juntar um cadastro duplicado solta os vínculos de responsável dele | igual ao Koha | 28 |
| AUT-S1 | média | defeito confirmado | Em rede com "cada unidade vê só os seus leitores", a separação entre as unidades tem uma brecha | difere | 13 |
| AUT-S2 | média | defeito confirmado | Trocar a senha não encerra todos os acessos que já estavam abertos | só do Elzevir | 13 |
| AUT-S3 | média | defeito confirmado | A proteção contra tentativas de adivinhar a senha do leitor tem uma falha | difere | 13 |
| CFG-2 | média | defeito confirmado | Duas tarifas aceitam vírgula e perdem os centavos | igual ao Koha | 12 |
| CFG-3 | média | defeito confirmado | "Desfazer" não volta ao valor que a instalação gravou | só do Elzevir | 34 |
| CFG-4 | média | defeito confirmado | Quem salva uma página de regras aberta há mais tempo desfaz a mudança do colega | igual ao Koha | 34 |
| CFG-5 | média | defeito confirmado | Três perguntas têm mais opções do que a tela consegue gravar | difere | 34 |
| CFG-8 | média | defeito confirmado | O filtro do código de barras não vale em todos os lugares | difere | 43 |
| CFG-9 | média | melhoria | Valores do `elzevir.toml` que passam sem erro ou com erro que não ajuda | igual ao Koha | 43 |
| CFG-14 | média | melhoria | Prazo de privacidade em branco aparece como "Não definido", sem dizer que isso é guardar para sempre | difere | 6 |
| KOH-9 | média | defeito confirmado | Se o computador da troca não estiver no fuso da biblioteca, todos os empréstimos vencem três horas antes | chega diferente | 19 |
| KOH-10 | média | defeito confirmado | Código escrito com outra caixa ("liv" em vez de "LIV") vira outro tipo, ou perde leitor, empréstimo e obra | chega diferente | 19 |
| KOH-11 | média | defeito confirmado | Dívida que no Koha não bloqueia passa a bloquear o empréstimo | chega diferente | 19 |
| KOH-12 | média | defeito confirmado | Restrição que deveria cair quando o leitor paga continua para sempre | chega diferente | 19 |
| KOH-13 | média | defeito confirmado | Limite por "tipo pai" aparece como aplicado e não limita nada | chega diferente | 19 |
| KOH-14 | média | defeito confirmado | Reserva que só aceitava um tipo de item passa a aceitar qualquer um | chega diferente | 19 |
| KOH-15 | média | defeito confirmado | A descrição e a observação das cobranças feitas à mão se perdem | chega diferente | 19 |
| KOH-16 | média | defeito confirmado | Leitor "estatístico" do Koha passa a levar livro de verdade | chega diferente | 19 |
| KOH-17 | média | defeito confirmado | Unidade que não recebe reservas para retirada passa a receber | chega diferente | 19 |
| KOH-24 | média | dúvida para o Paulo | A cobrança automática de item perdido pode começar onde o Koha não fazia | chega diferente | 5 |
| BIB-5 | média | defeito confirmado | Corrigir o autor não corrige a mesma pessoa como assunto, e ninguém é avisado | difere | 35 |
| BIB-6 | média | defeito confirmado | Registro criado no Elzevir sai sem número próprio e, se voltar, duplica | difere | 35 |
| BIB-7 | média | defeito confirmado | Título uniforme com partes junta obras diferentes como se fossem a mesma | só do Elzevir | 36 |
| BIB-8 | média | defeito confirmado | "org." (organizador) vira "Originador", e "rev." (revisor) vira "Resenhista" | difere | 35 |
| BIB-9 | média | defeito confirmado | Procurar pelo ISBN no campo ISBN falha quando o livro tem a outra forma, ou quando o número veio com pontuação | difere | 35 |
| BIB-10 | média | defeito confirmado | A forma de nome que a biblioteca já rejeitou volta com a próxima importação | só do Elzevir | 35 |
| BIB-13 | média | melhoria | Exemplar que chega só com CDU ou com a classificação do Congresso fica sem número de chamada | só do Elzevir | 36 |
| BIB-14 | média | melhoria | Importação grande que para no meio não perde nada, mas as telas não mostram o caminho para continuar | só do Elzevir | 46 |
| ACQ-5 | média | defeito confirmado | Salvar um fundo aberto antes apaga, sem aviso, o que outra pessoa mudou | igual ao Koha | 30 |
| ACQ-6 | média | defeito confirmado | Clique duplo grava duas vezes o ajuste da nota, a linha do pedido e o orçamento | igual ao Koha | 30 |
| ACQ-7 | média | defeito confirmado | "Não sai" marca um fascículo na tela e o sistema pula outro | igual ao Koha | 38 |
| ACQ-8 | média | defeito confirmado | Fascículo que a biblioteca marcou como perdido continua na lista do que ela tem, no OPAC e no MARC | igual ao Koha | 38 |
| ACQ-9 | média | defeito confirmado | A data do recebimento aceita qualquer ano e vira a data de aquisição do exemplar | não conferido | 38 |
| ACQ-10 | média | defeito confirmado | "Retirado", "Baixado" e "Descartado" são a mesma situação do exemplar, e "retirado" também quer dizer outra coisa | só do Elzevir | 39 |
| EMP-11 | baixa | defeito confirmado | O aviso de empréstimo sai em nome da unidade errada quando a rede escolhe outra unidade para as regras | difere | 40 |
| EMP-12 | baixa | defeito confirmado | Desfazer um empréstimo não devolve o estado do exemplar que o próprio empréstimo mudou | só do Elzevir | 40 |
| EMP-13 | baixa | risco possível | Uma confirmação vale também para o que apareceu depois da pergunta | igual ao Koha | 40 |
| EMP-15 | baixa | melhoria | Dia fechado lançado depois não adia os vencimentos já dados, e não há como adiar em lote | difere | 40 |
| EMP-17 | baixa | dúvida para o Paulo | Renovar tira o bloqueio por atraso, mesmo quando a biblioteca escolheu que só a equipe o tira | igual ao Koha | 40 |
| DIN-12 | baixa | melhoria | A devolução anuncia "Multa por atraso: 5,00" mesmo quando a multa já foi paga | só do Elzevir | 41 |
| DIN-13 | baixa | defeito confirmado | O recibo por e-mail do pagamento no terminal esquece parte do que foi pago | não conferido | 41 |
| DIN-15 | baixa | melhoria | Anular um reembolso em dinheiro lançado por engano deixa a pessoa devendo, e a gaveta não volta sozinha | igual ao Koha | 41 |
| RES-12 | baixa | melhoria | Livro perdido, enviado à mão ou com a viagem cancelada: a reserva separada fica no estado antigo | igual ao Koha | 42 |
| RES-14 | baixa | melhoria | Em rede, o fim da restrição por atraso é decidido pela regra da unidade do livro devolvido, e não pela de cada livro que ainda falta | igual ao Koha | 42 |
| AUT-9 | baixa | melhoria | Uma mensagem de empréstimo repetida pelo terminal gasta uma renovação | igual ao Koha | 44 |
| AUT-10 | baixa | melhoria | Depois de juntar cadastros, a mesma pessoa fica duas vezes na fila do mesmo título | igual ao Koha | 28 |
| AUT-S4 | baixa | defeito confirmado | Uma proteção de senha dos terminais de autoatendimento está incompleta | difere | 13 |
| CFG-10 | baixa | melhoria | Números sem limite máximo nas escolhas da tela | igual ao Koha | 43 |
| CFG-11 | baixa | melhoria | A tela de regras não avisa que a multa sem intervalo não cobra nada | igual ao Koha | 43 |
| CFG-12 | baixa | melhoria | O registro diz menos do que o programa faz em três escolhas | só do Elzevir | 43 |
| CFG-15 | baixa | defeito confirmado | A página que mostra a configuração em vigor não enxerga o formato de código de barras escolhido na tela | só do Elzevir | 46 |
| KOH-18 | baixa | melhoria | Valor recusado não diz o que vai valer no lugar | chega diferente | 44 |
| KOH-19 | baixa | risco possível | No dia da troca, os avisos de "vence amanhã", renovação e carteirinha podem sair duas vezes | chega diferente | 44 |
| KOH-20 | baixa | defeito confirmado | Com `item-level_itypes` desligado, o prazo muda e o relatório só diz "funciona de um jeito fixo" | chega diferente | 44 |
| KOH-21 | baixa | defeito confirmado | Reserva marcada "sempre por último" perde a marca | chega diferente | 44 |
| KOH-22 | baixa | risco possível | Opções por categoria e por tipo que o Koha tem somem sem aviso | chega diferente | 44 |
| KOH-23 | baixa | risco possível | Hora do pedido de cancelamento de reserva chega três horas adiantada | chega diferente | 44 |
| KOH-25 | baixa | melhoria | A biblioteca que não usava "o leitor diz que já devolveu" passa a ter o recurso ligado | chega diferente | 44 |
| BIB-11 | baixa | defeito confirmado | UNIMARC perde o periódico do artigo, a nota de tese, o elenco e o código de barras do produto, sem dizer | só do Elzevir | 37 |
| ACQ-11 | baixa | defeito confirmado | Vários conceitos têm dois ou três nomes, e o verificador de termos não percebe | só do Elzevir | 39 |
| ACQ-12 | baixa | defeito confirmado | O texto do calendário promete uma regra que a biblioteca pode ter desligado | só do Elzevir | 39 |
| ACQ-13 | baixa | defeito confirmado | Numa cesta reaberta, "retirar" uma linha recebida em parte dá erro cru | só do Elzevir | 38 |
| ACQ-14 | baixa | melhoria | Frete ou ajuste sem fundo não entra em conta nenhuma, e a tela não avisa | igual ao Koha | 38 |

### 2.2. Empréstimo, renovação, vencimento, calendário e limites

#### EMP-1: Quando o governo muda o horário de verão, livros emprestados não podem mais ser devolvidos e as multas da biblioteca inteira param

- Classe: defeito confirmado (depende de um fato externo: a lei do fuso mudar entre o empréstimo e o vencimento)
- Gravidade: alta (parada do balcão)
- Onde: `crates/elzevir-store/src/renewals.rs:59` (`zoned`), `overdue_fines.rs:147` (`loans_out`), `loan_desk.rs:102` (`loans`), `situation.rs:26` (`overdue_loans`), `returns.rs:153` (`moment`). O vencimento é gravado como texto com o deslocamento e o nome do fuso (`2026-12-03T23:59:00-03:00[America/Sao_Paulo]`) e lido com `parse::<Zoned>()`, que por padrão recusa o texto se o deslocamento não for o que a tabela de fusos diz hoje.
- O que acontece: cada empréstimo guarda "-03:00". Se o horário de verão voltar (ou mudar, como no Paraguai em outubro de 2024) e o computador receber a tabela nova, todo empréstimo que vence depois da mudança fica ilegível. O leitor não abre, a devolução e a renovação dão erro interno, e a rodada de multas e a de avisos de atraso param para a biblioteca inteira, porque um só empréstimo ilegível derruba a rodada toda.
- Como reproduzir: `p22a` empresta com a tabela normal; `p22b` abre a mesma base com uma tabela de fusos em que o horário de verão volta em 29/11/2026 (`TZDIR` apontando para ela). Resultado real:
  ```
  P22b now = 2026-12-07T10:00:00-02:00[America/Sao_Paulo]
     patron's loans = Err(Unavailable("... datetime has offset `-03`, but the time zone `America/Sao_Paulo` ... unambiguously has offset `-02`"))
     return of 0001 = Err(Storage(Sqlite("Conversion error from type Text at index: 2 ...")))
     fines of the night, whole library = Err(Storage(...))
     overdue notices = Err(Storage(...))
     return of 0002, due before the change = Ok("ok")
  ---- a mesma base, com a tabela antiga: tudo Ok
  ```
- No Koha: o vencimento é gravado sem deslocamento (`date_due` é data e hora local, `C4/Circulation.pm:3673`, `strftime('%Y-%m-%d %H:%M')`), então a mudança da lei não estraga nada. Não está nos desvios registrados.
- Efeito no dia a dia da biblioteca: no dia em que a atualização do sistema trouxer o fuso novo, o balcão para de receber livros e ninguém entende por quê. No Brasil o assunto volta todo ano; em outros países muda com frequência.
- Correção proposta: ler o texto pedindo que, em caso de conflito, valha a hora local escrita (em `jiff`, `OffsetConflict::AlwaysTimeZone`), num único leitor usado por todos; e fazer as rodadas da noite pularem e contarem um empréstimo ilegível em vez de pararem.
- Testes necessários: uma base com deslocamento diferente do da tabela, passando por abrir leitor, devolver, renovar, emprestar outro, multas, avisos, renovação automática e relatórios.

#### EMP-2: Data-limite vencida faz o livro sair já atrasado, com multa cheia, sem perguntar nada

- Classe: defeito confirmado
- Gravidade: alta (cobrança errada e silenciosa)
- Onde: `crates/elzevir-store/src/loans/mod.rs:646` (`ask_past_due`), que só confere a data quando o balcão a escolheu à mão; `checked` (mesmo arquivo, linha 1161) não confere a data que as regras calcularam.
- O que acontece: a regra "Data-limite de devolução" (por exemplo, 30/06, fim do semestre) fica esquecida depois da data. Todo empréstimo novo sai com vencimento em 30/06, no passado. Nenhuma pergunta, nenhum aviso, e a primeira rodada de multas cobra desde 30/06.
- Como reproduzir: `p02`. Regras: prazo 14, multa 1,00 por dia, data-limite 2026-06-30 comparação 0 (ou -1, ou sem comparação). Empréstimo em 19/11/2026 sem confirmação:
  ```
  P2 hard exact past: lend 2026-11-19 unconfirmed = Ok(CheckedOut { ... due: 2026-06-30T23:59:00-03:00, alerts: [] ... })
     charged OverduesCharged { overdue: 1, charged: 1 }
     account: OVERDUE UNRETURNED 14200/14200      <- R$ 142,00 uma hora depois de emprestar
  ```
  O mesmo com a comparação "-1" (teto) e sem comparação.
- No Koha: `CanBookBeIssued` calcula o vencimento e pede confirmação (`INVALID_DATE`) sempre que ele é anterior a agora, tenha sido escolhido ou calculado (`C4/Circulation.pm:868-870`). Não está nos desvios registrados; `checkout.md`, item 34, cita `INVALID_DATE` só para a data escolhida.
- Efeito no dia a dia da biblioteca: escola ou faculdade que usa data-limite e esquece de trocar no semestre seguinte. O leitor sai com o livro e recebe cobrança no mesmo dia. No autoatendimento também, sem ninguém para notar.
- Correção proposta: aplicar `ask_past_due` ao vencimento que vai valer (o calculado ou o escolhido); no autoatendimento, recusar. Na tela das regras, avisar que a data-limite já passou.
- Testes necessários: data-limite passada com as três comparações, no balcão, na lista de códigos, no autoatendimento e no simulador.

#### EMP-3: Renovação automática que não consegue estender o prazo se repete toda noite e cobra os mesmos dias várias vezes

- Classe: defeito confirmado (o Koha faz igual, pela leitura do código; não está registrado)
- Gravidade: alta (cobrança errada e silenciosa)
- Onde: `crates/elzevir-store/src/renewals.rs:861` (`auto_renew_loan`) e `:690` (`apply`): nenhum dos dois confere se o novo vencimento é depois do antigo.
- O que acontece: quando há um teto (data-limite) ou "devolver antes do fim do cadastro" ligado e o cadastro acabou, a renovação automática dá a mesma data de antes. O programa conta como renovação feita, fecha a multa e, na noite seguinte, faz tudo de novo, cobrando outra vez desde a mesma data. A multa cresce 1+2+3+4... e as renovações se gastam uma por noite.
- Como reproduzir: `p20`. Prazo 7, renovação automática ligada, 10 renovações, multa 1,00 por dia, teto em 09/11, rodadas de 9 a 19/11:
  ```
  P20 ceiling 2026-11-09
     loans: 2026-11-09T23:59 ren=10 res=auto_renew_final
     account: OVERDUE RENEWED 100 | 200 | 300 | 400 | 500 | 600 | 700 | 800 | 900 | 1000
     total charged: 5500      <- R$ 55,00; dez dias de atraso valem R$ 10,00
  P20 enrolment ended 2026-11-09, return before expiry
     total charged: 5500
  ```
- No Koha: `attempt_auto_renew` chama `AddRenewal` sem comparar as datas (`Koha/Checkout.pm:218`), `AddRenewal` fecha a multa como `RENEWED` e a rodada seguinte abre outra (`C4/Circulation.pm:3610-3631`, `C4/Overdues.pm` `UpdateFine`). Pela leitura, o resultado é o mesmo. Não foi gravado no oráculo.
- Efeito no dia a dia da biblioteca: é a combinação típica de faculdade: teto no fim do semestre e renovação automática. Quem se atrasa dez dias deve cinco vezes e meia o certo.
- Correção proposta: não renovar (nem automaticamente nem no balcão) quando o novo vencimento não for posterior ao atual; na automática, usar um motivo próprio e avisar o leitor. Registrar como desvio do Koha.
- Testes necessários: teto alcançado, cadastro vencido com `ReturnBeforeExpiry`, prazo de renovação zero, cada um com várias noites seguidas.

#### EMP-6: Um prazo enorme digitado numa regra derruba o programa inteiro

- Classe: defeito confirmado
- Gravidade: alta (parada geral), com pouca chance de acontecer
- Onde: `crates/elzevir-domain/src/due_date.rs:378` (`plus_days`), `:274` (`hourly_due`) e `:330` (`add_hours`), `crates/elzevir-domain/src/calendar.rs:216` (`add_days`), `crates/elzevir-domain/src/hold.rs:298` (`last_pickup_day`): usam `.days()`/`.hours()`, que param o programa quando o número passa de 7.304.484 dias ou 175.307.616 horas. `crates/elzevir-store/src/writer.rs` não protege a linha que grava.
- O que acontece: alguém escreve 9999999 para dizer "sem prazo". No primeiro empréstimo (com cálculo `Datedue`, `Days` ou `Dayweek`), a parte do programa que grava morre. A partir daí nada mais é gravado em lugar nenhum, até reiniciar, e volta a morrer no próximo empréstimo. A página do leitor também quebra, porque mostra o vencimento previsto.
- Como reproduzir: `p01`, `p21`, `p25`:
  ```
  thread 'elzevir-writer' panicked at jiff .../span.rs:788: value for days is out of bounds
  P1 days/Datedue/9999999: first checkout = Err(WriterGone)
     other command after it = Err(WriterGone)
  P21 holds_pickup_period=99999999: set aside = Err(WriterGone); library still writes = false
  P25 due date shown on the patron's page: PANIC
  ```
  Com o cálculo `Calendar` (o padrão de uma biblioteca nova) o empréstimo é recusado sem derrubar nada.
- No Koha: não testei; cada pedido roda separado, então um erro não derruba os outros.
- Efeito no dia a dia da biblioteca: um número com sete dígitos numa regra para o balcão, o catálogo e o portal ao mesmo tempo.
- Correção proposta: usar `try_days`/`try_hours` nesses quatro lugares (o código já faz assim em `soonest_before` e na suspensão); pôr um limite na tela (por exemplo, 3.650 dias); proteger a gravação para que uma falha recuse só aquele comando.
- Testes necessários: cada regra de dias e horas com o maior número aceito pela tela, em todos os modos de cálculo.

#### EMP-7: Renovar um livro muito atrasado cobra duas vezes os mesmos dias

- Classe: dúvida para o Paulo (o Koha faz igual, pela leitura do código)
- Gravidade: média
- Onde: `crates/elzevir-store/src/renewals.rs:741` (`settle_fine`) e `:690` (`apply`).
- O que acontece: com o prazo contado do vencimento (o padrão), renovar um livro 19 dias atrasado cobra 19 dias e dá um vencimento novo que também já passou. A rodada seguinte abre outra multa pelos dias que já foram cobrados. A tela diz "renovado até 08/11" num dia 20/11, sem dizer que continua atrasado.
- Como reproduzir: `p16`:
  ```
  renew on 20/11 = due 2026-11-08, fine 1900
  same day, after the hourly round: OVERDUE RENEWED 1900 | OVERDUE UNRETURNED 1200   <- 31,00 por 19 dias
  com o prazo contado de "agora": só 1900
  ```
- No Koha: igual (`C4/Circulation.pm:3610-3631`). A especificação (`renewal.md`, 6a e caso 3) descreve as duas multas, mas não que os dias se repetem.
- Efeito no dia a dia da biblioteca: o leitor que renova com atraso, de boa-fé, paga até o dobro.
- Correção proposta: quando o vencimento novo também já passou, avisar o balcão e o leitor e, se o Paulo quiser, contar a partir de agora nesse caso (desvio registrado).
- Testes necessários: atraso maior que o prazo de renovação, no balcão, no portal e na rodada automática.
- Outro caso, com tarifa por dia: o livro que venceu em 17/12 e foi renovado em 27/12 pagou 10,00 de multa e mais 7,00 de tarifa pelos dias 17 a 24, que já tinham passado e já estavam na multa. O Koha conta igual (`from_date` é o vencimento antigo).

#### EMP-8: Servidor desligado por dias: a renovação automática não recupera os dias perdidos e cobra o período todo

- Classe: risco possível (comportamento reproduzido; se é defeito depende do que se espera)
- Gravidade: média
- Onde: `crates/elzevir-store/src/renewals.rs:817` (`auto_renew`), uma vez por dia, sempre com o relógio de agora.
- O que acontece: em biblioteca pequena o computador fica desligado no recesso. Um empréstimo que se renovaria sozinho três vezes, com R$ 3,00 de multa, volta com R$ 30,00.
- Como reproduzir: `p15`, prazo 7, multa 1,00, mesmas datas:
  ```
  every day             : ren=3, OVERDUE RENEWED 100 | 100 | 100
  off from 10 to 24     : ren=3, OVERDUE RENEWED 1600 | 1000 | 400
  ```
- No Koha: igual se o cron parar, mas o Koha roda em servidor sempre ligado; o Elzevir se propõe a rodar em computador de mesa.
- Efeito no dia a dia da biblioteca: leitores cobrados por o servidor da biblioteca ter ficado desligado.
- Correção proposta: ao voltar, processar os dias perdidos em ordem (para cada empréstimo, a renovação conta como feita no dia em que caberia), ou não cobrar multa numa renovação automática.
- Testes necessários: 1, 7 e 21 dias sem rodada, com e sem dias fechados.

#### EMP-9: À noite, as multas rodam antes das renovações automáticas; no Koha é o contrário

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir/src/task_works.rs:49-58` (`ROUND`, com o comentário "in Koha's order of a night: the fines first").
- O que acontece: a multa do primeiro dia é lançada antes de o programa tentar renovar. Se a biblioteca tem um limite de dívida baixo para renovar (0,00 ou menos que a multa de um dia), a renovação automática é recusada por causa da multa recém-lançada, o empréstimo fica atrasado e a multa cresce. O leitor com aviso por empréstimo não é avisado, porque `too_much_owing` não gera aviso.
- Como reproduzir: `p05`, limite 0,50, multa 1,00 por dia, situação em 13/11:
  ```
  multas primeiro (Elzevir)     : vence 09/11, ren=0, too_much_owing, OVERDUE UNRETURNED 400
  renovações primeiro (Koha)    : vence 16/11, ren=1, OVERDUE RENEWED 100
  ```
- No Koha: `debian/koha-common.cron.daily` roda `automatic_renewals.pl` antes de `fines.pl`. Não está nos desvios registrados.
- Efeito no dia a dia da biblioteca: em biblioteca que não deixa renovar com dívida, a renovação automática simplesmente não funciona para quem tem multa por dia, e ninguém diz por quê.
- Correção proposta: pôr `AutoRenewals` antes de `Fines` e corrigir o comentário.
- Testes necessários: a rodada completa, na ordem real, com limite de renovação 0,00 e multa por dia.

#### EMP-10: Renovação automática com "antes de" em branco sempre custa um dia de multa

- Classe: dúvida para o Paulo (igual ao Koha)
- Gravidade: média
- Onde: `crates/elzevir-domain/src/auto_renewal.rs:258` (`soonest_automatic`): sem a regra "Sem renovação automática antes de", a hora mais cedo é o próprio vencimento, 23:59, e a rodada só passa no dia seguinte, já com um dia de atraso.
- O que acontece: cada renovação automática cobra um dia. Com a regra em 1, não cobra nada.
- Como reproduzir: `p05` e `p15`: `ren=3 ... OVERDUE RENEWED 100 | 100 | 100`; com `noautorenewalbefore=1`, conta vazia.
- No Koha: igual com o valor padrão de `NoRenewalBeforePrecision` (`exact_time`); o Koha tem a opção `date`, que o Elzevir adiou (`koha-sysprefs.md:358` diz que ela "nunca muda o vencimento", mas muda a multa).
- Efeito no dia a dia da biblioteca: o leitor é avisado de que o livro "renova sozinho" e paga por isso.
- Correção proposta: avisar na tela das regras quando há renovação automática, multa e esse campo em branco; ou contar pelo começo do dia do vencimento.
- Testes necessários: renovação automática com multa, com o campo em branco, 0 e 1.

#### EMP-14: Renovar pode encurtar o prazo ou não mudar nada, e a tela diz "renovado"

- Classe: melhoria (o Koha faz igual, pela leitura do código)
- Gravidade: média
- Onde: `crates/elzevir-domain/src/circulation.rs:215` (`renewal_due`) e `crates/elzevir-store/src/renewals.rs:690` (`apply`).
- O que acontece: a renovação gasta uma das permitidas e troca o vencimento pelo calculado, mesmo que seja igual ou anterior. Com taxa por dia, ainda cobra pelos dias retirados.
- Como reproduzir: `p06` e `p17`:
  ```
  sem regra de prazo de renovação   : vence 16/11 -> 16/11, 1 renovação gasta
  prazo contado de agora (7 dias)   : vence 16/11 -> 10/11
  "devolver antes do fim do cadastro", cadastro acabou em 05/11, renovado em 10/11 : vence 16/11 -> 05/11 (já atrasado)
  taxa de 1,00 por dia              : renovação que tira 6 dias cobra 6,00
  ```
- No Koha: `AddRenewal` também não compara as datas (`C4/Circulation.pm:3610-3631`) e `days_between` troca a ordem das datas (`Koha/Calendar.pm`).
- Efeito no dia a dia da biblioteca: o leitor renova pelo portal e perde prazo, ou fica atrasado na hora.
- Correção proposta: a mesma do EMP-3: recusar com explicação quando o vencimento novo não for posterior ao atual.
- Testes necessários: os quatro casos acima no balcão, no portal e no autoatendimento.

#### EMP-16: A renovação feita quando a pessoa paga a multa não fica no histórico nem avisa ninguém

- Classe: defeito confirmado
- Gravidade: média (só para quem liga "renovar quando a multa é paga", que vem desligado)
- Onde: `crates/elzevir-store/src/renewals.rs:502` (`renew_paid`), que não chama `note` (`:457`) nem `tell` (`:471`), como a renovação do balcão, a do site e a automática chamam.
- O que acontece: o prazo muda e o contador de renovações sobe, mas não é gravada a linha da renovação (quando, em que unidade, por quem), e o aviso de renovação não sai para quem pediu para receber.
- Como reproduzir: mesma pessoa, mesmo livro, renovado no balcão e renovado pelo pagamento:
```
balcão:    vence 24/12, renovações 1 | linhas no histórico 1 | avisos: renovado
pagamento: vence 24/12, renovações 1 | linhas no histórico 0 | avisos: nenhum
```
- No Koha: `Koha/Account/Line.pm` (`renew_item`) chama `AddRenewal`, que grava `checkout_renewals` e manda o aviso. A especificação do Elzevir diz "cada renovação é guardada" (`renewal.md`, 6c). Não está nos desvios.
- Efeito no dia a dia: o relatório de renovações conta de menos, e o leitor não fica sabendo do prazo novo.
- Correção proposta: gravar a linha e mandar o aviso também nesse caminho.
- Testes necessários: pagamento inteiro e em parte, no balcão e pelo terminal.

#### EMP-11: O aviso de empréstimo sai em nome da unidade errada quando a rede escolhe outra unidade para as regras

- Classe: defeito confirmado
- Gravidade: baixa
- Onde: `crates/elzevir-store/src/loans/mod.rs:886` (`write_loan` passa `item.holding_branch` onde `record_loan` pede "a unidade cujas regras valem").
- O que acontece: o comprovante por e-mail ou SMS sai sempre da unidade onde o exemplar estava, mesmo quando a rede escolheu as regras da unidade do leitor ou do balcão. O texto e o remetente são os da unidade errada.
- Como reproduzir: `p04`, exemplar na Central, leitor da Terceira, balcão no Anexo:
  ```
  ItemHomeLibrary -> CHECKOUT of Central   PatronLibrary -> CHECKOUT of Central   PickupLibrary -> CHECKOUT of Central
  ```
- No Koha: usa a unidade do `CircControl` (`C4/Circulation.pm:2005-2012`), ou seja, Terceira e Anexo nos dois últimos casos. Não está nos desvios registrados. O código é anterior à escolha da unidade.
- Correção proposta: passar a unidade das regras (`scope.branch`).
- Testes necessários: o caso acima, nas três escolhas.

#### EMP-12: Desfazer um empréstimo não devolve o estado do exemplar que o próprio empréstimo mudou

- Classe: defeito confirmado
- Gravidade: baixa
- Onde: `crates/elzevir-store/src/undo_checkout.rs` (`take_back`); o empréstimo muda o estado em `loans/mod.rs` (`leaves`, que chama `desk_statuses::pass` e `shelf_rules::pass`), e `BeforeCheckout` não guarda nem um nem outro.
- O que acontece: se a biblioteca tem uma regra de estado ou de localização "ao emprestar", desfazer deixa o exemplar com o estado novo. Se for "não emprestável", o próximo empréstimo é recusado sem motivo aparente.
- Como reproduzir: `p18`: `undo ok=true status before=0 during=-2 after=-2`.
- No Koha: não há desfazer. O desvio registrado DEV-0020 promete que o exemplar fica como antes; o item 40 de `checkout.md` lista o que volta e não diz que isto fica.
- Correção proposta: guardar e devolver o estado e a localização, ou dizer ao balcão que ficaram.
- Testes necessários: desfazer com regra de estado e com regra de localização ao emprestar.

#### EMP-13: Uma confirmação vale também para o que apareceu depois da pergunta

- Classe: risco possível
- Gravidade: baixa
- Onde: `crates/elzevir-app/src/loans.rs` (`CheckoutRequest::confirmed`, um só sim ou não) e `crates/elzevir-store/src/loans/mod.rs:708` (`confirmed`).
- O que acontece: o balcão vê "deve R$ 1,00, confirma?". Enquanto o leitor procura o dinheiro, alguém reserva o exemplar pelo portal. O "confirmar" empresta por cima da reserva, e a resposta não diz que havia reserva.
- Como reproduzir: `p10`: a pergunta mostrou só a dívida; depois da reserva, `confirmed 0001 (held now) = Ok(... alerts: [] ...)`.
- No Koha: igual (`issueconfirmed`). A renovação preparada do Elzevir já resolve isso com `as_shown`.
- Correção proposta: o botão leva a lista do que foi mostrado; se a lista mudou, perguntar de novo.
- Testes necessários: reserva, dívida nova e item perdido que surgem entre a pergunta e o sim.

#### EMP-15: Dia fechado lançado depois não adia os vencimentos já dados, e não há como adiar em lote

- Classe: melhoria
- Gravidade: baixa
- Onde: `crates/elzevir-store/src/calendar.rs`; não achei ferramenta nem item no roteiro (procurei `batch_extend_due` e termos próximos em `docs/` e `crates/`).
- O que acontece: com um fechamento inesperado (obra, enchente), os livros que vencem naqueles dias continuam vencendo.
- No Koha: o cálculo também não muda sozinho, mas existe a ferramenta de adiar em lote (`tools/batch_extend_due_dates.pl`).
- Correção proposta: ao fechar datas, a tela dizer quantos empréstimos vencem nelas e oferecer adiar.
- Testes necessários: fechar um período com empréstimos vencendo dentro dele, com e sem multa em dia fechado.

#### EMP-17: Renovar tira o bloqueio por atraso, mesmo quando a biblioteca escolheu que só a equipe o tira

- Classe: dúvida para o Paulo (o Koha faz igual, pela leitura do código)
- Gravidade: baixa
- Onde: `crates/elzevir-store/src/renewals.rs:785`; escrito em `docs/specs/circulation/renewal.md`, 6b.
- O que acontece: a escolha "quando acaba a restrição por atraso" só vale para a devolução. Na renovação, se não sobra nenhum atraso, a restrição cai sempre.
- Como reproduzir:
```
escolha "só a equipe":            devolver mantém a restrição | renovar tira
escolha "quando nada mais atrasa": devolver tira             | renovar tira
```
- No Koha: `AddRenewal` tira sem olhar `AutoRemoveOverduesRestrictions`; o texto da preferência fala só de devolução.
- Efeito no dia a dia: quem quer conversar com o leitor antes de liberar perde esse momento quando ele renova pelo site.
- O que recomendo: a renovação obedecer à mesma escolha. Registrar como diferença do Koha.
- Testes necessários: as três escolhas, no balcão, no site e na renovação automática.

#### EMP: o que conferi e está certo

- Limite de empréstimos com regra geral e regra por política juntas: contam separado, como no Koha (sonda `p13`: 1 DVD e 2 livros passam, o seguinte de cada pede exceção). Leitura de `too_many` contra `TooMany` e `_check_max_qty`, inclusive uso no local, limite em branco, zero, negativo e por unidade.
- Dois balcões com o mesmo exemplar ao mesmo tempo: um empresta, o outro recebe "está com outro leitor" (`p19`). O limite também vale entre balcões.
- Vencimento caindo numa semana inteira fechada, nos quatro modos de cálculo, e renovação a partir dele (`p26`).
- Empréstimo por hora à noite com o dia seguinte fechado (vai às 10h30 do próximo dia aberto, como no Koha) e zonas com horário de verão conhecido, Nova York e Santiago (`p26`). O problema do EMP-1 é só quando a tabela muda.
- Ordem das recusas da renovação e da renovação automática contra `CanBookBeRenewed` e `_CanBookBeAutoRenewed`: igual, por leitura.
- Rodada automática duas vezes no mesmo dia: a segunda não faz nada, por leitura (`first_run_today`, na mesma transação).
- Suspensão vale até a véspera da data final, e o cadastro até o último dia, como no Koha, por leitura.
- Empréstimo menor quando há muitas reservas (`high_holds`) contra `checkHighHolds`: igual, por leitura.
- Autoatendimento, portal, balcão e API usam a mesma checagem de empréstimo e renovação, por leitura.
- Idades das categorias e renovação do próprio cadastro: li as regras e não achei erro.

#### EMP: diferenças propositais conferidas

- DEV-0008 (uso no local não é alongado pelo prazo reduzido), DEV-0016 (data escolhida depois do prazo pede exceção), DEV-0020 (desfazer empréstimo) e DEV-0051 (exceção na renovação conta os outros motivos): registradas e coerentes com o código que li. Não reexecutei os testes delas.
- DEV-0020 diz que o exemplar volta como estava; o estado e a localização mudados pelo empréstimo não voltam (EMP-12).
- Uma rodada automática por dia está só em `automatic-renewal.md`, seção 5, e não em `known-deviations.md`.
- EMP-1, 2, 5, 9 e 11 são diferenças do Koha sem registro.

### 2.3. Devolução, multas, suspensões, perdas, conta do leitor e caixa

#### DIN-1: Quem pagou a multa e depois teve a multa diminuída perde o dinheiro, sem nenhum aviso

- Classe: defeito confirmado
- Gravidade: crítica
- Onde: `crates/elzevir-domain/src/account.rs:437` (`adjusted_outstanding`), usado em `crates/elzevir-store/src/accounts.rs:214` (`charge_overdue`). O reembolso à mão também fica preso: `crates/elzevir-domain/src/account.rs:280` (`Reducible::most`).
- O que acontece: a multa cresce todo dia enquanto o livro está fora. A pessoa paga a multa. Depois a multa é recalculada para menos (devolução com data anterior, caixa de devolução, ou fechamento da biblioteca lançado depois). O Elzevir baixa o valor da multa e zera o que falta pagar, mas o que a pessoa pagou a mais some: não vira crédito, não aparece mensagem, e a equipe não consegue nem reembolsar, porque o reembolso só vai até o novo valor da multa. Se a equipe anular o pagamento, a pessoa passa a dever o valor antigo inteiro (8,00 numa multa que vale 3,00).
- Como reproduzir: P1, P2 e P24 de `probe_din.rs`.
```
P24 (caixa: venceu sexta, livro estava na caixa, pessoa paga 2,00 no balcão na segunda, depois a caixa é esvaziada)
fim de semana: 1:OVERDUE UNRETURNED 200 (resta 200)
devolvido pela caixa: multa dita None | 1:OVERDUE RETURNED 0 (resta 0) | 2:PAYMENT - -200 (resta 0) | saldo 0
P1 (pagou 8,00; devolvido com data em que a multa vale 3,00)
depois: 1:OVERDUE RETURNED 300 (resta 0) | 2:PAYMENT - -800 (resta 0) | saldo 0      <- sumiram 5,00
tentar reembolsar 500: Err(MoreThanGiven { most: Money(200) })   (depois de um reembolso de 1,00)
anular o pagamento: Ok(Money(800)) -> 1:OVERDUE RETURNED 300 (resta 800) ...          <- deve 8,00 numa multa de 3,00
P1 (devolvido com data em dia): 1:OVERDUE RETURNED 0 | 2:PAYMENT -800 | reembolso possível: 0   <- sumiram 8,00
P2 (pagou 6,00; depois lançam 4 dias de fechamento; roda a tarefa diária)
1:OVERDUE UNRETURNED 300 (resta 0) | 2:PAYMENT - -600 (resta 0) | saldo 0            <- sumiram 3,00
```
  A conferência ao acaso (P30, 1.945 passos) achou o mesmo por outro caminho: o saldo da multa deixa de bater com a soma dos movimentos.
- No Koha: `Koha/Account/Line.pm:852-888` (`adjust`) cria um crédito `OVERPAYMENT` com o que foi pago a mais (menos o que foi só perdoado). O próprio Koha testa isso em `t/db_dependent/Koha/Account/Line.t:724`. Não está nos desvios registrados. O comentário do código do Elzevir cita essa função como origem e diz o contrário do que ela faz; a especificação `account.md`, §6, tira o `OVERPAYMENT` do escopo como se fosse "troco". A gravação do oráculo (`koha-backdated-returns-oracle.tsv`) só tem multas não pagas, por isso os testes não pegam.
- Efeito no dia a dia: acontece com o uso normal da caixa de devolução: a pessoa paga na segunda-feira a multa do fim de semana e só depois a caixa é esvaziada. A biblioteca fica com dinheiro que não é dela, e o extrato da pessoa mostra uma multa de 0,00 e um pagamento sem explicação.
- Correção proposta: ao baixar uma multa para menos do que foi pago, criar um crédito `OVERPAYMENT` com a diferença, contando só o que foi dado de verdade (sem baixa, desconto nem perdão), como o Koha; dizer isso na linha da devolução ("Pago a mais: 5,00, ficou como crédito"). Fazer também uma busca nas contas já existentes (multas cujo saldo não bate com a soma dos movimentos) para devolver o que sumiu.
- Testes necessários: multa paga inteira, paga em parte, paga e em parte perdoada, seguida de devolução com data anterior, caixa, fechamento lançado depois e mudança da regra; anular o pagamento depois disso; gravação no oráculo com a multa paga; e a conferência "saldo = soma dos movimentos" depois de cada passo.

#### DIN-2: Livro perdido e achado devolve também o pagamento que tinha sido anulado

- Classe: defeito confirmado
- Gravidade: crítica
- Onde: `crates/elzevir-store/src/lost_found.rs:128` (`paid`): soma os movimentos `APPLY` e não desconta os de anulação (`VOID`), nem olha se o crédito foi anulado. Usado por `settle` (achado) e `undo_charges` (alegação retirada).
- O que acontece: a equipe lança o pagamento do livro perdido na forma errada, anula, e lança de novo (coisa comum). Quando o livro aparece, o Elzevir conta os dois pagamentos e dá o dobro de crédito.
- Como reproduzir: P4.
```
pago de novo: ... 3:LOST - 4500 (resta 0) | 4:PAYMENT VOID -4800 | 5:VOID 4800 | 6:PAYMENT - -4800 (resta 0)
achado: lost_refunded: Some(9000), processing_refunded: Some(600)  | saldo -9500
caso comum (um pagamento só): lost_refunded 4500, processing 300   | saldo -4700
```
  Na conferência ao acaso (P30, semente 7) uma pessoa cujo único pagamento foi anulado, e que teve parte perdoada, saiu com 14,55 de crédito sem ter dado nada.
- No Koha: `Koha/Item.pm:1818-1830` soma todos os movimentos ligados a um crédito, inclusive o de anulação, que é positivo, e por isso o anulado se cancela. Paridade exigida (`lost-items.md`, §4). Não está nos desvios.
- Efeito no dia a dia: a biblioteca devolve 90,00 por um livro de 45,00. A tela diz "devolvido 90,00", mas quem está no balcão não tem motivo para desconfiar.
- Correção proposta: contar só créditos não anulados (como já faz `account_reductions.rs`, `reducible`), ou somar também os movimentos `VOID`.
- Testes necessários: pagar, anular, pagar de novo, achar; pagar, anular, dar baixa, achar; o mesmo com a taxa e com a alegação retirada.

#### DIN-3: Na devolução de hoje, a multa que passou a valer zero continua sendo cobrada

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-store/src/overdue_fines.rs:84` (`update_overdue_fine`) e `crates/elzevir-store/src/returns.rs:383` (`fine_late` só usa o modo "data anterior" quando a data dada difere da hora da leitura).
- O que acontece: se a biblioteca ficou fechada (enchente, greve) e o fechamento é lançado depois, o recálculo da devolução diminui a multa, mas só se ainda sobrar alguma coisa. Quando a conta dá exatamente zero, o Elzevir não mexe, e a pessoa fica devendo o valor antigo. O mesmo quando a biblioteca apaga o valor da multa durante o atraso, ou aumenta a carência.
- Como reproduzir: P3.
```
carência de 1 dia, 4 dias de atraso, 3 deles fechados: cresceu 400 | devolvido: OVERDUE RETURNED 400 (resta 400) | multa dita None
um dia de fechamento a menos:                           cresceu 400 | devolvido: OVERDUE RETURNED 200 (resta 200)
a mesma devolução com data de 1 minuto antes:           [] (multa apagada)
regra da multa apagada durante o atraso:                OVERDUE RETURNED 400 (resta 400) | multa dita None
```
- No Koha: `C4/Circulation.pm:2345` preenche sempre a data da devolução e a passa adiante (linha 2509), e por isso `:5131-5145` leva a multa a 0 em toda devolução, não só na que tem data anterior. O comentário no Elzevir entende que é só para a data anterior. Não está nos desvios. Os casos gravados no oráculo só têm multa crescida com data anterior.
- Efeito no dia a dia: quem devia menos paga menos, e quem não devia nada paga tudo. A tela da devolução não fala de multa nenhuma, e a dívida aparece depois.
- Correção proposta: na devolução, levar a multa que estava crescendo ao valor calculado, mesmo zero. Na renovação manter como está (o Koha não zera ali).
- Testes necessários: fechamento lançado depois com resultado zero e maior que zero, carência, cobrança por semana, regra apagada; gravar no oráculo "multa crescida, devolução agora, valor zero".

#### DIN-4: Depois de uma alegação de devolução cobrada por engano e retirada, o livro nunca mais é cobrado se se perder de verdade

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-store/src/long_overdue.rs:116` (`charged_for_loss`), usado em `charge_lost` (`:97`) e em `return_claims.rs:143`.
- O que acontece: "já foi cobrado por este empréstimo?" responde sim mesmo quando a cobrança foi devolvida inteira ao retirar a alegação. O empréstimo continua aberto, e se meses depois o livro é dado como perdido, ninguém é cobrado e nada avisa a equipe.
- Como reproduzir: P7.
```
alegado, cobrado [Processing 300, Lost 4500] ; retirada, devolvido 4500 e 300
pela equipe: marcado perdido em 2027-02: charged: [], loan_ended: true | saldo 0
pela rodada de atraso longo: LongOverdueMarked { lost: 1, charged: 0 } | saldo 0
por nova alegação cobrada: cobrado [] | saldo 0
```
- No Koha: não existe "retirar a alegação" que devolva a cobrança; é função própria do Elzevir (`return-claims.md`, item 14: "o empréstimo segue como se não tivesse havido alegação"). O resultado contraria esse item.
- Efeito no dia a dia: um clique errado meses antes faz a biblioteca perder o valor do livro.
- Correção proposta: contar como já cobrada só a perda cuja cobrança não foi devolvida (situação diferente de `FOUND`).
- Testes necessários: os três caminhos acima, e a repetição (alegar, retirar, alegar, retirar, perder).

#### DIN-5: Retirar a alegação de uma pessoa pode devolver a cobrança de outra

- Classe: defeito confirmado
- Gravidade: alta (raro, mas mexe no dinheiro de quem não tem nada a ver)
- Onde: `crates/elzevir-store/src/lost_found.rs:401` (`undo_charges`) com `newest_charge` (`:102`): procura a cobrança mais nova do **exemplar**, sem olhar de que empréstimo ou de quem é.
- O que acontece: Ana perdeu o livro, pagou 45,00, e a regra da biblioteca não devolve. O livro voltou e ficou sem preço no cadastro. Bia o pega emprestado, alega que devolveu e é cobrada só da taxa (3,00). A equipe retira a alegação de Bia. O Elzevir devolve os 3,00 de Bia e também os 45,00 de Ana.
- Como reproduzir: P22.
```
Bia alega, cobrado [Processing 300]
retirada: devolvido Some(4500) Some(300) ; saldos: Ana -4500 Bia 0
```
- No Koha: não existe esta função.
- Efeito no dia a dia: crédito indevido na conta de outra pessoa, e a tela de Bia diz que 45,00 foram devolvidos.
- Correção proposta: `undo_charges` deve desfazer só as cobranças do empréstimo da alegação (`loan_id`).
- Testes necessários: exemplar com cobrança antiga não resolvida de outra pessoa, com e sem preço.

#### DIN-10: Reembolso ou desconto dado pela equipe não conta quando o livro é achado: a pessoa recebe duas vezes

- Classe: defeito confirmado (o Koha faz igual, pela leitura do código)
- Gravidade: alta (era média; subiu com o caso do desconto de 100%)
- Onde: `crates/elzevir-store/src/lost_found.rs:128` (`paid`) e `crates/elzevir-domain/src/lost_item.rs` (`refund`).
- O que acontece: o reembolso feito à mão desconta o que o achado já devolveu, mas o achado não desconta o que a equipe já reembolsou. O desconto também é tratado como dinheiro pago.
- Como reproduzir: P5.
```
pagou 45,00, equipe reembolsou 45,00 em dinheiro, livro achado: lost_refunded 4500 (de novo) | saldo -4400
desconto de 20,00 e pagamento de 25,00, livro achado: lost_refunded 4500 (pagou 25,00)      | saldo -4400
desconto de 45,00 (100%), nada pago, livro achado: lost_refunded 4500, crédito de 45,00 a quem não pagou nada
```
- No Koha: `Koha/Item.pm:1818-1830` (só tira as baixas). O DEV-0022 diz "um reembolso devolve só o que alguém deu", e isso não foi levado para o achado.
- Efeito no dia a dia: perda de dinheiro da biblioteca, com uma mensagem que parece normal. O caso mais comum é o da equipe que perdoa a cobrança pelo botão de desconto, e o livro aparece semanas depois.
- Correção proposta: usar no achado a mesma conta do reembolso (`Reducible`): o que foi dado, menos o já reembolsado. É desvio de valor; precisa do "Aprovo". A função é a mesma do DIN-2 (`paid`), então os dois vão no mesmo PR.
- Testes necessários: reembolso em dinheiro, como crédito, desconto e perdão antes do achado.

#### DIN-6: Com o teto de multas atingido, a devolução em dia (caixa) não tira a multa

- Classe: defeito confirmado (igual ao Koha pela leitura do código, e não registrado)
- Gravidade: média (só para quem usa o teto e chegou nele; o efeito é cobrança errada)
- Onde: `crates/elzevir-domain/src/account.rs:414` (`update_fine`): com o teto atingido não faz nada, nem para diminuir.
- O que acontece: a pessoa com multas no teto devolve pela caixa, no prazo. A multa devia sumir e fica inteira.
- Como reproduzir: P10.
```
teto None: devolvido no prazo (caixa): [] multa None
teto 500:  devolvido no prazo (caixa): [OVERDUE RETURNED 500 (resta 500)] multa Some(500)
```
- No Koha: `C4/Overdues.pm:607-608` também sai antes de ajustar. É paridade com um erro do Koha; a regra da casa pede registrar o desvio desejado.
- Efeito no dia a dia: cobra multa de quem devolveu em dia; contraria `check-in.md`, item 17 ("some quando a data não é de atraso").
- Correção proposta: o teto só pode limitar aumento; diminuição passa sempre. Registrar como desvio, com o "Aprovo" do Paulo.
- Testes necessários: teto atingido com uma e com várias multas, devolução com data anterior e fechamento lançado depois.

#### DIN-7: Exemplar sem preço: a taxa de processamento é cobrada duas vezes

- Classe: defeito confirmado (o Koha faz igual, pela leitura do código)
- Gravidade: média
- Onde: `crates/elzevir-store/src/long_overdue.rs:116` (`charged_for_loss` só procura a cobrança `LOST`; sem preço, só existe a `PROCESSING`).
- O que acontece: a alegação cobra a taxa; quando o livro é dado como perdido (à mão ou sozinho, pelo prazo da alegação), a taxa é cobrada de novo.
- Como reproduzir: P21: `1:PROCESSING 300 | 2:PROCESSING 300 | saldo 600`, nos três caminhos (na alegação, na situação do exemplar, pelo prazo).
- No Koha: `C4/Accounts.pm:114-123` também só procura `LOST`. A especificação do Elzevir promete "nunca duas vezes pelo mesmo empréstimo" (`return-claims.md`, item 5; `lost-items.md`, item 4). Não está nos desvios.
- Efeito no dia a dia: atinge bibliotecas que não cadastram preço e só cobram a taxa. No caso do prazo, acontece sozinho, sem ninguém ver.
- Correção proposta: considerar também a `PROCESSING` do mesmo empréstimo ainda não devolvida.
- Testes necessários: exemplar sem preço nos três caminhos.

#### DIN-8: Com a regra "cobrar a multa ao achar", os dias antes da perda são cobrados duas vezes

- Classe: defeito confirmado (o Koha faz igual, pela leitura do código)
- Gravidade: média (só para quem escolhe essa regra e não perdoa a multa na perda)
- Onde: `crates/elzevir-store/src/lost_found.rs:450` (`charge_last_loan`).
- O que acontece: a multa que parou na perda continua devida, e a devolução cria outra desde o vencimento, com os mesmos dias dentro.
- Como reproduzir: P23: perdido com 8 dias (8,00), achado com 10 dias: `OVERDUE LOST 800 | OVERDUE RETURNED 1000 | saldo 1800`. Para 10 dias a 1,00, o certo é 10,00. O próprio teste do projeto (`tests/checkout.rs`, `the_charge_rule_charges_the_fine_of_the_last_loan_up_to_the_checkin`) aceita 1,00 + 5,00 para 10 dias de 0,50.
- No Koha: `C4/Overdues.pm:591-600` só acha a multa em situação `UNRETURNED`, e cria outra. Essa regra não foi gravada no oráculo: `koha-lost-items-oracle.tsv` só tem `refund`, `refund_unpaid` e `restore`, embora `lost-items.md`, item 20, diga "cada regra".
- Efeito no dia a dia: multa a mais, com a tela dizendo só "a multa até hoje foi cobrada: 10,00".
- Correção proposta: levar a multa parada na perda ao valor até hoje, em vez de criar outra; antes, gravar o caso no oráculo e registrar o desvio.
- Testes necessários: com e sem perdão na perda, multa já paga.

#### DIN-9: O prazo para devolver o dinheiro do livro perdido deixa de valer se o exemplar sumir da estante e aparecer

- Classe: defeito confirmado (o Koha faz igual, pela leitura do código)
- Gravidade: média
- Onde: `crates/elzevir-store/src/lost_found.rs` (`out_of_term` e `newest_charge`): quando o prazo venceu, a cobrança não é marcada como resolvida.
- O que acontece: a biblioteca não devolve dinheiro de livro que volta depois de 30 dias. Ele volta com 72 dias e nada é devolvido, certo. Meses depois o exemplar some da estante (inventário) e é achado dois dias depois: o Elzevir devolve os 45,00 e a taxa à pessoa antiga.
- Como reproduzir: P13: `achado 72 dias depois: no_refund CameBackLate`; depois `sumiu da estante em junho e foi achado: lost_refunded: Some(4500), processing_refunded: Some(300) | saldo -4700`.
- No Koha: `Koha/Item.pm:1737-1742` também sai sem marcar. Não registrado.
- Efeito no dia a dia: um inventário pode soltar devoluções de cobranças antigas, a quem já tinha perdido o prazo.
- Correção proposta: ao recusar pelo prazo, marcar a cobrança como resolvida, ou só devolver cobrança da perda atual.
- Testes necessários: o caso acima, à mão e pelo inventário.

#### DIN-11: Empréstimo por hora nunca suspende, e nenhuma tela diz isso

- Classe: defeito confirmado (configuração que existe e não faz nada)
- Gravidade: média
- Onde: `crates/elzevir-domain/src/suspension.rs:227`; o efeito declarado em `crates/elzevir-domain/src/circulation_rules.rs` (`rule_effect`) é "decide", sem ressalva.
- O que acontece: a regra "Suspensão em dias" numa política por hora é ignorada. A tela de regras, o simulador e a troca do Koha não avisam. Só `suspension.md`, §5, fala disso. Os perfis público, escolar e universitário já criam a suspensão de 1 dia por dia de atraso.
- Como reproduzir: P9: em dias, `suspenso ate 2026-12-07`; em horas, quase 10 dias de atraso, `suspenso ate None` (a multa sai).
- No Koha: `C4/Circulation.pm:3059` suspende também por hora (e multiplica por 24, com resultado exagerado).
- Efeito no dia a dia: notebooks, chaves de sala e reserva de curso por hora voltam atrasados sem suspensão, e a biblioteca acha que a regra vale.
- Correção proposta: dizer na regra e no relatório da troca que ali não vale, e depois decidir a conta certa (pergunta para o Paulo: 1 hora de atraso suspende por quanto?).
- Testes necessários: aviso na tela de regras, no simulador e no relatório da troca.

#### DIN-14: Quem repôs o livro perdido com outro exemplar ganha crédito em dinheiro quando o original aparece

- Classe: dúvida para o Paulo
- Gravidade: média
- Onde: `crates/elzevir-store/src/lost_found.rs:128` (só a baixa é deixada de fora; `REPLACEMENT` e `COMPENSATION`, que são do Elzevir, contam como pagos).
- Como reproduzir: P5: `4:REPLACEMENT - -4500 | 5:LOST_FOUND - -4500 (resta -4500)`. A pessoa trouxe outro exemplar e agora tem 45,00 de crédito, que pode pagar multas ou ser usado.
- Pergunta: quando o original aparece, a pessoa que trouxe outro exemplar deve receber crédito em dinheiro, receber o exemplar de volta, ou nada?

#### DIN-12: A devolução anuncia "Multa por atraso: 5,00" mesmo quando a multa já foi paga

- Classe: melhoria
- Gravidade: baixa
- Onde: `crates/elzevir-store/src/accounts.rs` (`charge_overdue` devolve o valor da multa, não o que falta), mostrado em `crates/elzevir-web/src/checkin_line.rs:134`.
- Como reproduzir: P16: `multa dita Some(500) | OVERDUE RETURNED 500 (resta 0) | PAYMENT -500 | deve 0`.
- Efeito no dia a dia: quem atende pode cobrar de novo na conversa. O sistema não deixa lançar, porque nada é devido.
- Correção proposta: dizer "Multa por atraso: 5,00, já paga" ou o que falta.

#### DIN-13: O recibo por e-mail do pagamento no terminal esquece parte do que foi pago

- Classe: defeito confirmado
- Gravidade: baixa
- Onde: `crates/elzevir-store/src/accounts.rs:612-622` (`receive_payment`): o recibo recebe só as linhas escolhidas, e não as que o resto do dinheiro pagou.
- Como reproduzir: P17: deve 3,00 e 2,50, paga 5,50 no terminal escolhendo a primeira: `recibo: total 550 linhas "MANUAL 300 resta 0"` (falta a de 2,50).
- No Koha: não conferi o recibo por e-mail desse caso.
- Efeito no dia a dia: o recibo diz que recebeu 5,50 e explica só 3,00. A conta fica certa.
- Correção proposta: juntar as linhas das duas aplicações antes de montar o recibo.

#### DIN-15: Anular um reembolso em dinheiro lançado por engano deixa a pessoa devendo, e a gaveta não volta sozinha

- Classe: melhoria (o Koha faz igual, pela leitura do código)
- Gravidade: baixa
- Onde: `crates/elzevir-store/src/cash/lines.rs` (`place_of_void`) e a anulação de `REFUND`; regra escrita em `docs/specs/circulation/account.md`, item 48.
- O que acontece: a anulação do reembolso reabre uma dívida `PAYOUT` no nome da pessoa e não mexe no valor esperado da gaveta. Isso é de propósito e está certo quando a pessoa levou o dinheiro: ela passa a dever o que recebeu, e a gaveta continua com o dinheiro a menos. Falta o outro caso: o reembolso foi digitado por engano e nenhum dinheiro saiu. Aí a gaveta sobra na contagem, e a equipe precisa lançar um recebimento que não existiu para acertar as duas coisas.
- Como reproduzir: sessão aberta com 50,00, pagamento de 40,00, reembolso de 20,00 em dinheiro, anulação do reembolso:
```
4:PAYOUT 2000 (resta 2000) | 5:VOID 2000 (resta 0)     saldo da pessoa: +20,00
contagem com 70,00 (o dinheiro saiu): diferença 0
a pessoa devolve os 20,00: contagem com 90,00, diferença 0
```
- No Koha: `Koha/Account/Line.pm` (`void`) também deixa o `PAYOUT` em aberto. O DEV-0041 só fala de pagamento anulado, não de reembolso, então não há contradição.
- Efeito no dia a dia: raro. Quem anula na hora fica sem entender por que a pessoa deve 20,00.
- Correção proposta: ao anular um reembolso em dinheiro, perguntar "o dinheiro chegou a sair da gaveta?". Se não, anular as duas linhas e tirar as duas do valor esperado.
- Testes necessários: as duas respostas, com a sessão aberta e já fechada.

#### DIN: o que conferi e está certo

- **Rodada diária, uma rodada só depois de dias parada, ou só a multa da devolução**: mesmo total em 22 combinações (carência, cobrança por semana no começo do período, teto por item, teto no preço do livro, por hora, domingos e feriados), com três rodadas por dia (P11; a saída foi interrompida pelo tempo nas duas últimas das 24).
- **Rodada depois da devolução** não cobra nada; rodar várias vezes no dia não muda nada (P11, P15).
- **Renovado com atraso e atrasado de novo**: duas multas, cada uma com os seus dias, sem dia repetido (P15).
- **Rede**: multa por unidade com valores e calendários diferentes, devolvido em outra unidade, nas seis combinações de "de quem é a regra": a rodada diária e a devolução dão o mesmo valor (P20).
- **Suspensão que estende outra** e teto de dias: certo (P12). Suspensões de tipos diferentes convivem e cada uma é retirada sozinha (leitura de `restrictions.rs`, `manual_restrictions.rs`).
- **1.945 passos ao acaso** (emprestar, devolver, perder, achar, pagar, dar baixa, repor, anular, descontar, reembolsar, usar créditos, passar dias): nenhum débito negativo, nenhum crédito fora do limite, e saldo igual à soma dos movimentos, fora os casos de DIN-1 e DIN-2 (P30).
- Valores digitados com vírgula, ponto, milhar, zero, negativo e muito grandes (leitura de `typed_amount` e dos testes): zero, negativo e mais de 12 caracteres são recusados. Valor de regra com vírgula é recusado antes de gravar.
- O mesmo formulário enviado duas vezes, pagamento maior que a dívida, linha de outra pessoa: recusados (leitura).
- Número de empréstimo não é reaproveitado (`loan_ids.sql`), então uma cobrança antiga não gruda em empréstimo novo.
- Caixa: pagamento, reembolso e anulação entram na sessão certa pela leitura de `cash/lines.rs` e `cash/read.rs`; recontar soma as mesmas linhas.
- Juntar dois cadastros leva as dívidas, os créditos e a suspensão mais longa; um cadastro com movimento não é apagado (leitura).

#### DIN: diferenças propositais conferidas

- DEV-0009 (data futura ou antes do empréstimo recusada): registrada, com teste, coerente.
- DEV-0021 (desconto não cria segunda multa): registrada, com teste, coerente; o mesmo cuidado falta em DIN-8.
- DEV-0022 (reembolso só do que foi dado): registrada, com teste; **incoerente** com o achado (DIN-10) e com a multa diminuída (DIN-1).
- DEV-0025 (alegação para também a suspensão): registrada, com teste, coerente.
- DEV-0027 (preço zero), DEV-0040, DEV-0041 (caixa), DEV-0042 (recibo): registradas, com gravação do oráculo na pasta de testes. Não refiz a comparação.
- Diferenças **não registradas**: DIN-1, DIN-2 e DIN-3 (contra o Koha) e DIN-11 (só na especificação).

### 2.4. Reservas, fila, retirada, transferências e avisos

#### RES-1: Livro separado para um leitor é emprestado a outro, e a reserva do primeiro continua "aguardando retirada", vence e é cobrada

- Classe: defeito confirmado
- Gravidade: alta (chega a cobrança errada quando a biblioteca cobra por reserva não retirada)
- Onde: `crates/elzevir-store/src/loans/mod.rs:877` (`write_loan`), que só chama `fill_at_checkout` (`crates/elzevir-store/src/holds.rs:1340`). Esta só trata a reserva de quem leva o livro. A função que devolve a reserva à fila existe (`holds.rs:945`, `back_to_queue`), mas o balcão nunca a chama.
- O que acontece: o balcão confirma o empréstimo de um livro que esperava a Bia. A reserva dela fica "aguardando, exemplar 0001, até 27/11", embora o livro tenha saído com a Ana. Daí em diante:
  - a Bia fica fora da fila, e a próxima cópia devolvida vai para o Caio, que estava atrás dela;
  - a lista "Reservas aguardando retirada" manda procurar um livro que não está lá;
  - o lembrete de retirada sai para a Bia;
  - passado o prazo, a rotina cancela a reserva e cobra dela a taxa de quem não veio buscar.
  O mesmo ocorre com a reserva em trânsito (caso C04): fica "em trânsito" enquanto o livro está emprestado.
- Como reproduzir: `probe_res.rs`, C01, C02 e C04. C01 usa as escolhas "reservas aguardando expiram", lembrete de 2 dias e a regra `expire_reserves_charge` = 2,00. Resultado real:
```
C01 d) reservas depois: h1 000124 W pos0 item=0001 retirada=Anexo desde=2026-11-20 ate=2026-11-27 | h2 000125 fila pos1 ... || dono=Central esta=Anexo emprestado=1
C01 e) lista aguardando retirada: [("Souza", Some("0001"), Some(2026-11-27))]
C01 f) outra copia devolvida em Anexo responde a: ... Reserved(HoldId(2))        <- Caio, e não a Bia
C01 i) avisos: 000124 HOLD email ... | 000124 HOLD_REMINDER email pending dia 2026-11-25 Anexo
C01 k) ... encerradas: CANCELLED 2026-11-28T08:00 ... || conta da Bia: RESERVE_EXPIRED 200 aberto 200
```
  C02: se o livro volta depois do prazo, a reserva reaparece como "aguardando até 27/11", já vencida, e a Bia não é avisada de novo.
- No Koha: a tela que confirma o empréstimo já vem marcada em "Revert waiting status" (ou "Revert hold transfer status"), com a opção de cancelar (`koha-tmpl/intranet-tmpl/prog/en/modules/circ/circulation.tt:363-378`). `C4::Reserves::MoveReserve` devolve a reserva ao primeiro lugar da fila. Não está nos desvios registrados. A especificação põe `cancelreserve` em "Outside this part" (`docs/specs/circulation/holds.md:244`) e não achei cartão no roteiro. O empréstimo registrado sem conexão faz o certo e diz "as in Koha" (`crates/elzevir-store/src/offline/mod.rs:380`), então os dois caminhos do Elzevir discordam.
- Efeito no dia a dia da biblioteca: o leitor que esperou meses perde a vez sem saber, vai buscar um livro que não está lá e pode ser cobrado por isso.
- Correção proposta: ao confirmar o empréstimo de um livro separado ou em trânsito para outra pessoa, devolver a reserva dela ao primeiro lugar da fila na mesma operação, e dizer isso na tela. Oferecer "cancelar a reserva" como segunda opção. "Desfazer empréstimo" precisa trazer a reserva de volta como era.
- Testes necessários: C01, C02 e C04 com o resultado invertido; desfazer o empréstimo; reserva de um exemplar só; pedido de qualquer edição; gravação no oráculo da confirmação com `cancelreserve=revert`.

#### RES-2: Reserva cancelada ou vencida durante a viagem: o livro chega, e o sistema manda guardá-lo na biblioteca errada

- Classe: defeito confirmado (só em rede de bibliotecas)
- Gravidade: alta
- Onde: `crates/elzevir-domain/src/checkin.rs:293` (toda transferência que chega vira `Arrived`, sem olhar o motivo da viagem) e `crates/elzevir-web/src/checkin_line.rs:220` (`Arrived` sem reserva mostra "Devolva à estante, em Anexo").
- O que acontece: o livro de Central viaja para o Anexo por causa de uma reserva. No caminho a reserva é cancelada, ou passa do último dia. Quando o Anexo lê o livro, a transferência "chega", nenhuma viagem de volta é aberta, e o próximo passo é guardá-lo na estante do Anexo. Só uma segunda leitura o manda para casa, e nada na tela pede essa leitura.
- Como reproduzir: C05 (cancelada pela equipe) e C14 (vencida pela rotina). Resultado real:
```
C05 e) chega no Anexo: destino=Arrived { from: BranchId(1) } reserva=None
C05 f) 0001 Central->Anexo Reserve chegou 2026-11-21T10:00 ... || dono=Central esta=Anexo emprestado=0
C05 g) lido de novo no Anexo: destino=Sent { to: BranchId(1), reason: ReturnToHome }
```
- No Koha: tratado de propósito. `C4/Circulation.pm:2604-2611` e `2789-2822`; o comentário diz "validTransfer=1 allows us returning the item back if the reserve is cancelled": a viagem de motivo `Reserve` que chega sem reserva manda o livro para casa na mesma leitura. Não está nos desvios. `check-in.md`, item 8, não cita o caso.
- Efeito no dia a dia da biblioteca: livros de uma unidade se espalham pelas outras, sem lista que os mostre.
- Correção proposta: quando a viagem que chega era para reserva e nenhuma reserva responde, aplicar a regra de devolução (enviar, ou "ele é de Central: envie para lá").
- Testes necessários: C05 e C14 invertidos; `returnbranch` = `noreturn`; limite de transferência na volta; próxima reserva da fila atendida na chegada; gravação no oráculo.

#### RES-3: Se o computador estiver desligado no dia exato, o aviso de atraso nunca sai e o bloqueio nunca é aplicado

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-domain/src/notice.rs:287` (`triggered` compara com "igual"), `crates/elzevir-store/src/notices.rs:360` (`due_today`); o mesmo para "vence em N dias" e "vence hoje", `crates/elzevir-domain/src/due_notice.rs:251` (`wanted`).
- O que acontece: cada nível sai só no dia em que o atraso é exatamente igual ao número da regra. Se o servidor não rodou naquele dia, nada recupera. Como os prazos são em dias corridos, o mesmo empréstimo cai sempre no mesmo dia da semana.
- Como reproduzir: C10. Regra: 1º aviso com 3 dias, 2º com 10 dias e bloqueio. Empréstimo vence na quinta, 19/11. Resultado real:
```
C10 desligado no fim de semana=false: avisos: [ADVANCE | DUE | OVERDUE n1 dia 2026-11-22 | OVERDUE n2 dia 2026-11-29] bloqueios: 1
C10 desligado no fim de semana=true:  avisos: [ADVANCE | DUE] bloqueios: 0
```
- No Koha: igual com `overdue_notices.pl -t`, e o manual do próprio programa avisa do risco (`misc/cronjobs/overdue_notices.pl:157-165`). Lá o agendador costuma estar num servidor ligado o tempo todo. O Elzevir já corrigiu isso em dois avisos irmãos, fim do cadastro e lembrete de reserva, que olham até 7 dias para trás (`expiry-notices.md`, item 5; `hold-reminder.md`, item 4). Para atraso e vencimento, nem a especificação nem os desvios dizem nada.
- Efeito no dia a dia da biblioteca: numa biblioteca que desliga o computador no fim de semana, parte dos leitores nunca recebe aviso nem bloqueio, e outros recebem. A Central de avisos mostra só se a rotina rodou hoje, não o que se perdeu.
- Correção proposta: guardar o último dia em que a rotina rodou e mandar o nível cujo dia passou desde então, um só por empréstimo (o mais alto), com limite de dias. Para "vence hoje", não mandar atrasado.
- Testes necessários: C10 invertido; desligado por 1, 3 e 10 dias; dois níveis perdidos juntos; dias fechados com `OverdueNoticeCalendar`; duas rodadas no mesmo dia; primeira rodada depois da migração (não pode disparar tudo). Registrar como desvio.

#### RES-4: Avisos velhos nunca caducam: saem semanas depois, para livro já devolvido e reserva já retirada

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-store/src/notices.rs:614` (`pending_sql`): só o lembrete de reserva confere se ainda é verdade. Atraso, "vence hoje", "vence em breve" e "reserva aguardando" saem sempre, por e-mail, telefone ou papel.
- O que acontece: sem servidor de e-mail configurado, os avisos se acumulam como "a enviar", e a Central de avisos promete "Nenhum se perde". No dia em que alguém configura o e-mail, saem todos, 100 a cada 15 minutos, com texto de hoje: "vencem hoje", "estão em atraso", "aguarda retirada". No papel, a carta de atraso continua na lista de impressão depois da devolução.
- Como reproduzir: C08 (e-mail) e C09 (papel). Resultado real, com o livro devolvido e a reserva retirada em 23/11:
```
C08 b) emprestimos abertos: 0 reservas: ""
C08 c) sairia hoje para 000123@example.org: Advance itens=[0002, 2026-11-19]
C08 c) sairia hoje para 000123@example.org: Due itens=[0002, 2026-11-19]
C08 c) sairia hoje para 000123@example.org: Overdue(First) itens=[0002, 2026-11-19]
C08 c) sairia hoje para 000124@example.org: HoldWaiting(2026-11-27) itens=[0001]
C09 a) devolvido em 23/11; em papel, a imprimir: [(Overdue(First), "Ana Silva", ["0002"])]
```
- No Koha: a mensagem que não consegue sair fica como "falhou" (`C4/Letters.pm`, `_send_message_by_email`, `SENDMAIL`) e não volta sozinha; a carta em papel é juntada pelo agendador (`gather_print_notices.pl`). Não está nos desvios.
- Efeito no dia a dia da biblioteca: uma biblioteca que começa a usar o sistema sem e-mail cobra leitores por livros já devolvidos no dia em que liga o e-mail. Uma que imprime as cartas uma vez por semana faz o mesmo no papel.
- Correção proposta: antes de enviar ou imprimir, conferir se ainda vale (empréstimo aberto e com o mesmo vencimento; reserva ainda aguardando até aquele dia), como já se faz no lembrete. O que não vale mais vira "não enviado: já resolvido". Ao ligar o e-mail, dizer quantos esperam e desde quando, e oferecer descartar.
- Testes necessários: C08 e C09 invertidos; aviso com dois livros, um devolvido; renovação entre gerar e enviar; servidor de e-mail fora por 3 dias.

#### RES-5: Na rede em que uma biblioteca separa cada reserva, a lista esconde reservas com mais de 2 dias

- Classe: defeito confirmado no modo "uma biblioteca separa"; melhoria no modo comum
- Gravidade: alta no modo de rede
- Onde: `crates/elzevir-domain/src/holds_to_pull.rs:157-173` (`DAYS_BACK = 2`, contado do dia em que a reserva foi feita), usado também no modo de rede; `crates/elzevir-web-templates/templates/staff_transfers.html:48` (o número do quadro abre a lista sem datas); `crates/elzevir-store/src/transfers.rs:209` (o quadro conta sem limite de dias).
- O que acontece: Central procura o livro e marca "não encontrado". A tela promete "em segundos a reserva passa para outro exemplar ou outra unidade", e ela passa para o Anexo. Mas a lista do Anexo abre só com reservas feitas de 2 dias para cá. O quadro da rede diz que o Anexo tem 1 a separar, e a lista que o número abre está vazia. A contagem do início usa o mesmo filtro.
- Como reproduzir: C17 e C11. Reserva feita em 20/11, "não encontrado" em 22/11. Resultado real:
```
C17 2026-11-22: quadro da rede=[("Anexo", 1), ("Central", 0)]; lista de Central=0 lista do Anexo=1
C17 2026-11-23: quadro da rede=[("Anexo", 1), ("Central", 0)]; lista de Central=0 lista do Anexo=0
C17 2026-11-30: quadro da rede=[("Anexo", 1), ("Central", 0)]; lista de Central=0 lista do Anexo=0
```
- No Koha: a lista também abre com 2 dias, mas a biblioteca muda isso (`HoldsToPullStartDate`), e a fila calculada (`HoldsQueue`) não tem limite de dias. No Elzevir o número é fixo (`koha-sysprefs.md:341`). O modo de rede é próprio do Elzevir (ADR 0033), e a especificação promete "so that no hold waits unseen" (`holds-to-pull.md`, item 19).
- Efeito no dia a dia da biblioteca: depois de um feriado prolongado, ou quando a primeira unidade não acha o livro, ninguém vê a reserva. O leitor espera sem fim com o livro na estante de outra unidade.
- Correção proposta: no modo de rede, mostrar toda reserva designada, sem limite de dias. No modo comum, dizer "há N reservas mais antigas" com link, e deixar a biblioteca escolher os dias.
- Testes necessários: C11 e C17 invertidos; o quadro, a contagem do início e a lista dão sempre o mesmo número.

#### RES-6: Senha do e-mail vencida ou cota diária esgotada: os avisos do dia são dados como falhos, e a tela culpa o endereço do leitor

- Classe: defeito confirmado
- Gravidade: média (alta se a biblioteca bloqueia quem tem aviso falho)
- Onde: `crates/elzevir/src/notice_mail.rs:478` (`deliver_copied`: todo erro "permanente" vira falha do aviso); `crates/elzevir-app/src/notices.rs:65` (o código 550 conta como endereço errado).
- O que acontece: a senha recusada (535) e a cota de envio esgotada (550 5.4.5, texto do Gmail) são respostas permanentes. O servidor marca o aviso como "falhou", segue para o próximo e repete o erro, até 100 por rodada. Nada é tentado de novo, e reenviar é um por um. A Central diz: "O servidor de e-mail recusou o endereço ... (código 535). Próximo passo: confira com o leitor, corrija a ficha". Com a escolha de bloquear por aviso falho (desligada de fábrica), a cota esgotada bloqueia o leitor.
- Como reproduzir: `probe_res_smtp` (mesma biblioteca de e-mail e mesmas chamadas, contra um servidor local de mentira) e C20. Resultado real:
```
senha da conta de e-mail vencida ou trocada: aviso 1: is_permanent=true codigo=Some(535) -> marcado FALHOU, nao tenta de novo
cota diaria de envio esgotada (texto do Gmail): aviso 1: is_permanent=true codigo=Some(550) -> marcado FALHOU, nao tenta de novo
C20 bloqueios: NOTICE_FAILURE_SUSPENSION avisos: 000124 HOLD email failed
```
- No Koha: também marca como falho e não repete. A diferença é a promessa: `notices.md`, item 17b, e o DEV-0019 dizem que a culpa da biblioteca não conta contra o leitor, e a cota com 550 conta.
- Efeito no dia a dia da biblioteca: troca-se a senha da conta na sexta, e na segunda os avisos do fim de semana estão perdidos, com instrução para corrigir fichas que estão certas.
- Correção proposta: erro antes do destinatário (conexão, senha, remetente) para a rodada e deixa tudo pendente, com alerta para quem cuida do servidor. No 550, ler o código estendido (5.1.x é endereço; 5.4.5 e 5.7.x não). Botão "enviar de novo todos os que falharam por este motivo".
- Testes necessários: servidor de teste que responde 535, 530, 550 5.4.5, 550 5.7.1 e 550 5.1.1.

#### RES-7: Livro em viagem que é emprestado continua "a caminho" da outra biblioteca durante todo o empréstimo

- Classe: defeito confirmado (só em rede)
- Gravidade: média
- Onde: `crates/elzevir-store/src/loans/mod.rs:424` (`record_loan`) e `:474` (`leaves`): o empréstimo não fecha a transferência aberta. O empréstimo registrado sem conexão usa a mesma função (por leitura). O empréstimo a biblioteca parceira fecha (`loans/partners.rs:94`).
- O que acontece: o livro de Central é devolvido no Anexo e fica "a caminho" de Central. Antes de sair, outro leitor o leva no Anexo. A transferência segue aberta: Central o vê em "A caminho daqui", atrasado, e o quadro da rede o conta. Na devolução a viagem antiga é reaproveitada com a data velha, então ele já sai "atrasado". Também nasce uma transferência nova para livro emprestado se a equipe cancelar a reserva do RES-1 com a escolha "enviar ao cancelar" (C13).
- Como reproduzir: C03, C04, C13 e C19. Resultado real:
```
C03 c) 0001 Anexo->Central ReturnToHome ABERTA || dono=Central esta=Anexo emprestado=1
C03 d) a caminho de Central: [("0001", 2026-11-20)]
C19 d) enviado de verdade em 03/12, mas a transferencia diz: 0001 Anexo->Central ReturnToHome ABERTA
C13 b) 0001 Anexo->Central CancelReserve ABERTA || dono=Central esta=Anexo emprestado=1
```
- No Koha: `C4/Circulation.pm:1791-1805` encerra a transferência no empréstimo ("Forced branchtransfer"). Não está nos desvios.
- Efeito no dia a dia da biblioteca: a unidade de origem procura malotes que nunca saíram, e a lista de atrasados perde o valor.
- Correção proposta: encerrar a transferência aberta ao emprestar, nos dois caminhos; "desfazer" a reabre. Não abrir transferência para livro emprestado.
- Testes necessários: C03, C13 e C19 invertidos; livro numa remessa já formada; desfazer empréstimo.

#### RES-8: O livro atende a uma reserva daqui, mas o próximo passo diz para enviá-lo a outra biblioteca

- Classe: defeito confirmado (instrução contraditória na tela)
- Gravidade: média
- Onde: `crates/elzevir-web/src/checkin_line.rs:206`: "em trânsito para outra" vem antes de "atende a uma reserva", sem olhar onde é a retirada. Vem do item 29 de `check-in.md`.
- O que acontece: o livro ainda está no Anexo, com viagem aberta para Central. Alguém o reserva para retirar no Anexo. Na leitura, a linha diz "Atende a uma reserva com retirada em Anexo" e termina com "Próximo passo: Está em trânsito para Central: envie para lá", ao lado do botão "Separar para a reserva".
- Como reproduzir: C15 mostra o que o sistema devolve; a frase é a primeira linha da decisão em `next_step`, lida no código.
```
C15 b) lido de novo no Anexo: destino=WrongBranch { to: BranchId(1) } reserva=Reserved(HoldId(1)), pickup: BranchId(2)
```
- No Koha: a reserva encontrada abre a janela que pede a confirmação. Não está nos desvios.
- Efeito no dia a dia da biblioteca: quem segue a frase manda o livro passear, e o leitor espera dois malotes a mais.
- Correção proposta: quando a leitura encontra uma reserva ainda na fila, ou uma em trânsito cuja retirada é aqui, o próximo passo é separar.
- Testes necessários: as quatro combinações de viagem aberta e reserva (retirada aqui ou em outra).

#### RES-9: Num servidor ligado dia e noite, avisos por WhatsApp e SMS saem de madrugada

- Classe: melhoria
- Gravidade: média
- Onde: `crates/elzevir/src/task_works.rs` (`EVERY`, tentativa a cada hora) e `crates/elzevir/src/notice_phone.rs` (`EVERY`, envio a cada 15 minutos); não há nenhum horário permitido.
- O que acontece: as rotinas diárias rodam na primeira tentativa do dia, entre 0h e 1h, e o canal de telefone envia em até 15 minutos.
- Como reproduzir: leitura do código; não executei o servidor por uma noite.
- No Koha: o pacote Debian roda as rotinas diárias pelo `cron.daily`, no horário da máquina, em geral de manhã cedo.
- Efeito no dia a dia da biblioteca: leitores acordados pela biblioteca.
- Correção proposta: escolha "horário em que os avisos por telefone podem sair", com 8h às 20h de fábrica, no fuso da biblioteca.
- Testes necessários: aviso gerado à 0h10 sai às 8h; fuso; aviso de reserva gerado às 19h59.

#### RES-10: Depois que a rotina cancela a reserva vencida, ninguém é avisado de tirar o livro da estante de reservas

- Classe: melhoria
- Gravidade: média em rede, baixa numa biblioteca só
- Onde: `crates/elzevir-store/src/holds.rs` (`expire_holds`) e a lista "Reservas aguardando retirada".
- O que acontece: com "reservas aguardando expiram" ligada, o grupo "prazo vencido, a recolher" fica vazio, porque a rotina de cada hora cancela antes. O livro some de todas as listas. Se é de outra unidade, também não há viagem de volta.
- Como reproduzir: C18.
```
C18 livro de Central na estante de reservas do Anexo: aguardando=0 passados=0 a receber em Central=0 transferencias=[] || dono=Central esta=Anexo
```
- No Koha: igual, e a especificação sabe disso (`holds.md`, item 26.3).
- Efeito no dia a dia da biblioteca: livros esquecidos na estante de reservas, dados como disponíveis no catálogo.
- Correção proposta: grupo "Encerradas pela rotina, a recolher", que esvazia quando o livro é lido.
- Testes necessários: C18 com a lista cheia; livro lido sai da lista.

#### RES-11: Ao separar o livro, a equipe não fica sabendo que o leitor não será avisado

- Classe: melhoria
- Gravidade: média
- Onde: `crates/elzevir-app/src/holds.rs:409` (`SetAside` não diz se o aviso saiu), embora `queue_hold_notice` saiba.
- O que acontece: leitor sem a preferência "reserva aguardando" não recebe nada, e leitor sem e-mail vai para o papel. A tela diz apenas "Coloque na estante de reservas; aguarda retirada até D". Só "Avisar de novo" conta quem não recebe.
- Como reproduzir: leitura do código (`crates/elzevir-store/src/notices.rs`, `queue_hold_notice`, e as frases `hold-set-aside-*`).
- No Koha: também não diz.
- Efeito no dia a dia da biblioteca: a reserva vence sem que o leitor soubesse que o livro chegou.
- Correção proposta: acrescentar "O leitor não recebe este aviso: ligue para ele" ou "O aviso vai em papel: imprima".
- Testes necessários: sem preferência; sem e-mail; com telefone.

#### RES-13: A reserva feita no autoatendimento passa por travas que valem para o leitor no site

- Classe: dúvida para o Paulo (parte é diferença já aprovada, parte é igual ao Koha)
- Gravidade: média (só para biblioteca com terminal que manda reserva)
- Onde: `crates/elzevir-sip2/src/server/hold.rs` (`place`), que faz a reserva como se fosse a equipe.
- O que acontece: o DEV-0039, aprovado, diz que a reserva no terminal segue as regras do balcão. Por isso ela passa por cima de três escolhas que valem para o leitor no site: "carteirinha vencida não reserva", "o leitor escolhe onde retirar" e "não oferecer unidade que tem o livro na estante" (a do DEV-0031). O que não fecha: **mudar** a unidade pelo terminal respeita a escolha da retirada, e **fazer** a reserva não. A reserva também fica registrada como feita no balcão.
- O que não se confirmou: leitor com restrição é recusado nos dois casos. Com dívida acima do limite, a reserva é aceita com aviso, como no Koha.
- Como reproduzir:
```
biblioteca escolhe a retirada:       terminal -> Anexo (o que pediu) | site -> Central (a da biblioteca)
unidade que tem o livro na estante:  terminal aceita                 | site recusa
restrição:                           os dois recusam
vencido, e a biblioteca barra:       terminal aceita                 | site recusa
```
- No Koha: o terminal também não olha essas três opções (`C4/SIP/ILS/Transaction/Hold.pm`, `do_hold`), só avisa a máquina de que o leitor vencido não pode reservar.
- O que recomendo: fazer a reserva pelo terminal respeitar as mesmas três escolhas do leitor, como a mudança já respeita, e anotar isso no DEV-0039.
- Testes necessários: fazer e mudar reserva pelo terminal com as três escolhas ligadas e desligadas.

#### RES-12: Livro perdido, enviado à mão ou com a viagem cancelada: a reserva separada fica no estado antigo

- Classe: melhoria (igual ao Koha)
- Gravidade: baixa
- Onde: `crates/elzevir-store/src/item_status.rs` (`lose`), `crates/elzevir-store/src/transfers.rs` (`send`, `cancel`).
- O que acontece: marcar como perdido o livro que esperava a Bia mantém "aguardando", e o lembrete a chama para buscar um livro perdido (C12). "Enviar mesmo assim" mantém a reserva aguardando no Anexo com o livro na estrada (C06). Cancelar a viagem de uma reserva a deixa "em trânsito" sem viagem, e a tela não cita a reserva (C07).
- Como reproduzir: C06, C07 e C12.
- No Koha: igual nos três (`LostItem`, `IgnoreHold` de `branchtransfers.pl`, `returns.pl:269`).
- Efeito no dia a dia da biblioteca: pequeno e corrigível; a próxima leitura do livro conserta os dois últimos.
- Correção proposta: nesses três momentos, perguntar se a reserva volta à fila.
- Testes necessários: os três casos, com a reserva de volta ao primeiro lugar.

#### RES-14: Em rede, o fim da restrição por atraso é decidido pela regra da unidade do livro devolvido, e não pela de cada livro que ainda falta

- Classe: melhoria (o Koha faz igual, pela leitura do código)
- Gravidade: baixa (só em rede, com regras diferentes por unidade e a escolha "quando nada mais que restringe está atrasado")
- Onde: `crates/elzevir-store/src/notices.rs:477` (`end_overdue_restriction`).
- O que acontece: o código lê a regra e o calendário da unidade do empréstimo que acabou e usa os dois para todos os outros livros da pessoa.
- Como reproduzir: Central restringe com 3 dias, Anexo só com 30; dois livros com 10 dias de atraso:
```
devolve o do Anexo, fica o da Central (que restringe): a restrição cai
devolve o da Central, fica o do Anexo (que não restringe): a restrição continua
```
- No Koha: `Koha/Patron.pm` (`has_restricting_overdues`) recebe só a unidade do empréstimo devolvido.
- Livro perdido: conferi também. Dar o livro por perdido encerra o empréstimo e passa pela mesma conta, igual ao Koha; não achei erro separado.
- Correção proposta: olhar cada livro com a regra e o calendário da unidade dele.
- Testes necessários: os dois casos acima, com e sem dia fechado em uma das unidades.

#### RES: o que conferi e está certo

- **Exemplar lido numa terceira biblioteca, reserva aguardando lida em outra unidade:** volta à fila em primeiro e segue viagem. Leitura do código contra `AddReturn` e `revert_found`; C06 d mostra a volta à fila.
- **Qual reserva o exemplar atende** (`holdallowed`, `hold_fulfillment_policy`, grupos, limite de transferência, suspensa, dia futuro): `hold_for_item` lido ao lado de `CheckReserves`, com as mesmas recusas.
- **Fila sem buracos** ao cancelar, atender, vencer e devolver à fila: `fix_priority` é chamada nesses caminhos. Exceção conhecida e igual ao Koha: mudar um exemplar de registro (`item_move.rs`) deixa posições repetidas até a próxima mudança na fila; a ordem continua definida.
- **Último dia de retirada** (regra por unidade de retirada, dias fechados, dia pedido pelo leitor) e **vencimento em dia fechado**: iguais a `set_waiting` e `CancelExpiredReserves`, por leitura.
- **Rotina duas vezes no mesmo dia:** avisos e lembretes não repetem (`first_run_today`), e o vencimento de reservas não cobra duas vezes, porque a reserva deixa de existir.
- **Categoria sem regra quando a unidade tem regra para outra categoria:** não recebe aviso, igual ao Koha. **Unidade do aviso, do texto, do remetente e do calendário:** a mesma em todo o caminho.
- **Leitor sem e-mail:** atraso vai para papel e a unidade recebe a contagem; os outros avisos ficam como falhos com o motivo. **Texto e datas em português:** textos lidos, sem erro.
- **Exclusão de exemplar:** recusada se ele está separado, tem reserva própria ou é o último de um título com fila. **Renovar** o livro que saiu com a Ana é recusado por causa da reserva (C01 g).

Conferência por leitura do código, com execução só onde cito um caso. Não rodei a bateria de testes do projeto (ver abaixo).

#### RES: diferenças propositais conferidas

DEV-0010, 0017, 0018, 0029, 0035 e 0037: registradas, com teste ou gravação que existe, e coerentes com o código que li. DEV-0007, 0024, 0028, 0031, 0034, 0039 e 0048: registradas e com arquivo de prova citado; não comparei o código delas linha a linha. DEV-0019 (aviso falho só bloqueia por endereço errado): registrada, mas a cota esgotada com código 550 a contradiz (RES-6). Sem registro: RES-1, RES-2, RES-7 e RES-8.

### 2.5. Autoatendimento, conta do leitor, privacidade e junção de cadastros

#### AUT-1: Quem para de guardar o histórico de leitura continua com os livros antigos ligados ao nome, e a tela diz o contrário

- Classe: defeito confirmado
- Gravidade: alta (promessa de privacidade que não é cumprida)
- Onde: `crates/elzevir-store/src/patrons.rs:294` (`set_reading_history` só muda a marca do cadastro); `crates/elzevir-store/src/patron_retention.rs` (`apply` só desliga devoluções quando existe `reading_history_days`); texto da tela em `crates/elzevir-web-templates/locales/pt-BR/main.ftl:7759` (`opac-privacy-history-kept`), escolhido em `crates/elzevir-web/src/opac_privacy.rs` (`periods`)
- O que acontece: a página de privacidade diz ao leitor que guarda histórico: "os exemplares que você devolve e as suas reservas encerradas ficam ligados a você **até você deixar de mantê-lo**". O leitor aperta "Parar de guardar meu histórico". A partir daí a frase vira "Você não mantém histórico de leitura: quando você devolve um exemplar [...] a biblioteca guarda o registro sem o seu nome". Mas as devoluções antigas continuam com o nome dele no banco, sem prazo, se a biblioteca não definiu `reading_history_days` (o padrão é não ter prazo). Só saem se ele descobrir, mais abaixo, o formulário "Esquecer meu histórico".
  As próprias especificações se contradizem: `docs/specs/opac/patron-account.md` item 27 e item 57 dizem que parar não apaga (como no Koha); o item 66 e a tela dizem que apaga; e `docs/specs/operations/reports.md` ("A returned loan has a patron only when that patron keeps a reading history") supõe que apaga. Por isso os relatórios da equipe continuam mostrando o nome.
- Como reproduzir: sonda E.
```
   while kept      : ["A1 | 1 | 2026-02-05T10:00:00-03:00[America/Sao_Paulo]"]
   stop: Ok(())
   400 days later  : ["A1 | SA1 | 0 | 0001 | 2026-02-05T10:00:00-03:00[America/Sao_Paulo]"]
   her own copy of the data says: returned_loans = [{"branch_id":2,"category_id":1,"due":"2026-02-09T23:59:00-03:00[America/Sao_Paulo]","id":1,"issued_at":"2026-02-02T10:00:00-03:00[America/Sao_Paulo]","item_barcode":"0001","item_id":1,"loan_id":1,"on_site":0,
   her history page: Ok(None)
```
- No Koha: tem o mesmo engano. A tela avisa que "Never" "will delete all previous checkout history immediately" (`opac-privacy.tt:108`), mas `opac/opac-privacy.pl:50-65` só grava a escolha. A diferença é que, no Koha, a limpeza que a biblioteca roda (`Koha/Patrons.pm:177-206`) tira o nome das devoluções antigas de todos que não escolheram "para sempre"; no Elzevir isso só acontece se `reading_history_days` estiver definido, e aí vale também para quem quer guardar. Não está nos desvios registrados.
- Efeito no dia a dia da biblioteca: o leitor exerce um direito da LGPD, a tela confirma, e a lista do que ele leu continua lá (na cópia dos dados, nos relatórios com leitor, nas cópias de segurança). Se ele voltar a aceitar o histórico, os livros antigos reaparecem.
- Correção proposta: ao parar, perguntar "quer também esquecer o que já foi guardado?" com as duas respostas claras; e trocar o texto da tela para dizer a verdade ("ficam ligados a você até você pedir para esquecer"). Paulo decide se parar deve apagar por padrão.
- Testes necessários: parar de guardar e conferir `returned_loans` e `ended_holds`; o texto da página depois de parar, quando ainda há linhas antigas; relatório de devolvidos com leitor que parou.

#### AUT-3: Os avisos enviados formam um segundo histórico de leitura, sem prazo, até para quem não guarda histórico

- Classe: defeito confirmado (a combinação); a regra de prazo é decisão do Paulo
- Gravidade: alta
- Onde: tabelas `notices` e `notice_items`. Únicos lugares que apagam: `undo_checkout.rs:283-287`, `hold_reminders.rs:61-62`, `patron_merge.rs:192-193`, `loan_notes.rs:150`. `patron_retention.rs`, `patron_reading_history.rs::forget` e `patron_loan_log.rs` não tocam nelas.
- O que acontece: cada aviso (empréstimo, devolução, vencimento, atraso, reserva pronta, renovação) guarda o leitor e o exemplar. Quando o empréstimo termina, o Elzevir tira o nome do leitor da devolução e do registro de ações, mas não do aviso. Com os avisos de empréstimo ou devolução ligados, dá para saber tudo o que a pessoa levou, para sempre. "Esquecer meu histórico" e o prazo `reading_history_days` também não mexem nos avisos.
- Como reproduzir: sonda A.
```
   returned_loans before: ["NULL | 1", "3 | 2"]
   kept asks to forget: Ok(())
   returned_loans after: ["NULL | 1", "NULL | 2"]
   WHO BORROWED WHAT, from the notices, 13 months later:
     N1 | SN1 | 0 | CHECKOUT | 2026-02-02 | sent | 0001 | Dom Casmurro
     K1 | SK1 | 1 | CHECKOUT | 2026-02-02 | sent | 0002 | Dom Casmurro
     N1 | SN1 | 0 | CHECKIN | 2026-02-05 | sent | 0001 | Dom Casmurro
     K1 | SK1 | 1 | CHECKIN | 2026-02-05 | sent | 0002 | Dom Casmurro
```
- No Koha: a instalação por pacote (a comum) apaga os avisos com mais de 30 dias toda noite: `debian/koha-common.cron.daily:31` chama `cleanup_database.pl --confirm --mail`, que apaga de `message_queue` (`misc/cronjobs/cleanup_database.pl:75` e `:375-384`). No Elzevir não existe limpeza nem escolha equivalente. `docs/specs/circulation/lgpd.md` item 4 fala dos avisos só na anonimização; `notices.md` item 43 esconde os títulos na tela "so that it is not a second reading history", mas o dado fica no banco, na cópia de segurança e na cópia dos dados do leitor.
- Efeito no dia a dia: a biblioteca acredita que não guarda quem leu o quê, e guarda. O banco também cresce sem parar (um ou mais avisos por empréstimo).
- Correção proposta: na limpeza diária, desligar o exemplar do aviso já enviado quando o empréstimo ou a reserva terminou e o leitor não guarda histórico; "Esquecer" faz o mesmo; e um prazo para apagar avisos enviados (o Koha usa 30 dias), que não toque nos de cobrança de atraso ainda em aberto.
- Testes necessários: os do tipo da sonda A, mais "Esquecer meu histórico" e o prazo de histórico.

#### AUT-5: A limpeza automática apaga o responsável de uma criança ativa

- Classe: defeito confirmado
- Gravidade: alta (apaga dados sem volta), só onde a biblioteca ligou `anonymize_expired_days`
- Onde: `crates/elzevir-store/src/patron_retention.rs:22-30` (`EXPIRED`); a consulta vizinha `WAITING` (linhas 32-42) faz a pergunta que falta aqui
- O que acontece: com o prazo ligado, o leitor com inscrição vencida há mais de N dias perde nome, telefone, e-mail e endereço. A consulta confere empréstimo, reserva e dívida, mas não confere se a pessoa é responsável (fiadora) de alguém. A mãe que nunca mais renovou a própria carteirinha, mas responde pelo filho que usa a biblioteca toda semana, é apagada e o vínculo some. Usar a biblioteca só adia a limpeza se ela escolheu guardar o "último uso" (vem desligado), e o uso do filho não adia a da mãe.
- Como reproduzir: sonda C.
```
   Some(Patrons(GuarantorsSet(PatronId(3))))
   before: ["3 | 2"] ["M1 | SM1 | pM1@example.org | Rua X"]
   retention 2026-11-12: Some(Patrons(RetentionApplied(RetentionApplied { ran: true, history: 0, log_lines: 0, anonymized: 1, kept: 0, waiting: 0, suggestions: 0, donors: 0, report_results: 0 })))
   after: [] ["anon-2 |  | NULL | NULL"]
```
- No Koha: `Koha::Patrons->search_anonymize_candidates` (`Koha/Patrons.pm:350`) também não olha, mas mantém o vínculo; e `safe_to_delete` recusa apagar quem é responsável. `guarantors.md` item 7 e caso 8 registram que anonimizar solta o vínculo, sem falar do caso automático.
- Efeito no dia a dia: a criança com livro atrasado fica sem ninguém para cobrar, e os avisos que iam para o responsável param, sem ninguém saber.
- Correção proposta: em `EXPIRED`, não anonimizar quem é responsável por leitor não anonimizado; contar entre os "mantidos", como já acontece com quem tem dívida.
- Testes necessários: responsável vencido com dependente ativo; com dependente também vencido; com dependente já anonimizado.
- Outros casos, achados na conferência da segunda auditoria:
  - **pela tela**, anonimizar o responsável de um leitor ativo também é aceito, e o aviso da tela não fala dos dependentes. Apagar o mesmo cadastro é recusado. A especificação (`guarantors.md`, item 7) prevê que o vínculo caia, então aqui o que falta é avisar;
  - **quem tem dinheiro a receber** também é apagado: a consulta só poupa quem tem saldo devedor maior que zero.
```
crédito de 10,00 a favor da pessoa:             anonimizado
débito de 5,00 e crédito de 5,00, os dois abertos: anonimizado
débito de 5,00:                                  mantido
```
- Correção para esses casos: poupar quem tem qualquer valor em aberto, a favor ou contra, e, na tela, dizer de quem a pessoa é responsável antes de confirmar.

#### AUT-8: Mudar em lote a data de fim da inscrição para o passado pode apagar muitos leitores no dia seguinte

- Classe: risco possível (a segunda metade foi executada; a primeira é leitura)
- Gravidade: alta se acontecer (sem volta), improvável
- Onde: `crates/elzevir-store/src/patron_batches.rs` (aceita data passada) junto com `patron_retention.rs` (`EXPIRED`)
- O que acontece: com `anonymize_expired_days` ligado, uma data digitada errada (por exemplo 2016 em vez de 2026) num lote faz a limpeza diária seguinte anonimizar todos os que não têm empréstimo, reserva, dívida, nem uso recente registrado. Desfazer o lote não traz os dados de volta. Guardar o "último uso" protegeria quem usou há pouco, mas vem desligado.
- Como reproduzir: sonda G, com a data gravada direto no banco (é o que `set_expires`, em `patron_batches.rs:365`, grava). Não há recusa nem aviso de data passada nos textos do lote (`main.ftl:9709-9811`).
```
   retention 2026-11-12: Some(Patrons(RetentionApplied(RetentionApplied { ran: true, history: 0, log_lines: 0, anonymized: 6, kept: 0, waiting: 0, suggestions: 0, donors: 0, report_results: 0 })))
   after: ["anon-1 |  | NULL", "anon-2 |  | NULL", "anon-3 |  | NULL", "anon-4 |  | NULL", "anon-5 |  | NULL", "anon-6 |  | NULL"]
```
- No Koha: mesmo encadeamento é possível (`tools/modborrowers.pl` e `PatronAnonymizeDelay`), mas o Koha espera ainda `PatronRemovalDelay` para apagar.
- Correção proposta: a prévia do lote dizer "N destes serão anonimizados na próxima limpeza", e a limpeza parar e pedir confirmação quando o número do dia for muito maior que o costume.
- Testes necessários: prévia do lote com data passada e prazo ligado.

#### AUT-2: Juntar cadastros dá histórico de leitura a quem escolheu não ter

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-store/src/patron_merge.rs:18-24` (`MOVED`: `returned_loans` e `ended_holds` vão inteiros para o cadastro que fica)
- O que acontece: o cadastro que fica não guarda histórico; o duplicado guardava. Depois de juntar, as devoluções do duplicado ficam ligadas ao cadastro que disse "não". A limpeza diária não as tira, e a tela de privacidade diz que nada é guardado com o nome.
- Como reproduzir: sonda E, segunda parte.
```
   merge true
   after the merge : ["A1 | 0 | 0001 | 2026-02-05T10:00:00-03:00[America/Sao_Paulo]", "C1 | 0 | 0002 | 2026-11-05T10:00:00-03:00[America/Sao_Paulo]"]
(C1 é quem fica e não guarda histórico: 0; o empréstimo 0002 era do duplicado)
```
- No Koha: `Koha::Patron::merge_with` também move `OldIssue` e `OldReserve`, e mantém a regra de privacidade de quem fica (`Koha/Patron.pm:82` e `:748`). Igual ao Koha, porém sem aviso. Não está nos desvios registrados.
- Efeito no dia a dia: o balcão junta dois cadastros da mesma pessoa e, sem saber, passa por cima da escolha de privacidade dela.
- Correção proposta: ao juntar, se quem fica não guarda histórico, as devoluções e reservas encerradas do outro entram sem nome; ou a tela pergunta. A mesma limpeza diária que já tira o nome do registro de ações pode tirar também dessas linhas.
- Testes necessários: juntar nas quatro combinações de "guarda / não guarda".

#### AUT-4: Quatro ações do registro ainda guardam o leitor depois que o empréstimo ou a reserva acabou

- Classe: defeito confirmado (três das quatro ações executadas; `circ.remove_loan_note` por leitura)
- Gravidade: média
- Onde: `crates/elzevir-store/src/patron_loan_log.rs:22-60` (`ENDED_LOAN` e `ENDED_HOLD` não têm `circ.write_loan_note`, `circ.remove_loan_note`, `circ.not_on_shelf` e `circ.expire_holds`)
- O que acontece: a limpeza diária tira o nome do leitor das ações de empréstimos e reservas terminados, para o registro não virar histórico de leitura. A lista de ações esqueceu quatro. Elas ligam leitor e exemplar para sempre: escrever ou apagar uma nota num empréstimo, "não achei na estante" e reserva vencida que passou para o próximo.
- Como reproduzir: sonda B.
```
   open loans/holds: ["0 | 0"]
   retention 2027-12-05: Some(Patrons(RetentionApplied(RetentionApplied { ran: true, history: 0, log_lines: 0, anonymized: 0, kept: 0, waiting: 0, suggestions: 0, donors: 0, report_results: 0 })))
     19 | circ.write_loan_note | {"patron":2,"item":1} | 4:1,5:2
     22 | circ.not_on_shelf | {"Circulation":{"NotOnShelf":{"item":2,"hold":1,"reason":"nao achei","at":"2026-11-21T10:00:00-03:00[America/Sao_Paulo]"}}} | 4:2,5:3,6:1
     26 | circ.expire_holds | {"Circulation":{"ExpireHolds":{"at":"2026-11-30T00:30:00-03:00[America/Sao_Paulo]"}}} | 4:3,5:4,6:2
   REFUSED Rejected(Patrons(HasMovement(Desk)))
   may the record of caio be deleted? false
   loan_notes after anonymize: ["1 | 1 | 2 | the pages about my illness are torn | 1794402000000 | 0"]
```
- No Koha: `action_logs` guarda tudo, sem limite; a limpeza é promessa própria do Elzevir (`lgpd.md` itens 35 a 37). Não é paridade.
- Também visto na sonda: o texto da nota que ninguém leu continua no banco depois de anonimizar o leitor (última linha), porque sem histórico já não se sabe de quem ela era. `loan-notes.md` item 14 e `personal-data.json` admitem o caso; o texto é livre e pode dizer algo da pessoa.
- Efeito no dia a dia: vazamento pequeno, mas quebra uma promessa escrita. Efeito colateral: um cadastro feito por engano, com só uma dessas linhas, não pode mais ser apagado, porque conta como "movimento".
- Correção proposta: incluir as quatro ações nas duas listas, e um teste que percorra todas as ações que ligam leitor e exemplar e exija que cada uma esteja na lista ou numa exceção com motivo.
- Testes necessários: esse teste de cobertura.

#### AUT-7: Juntar um cadastro duplicado solta os vínculos de responsável dele

- Classe: dúvida para o Paulo (funciona como está escrito, igual ao Koha)
- Gravidade: média
- Onde: `crates/elzevir-store/src/patron_merge.rs` (`DROPPED`: `DELETE FROM patron_guarantors WHERE guarantee_id = ?1 OR guarantor_id = ?1`)
- O que acontece: a mãe tem dois cadastros. O filho está ligado ao que vai sumir. Ao juntar, o filho fica sem responsável, e a tela depois de juntar conta empréstimos, reservas e débitos, mas não diz que um dependente perdeu o vínculo.
- Como reproduzir: sonda D.
```
   guarantors before ["4 | 3"]
   merge Some(Patrons(Enrolment(Merged(Merged { patron: PatronId(2), merged: PatronId(3), cardnumber: "D1", loans: 1, holds: 1, account_lines: 0 }))))
   guarantors []
     17 | patrons.set_guarantors | {"guarantee":4,"guarantors":1} | 5:3,5:4
```
- No Koha: igual: a relação some junto com o cadastro apagado, porque `RESULTSET_PATRON_ID_MAPPING` (`Koha/Patron.pm:82`) não a move. `patrons.md` item 34 registra como intencional.
- Efeito no dia a dia: criança sem responsável; bloqueios por dívida do dependente e avisos para o responsável deixam de funcionar.
- A tela diz só: "O cadastro da carteirinha D1 foi mesclado neste e apagado. Movidos: 1 empréstimos, 1 reservas, 0 lançamentos na conta" (`patron-merged`, `main.ftl:917`).
- Correção proposta: mover o vínculo quando quem fica pode ser responsável; no mínimo, avisar na tela "Fulano perdeu o responsável".
- Testes necessários: juntar com o duplicado sendo responsável, e sendo dependente.

#### AUT-S1: Em rede com "cada unidade vê só os seus leitores", a separação entre as unidades tem uma brecha

- Classe: defeito confirmado
- Gravidade: média
- Onde, como reproduzir, efeito e correção em detalhe: enviados ao Paulo na conversa da tarefa, porque este ramo é público.
- Testes necessários: um por proteção, que falha hoje e passa depois.

#### AUT-S2: Trocar a senha não encerra todos os acessos que já estavam abertos

- Classe: defeito confirmado
- Gravidade: média
- Onde, como reproduzir, efeito e correção em detalhe: enviados ao Paulo na conversa da tarefa, porque este ramo é público.
- Testes necessários: um por proteção, que falha hoje e passa depois.

#### AUT-S3: A proteção contra tentativas de adivinhar a senha do leitor tem uma falha

- Classe: defeito confirmado
- Gravidade: média
- Onde, como reproduzir, efeito e correção em detalhe: enviados ao Paulo na conversa da tarefa, porque este ramo é público.
- Testes necessários: um por proteção, que falha hoje e passa depois.

#### AUT-9: Uma mensagem de empréstimo repetida pelo terminal gasta uma renovação

- Classe: melhoria (hoje é igual ao Koha)
- Gravidade: baixa
- Onde: `crates/elzevir-sip2/src/server/circulation.rs:370` (`renew_as_checkout`)
- O que acontece: o terminal envia o empréstimo, a resposta se perde na rede e ele envia de novo. O segundo envio vira renovação, o terceiro também, até "Issue failed : NO_MORE_RENEWALS". O leitor sai com menos renovações, sem saber. Para pagamentos o Elzevir já resolveu isso (DEV-0038).
- Como reproduzir: sonda F.
```
   the same checkout four times:
     121NNY20261126    143005AOCentral|AA000123|AB0001|AJDom Casmurro|AH20261203    235900|
     121YNY20261126    143005AOCentral|AA000123|AB0001|AJDom Casmurro|AH20261210    235900|AFItem already checked out to you: renewing item.|
     121YNY20261126    143005AOCentral|AA000123|AB0001|AJDom Casmurro|AH20261217    235900|AFItem already checked out to you: renewing item.|
     120NUN20261126    143005AOCentral|AA000123|AB0001|AJDom Casmurro|AH|AFIssue failed : NO_MORE_RENEWALS|BLY|
   loan: ["2026-12-17T23:59:00-03:00[America/Sao_Paulo] | 2"]
```
- No Koha: igual (`C4::SIP::ILS::Transaction::Checkout`).
- Correção proposta: tratar como repetição, e não renovação, o empréstimo do mesmo exemplar para o mesmo leitor no mesmo terminal poucos segundos depois. Precisa de desvio aprovado, porque SIP2 é área de paridade.
- Testes necessários: repetição em 5 segundos e em 5 dias.

#### AUT-10: Depois de juntar cadastros, a mesma pessoa fica duas vezes na fila do mesmo título

- Classe: melhoria (o Koha faz igual)
- Gravidade: baixa a média
- Onde: `crates/elzevir-store/src/patron_merge.rs:19` (`UPDATE holds SET patron_id = ?1`)
- O que acontece: os dois cadastros tinham reserva do mesmo título. Depois de juntar, a pessoa ocupa dois lugares, mesmo com a regra de uma reserva por título. Quando ela leva o livro, só uma reserva se encerra; a outra continua, e o próximo exemplar devolvido é separado para quem acabou de levar o título.
- Como reproduzir: sonda D (regra `holds_per_record = 1`; colunas: reserva, leitor, lugar).
```
   holds Ok(1) Ok(2) Ok(3)
   merge Some(Patrons(Enrolment(Merged(Merged { patron: PatronId(2), merged: PatronId(3), cardnumber: "D1", loans: 1, holds: 1, account_lines: 0 }))))
   holds now ["1 | 2 | 1", "2 | 5 | 2", "3 | 2 | 3"]
   lend Ok(2026-11-29)
   holds now ["2 | 5 | 1", "3 | 2 | 2"]
```
- No Koha: `merge_with` também só muda o dono (`Koha/Patron.pm:797-800`). Não está nos desvios registrados.
- Efeito no dia a dia: um exemplar parado na estante de reservas para quem não precisa, e o leitor seguinte esperando mais.
- Correção proposta: ao juntar, ficar com a melhor das duas reservas do mesmo título (como já é feito com as listas de circulação de periódicos) e dizer isso na tela.
- Testes necessários: juntar com reservas do mesmo título nas duas ordens; com uma já separada.

#### AUT-S4: Uma proteção de senha dos terminais de autoatendimento está incompleta

- Classe: defeito confirmado
- Gravidade: baixa
- Onde, como reproduzir, efeito e correção em detalhe: enviados ao Paulo na conversa da tarefa, porque este ramo é público.
- Testes necessários: um por proteção, que falha hoje e passa depois.

#### AUT: o que conferi e está certo

Por execução:
- "Esquecer meu histórico" tira o nome das devoluções na hora (sonda A) e o registro de ações perde o leitor no dia seguinte (sondas A, B e E).
- O texto da nota do leitor sobre o empréstimo não fica no registro de ações (sonda B, busca pela palavra: nada).
- Reserva vencida passa para o próximo da fila e a primeira se encerra (sonda B).
- Ao juntar, empréstimo e reserva passam para o cadastro que fica (sonda D).

Por leitura do código, sem achar problema:
- API: cada rota do leitor usa o leitor do token; empréstimo ou reserva de outro responde "não encontrado"; reserva e renovação passam pelas mesmas funções do balcão e do site; a troca obrigatória de senha e a política de privacidade também fecham a API.
- "Site sem contas de leitor" fecha também a API (`opac_closed.rs`).
- Proteção contra formulário forjado (CSRF): varri os formulários POST/PUT/DELETE com um programa; todos chegam a uma conferência, menos os públicos ou por token. Em quatro casos a conferência fica numa função comum que não abri uma a uma.
- Listas, recibos e históricos de reserva ou de lançamento: conferem se a linha é daquele leitor.
- Exceção autorizada na hora: vale para uma operação, é conferida de novo ao gravar, e fica registrada com quem autorizou; o terminal SIP2 nunca abre exceção.
- SIP2: conta e terminal conferidos a cada mensagem; pagamento com identificador entra uma vez só; débito de outro leitor é recusado; confirmações do empréstimo iguais às do Koha (`Checkout.pm:78-145`). `29` compara o código de barras cru, como o Koha (`ILS.pm:573`).
- Balcão sem internet: linha repetida não faz nada; devolução que chega antes do empréstimo mais antigo de outra unidade faz esse empréstimo esperar uma pessoa (`seen_since`); carteirinha antiga ou de cadastro juntado acha a pessoa certa; exemplar ou carteirinha que não existe mais espera; cada linha é uma transação.
- Apagar cadastro com qualquer movimento é recusado.

#### AUT: diferenças propositais conferidas

- DEV-0003, 0004, 0009, 0010, 0023, 0034, 0036, 0038, 0039 e 0051: registradas, com cenário citado, e coerentes com o código que li. DEV-0005 está encerrada. DEV-0026 (filtro `T-prefix`) explica a diferença que vi no filtro de código de barras. Não rodei os testes desses desvios.
- Diferenças escritas só nas especificações, fora de `known-deviations.md`: parar o histórico esconde a página (`patron-account.md` 54-58); encerrar as outras entradas ao trocar a senha (item 63); juntar um cadastro por vez e guardar o número antigo (`patrons.md` 30-34). São coerentes, salvo o que está em AUT-1 e AUT-S2.

### 2.6. Configurações

#### CFG-1: A tela de regras de circulação aceita qualquer texto e troca o sentido sem avisar

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-domain/src/circulation_rules.rs:173` (`checked_value`), que só confere o tamanho e nove regras de dinheiro; `crates/elzevir-web-templates/templates/staff_circulation_rules.html:59`, que usa a mesma caixa de texto livre para todas as regras; leitura em `crates/elzevir-domain/src/checkout.rs:1318` (`loan_rule`) e `:1353` (`perl_whole`), `account.rs:447` (`fine_rule`), `suspension.rs`, `auto_renewal.rs:187`, `hold.rs:1045`.
- O que acontece: a pessoa digita a regra em português e a tela responde "Gravado". O programa procura um número no começo do texto; quando não acha, usa zero. Na renovação automática e no cancelamento de reserva, qualquer texto diferente de 0 conta como sim; em outras duas de "sim ou não" só o número 1 conta como sim. A tela não diz quais valores servem, e a coluna "Vale aqui" repete o texto digitado como se valesse. Exemplos:
  - "horas" na unidade do prazo: o empréstimo de 4 horas vira de 4 **dias**;
  - "quatorze" no prazo: o livro vence no mesmo dia;
  - "22/11/2026" na data-limite: a data é ignorada;
  - "diário" no intervalo da multa: a multa **nunca** é cobrada;
  - "cinco" no número de empréstimos: o limite vira zero e todo leitor aparece como "limite atingido";
  - "não" na renovação automática ou em "cancelar reservas aguardando retirada": a função **liga**;
  - "não" em "Reserva de exemplar específico pelo OPAC" ou na "Política de reserva": **libera** a reserva.
- Como reproduzir: sonda `probe_cfg_a c`. Resultado:

```
(empréstimo em 19/11/2026 às 10h; devolução em 15/12/2026)
[C] [("issuelength", "14 dias")] => gravado; vence 2026-12-03T23:59:00-03:00
[C] [("issuelength", "quatorze")] => gravado; vence 2026-11-19T23:59:00-03:00
[C] [("issuelength", "2 semanas")] => gravado; vence 2026-11-21T23:59:00-03:00
[C] [("issuelength", "4"), ("lengthunit", "hours")] => gravado; vence 2026-11-19T14:00:00-03:00
[C] [("issuelength", "4"), ("lengthunit", "horas")] => gravado; vence 2026-11-23T23:59:00-03:00
[C] [("maxissueqty", "cinco")] => gravado; emprestimo NeedsConfirmation([PatronCannotBorrow, TooMany(… count: 0, max_allowed: "cinco" …)])
[C] [("hardduedate", "2026-11-22"), ("hardduedatecompare", "-1")] => gravado; vence 2026-11-22T23:59:00-03:00
[C] [("hardduedate", "22/11/2026"), ("hardduedatecompare", "-1")] => gravado; vence 2026-11-26T23:59:00-03:00
[C] [("auto_renew", "não")] => gravado; vence 2026-11-26T23:59:00-03:00; RENOVA SOZINHO
[C2] chargeperiod="diário" gravada; Ok("renova"); multa None suspenso ate Some(2026-12-27)
[C2] chargeperiod="1 dia" gravada; Ok("renova"); multa Some(Money(600)) suspenso ate Some(2026-12-27)
[C2] finedays="um" gravada; Ok("renova"); multa Some(Money(600)) suspenso ate None
[C2] maxsuspensiondays="sem limite" gravada; Ok("renova"); multa Some(Money(600)) suspenso ate Some(2026-12-15)
[C2] renewalsallowed="três" gravada; Err(Refused(TooMany …)); multa Some(Money(950)) suspenso ate Some(2027-01-03)
[C2] waiting_hold_cancellation="não" gravada; Ok("renova"); multa Some(Money(600)) suspenso ate Some(2026-12-27)

Na página do programa em funcionamento:
   digitei {'v.lengthunit': 'horas'}: aceita "Gravado"  | gravado [('horas',)]
   digitei {'v.auto_renew': 'não'}: aceita "Gravado"  | gravado [('não',)]
   digitei {'v.hardduedate': '22/11/2026'}: aceita "Gravado"  | gravado [('22/11/2026',)]
   digitei {'v.chargeperiod': 'diário'}: aceita "Gravado"  | gravado [('diário',)]
   digitei {'v.fine': '0,50'}: recusada  role="alert">Fine amount: write an amount with digits and a dot, such as 1.50.</ | gravado []
   digitei {'v.lost_item_processing_fee': '4,50'}: aceita "Gravado"  | gravado [('4,50',)]
   digitei {'v.maxissueqty': 'cinco'}: aceita "Gravado"  | gravado [('cinco',)]
   coluna "Vale aqui": lengthunit -> horas 
   coluna "Vale aqui": auto_renew -> não 
   coluna "Vale aqui": hardduedate -> 22/11/2026 
   coluna "Vale aqui": chargeperiod -> diário 
   coluna "Vale aqui": maxissueqty -> cinco 
```

- No Koha: a tela usa listas fechadas para unidade do prazo, calendário, comparação da data-limite, momento da cobrança, renovação automática e reservas, um calendário para a data, e apaga o que não começa por número (`koha-tmpl/intranet-tmpl/prog/en/modules/admin/smart-rules.tt:499-521`; `admin/smart-rules.pl:251-398` e `:687`, `strip_non_numeric`). Não está nos desvios registrados. O item 5 de `docs/specs/circulation/rules.md` descreve só o limite de tamanho e o formato do dinheiro.
- Efeito no dia a dia da biblioteca: um erro de digitação muda prazo, multa ou bloqueio de todos os leitores e ninguém percebe até alguém reclamar.
- Correção proposta: cada tipo de regra declarar o que aceita (número, sim/não, lista de nomes, data) no mesmo arquivo gerado das regras; a tela mostrar lista, sim/não ou calendário; a gravação recusar o resto dizendo o que serve. Manter a leitura tolerante só para o que já veio do Koha, e mostrar em "Vale aqui" o valor que o programa entendeu.
- Testes necessários: um caso por tipo de valor recusado; um que confira que as telas só oferecem valores que o domínio reconhece; o valor herdado do Koha continua lido como hoje.
- Outros casos, achados na conferência da segunda auditoria:
  - tarifa por dia com a unidade do prazo escrita "dias" ou em branco: o empréstimo sai com 7 dias e a tarifa **não é cobrada**. Em branco é um caso à parte: o prazo entende "dias", e a tarifa entende "nada". O Koha também não cobra, mas a tela dele sempre grava a unidade;
  - desconto de tarifa `-10`: a tarifa de 10,00 virou 11,00. No Koha o campo recusa sinal de menos.
- Outros casos, da área de empréstimo: data-limite `31/12/2026` é ignorada; "antes" na comparação vira "exatamente"; simultâneos "ilimitado" ou "-1" impedem qualquer empréstimo; prazo de renovação em branco herda o da regra geral (DVD com prazo 3 renova por 14 dias), e no Koha usaria o prazo da própria linha.

#### CFG-6: Trocar o nome de uma categoria na tela impede o servidor de ligar de novo

- Classe: defeito confirmado
- Gravidade: alta (a biblioteca para)
- Onde: `crates/elzevir/src/main.rs:939` (`registration_offer`) e `:955` (`left_out`), `crates/elzevir-store/src/self_registration.rs:372`.
- O que acontece: três chaves do `elzevir.toml` guardam **nomes**: `[opac] self_registration_category`, `[opac] self_registration_branches` e `[suggestions] excluded_categories`. Se alguém troca o nome da categoria ou da unidade na tela, tudo continua funcionando até o servidor reiniciar. Aí ele não liga mais. A pessoa que trocou o nome não vê nenhum aviso, e o erro aparece dias depois, para quem reiniciou ou depois de uma atualização.
- Como reproduzir: programa em funcionamento, com uma categoria "Visitante", trocando o nome pela tela:

```
   programa: ['elzevir: listening on http://127.0.0.1:7461']
criar unidade: (303, '/equipe/admin/cadastros?saved=1#registry-branches') [('Visitante',)]
--- arquivo: [opac] | self_registration = true | self_registration_category = "Visitante" | 
 1a vez:
   programa: ['elzevir: listening on http://127.0.0.1:7461']
 troco o nome da categoria na tela: (303, '/equipe/leitores/categorias?saved=1') [('Visitante de fora',)]
 depois de reiniciar:
   programa: ['elzevir: opac: self_registration_category: no patron category "Visitante"']
   programa: ['elzevir: listening on http://127.0.0.1:7461']
--- arquivo: [suggestions] | excluded_categories = ["Visitante"] | 
 1a vez:
   programa: ['elzevir: listening on http://127.0.0.1:7461']
 troco o nome da categoria na tela: (303, '/equipe/leitores/categorias?saved=1') [('Visitante de fora',)]
 depois de reiniciar:
   programa: ['elzevir: [suggestions]: excluded category `Visitante` is not a patron category']
   programa: ['elzevir: listening on http://127.0.0.1:7461']
```

- No Koha: usa códigos, que não mudam quando o nome muda (`PatronSelfRegistrationDefaultCategory`). O item 35 de `docs/specs/opac/patron-account.md` diz que um nome desconhecido no arquivo para o servidor, pensando no erro de digitação; não fala da troca de nome pela tela.
- Efeito no dia a dia da biblioteca: uma troca de nome inocente vira biblioteca parada numa manhã qualquer, sem relação aparente com a causa. Só atinge quem usa essas três linhas do arquivo.
- Correção proposta: ao ligar, um nome que não existe desliga só aquela função e vira aviso na página de saúde e no começo do serviço, como já é feito com os terminais de autoatendimento. Na tela, avisar que o arquivo usa aquele nome.
- Testes necessários: trocar o nome da categoria e da unidade e reiniciar, nas três chaves.

#### CFG-7: No arquivo, zero dias quer dizer "apagar já"; na tela, zero quer dizer "nunca"

- Classe: risco possível, com pergunta para o Paulo
- Gravidade: alta (não tem volta)
- Onde: `crates/elzevir/src/config/mod.rs:817-825` e `:1313` (`retention`), `crates/elzevir-store/src/patron_retention.rs:45` (`before`).
- O que acontece: em `[privacy]`, `anonymize_expired_days = 0` anonimiza o leitor no próprio dia em que a inscrição vence, quando ela ainda vale; `reading_history_days = 0` tira o nome de todo empréstimo devolvido até ontem, mesmo de quem pediu para guardar (este segundo, por leitura). Nas perguntas da tela a biblioteca lê muitas vezes "Zero guarda sempre" ou "Zero é nunca". Quem escrever 0 querendo desligar perde os dados na primeira rodada, que acontece ao ligar o servidor. No mesmo arquivo, `[suggestions] keep_days = 0` e `[import]` com 0 são recusados.
- Como reproduzir: sonda `probe_cfg_a h`. Resultado:

```
[H] antes: Silva Ana 000123
[H] rodada de 2026-11-28 com 0 dias:  { ran: true, history: 0, log_lines: 2, anonymized: 1, kept: 0, waiting: 0, suggestions: 0, donors: 0, report_results: 0 }
[H] leitor:   anon-1; emprestimos sem leitor: 1
[H] rodada de 2026-11-29 com 0 dias:  { ran: true, history: 0, log_lines: 0, anonymized: 0, kept: 0, waiting: 0, suggestions: 0, donors: 0, report_results: 0 }
[H] leitor:   anon-1; emprestimos sem leitor: 1
```

- No Koha: `PatronAnonymizeDelay = 0` também anonimiza já, e vazio é que desliga (`Koha/Patrons.pm:350-363`). Não está nos desvios nem na especificação (`docs/specs/circulation/lgpd.md`, itens 12 a 15, não falam do zero).
- Efeito no dia a dia da biblioteca: perda definitiva do cadastro de quem estava só com a inscrição vencida.
- Correção proposta: recusar 0 nas três chaves, com a mensagem "para nunca apagar, retire a linha". Quem quiser apagar no dia seguinte usa 1.
- Testes necessários: 0 recusado nas três; 1 continua valendo.

#### CFG-13: "Dar por perdido" com zero dias tira o livro da pessoa e cobra já no dia seguinte ao vencimento

- Classe: defeito confirmado (a conta do zero é igual à do Koha; o que falta é recusar ou avisar)
- Gravidade: alta (estava dentro do CFG-9 como média; subiu porque gera cobrança e porque o zero pode vir sozinho do Koha)
- Onde: `crates/elzevir-domain/src/long_overdue.rs` (`is_long_overdue`), `crates/elzevir/src/config/mod.rs` (`LongOverdue::settings`), `crates/elzevir-app/src/koha_prefs/mod.rs:490` (`long_overdue`).
- O que acontece: com `days = 0`, tudo o que venceu até ontem é dado por perdido, o empréstimo é encerrado e o preço do livro é cobrado. Quem escreve 0 costuma querer dizer "desligado". E `days` igual ou maior que `max_days` (366 de fábrica) desliga a rotina sem dizer nada.
- Como reproduzir: exemplar de 45,00 vencido em 27/12, rodada em 28/12:
```
days=0   max_days=366: 1 perdido, 1 cobrado | LOST 4500
days=1   max_days=366: 0 | days=30: 0
days=366 max_days=366: 0 (nunca roda) | days=400: 0 (nunca roda)
```
  Pela troca, com `DefaultLongOverdueDays = 0` num Koha inventado: o relatório só diz "Written to [circulation.long_overdue] days". Segundos depois de ligar o servidor, o livro vencido estava perdido e o empréstimo, encerrado.
- No Koha: o zero também vale (`longoverdue.pl`, `>= 0`), mas a rotina só roda se alguém a agendou (veja KOH-24).
- Efeito no dia a dia: na primeira hora, todos os atrasados da biblioteca viram livro perdido e cobrado.
- Correção proposta: recusar 0 e recusar `days` maior ou igual a `max_days`, dizendo como desligar. Na troca, um 0 fica desligado e aparece no relatório.
- Testes necessários: 0, 1, igual e maior que o limite; troca com 0.

#### CFG-2: Duas tarifas aceitam vírgula e perdem os centavos

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-data/src/generated/circulation_rule_kinds.rs` (`lost_item_processing_fee` e `expire_reserves_charge` sem a marca de dinheiro) e `crates/elzevir-domain/src/account.rs:468` (`rule_money`), que para no primeiro sinal que não seja ponto.
- O que acontece: "4,50" na "Tarifa de processamento de exemplar perdido" ou na "Tarifa de reserva expirada" é gravada e cobra **4,00**; "0,50" cobra zero. As outras tarifas da mesma tela recusam a vírgula com uma mensagem, e o preço de reposição, no rodapé da mesma página, aceita a vírgula e lê certo. São três comportamentos na mesma página.
- Como reproduzir: sonda `probe_cfg_a j`. Resultado:

```
[J] lost_item_processing_fee = "4.50": gravada
[J] expire_reserves_charge = "4.50": gravada
[J] fine = "4.50": gravada
[J] hold_fee = "4.50": gravada
[J] cobrado na perda com "4.50": PROCESSING - 450 450, LOST - 4500 4500
[J] lost_item_processing_fee = "4,50": gravada
[J] expire_reserves_charge = "4,50": gravada
[J] fine = "4,50": recusada
[J] hold_fee = "4,50": recusada
[J] cobrado na perda com "4,50": PROCESSING - 400 400, LOST - 4500 4500
[J] lost_item_processing_fee = "R$ 4,50": gravada
[J] expire_reserves_charge = "R$ 4,50": gravada
[J] fine = "R$ 4,50": recusada
[J] hold_fee = "R$ 4,50": recusada
[J] cobrado na perda com "R$ 4,50": LOST - 4500 4500
[J] lost_item_processing_fee = "0,50": gravada
[J] expire_reserves_charge = "0,50": gravada
[J] fine = "0,50": recusada
[J] hold_fee = "0,50": recusada
[J] cobrado na perda com "0,50": LOST - 4500 4500
```

- No Koha: as duas também não têm a marca de dinheiro (`Koha/CirculationRules.pm:59-62` e `:111-114`), então o Koha tem a mesma falha. Conferi isso por leitura, sem rodar o Koha. Não está nos desvios registrados.
- Efeito no dia a dia da biblioteca: cobrança menor que a combinada, sem nenhum aviso.
- Correção proposta: tratar as duas como dinheiro e, nas onze, aceitar vírgula ou ponto e guardar com ponto. Registrar como desvio do Koha.
- Testes necessários: "4,50", "4.50" e "R$ 4,50" nas onze regras de dinheiro, conferindo o valor cobrado.

#### CFG-3: "Desfazer" não volta ao valor que a instalação gravou

- Classe: defeito confirmado
- Gravidade: média (privacidade)
- Onde: `crates/elzevir-web/src/circulation_choices/mod.rs:439` (`undo_value`), `crates/elzevir-app/src/circulation_settings.rs` (`last_change`), e os valores gravados na criação do banco em `crates/elzevir-store/src/circulation_columns.rs:626`, `:1391` e `:1605`.
- O que acontece: o Elzevir grava três valores próprios ao criar o banco, de propósito diferentes dos do Koha: a equipe **não** abre o histórico de leitura, a sessão da equipe dura 8 horas, e o código da organização fica vazio. Essa gravação não entra no histórico. Quando alguém muda uma dessas escolhas e aperta "Desfazer", a tela acha que antes não havia nada gravado e volta ao padrão do **Koha**, não ao valor anterior. Mudar e desfazer deixa: histórico de leitura **aberto à equipe**, sessão de **1 dia** e código `OSt`.
- Como reproduzir: sonda `probe_cfg_a d` e a página do programa em funcionamento. Resultado:

```
   staff.privacy.staff_see_history: banco antes=0 mudei->1 (303) desfiz->None (303) tela mostra ['yes']
   staff.accounts.session_minutes: banco antes=480 mudei->60 (303) desfiz->None (303) tela mostra ['number', '1440']
   staff.catalog.organization_code: banco antes='' mudei->'BR-PrPAL' (303) desfiz->None (303) tela mostra ['text', 'OSt']
```

- No Koha: não há "Desfazer". A decisão de não seguir o Koha nesses três está escrita em `docs/specs/operations/policy-choices.md` (item 48, para a sessão); o "Desfazer" contraria essa decisão.
- Efeito no dia a dia da biblioteca: depois de testar a opção e desfazer, quem tem a permissão de privacidade passa a poder abrir as leituras de quem guarda histórico, e o balcão fica aberto a noite toda. Cada abertura do histórico continua registrada, e só vale para leitores que concordaram em guardar; por isso a gravidade é média.
- Correção proposta: guardar no histórico o valor lido no banco antes da mudança, mesmo quando ninguém o gravou por tela; "Desfazer" regrava esse valor. Outra saída é registrar os três no histórico durante a criação do banco.
- Testes necessários: para as 297 escolhas dessa página: mudar, desfazer e comparar com o valor de antes.

#### CFG-4: Quem salva uma página de regras aberta há mais tempo desfaz a mudança do colega

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-web/src/circulation_rules.rs:300` (`changes`) e `CirculationCommand::SetRules`, que não leva versão.
- O que acontece: Ana e Bruno abrem as regras do mesmo escopo. Ana muda o prazo de 7 para 14 e grava. Bruno, com a página antiga, muda só a multa e grava. O programa compara o que a página de Bruno tem com o que está gravado **agora**; o prazo antigo (7) parece uma mudança, e o prazo volta a 7. Ninguém é avisado. As páginas de escolhas têm a proteção (`row_version`) e avisam.
- Como reproduzir: programa em funcionamento, duas páginas abertas:

```
   comeco: prazo [('7',)] multa [('0.50',)]
   Ana grava prazo 14: 303 -> prazo [('14',)]
   Bruno, com a pagina antiga, grava so a multa 1.00: 303 /equipe/admin/regras?branch=0&category=0&policy=0&saved=1#rules-scope -> prazo [('7',)] multa [('1.00',)]
```

  A mesma situação na página das escolhas é recusada: "Someone saved the choices after you opened this page. The page now shows what is saved; choose again if needed."
- No Koha: é igual, a última gravação vence (`admin/smart-rules.pl`). Não está nos desvios registrados.
- Efeito no dia a dia da biblioteca: raro numa biblioteca só; provável numa rede em que várias pessoas ajustam regras no mesmo dia, porque o prazo ou a multa muda sozinho.
- Correção proposta: a página enviar também o valor que mostrou; a gravação comparar com ele e recusar com "esta regra mudou enquanto você editava", mostrando os dois valores.
- Testes necessários: duas páginas abertas no mesmo escopo, gravando regras diferentes e a mesma regra.

#### CFG-5: Três perguntas têm mais opções do que a tela consegue gravar

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-web/src/circulation_choices/mod.rs:1175` (`MAX_CHECKED = 16`) e `:1199` (`from_pairs`).
- O que acontece: a tela grava no máximo 16 caixinhas marcadas e descarta as outras sem avisar. O comentário do código diz que nesse caso a gravação seria recusada, mas não é. São atingidas:
  - `opac.portal.hidden_notes` (22 opções): quem marca todas as notas para esconder do público deixa **seis à mostra**: entidade publicadora, instrumento de pesquisa, índice, documentação, exposições e fonte da descrição;
  - `staff.accounts.limited_item_fields` (18): "nota pública" e "nota interna" não são liberadas;
  - `technical.serials.copy_leaves_empty` (22): idioma dos nomes, data do primeiro fascículo, data de início, duração, data de término e tolerância continuam sendo copiados.
- Como reproduzir: programa em funcionamento, marcando todas as caixas e gravando:

```
   opac.portal.hidden_notes: marcadas 22, resposta 303 /equipe/admin/escolhas?feito=salvo, gravadas 16; perdidas: ['issuing', 'finding', 'index', 'doc', 'exhibit', 'descsource']
   staff.accounts.limited_item_fields: marcadas 18, resposta 303 /equipe/admin/escolhas?feito=salvo, gravadas 16; perdidas: ['public_note', 'staff_note']
   technical.serials.copy_leaves_empty: marcadas 22, resposta 303 /equipe/admin/escolhas?feito=salvo, gravadas 16; perdidas: ['language', 'first_issue', 'start', 'length', 'end', 'grace_days']
```

- No Koha: são textos ou listas sem esse limite (`NotesToHide`, `SubfieldsToAllowForRestrictedBatchmod`, `SubscriptionDuplicateDroppedInput`).
- Efeito no dia a dia da biblioteca: a tela diz "Gravado" e as últimas caixinhas aparecem desmarcadas. Notas que a biblioteca quis esconder continuam no OPAC.
- Correção proposta: calcular o limite a partir do maior conjunto declarado no registro, e recusar em vez de descartar quando passar.
- Testes necessários: marcar todas as opções de cada pergunta de múltipla escolha pela página e conferir o que ficou gravado.

#### CFG-8: O filtro do código de barras não vale em todos os lugares

- Classe: defeito confirmado
- Gravidade: média para quem usa o filtro; nenhuma para quem não usa (vem desligado)
- Onde: `crates/elzevir-store/src/shelf_inventory.rs:153` (`find`), `desk_records.rs:23` (`add`) e `:77` (`holder`), `courses/aside.rs:202`, `courses/lists.rs:159`, `courses/end.rs:190`, `loan_desk.rs:363` (`work_of`).
- O que acontece: a escolha "O que se faz com o código de barras lido" transforma o que o leitor de código manda antes de procurar o exemplar. A especificação diz que isso vale em todo lugar, "o inventário" incluído (`docs/specs/circulation/checkout.md`, item 12a). Não vale no inventário feito andando pela estante, no cadastro rápido do balcão nem nas bibliografias de curso. No cadastro rápido é pior: o código é gravado como veio do leitor, e o empréstimo logo em seguida responde "código desconhecido" para o livro que acabou de ser cadastrado (visto com o filtro EAN13 e um código de 12 dígitos).
- Como reproduzir: sonda `probe_cfg_a g` (inventário e cadastro rápido; os outros quatro lugares foram conferidos por leitura). Resultado:

```
[G] emprestar '99 90': Ok("2026-11-26T23:59:00-03:00")
[G] devolver '99 90': Ok("ok")
[G] EAN13: cadastro rapido '036000291452': criado
[G] EAN13: emprestar '036000291452' em seguida: Err(UnknownBarcode)
[G] sem filtro: emprestar '036000291452': Ok("2026-11-26T23:59:00-03:00")
[G] inventario na estante '9990': achou=true problemas=[]
[G] inventario na estante '0123 4567 8905': achou=false problemas=[UnknownBarcode]
```

- No Koha: o filtro vale no inventário (`tools/inventory.pl:223`), nas bibliografias de curso (`course_reserves/add_items.pl:45`) e ao gravar qualquer exemplar (`Koha::Item::store`). Não está nos desvios registrados.
- Efeito no dia a dia da biblioteca: em biblioteca com leitor CueCat, etiqueta com espaço ou código curto de 12 dígitos, o inventário acusa "código desconhecido" para livros que existem.
- Correção proposta: usar `policy::scanned_barcode` nesses seis lugares e, ao gravar exemplar, também no cadastro rápido, no fascículo e no pedido de compra.
- Testes necessários: um teste que liste as consultas `barcode = ?` e falhe quando uma nova não passar pelo filtro; um caso por tela.

#### CFG-9: Valores do `elzevir.toml` que passam sem erro ou com erro que não ajuda

- Classe: melhoria
- Gravidade: média
- Onde: `crates/elzevir/src/config/mod.rs:1182` (`load`), `parse` e `LongOverdue::settings`; `crates/elzevir/src/opac_config.rs` (`known_address`).
- O que acontece:
  1. e 2. O zero e o limite trocado de `[circulation.long_overdue]` viraram um achado próprio, CFG-13.
  3. `[opac] address` errado é ignorado sem aviso quando "esqueci a senha" ou "compartilhar listas" foram ligados pela tela: a função fica ligada e o link não aparece.
  4. Valor errado numa opção mostra só "elzevir.toml at line N: invalid configuration", em inglês, sem dizer a chave nem o que serve.
  5. Existem **dois arquivos chamados `elzevir.toml`**: o que `elzevir init` cria, com endereço e pasta, e o da pasta de dados, com as chaves deste relatório. Uma seção no arquivo errado dá erro, mas a mensagem não diz que o lugar certo é o outro.
  6. Arquivo que falta é tratado como "tudo no padrão", sem nenhuma linha avisando; quem apaga ou renomeia o arquivo perde e-mail, terminais e prazos de apagamento sem perceber.
- Como reproduzir: programa em funcionamento e sonda `probe_cfg_a k` para os itens 1 e 2:

```
[sem arquivo]
    elzevir: listening on http://127.0.0.1:7461
[valor errado numa opcao]
    elzevir: …/data-local/elzevir.toml at line 2: invalid configuration
[sim/nao escrito em portugues]
    elzevir: …/data-local/elzevir.toml at line 2: invalid configuration
[long_overdue max_days menor que days]
    elzevir: listening on http://127.0.0.1:7461
[suggestions keep_days 0]
    elzevir: …/data-local/elzevir.toml: [suggestions]: keep_days is at least 1
[opac address errado]
    elzevir: listening on http://127.0.0.1:7461
== os dois arquivos com o mesmo nome
[privacy] escrito no elzevir.toml de fora
    elzevir: invalid configuration …/elzevir.toml at line 12, column 2; check supported keys and value types
[server] escrito no elzevir.toml de dentro da pasta de dados
    elzevir: …/data-local/elzevir.toml at line 1: unknown field server
[K] days=0 max_days=366: LongOverdueMarked { lost: 2, charged: 2 }; perdidos: 2; cobrado: 9000
[K] days=90 max_days=30: LongOverdueMarked { lost: 0, charged: 0 }; perdidos: 0; cobrado: 0
[K] days=90 max_days=90: LongOverdueMarked { lost: 0, charged: 0 }; perdidos: 0; cobrado: 0
[K] days=90 max_days=366: LongOverdueMarked { lost: 1, charged: 1 }; perdidos: 1; cobrado: 4500
```

- No Koha: `longoverdue.pl` também aceita 0 dias (`misc/cronjobs/longoverdue.pl:309`) e também não confere o intervalo; o próprio código anota que falta conferir (`:292-294`).
- Efeito no dia a dia da biblioteca: quem cuida do servidor não consegue achar o próprio erro, ou só descobre dias depois.
- Correção proposta: recusar `days = 0` e `max_days <= days`; validar `[opac] address` sempre que estiver escrito; incluir a chave e os valores aceitos na mensagem; dar nomes diferentes aos dois arquivos, ou citar o outro na mensagem; na página de saúde, dizer quando não há arquivo.
- Testes necessários: um caso por linha acima.

#### CFG-14: Prazo de privacidade em branco aparece como "Não definido", sem dizer que isso é guardar para sempre

- Classe: melhoria
- Gravidade: média (é o que a biblioteca responde quando alguém pergunta por quanto tempo guarda os dados)
- Onde: `/equipe/admin/configuracao`; `crates/elzevir-app/src/file_keys.rs:267-277`; textos `file-key-privacy-*`.
- O que acontece: sem valor em `reading_history_days`, `anonymize_expired_days` e `donor_days`, nada é apagado. A página mostra "Não definido" nos três, com a nota "decide o que é apagado de vez". Quem lê pode entender que existe um prazo padrão. Na mesma página, uma escolha parecida, a dos resultados de relatório, diz o certo: "até alguém apagar".
- Como reproduzir: servidor sem a seção `[privacy]` e abrir a página.
- No Koha: a tela da preferência avisa que vazio não faz nada e que zero é "agora".
- Correção proposta: mostrar "Em branco: guarda para sempre" nos três e, no zero, a recusa do CFG-7. O padrão não muda.
- Testes necessários: os três em branco e com valor.

#### CFG-10: Números sem limite máximo nas escolhas da tela

- Classe: melhoria (segurança numa delas)
- Gravidade: baixa
- Onde: `crates/elzevir-app/src/circulation_settings.rs:794` (`number_fits`), que só limita duas escolhas.
- O que acontece: "Depois de quantas senhas erradas a pessoa precisa esperar?" aceita 4 bilhões, e assim a porta nunca segura um ataque de tentativa. `offline_oldest_days` e `course_end_notice_days` aceitam mais que os 365 da especificação (itens 75 e 106 de `policy-choices.md`); a pergunta diz que mais que isso conta como 365.
- Como reproduzir: sonda `probe_cfg_a i` e programa em funcionamento. Resultado:

```
[I] senhas erradas antes de esperar = 1000000: Ok(())
[I] senhas erradas antes de esperar = 4294967295: Ok(())
com 4000000000 gravado, 9 senhas erradas:
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
entrada certa: 303
volta a 5: (303, '/equipe/admin/escolhas?feito=salvo')
com 5, 7 senhas erradas:
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password.')
   (401, 'Invalid username or password. Wait 30 seconds before trying again.')
   (429, 'Too many refused attempts for this username from this computer or netw')
   (429, 'Too many refused attempts for this username from this computer or netw')
```

  Na sonda b, com cada escolha de número em 4.294.967.295, um dia inteiro de biblioteca (empréstimo, reserva, multa, avisos, rodadas, devolução) terminou sem erro em 34 das 35; a que falhou foi o mínimo de letras da carteirinha, com o qual ninguém consegue ser cadastrado.

- No Koha: também não há máximo (`FailedLoginAttempts` é texto livre).
- Efeito no dia a dia da biblioteca: pequeno; protege de um zero a mais digitado.
- Correção proposta: um máximo por escolha no registro (por exemplo, 20 senhas), mostrado na tela.
- Testes necessários: máximo e máximo mais um para cada escolha de número.

#### CFG-11: A tela de regras não avisa que a multa sem intervalo não cobra nada

- Classe: melhoria
- Gravidade: baixa
- Onde: `crates/elzevir-domain/src/account.rs:447` (`fine_rule`), página de regras.
- O que acontece: preencher só "Valor da multa" e deixar o intervalo em branco não cobra multa nenhuma, sem aviso. É igual ao Koha (`C4::Overdues::CalcFine`).
- Como reproduzir: sonda `probe_cfg_a e`:

```
[E] multa 0.50 sem intervalo: None
```

- Efeito no dia a dia da biblioteca: a biblioteca acha que cobra e não cobra.
- Correção proposta: aviso na linha da multa quando há valor sem intervalo; o mesmo para suspensão, limite e carência que se anulam.
- Testes necessários: um caso do aviso.

#### CFG-12: O registro diz menos do que o programa faz em três escolhas

- Classe: melhoria
- Gravidade: baixa
- Onde: `data/elzevir/policy-choices.json`, campo `consumers`; leitura em `crates/elzevir-web/src/api/patron.rs:661` e `:824`, `api/any_edition.rs:111`, `crates/elzevir-web/src/opac_self_renewal.rs`.
- O que acontece: a tela diz que `opac.account.renewals` e `opac.account.hold_requests` valem só no OPAC, mas também fecham a API; e que `enrolment_renewal_base` vale só no balcão, mas vale também no OPAC.
- Como reproduzir: leitura; comparação do campo `consumers` com quem lê cada escolha.
- No Koha: não se aplica.
- Efeito no dia a dia da biblioteca: quem desliga a renovação "no OPAC" desliga também o aplicativo, sem saber.
- Correção proposta: completar o campo e criar uma conferência automática entre o campo e o código.
- Testes necessários: essa conferência.

#### CFG-15: A página que mostra a configuração em vigor não enxerga o formato de código de barras escolhido na tela

- Classe: defeito confirmado
- Gravidade: baixa
- Onde: `crates/elzevir-app/src/file_keys.rs:171` (`catalog.auto_barcode` declarado como "só no arquivo").
- O que acontece: a escolha feita em "Configurações do catálogo" vale e está certa. Mas a página geral da configuração continua mostrando o valor do arquivo, com a nota "Só no arquivo: o servidor lê uma vez, quando é iniciado".
- Como reproduzir: escolher "Sequencial" em `/equipe/admin/catalogo` e abrir `/equipe/admin/configuracao`: continua `off`.
- No Koha: não se aplica.
- Efeito no dia a dia: quem confere a configuração por ali conclui o contrário do que acontece.
- Correção proposta: declarar a chave como escolha da biblioteca, com o link para a tela.
- Testes necessários: o valor da tela aparece na página geral; sem valor na tela, aparece o do arquivo.

#### CFG: o que conferi e está certo

- As escolhas gravadas uma a uma, com cada opção possível: 1057 gravações nas 297 escolhas da página principal. O valor lido foi sempre o gravado e nenhuma escolha mexeu em outra. 16 escolhas de módulos desligados foram recusadas, como deve ser, e as duas contagens de fascículos recusaram números fora de 1 a 100. A sonda apontou 553 "mudanças" que são só os três valores do CFG-3, que ela mesma tinha voltado ao padrão do Koha.
- Chave desconhecida no `elzevir.toml` impede o servidor de subir e a mensagem diz qual é. Capas, SIP2, e-mail, celular, política de privacidade, importação, sugestões e Z39.50 com valor ruim também param com mensagem clara.
- Terminal de autoatendimento sem conta não derruba o servidor: fica de fora e o programa diz qual.
- A espera depois de cinco senhas erradas funciona (30 segundos e depois recusa).
- Nenhuma senha ou chave fica no arquivo nem aparece na página: só o nome da variável e se está configurada.
- Mudança de dinheiro ou bloqueio pede motivo e permissão própria, e entra no histórico com valor antes e depois.
- A escolha "qualquer pessoa pode ver o catálogo" fecha na hora também a API (401), o OAI-PMH e o SRU (403), visto no programa em funcionamento; o Z39.50, por leitura.
- Quem chega por túnel ou outro servidor nunca é tratado como "computador da biblioteca".
- As quatro exceções por unidade são lidas no empréstimo, na devolução, na multa diária, na renovação da inscrição, no SIP2 e na situação do leitor.
- `days = 0` nas escolhas da tela é tratado como a pergunta diz, em todas as que conferi.
- A ordem das regras de circulação (unidade, categoria, política, qualquer) é a do Koha.

### 2.7. O que chega do Koha

#### KOH-1: A primeira ligação do Elzevir apaga os dados de leitores vencidos que o Koha manteria

- Classe: defeito confirmado (a diferença de regra está escrita em `lgpd.md`; o defeito é a troca chamar isso de "aplicado" e não avisar)
- Gravidade: crítica (perda de dados sem volta). Só atinge biblioteca que tenha `PatronAnonymizeDelay` preenchida; de fábrica ela vem vazia
- Onde: `crates/elzevir-app/src/koha_prefs/mod.rs:526` (`privacy`); `crates/elzevir-store/src/patron_retention.rs` (trecho `anonymize_expired_days` da rotina diária)
- O que acontece: o Koha só anonimiza o leitor vencido **e bloqueado**. O bloqueio vem de outra preferência, `LockExpiredDelay`. A troca copia só o prazo de anonimizar e larga a condição do bloqueio. Quando o servidor liga, a rotina do dia roda em segundos e apaga nome, e-mail, telefone e cartão dos vencidos (poupa só quem tem pendência, como dívida).
- Como reproduzir: `a.py` com `PatronAnonymizeDelay=0` e `LockExpiredDelay=1095` ("bloqueie depois de 3 anos e então anonimize"), troca, e servidor ligado sem rede por 15 segundos numa cópia:
```
relatório da troca:  PatronAnonymizeDelay -> [privacy] anonymize_expired_days     (em "applied")
                     LockExpiredDelay: Elzevir behaves one fixed way
antes:  ('9',  'Leitor9',  'C9',  venceu 2026-06-01)   ('17', 'Leitor17', 'C17', venceu 2024-05-01, x@example.org)
depois: ('9',  '', 'anon-8',  anonymized_at 2026-12-28T02:58:03Z)   ('17', '', 'anon-15', sem e-mail, sem telefone)
```
  O leitor 9 venceu há 7 meses e só precisava renovar. Com `PatronAnonymizeDelay=365` e sem bloqueio nenhum no Koha, o leitor 17 também foi apagado.
- No Koha: `Koha/Patrons.pm:350-374` e `misc/cronjobs/cleanup_database.pl`, que chama `search_anonymize_candidates({ locked => 1 })`. Nos dois casos os leitores 9 e 17 ficariam. Desvios: citado em `docs/specs/circulation/lgpd.md:240`; não está em `known-deviations.md` nem nos relatórios da troca.
- Efeito no dia a dia: no dia seguinte à troca, quem volta para renovar não existe mais. Os empréstimos antigos ficam sem dono. Só um backup recupera.
- Correção proposta: (1) a troca não liga a anonimização sozinha: deixa desligada e pede a decisão no relatório, dizendo **quantos leitores** seriam apagados no primeiro dia; (2) se mantiver, usar o prazo somado do Koha (`LockExpiredDelay` vazio = ninguém); (3) a primeira rotina depois da troca não anonimiza sem confirmação.
- Testes necessários: troca com só um dos prazos, com os dois e com zero; primeiro início do servidor não apaga ninguém que o Koha manteria; o relatório traz a contagem.

#### KOH-2: Duas categorias de leitor com a mesma descrição viram uma só, e o prazo e o limite saem errados

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-store/src/koha_migration.rs:217-228` (`save_category`: procura categoria pelo nome)
- O que acontece: no Koha a categoria é o código; a descrição pode repetir. A troca junta as duas pela descrição. Os leitores da segunda passam a ter as regras da primeira.
- Como reproduzir: `a.py`: `ADU` "Adulto" (7 dias, 3 livros) e `PRO` "Adulto" (30 dias, 20 livros). Leitor 3 é `PRO`:
```
patron categories: 3 created, 1 found by name
desk-day passo 3: Elzevir ok due 2027-01-04 (7 dias)      esperado: 2027-01-27 (30 dias)
circulation rules: 19 set, 0 left out                     (lista as regras 12 e 13, da PRO, como aplicadas)
verify-koha: WITHOUT A CAUSE borrowernumber 3: categorycode differs / id 12, id 13: not in the Elzevir
```
- No Koha: `categories.categorycode` é a chave. Não é desvio registrado; a regra "reaproveita categoria com o mesmo nome" está em `koha-patrons.md`, item 7, pensada para rodar de novo, não para duas categorias do mesmo Koha.
- Efeito: professor com prazo de aluno, limite menor, multa antes da hora. A troca diz "0 deixadas de fora". Só a conferência acusa, sem explicar.
- Correção proposta: nunca juntar duas categorias do mesmo banco; na segunda, criar "Adulto (PRO)" e avisar. Unidades e tipos de item já fazem certo: mantêm os dois mesmo com nome igual (`n.py`, casos n1 e n2).
- Testes necessários: duas categorias de mesma descrição com regras diferentes; rodar a troca duas vezes.

#### KOH-3: Tipo de item "não emprestável" no Koha passa a ser emprestado

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-app/src/import/koha_sql/database.rs` (de `itemtypes` lê só código e descrição); `crates/elzevir-app/src/koha_left_behind/tables.rs:352` (tabela dada como resolvida)
- O que acontece: o Koha tem a marca "não emprestar" no tipo (`itemtypes.notforloan`). A troca não lê e não avisa. Todo item desse tipo fica liberado para empréstimo e reserva.
- Como reproduzir: `a.py`, tipo `REF` com `notforloan=1`; passo 2: `Elzevir ok due 2027-01-11 23:59`. Nenhuma linha nos dois relatórios.
- No Koha: `C4/Circulation.pm:1132-1160` (NOT_FOR_LOAN) e `C4/Reserves.pm:839`. Os tipos de exemplo do próprio Koha (`REF`, `VM`) já vêm com essa marca (`sample_itemtypes.yml:56-59, 77-80`). O Elzevir decidiu não ter a marca no tipo ("an Item is not for loan by its own status", `docs/specs/circulation/holds-to-pull.md`), mas a troca não passa a marca para os exemplares. Não está em `known-deviations.md`.
- Efeito: enciclopédia, obra rara e material de consulta saem pela porta.
- Correção proposta: na troca, cada exemplar de tipo `notforloan` que não tenha situação própria recebe a situação "não emprestável"; o relatório diz quantos por tipo e lembra que exemplares novos precisam da mesma marca. (Ou uma regra de empréstimo zero para o tipo, se Paulo preferir.)
- Testes necessários: tipo marcado com exemplar sem situação, com situação própria e situação negativa ("encomendado"); empréstimo, reserva, site e autoatendimento.
- Outra prova, da área de empréstimo: duas cópias do Koha iguais em tudo menos nessa marca dão o mesmo plano de troca e o mesmo relatório. `itemtypes` é lida em `crates/elzevir-app/src/koha_migration/dump.rs:1099` e `crates/elzevir-app/src/import/koha_sql/mod.rs:294`, sem a marca.

#### KOH-4: Um exemplar com problema de tipo ou unidade faz a obra inteira ficar para trás, com todos os outros exemplares, empréstimos e reservas

- Classe: defeito confirmado
- Gravidade: alta (o relatório conta e lista, então não é silencioso)
- Onde: `crates/elzevir/src/switch_cli.rs:557` (`create_item_types`: só cria tipos dos exemplares, das regras e dos cursos, não o tipo do registro); recusa do registro inteiro na gravação do catálogo
- O que acontece: (a) o tipo que só aparece no registro (`942$c`) não é criado, mesmo existindo no Koha, e o registro é recusado; (b) exemplar sem tipo ou sem unidade derruba o registro todo, mesmo com outro exemplar bom.
- Como reproduzir: `c.py`:
```
records: 11 read, 5 stored, 6 refused
  biblionumber 2: item field 0 (952) has no item type ($y or 942$c)
  biblionumber 3: unknown item type `MAP`            <- MAP existe em itemtypes
  biblionumber 5: item field 0 (952) has no home branch ($a)
  biblionumber 9: unknown item type `MAP`            <- tinha um exemplar LIV perfeito
loans: 0 migrated, 1 left out (issue_id 1: no Item...)
```
  O empréstimo aberto do registro 3 e a reserva do 9 se perdem junto.
- No Koha: `Koha/Item.pm:427-431` usa o tipo do registro quando o do exemplar está vazio. Não é desvio registrado.
- Efeito: bancos antigos têm muito exemplar sem tipo. Livro na mão do leitor deixa de existir no sistema.
- Correção proposta: criar todos os tipos de `itemtypes`; levar o registro e os exemplares bons e recusar só o exemplar ruim; para exemplar sem tipo ou sem unidade, um tipo e uma unidade "a definir" escolhidos antes da troca. O relatório anterior à troca deve contar isso, para arrumar ainda no Koha.
- Testes necessários: os 11 registros de `c.py`, com empréstimo e reserva em cada um.

#### KOH-5: A segunda reserva do mesmo leitor na mesma obra some, contada como "já migrada"

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-store/src/koha_circulation.rs:253-263` (`add_hold`)
- O que acontece: se o leitor já tem uma reserva da obra, a próxima é pulada como se fosse repetição da troca. O Koha permite várias (`holds_per_record`): volume 1 e volume 2 de uma coleção.
- Como reproduzir: `a.py` (duas reservas, v.1 e v.2, com `holds_per_record=3`) e `b.py` (uma esperando no balcão e outra na fila):
```
holds: 6 migrated, 0 left out
loans and holds already migrated: 1
verify-koha: the patron already holds the record in the dump: 1 (reserve_id 2)
```
  Era a primeira troca, em pasta nova: nada podia estar "já migrado".
- No Koha: cada reserva é uma linha, e o limite por obra é a regra `holds_per_record` (`C4/Reserves.pm:601-608`). O próprio Elzevir aceita mais de uma (`crates/elzevir-domain/src/hold.rs:1192`). A regra está em `koha-circulation.md`, item 5, mas não em `known-deviations.md`.
- Efeito: o leitor perde a vez na fila e ninguém sabe.
- Correção proposta: reconhecer repetição pelo número da reserva do Koha, não por leitor + obra. Mudar o texto: "já migrada" só para o que veio de troca anterior.
- Testes necessários: duas reservas de volumes, esperando + na fila, e rodar a troca duas vezes sem duplicar.

#### KOH-6: Leitor com "cartão perdido" ou "endereço incorreto" no Koha volta a poder pegar livros

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-app/src/koha_migration/dump.rs:1470-1505` (`LEFT_OUT_COLUMNS`)
- O que acontece: as duas marcas bloqueiam o empréstimo no Koha. A troca as deixa para trás e só conta.
- Como reproduzir: `a.py`, passos 11 e 12: `Elzevir ok due 2027-01-04 23:59` nos dois. No relatório da troca, só isto, sem dizer que era bloqueio nem de quem: `borrowers columns not kept (patrons with a value): gonenoaddress: 1, lost: 1`.
- No Koha: `C4/Circulation.pm:906-912` (GNA e CARD_LOST impedem). `docs/specs/circulation/checkout.md`, item 18, promete que "vêm com o cadastro de leitores que as registra"; não vieram. Não está em `known-deviations.md`.
- Efeito: quem achou o cartão perdido leva livros em nome do dono.
- Correção proposta: transformar cada marca numa restrição do leitor, sem data de fim, com o motivo escrito. O Elzevir já tem restrições.
- Testes necessários: leitor com uma, com as duas, e já com outra restrição.
- As telas da troca não falam disso; a linha acima só aparece no terminal, em inglês.

#### KOH-7: Conta da equipe bloqueada no Koha chega liberada

- Classe: defeito confirmado quanto à falta de aviso (a mudança está escrita em `docs/specs/operations/staff-profiles.md`)
- Gravidade: alta
- O que acontece: quem foi impedido de entrar no Koha volta a ter acesso no Elzevir, e nenhum relatório da troca lista essas contas.
- Efeito no dia a dia da biblioteca: um ex-funcionário bloqueado pode voltar a entrar sem ninguém saber.
- Onde e como reproduzir: enviados ao Paulo na conversa da tarefa.
- Correção proposta: a conta chega bloqueada, ou o relatório da troca traz a lista para a direção decidir.
- Testes necessários: troca com uma conta bloqueada e uma normal.

#### KOH-8: O relatório que a direção aceita não mostra quase nenhuma das perdas acima, e a conferência não enxerga o que a troca não lê

- Classe: defeito confirmado
- Gravidade: alta (é a causa de as outras passarem despercebidas)
- Onde: `crates/elzevir-app/src/koha_left_behind/tables.rs:248-251, 294-369` (`Place::Switch`: "o relatório da própria etapa diz o que deixou"); `crates/elzevir-app/src/koha_verify/*`
- O que acontece:
  1. O relatório garante que toda **tabela** do Koha tem destino, mas não toda **coluna**. `itemtypes`, `categories`, `branches`, `issues`, `reserves`, `accountlines` e `restriction_types` contam como resolvidas mesmo quando a troca lê só parte. Só `borrowers` tem lista de colunas deixadas.
  2. `verify-koha` lê o banco do Koha com o mesmo leitor da troca (`KohaPlan`) e compara com o Elzevir. Pega o que não foi gravado (pegou KOH-2, 4 e 5), mas não o que nunca foi lido.
  3. Contas: compara só a soma em aberto e o número de linhas.
- Como reproduzir: com o banco de `a.py`, que tem todos os problemas acima, `report-koha-switch --lang pt-BR --annex` traz só duas linhas: `AllowHoldItemTypeSelection` e "tipos de cobrança e de crédito criados pela biblioteca: 2". A conferência não diz nada de KOH-1, 3, 6, 7, 9 e 11 a 17 (de KOH-10 acusa o leitor e o empréstimo, não o item `liv`).
- No Koha: não se aplica.
- Efeito: a direção assina um relatório que parece completo.
- Correção proposta: uma lista declarada de colunas das tabelas lidas, cada uma com destino (lida, sem efeito, deixada) e contagem de linhas com valor diferente do padrão; teste que falha quando uma coluna do `kohastructure.sql` não tem destino, como já existe para tabelas. Levar ao relatório da direção as consequências ("3 tipos não emprestáveis, 212 exemplares").
- Testes necessários: o teste de cobertura de colunas; um banco "cheio de casos" (serve o `a.py`) com o texto esperado do relatório.
- Conferido de novo na tela da troca (`/equipe/admin/troca-koha`), com um banco inventado: ela mostra só preferências e regras. O que o terminal diz e a tela não mostra: leitores, empréstimos e exemplares que ficaram de fora (2 leitores e 2 empréstimos no teste), aviso de atraso que era por SMS e fica sem forma de envio, categorias unidas pelo nome, permissões da equipe, tipos de cobrança e colunas que não vieram. A tela também chama de "guardada sem efeito" a preferência `DefaultLongOverdueSkipPatronCategories`, que na verdade **foi aplicada** nas categorias.
- Correção também para isso: a tela mostrar tudo o que o terminal mostra, na mesma ordem e em português.

#### KOH-9: Se o computador da troca não estiver no fuso da biblioteca, todos os empréstimos vencem três horas antes

- Classe: defeito confirmado
- Gravidade: média (alta se a troca for feita em servidor alugado, que costuma vir em UTC)
- Onde: `crates/elzevir/src/config/mod.rs:1204` (sem `[library] time_zone`, usa o fuso da máquina); `switch_cli.rs` não mostra o fuso
- Como reproduzir: `tz.sql`, máquina em UTC, sem fuso escolhido: o empréstimo fica gravado `2027-01-09T23:59:00+00:00[Etc/UTC]`. Depois de escolher America/Sao_Paulo, com bloqueio por atraso ligado, empréstimo às 21h30 do último dia: `impossible USERBLOCKEDOVERDUE`. Às 20h30 passa. Com o fuso certo durante a troca, passa nos dois.
- No Koha: o fuso é o do servidor do Koha. Não registrado.
- Efeito: leitor "atrasado" na noite do último dia; acertar o fuso depois não conserta o que já foi gravado.
- Correção proposta: a troca se recusa a começar sem fuso escolhido, ou mostra "fuso usado: X" no topo do relatório e pede confirmação.
- Testes necessários: troca sem fuso; com fuso diferente do da máquina.

#### KOH-10: Código escrito com outra caixa ("liv" em vez de "LIV") vira outro tipo, ou perde leitor, empréstimo e obra

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-store/src/places.rs:53-65` (`by_code`, comparação exata); `crates/elzevir-app/src/koha_migration/mod.rs` (`patron()`)
- Como reproduzir: item `liv`: 14 dias em vez de 21 (`a.py`, passos 5 e 6), sem aviso. Leitor de categoria `adu`: `categorycode not in categories`. Empréstimo com unidade `ctr`: `branchcode not in branches`, e o livro emprestado aparece disponível. Obras com `liv` ou `ctr`: recusadas (`c.py`, 10 e 11).
- No Koha: o banco compara sem distinguir maiúsculas (`utf8mb4_unicode_ci`), então é o mesmo código. Não registrado.
- Efeito: raro em dados digitados no Koha, mais comum em acervo importado de outro sistema.
- Correção proposta: comparar códigos sem diferenciar caixa e sem espaços no fim, como o banco do Koha, e contar no relatório quantos foram ajustados.
- Testes necessários: cada código (tipo, unidade, categoria, localização, coleção) em outra caixa.

#### KOH-11: Dívida que no Koha não bloqueia passa a bloquear o empréstimo

- Classe: defeito confirmado
- Gravidade: média
- Onde: `account_debit_types.restricts_checkouts` não é lida em lugar nenhum; `crates/elzevir-store/src/accounts.rs:35-46` (`owed` soma tudo)
- Como reproduzir: `a.py`, passo 10: dívida de 12,00 em cópias (`restricts_checkouts=0`), limite 10,00: `Elzevir impossible DEBT`.
- No Koha: `Koha/Account.pm:746-755` tira da soma os tipos que não bloqueiam; coluna em `kohastructure.sql:69`. Não registrado. O relatório da direção só diz que há "2 tipos de cobrança criados pela biblioteca".
- Efeito: leitor recusado no balcão por dívida que a biblioteca decidiu não contar.
- Correção proposta: guardar a marca no tipo de cobrança e usá-la nas somas de empréstimo, reserva e renovação.
- Testes necessários: misto de tipos que bloqueiam e não bloqueiam, no limite exato.

#### KOH-12: Restrição que deveria cair quando o leitor paga continua para sempre

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-app/src/koha_migration/dump.rs:990` (lê só código, texto e "do sistema")
- Como reproduzir: `a.py`, passos 14 e 15: leitor com restrição que cai ao pagar (`lift_after_payment=1`, `fee_limit=5`) paga 3,00 e continua `DEBARRED`.
- No Koha: `Koha/Patron/Debarments.pm:308-332`. `docs/specs/circulation/suspension.md:78` diz que "virá depois": ausência planejada, mas a troca não avisa.
- Efeito: quem pagou segue bloqueado até alguém tirar à mão.
- Correção proposta: enquanto o recurso não existe, o relatório lista os tipos com essa marca e quantos leitores têm.
- Testes necessários: o aviso no relatório; depois, o recurso com o limite exato.

#### KOH-13: Limite por "tipo pai" aparece como aplicado e não limita nada

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir/src/switch_cli.rs` (`create_item_types` e a lista "circulation rules applied"); `itemtypes.parent_type` não é lida
- O que acontece: no Koha, "1 mídia por vez" pode ser posto no tipo pai (Mídia) e vale para DVD + CD somados. O Elzevir não tem tipo pai. A troca cria "Mídia" como um tipo solto, que nenhum exemplar tem.
- Como reproduzir: `a2.py`: `id 16: maxissueqty = "1" (branch any, category ADU, item type MID)` está em **applied**. Passo 7 (DVD) ok, passo 8 (CD, mesmo leitor): `Elzevir ok due 2027-01-04`. Pelo código do Koha seria TOO_MANY.
- No Koha: `C4/Circulation.pm:441-461, 505-584`. O Elzevir declara não ter tipo pai em `checkout.md`, item 18; não está em `known-deviations.md`.
- Correção proposta: pôr essas regras em "guardadas sem efeito" (a seção já existe) e dizer quais tipos perdem o limite somado.
- Testes necessários: regra de tipo pai aparece como sem efeito nos dois relatórios.

#### KOH-14: Reserva que só aceitava um tipo de item passa a aceitar qualquer um

- Classe: defeito confirmado
- Gravidade: média
- Onde: `RESERVES` em `crates/elzevir-app/src/koha_migration/dump.rs:45` (não lê `itemtype`)
- Como reproduzir: `a.py`, passo 16: leitor 2 reservou "só o DVD"; na devolução do livro: `Reserved borrowernumber 2`.
- No Koha: `C4/Reserves.pm:912`. O relatório cita `AllowHoldItemTypeSelection` como preferência que não vem, mas não quantas reservas mudam.
- Efeito: leitor é avisado de um material que não pediu, e o livro fica parado no balcão.
- Correção proposta: quando só um exemplar da obra é daquele tipo, trazer como reserva do exemplar; nos outros casos, listar as reservas no relatório.
- Testes necessários: um exemplar do tipo, vários e nenhum.

#### KOH-15: A descrição e a observação das cobranças feitas à mão se perdem

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-store/src/koha_accounts.rs` (`add_line` grava sem `note`); `ACCOUNT_LINES` em `dump.rs:80` (não lê `description` nem `note`)
- Como reproduzir: `a.py`, cobrança manual de 30,00 "Capa rasgada…": chega com `note = None`. Nenhum relatório conta.
- No Koha: `accountlines.description` e `note` aparecem na conta do leitor. No próprio Elzevir, cobrança manual exige motivo (`docs/specs/circulation/account.md`, itens 38-39).
- Efeito: o leitor pergunta "que R$ 30,00 são esses?" e a equipe não sabe responder.
- Correção proposta: juntar descrição e observação do Koha no campo `note`, que já existe.
- Testes necessários: só descrição, só observação, as duas, texto longo.

#### KOH-16: Leitor "estatístico" do Koha passa a levar livro de verdade

- Classe: defeito confirmado
- Gravidade: média
- Onde: `dump.rs:965-987` (`category_type` só é usada para criança)
- Como reproduzir: `a.py`, passo 9, categoria tipo `X`: `Elzevir ok due 2027-01-18 23:59`.
- No Koha: `C4/Circulation.pm:885-904` anota uso no local e não empresta. O Elzevir declara não ter leitor estatístico (`check-in.md`, `patrons.md`, `guarantors.md`).
- Efeito: a equipe passa o cartão "uso interno", como sempre fez, e o livro da estante consta emprestado.
- Correção proposta: não trazer esse cadastro como leitor comum, ou trazê-lo com restrição, e dizer no relatório qual tela o substitui.
- Testes necessários: categoria `X` com e sem empréstimo aberto.

#### KOH-17: Unidade que não recebe reservas para retirada passa a receber

- Classe: defeito confirmado
- Gravidade: média
- Onde: `branches.pickup_location` não é lida em `dump.rs:224` (`BRANCHES`)
- Como reproduzir: `a.py`, passo 18: `Elzevir ok priority 5` numa unidade com `pickup_location=0`. Nada nos relatórios.
- No Koha: a reserva é recusada (`C4/Reserves.pm:732, 1510`) e a unidade some da lista de retirada (`Koha/Item.pm:1198-1221`).
- Efeito: o leitor escolhe o depósito ou o setor técnico como ponto de retirada.
- Correção proposta: guardar a marca na unidade; até lá, listar no relatório.
- Testes necessários: reserva no balcão, no site e pela API.

#### KOH-24: A cobrança automática de item perdido pode começar onde o Koha não fazia

- Classe: dúvida para o Paulo
- Gravidade: média (era baixa)
- O que acontece: a troca liga a rotina diária "atraso longo vira perdido" quando `DefaultLongOverdueDays` está preenchida. No Koha isso só acontece se alguém agendou `longoverdue.pl`, que não está no agendamento padrão (`debian/koha-common.cron.daily`). A cópia do banco não diz se estava agendado.
- Pergunta: a troca pode deixar essa rotina desligada até alguém confirmar?
- Conferido na segunda auditoria: com a preferência preenchida, a rotina roda segundos depois de o servidor ligar, encerra os empréstimos e cobra os livros. Se no Koha ela nunca esteve agendada, todos os atrasos antigos (até 366 dias) entram de uma vez. O caso do zero está no CFG-13.

#### KOH-18: Valor recusado não diz o que vai valer no lugar

- Classe: melhoria
- Gravidade: baixa
- Onde: `crates/elzevir/src/koha_switch_report_cli.rs:60`
- Como reproduzir: limite de dívida `noissuescharge` = `20,00` (com vírgula). O Koha lê 20. O relatório diz "não aceita este valor; ele fica em [koha_legacy] para revisão". Quem deve 12,00 é recusado; com `20` passa. Falta dizer que o limite que vale é o de fábrica.
- Correção proposta: aceitar vírgula decimal e escrever "enquanto isso vale: X".
- Testes necessários: `20,00`, `R$ 20`, negativo; texto com o valor que vale.

#### KOH-19: No dia da troca, os avisos de "vence amanhã", renovação e carteirinha podem sair duas vezes

- Classe: risco possível (só leitura de código)
- Gravidade: baixa
- Onde: `crates/elzevir-store/src/koha_rules.rs:119-122` segura só o aviso de **atraso**, e só quando vieram regras de atraso. As rotinas em `due_notices.rs`, `expiry_notices.rs`, `hold_reminders.rs` e `renewals.rs` não são seguradas.
- Correção proposta: segurar todas as rotinas que o Koha já rodou naquele dia.
- Testes necessários: uma troca com cada tipo de aviso pendente e o servidor ligado no mesmo dia.

#### KOH-20: Com `item-level_itypes` desligado, o prazo muda e o relatório só diz "funciona de um jeito fixo"

- Classe: defeito confirmado
- Gravidade: baixa (configuração pouco comum)
- Como reproduzir: `b.py`: item do tipo Livro em obra do tipo Revista: 30 dias no Elzevir, 3 pela regra do Koha.
- Correção proposta: na troca, dar a cada exemplar o tipo da obra quando a preferência estiver desligada, ou contar quantos exemplares mudam de prazo.
- Testes necessários: os dois estados da preferência.

#### KOH-21: Reserva marcada "sempre por último" perde a marca

- Classe: defeito confirmado
- Gravidade: baixa
- Como reproduzir: `a.py`, passo 17: a reserva nova entra em 4º; no Koha entraria em 3º, antes da marcada (`C4/Reserves.pm:1767-1796`). Nada no relatório.
- Correção proposta: listar no relatório.
- Testes necessários: o aviso no relatório.

#### KOH-22: Opções por categoria e por tipo que o Koha tem somem sem aviso

- Classe: risco possível (leitura de código)
- Gravidade: baixa
- Onde: `dump.rs:965-987`. Não lidas: `categories.BlockExpiredPatronOpacActions`, `checkprevcheckout`, `default_privacy`, `min_password_length`, `reset_password`, `change_password`; `itemtypes.checkprevcheckout`, `checkinmsg`, `automatic_checkin`; `issues.note` (recado do leitor sobre o empréstimo); `branches.issuing`, `branchreplyto`.
- Exemplo: categoria que pode reservar mesmo vencida, contra a preferência geral, perde a exceção (`Koha/Patron/Category.pm:55-65`).
- Correção proposta: a de KOH-8 (lista de colunas).
- Testes necessários: os de KOH-8.

#### KOH-23: Hora do pedido de cancelamento de reserva chega três horas adiantada

- Classe: risco possível (leitura de código)
- Gravidade: baixa
- Onde: `crates/elzevir-app/src/koha_migration/circulation.rs:261`: lê `creation_date` como hora local; no banco do Koha é `timestamp` (`kohastructure.sql:3547`), que a cópia grava em UTC.
- Correção proposta: ler com `zoned_from_utc` (mesmo arquivo, linha 218), que já existe para isso.
- Testes necessários: um pedido às 22h.

#### KOH-25: A biblioteca que não usava "o leitor diz que já devolveu" passa a ter o recurso ligado

- Classe: melhoria (o que o programa faz está escrito em `return-claims.md`, item 3)
- Gravidade: baixa
- O que acontece: no Koha, `ClaimReturnedLostValue` vazia ou 0 esconde o recurso. No Elzevir ele está sempre ligado e, com 0, usa a situação 1. A tela da troca mostra o texto da pergunta ("zero usa o número 1"), mas não diz que o recurso estava desligado.
- Como reproduzir: troca com a preferência em 0: "claim_returned_lost_value = 0 from ClaimReturnedLostValue", na lista do que foi aplicado.
- Efeito no dia a dia: a equipe encontra no balcão um botão que não conhecia, e ele muda a situação do exemplar.
- Correção proposta: uma linha no relatório da troca: "no Koha isto estava desligado; aqui está ligado". Se você quiser, um "não usar".
- Testes necessários: troca com vazio, 0 e um número.

#### KOH: o que conferi e está certo

- **Preferências:** rodei a troca uma vez para cada um de 93 valores esquisitos (vazio, `0`, `0.00`, com espaço, negativo, lista, valor antigo). Todos saíram com código 0. Só `PatronAnonymizeDelay` vazia e `AutoCreditNumber` vazia não são citadas, e as duas são "nada a fazer". Vazio e `0` em `noissuescharge`, `maxoutstanding` e `MaxFine` viram "sem limite". Valor inválido sempre aparece como recusado. `timeout` 0 vira 10 minutos, como no Koha.
- Comparei as opções de todas as escolhas com as telas de preferências do Koha: só `itemBarcodeInputFilter=libsuite8` não tem correspondente, e o relatório recusa e avisa.
- **Multa que ainda cresce:** continua na mesma linha (6,00 → 6,50), sem cobrar duas vezes.
- **Regras:** chegam com unidade, categoria e tipo certos, inclusive as de "qualquer".
- **Unidades e tipos** com nome repetido, vazio ou nulo: chegam separados, com o código no lugar do nome.
- Exemplar sem tipo usa o tipo da obra (quando o tipo já existe no Elzevir).
- `init` seguido da troca, na ordem do manual: as 8 regras iniciais saem.
- Leitor sem número de cartão, com empréstimo e dívida: fica de fora e é listado pelo número.
- **A conferência não é "a origem contra ela mesma":** ela lê o Elzevir gravado e pegou KOH-2, KOH-4 e KOH-5. O ponto cego é o descrito em KOH-8.

#### KOH: diferenças propositais conferidas

| Diferença | Onde está escrita | Em `known-deviations.md`? | Coerente? |
|---|---|---|---|
| Anonimiza vencido sem exigir bloqueio | `lgpd.md` §5 | não | não na troca (KOH-1) |
| Tipo "não emprestável" não existe | `holds-to-pull.md` §5 | não | não na troca (KOH-3) |
| Não há tipo pai | `checkout.md`, item 18 | não | o relatório contradiz (KOH-13) |
| Não há leitor estatístico | `check-in.md`, `patrons.md`, `guarantors.md` | não | a troca não avisa (KOH-16) |
| Conta bloqueada chega liberada | `staff-profiles.md:327` | não | a troca não avisa (KOH-7) |
| `item-level_itypes` fixo | `koha-sysprefs.md` | não | aviso fraco (KOH-20) |
| `AutoRenewalNotices=cron` vira "nunca" | `koha-sysprefs.md` | não | sim, aparece no relatório |
| Segunda reserva pulada | `koha-circulation.md`, item 5 | não | não: o Elzevir aceita várias (KOH-5) |

Ponto geral: essas diferenças estão nas especificações, mas não na lista única de desvios aprovados.

### 2.8. Modelo biblioteconômico

#### BIB-12: Informação que é só da equipe chega ao público por algumas saídas do registro

- Classe: defeito confirmado, reproduzido no programa em funcionamento
- Gravidade: crítica (vazamento)
- O que acontece: o portal e a busca escondem direito o que é da equipe, mas outras saídas públicas da mesma ficha não escondem.
- Efeito no dia a dia da biblioteca: recado interno e dados de quem doou um livro podem ser lidos por gente de fora.
- No Koha: a cópia feita pelo portal esconde parte desses dados. Não está nos desvios registrados (o DEV-0032 trata só do exemplar).
- Onde, como reproduzir e a correção em detalhe: enviados ao Paulo na conversa da tarefa, porque este ramo é público.
- Conferido de novo, por causa da segunda auditoria: uma das saídas usa um filtro próprio, mais fraco que o do portal, e deixa passar também nota interna e dado de aquisição. Os detalhes foram na conversa.
- Correção proposta: uma lista fechada do que pode sair, usada por **todas** as saídas públicas, sem filtro próprio em nenhuma.
- Testes necessários: a mesma ficha, com os campos da equipe preenchidos, por todas as saídas públicas.

#### BIB-1: Corrigir o nome de um autor apaga, no registro exportado, o segundo papel dele e o título da obra contida

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-app/src/marc_mapping/export/mod.rs:835` (`contribution_field`), `:911` (`subject_field`) e `:747` (`rebuild`); `marc_mapping/work.rs:119` (`contribution`), que lê só o primeiro `$e`/`$4` e nunca lê `$t`; `work.rs:359` (`subject`: o `630` lê só `$a`)
- O que acontece: a autoridade é compartilhada, então uma correção ("Prado, Ana" para "Prado, Ana Maria") muda todas as obras que a citam. O campo MARC de cada uma é escrito de novo a partir do modelo, e o modelo não guarda tudo o que o campo dizia. Somem: o segundo papel (`$e org. $e trad.` vira só `$e org`), o título da obra contida (`700 12 $a… $t Quincas Borba` vira um `700` só com o nome, repetido), as partes do título uniforme em assunto (`630 $a Bíblia $p N.T. $p Mateus` vira `$a Bíblia`), e os indicadores de nome sem sobrenome ("João Paulo II": `0` vira `1`) e de jurisdição ("Brasil. Congresso": `1` vira `2`). A tela diz quantas obras mudam, mas não diz que algo se perde.
- Como reproduzir: `p2.rs`, parte A. Resultado real:
```
renomear "Prado, Ana" -> "Prado, Ana Maria": ok
   - 700 1# $aPrado, Ana,$eorg.$etrad.
   + 700 1# $aPrado, Ana Maria,$eorg
renomear "Assis, Machado de, 1839-1908" -> "Machado de Assis, 1839-1908": ok
   - 700 12 $aAssis, Machado de,$d1839-1908.$tQuincas Borba.
   - 700 12 $aAssis, Machado de,$d1839-1908.$tHelena.
   + 700 1# $aMachado de Assis,$d1839-1908
   + 700 1# $aMachado de Assis,$d1839-1908
   - 100 0# $aJoão Paulo II,$cPapa,$d1920-2005      + 100 1# $aJoão Paulo II,$cPapa, Santo,$d1920-2005
   - 710 1# $aBrasil.$bCongresso Nacional$k(Teste)  + 710 2# $aBrasil.$bCongresso
   - 630 00 $aBíblia.$pN.T.$pMateus$vComentários.   + 630 00 $aBíblia sagrada$vComentários
```
- No Koha: a troca de autoridade (`C4::AuthoritiesMarc::merge`, `C4/AuthoritiesMarc.pm`) reescreve só os subcampos que existem na autoridade e devolve todos os outros ao campo (linhas 1729-1800, modo `loose`, o padrão), e só troca os indicadores que a autoridade controla. Desvio registrado: não. A especificação (`marc21-mapping.md`, §6) avisa que uma contribuição mudada perde `$d`, `$0` e `$1` "até existirem autoridades"; elas já existem, e o texto não fala de `$t` nem do segundo `$e`.
- Efeito no dia a dia: o registro original continua guardado no banco, mas tudo que sai (exportação, cópia para outra biblioteca por Z39.50/SRU, coleta OAI) passa a sair empobrecido, de uma vez, em todos os livros daquele nome. Numa troca de sistema a perda vira definitiva.
- Correção proposta: ao reescrever um campo cuja única mudança foi o nome, trocar só os subcampos do nome no campo original (como já é feito no `952` e no registro de autoridade exportado) e manter o resto e os indicadores. Guardar no modelo todos os papéis e o título da obra contida.
- Testes necessários: renomear, juntar e separar autoridade com `$e` repetido, `$4` repetido, `$t`, `$k`, `$5`, `630` com `$p`, e os indicadores 1XX/7XX.

#### BIB-2: Campos comuns ficam guardados, mas o catálogo não mostra nem encontra, e a importação não avisa

- Classe: defeito confirmado (a perda na busca e na tela); a escolha de quais campos trazer precisa de avaliação de um bibliotecário
- Gravidade: alta
- Onde: `marc_mapping/notes.rs:17` (lista de notas lidas: não tem `502`, `508`, `511`, `538`, `586`), `marc_mapping/work.rs` (`520` só o primeiro; `700 $t` nunca), `marc_mapping/instance.rs:76` (`series`: só o primeiro `490`), `880` nunca lido; relatório em `crates/elzevir-app/src/import/mod.rs:195` (`ImportReport`), que não tem lugar para "campos não usados"
- O que acontece: a nota de tese (`502`), o elenco (`511`), os créditos (`508`), os prêmios (`586`), a segunda série, o segundo resumo, os títulos dentro de uma coletânea (`700 $t`) e a escrita original em outro alfabeto (`880`) entram no registro original e só aparecem na exportação. Não estão na tela da equipe, nem no portal, nem na busca. Numa coletânea de três romances, o portal mostra o mesmo autor três vezes, sem os títulos. O relatório da importação diz que deu tudo certo. A importação de tabelas e a de autoridades avisam de coluna ou campo sem uso; a de registros MARC não.
- Como reproduzir: `p3.rs`, parte G. Resultado real:
```
registro 1 Dissertação                tela/OPAC: false busca: false
registro 1 Jabuti                     tela/OPAC: false busca: false
registro 2 Fernanda Montenegro        tela/OPAC: false busca: false
registro 3 Quincas Borba              tela/OPAC: false busca: false
registro 3 Biblioteca do estudante    tela/OPAC: false busca: false   (segunda série)
registro 3 xilogravura                tela/OPAC: false busca: false   (segundo resumo)
registro 4 ノルウェイ                  tela/OPAC: false busca: false   (880)
autores mostrados: [Assis, Machado de; Assis, Machado de; Assis, Machado de]
```
- No Koha: mostra no portal `502`, `508`, `511`, `586`, todos os `520`, todas as séries, os títulos relacionados e o `880` (`koha-tmpl/opac-tmpl/bootstrap/en/xslt/MARC21slim2OPACDetail.xsl:20, 803, 1355, 1371, 1390, 1401, 1414`) e indexa `502`, `508a`, `511a`, `520`, `538a`, `700t` (`admin/searchengine/elasticsearch/mappings.yaml:1823, 3080-3150`). Desvio registrado: não. A especificação só declara o `880` (`linking-entries.md`).
- Efeito no dia a dia: quem procura "dissertação UFPR", o ator de um filme ou "Quincas Borba" numa coletânea encontrava no Koha e não encontra no Elzevir. A equipe não tem como perceber, porque a troca não acusa.
- Correção proposta: (1) já: na conferência e no resultado da importação e no relatório da troca do Koha, listar os campos que ficaram só no original, com a contagem; (2) indexar para a busca o texto dos campos não lidos do registro original; (3) trazer `502` (`bf:dissertation`), `508`/`511` (`bf:credits`), `586` (`bf:awards`), `490` e `520` repetidos, e `7XX $t` como obra relacionada.
- Testes necessários: um registro de cada tipo de material com esses campos, conferindo tela, portal e busca; o relatório com a contagem.

#### BIB-3: Um artigo copiado de outra biblioteca aparece "dentro" de um livro que não tem nada a ver

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-app/src/hosts.rs:221` (`resolve`), usado por `crates/elzevir-store/src/host_links.rs:278` (`relink`) e, pela mesma regra, pelos campos `76X` a `78X` (`linking-entries.md`, item 14)
- O que acontece: o `773 $w (BR-OUTRA)345` diz "o periódico é o registro 345 da biblioteca BR-OUTRA". Quando esse periódico não está aqui, o Elzevir esquece a sigla e liga ao registro 345 de qualquer biblioteca, mesmo que o `$t` do artigo diga outro título.
- Como reproduzir: `p3.rs`, parte H: catálogo com o livro 345 "Culinária paranaense" (sigla BR-PlP); entra o artigo "O ciclo do café" com `773 $t Revista de história $w (BR-OUTRA)345`. Resultado real:
```
[parte -> hospedeiro ligado]   O ciclo do café | Culinária paranaense
tela do artigo, hospedeiros: titles: ["Culinária paranaense"], records: [InstanceId(1)]
```
- No Koha: só considera `$w` com a sigla da própria biblioteca ou sem sigla, e a segunda tentativa tira apenas a própria sigla (`Koha/Biblio.pm:1801-1857`, `get_marc_host`). O comentário do Elzevir cita essa função, mas leu a regra como "qualquer sigla". Desvio registrado: não. O teste da linha 299 de `hosts.rs` fixa o comportamento errado.
- Efeito no dia a dia: números pequenos de registro são comuns (o Koha usa 1, 2, 3…, e o próprio Elzevir dá ao hospedeiro o número da instância). O leitor vê "Em: Culinária paranaense", o livro de receitas ganha "Partes (1)", e a busca pelo título do periódico não acha o artigo pelo nome certo.
- Correção proposta: com sigla no `$w`, ligar somente se a sigla for igual à do registro, ou se for a sigla da própria biblioteca e o registro não tiver sigla. Conferir o título (`$t`) antes de ligar por número sem sigla. Migração que refaz as ligações.
- Testes necessários: sigla de fora sem o hospedeiro no acervo; sigla própria; sem sigla; título que não bate; os campos `780`/`785`.

#### BIB-4: O ISBN da coleção faz o volume 2 entrar no registro do volume 1

- Classe: defeito confirmado na conferência (a tela não deixa perceber); o casamento em si é igual ao do Koha
- Gravidade: alta
- Onde: `crates/elzevir-app/src/matching.rs:29` (`keys_of`: todo `020 $a` vale igual); conferência em `crates/elzevir-web/src/importing/mod.rs:1412` (`record_samples`) e `templates/staff_import.html:827`
- O que acontece: volumes de uma coleção trazem dois ISBN: o da "obra completa" e o do volume. Com a regra "ISBN", basta um igual. O volume 2 casa com o volume 1, o exemplar dele vai para o registro do volume 1 e o volume 2 não é criado. Com "Substituir", o volume 1 vira volume 2 e some.
- Como reproduzir: `p2.rs`, parte C. Resultado real:
```
manter:      1 | História geral da África v. 1 Metodologia | exemplares V1,V2
substituir:  1 | História geral da África v. 2 África antiga | exemplares V1,V2
```
- No Koha: a regra padrão de ISBN casaria do mesmo jeito, mas a tela da importação mostra a citação do registro encontrado, com ligação para ele (`koha-tmpl/intranet-tmpl/prog/en/modules/tools/manage-marc-import.tt:633-648`). No Elzevir a conferência mostra só "Possível casamento com a instância: 1" e uma linha técnica em inglês ("Candidates [InstanceId(1)] · Work 1 / Instance 1"), sem título.
- Efeito no dia a dia: o leitor pede o volume 1 e recebe o 2; a coleção parece ter um volume só.
- Correção proposta: não usar como chave o ISBN cujo qualificador diz conjunto ("obra completa", "coleção", "set", "o.c."), ou usar só quando não há outro; mostrar título, volume e ano do registro encontrado ao lado do que chega, e destacar quando o título ou o volume são diferentes.
- Testes necessários: coleção com ISBN de conjunto nos dois sentidos; reedição com o mesmo ISBN; a conferência com os dois títulos.

#### BIB-5: Corrigir o autor não corrige a mesma pessoa como assunto, e ninguém é avisado

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-store/src/authorities.rs:33` (`update_agent`: o assunto só muda se houver `authority_nodes`), `crates/elzevir-app/src/authority_duplicates.rs` (`link`: "agents and subjects never share a group")
- O que acontece: "Assis, Machado de" como autor e como assunto só são a mesma autoridade se a biblioteca importou o registro de autoridade dele. Sem isso (o caso comum de quem copia registros), são dois cadastros soltos: corrigir um deixa o outro com o nome velho. A lista de prováveis duplicados também não junta os dois. A exportação de autoridades, porém, trata os dois como um só enquanto o nome é igual (`authority-export.md`, item 8).
- Como reproduzir: `p2.rs`, parte A, "assuntos depois de renomear o autor": o assunto continua `Assis, Machado de, 1839-1908 -- Crítica e interpretação` depois que o autor virou `Machado de Assis, 1839-1908`.
- No Koha: uma autoridade serve ao `100`, ao `700` e ao `600`; a correção muda todos.
- Efeito no dia a dia: os livros dele e os livros sobre ele passam a ficar sob nomes diferentes no portal.
- Correção proposta: ao corrigir, procurar o outro lado (mesmo tipo e mesmo nome, também com subdivisões) e oferecer mudar junto, com a contagem na tela.
- Testes necessários: pessoa e entidade nos dois papéis, com e sem subdivisão, com e sem registro de autoridade; juntar autoridades.

#### BIB-6: Registro criado no Elzevir sai sem número próprio e, se voltar, duplica

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-store/src/export.rs` (`stored`/`records_after`), `marc_mapping/export/mod.rs:66` (`bibframe_to_marc`): nada escreve `001`; `marc_mapping/admin.rs:82` (`sign`) só escreve a sigla
- O que acontece: a ficha criada na tela é exportada sem `001` (o número de controle, obrigatório no MARC21) e sem outro número do Elzevir. As três regras de casamento são ISBN, ISSN e número do Koha. Tese, livro antigo, folheto e obra local não têm nenhum dos três: exportar, corrigir em outro programa e trazer de volta cria outra ficha, com qualquer regra.
- Como reproduzir: `p2.rs`, parte E. Resultado real: exportado `008, 100, 245`; reimportado com "Substituir" pela regra Koha e depois pela regra ISBN: `1 | As abelhas nativas`, `2 | As abelhas nativas`, `3 | As abelhas nativas`.
- No Koha: todo registro sai com `999 $c` (o número), e o casamento por ele funciona. Desvio registrado: não.
- Efeito no dia a dia: correção em lote fora do sistema não volta para o lugar; um catálogo coletivo que colhe por OAI, SRU ou Z39.50 não reconhece o mesmo registro na segunda vez.
- Correção proposta: escrever `001` com o número da instância e `003` com a sigla da biblioteca quando o registro não tem os seus (o Elzevir já faz isso para um hospedeiro), e aceitar esse par como quarta regra de casamento.
- Testes necessários: exportar e reimportar todo o acervo com registros de origem mista: nenhum novo.

#### BIB-7: Título uniforme com partes junta obras diferentes como se fossem a mesma

- Classe: defeito confirmado; o critério certo precisa de avaliação de um bibliotecário
- Gravidade: média
- Onde: `marc_mapping/work.rs:31` (`map`: o Hub é só o `$a` do `130`/`240`), `crates/elzevir-store/src/catalog.rs:398` (`titled_hub`)
- O que acontece: o Hub ("matriz") reúne original e traduções de uma obra. O Elzevir usa só o começo do título uniforme e joga fora número, parte, instrumento e seleção. Resultado real de `p2.rs`, parte B:
```
Sonatas   | Sonata ao luar + Sonata primavera
Bíblia    | O evangelho segundo Mateus + Livro dos salmos
Obras     | Contos escolhidos + Poesias escolhidas
Leis, etc | Código civil + Código penal
```
- No Koha: não existe agrupamento; o título uniforme aparece inteiro. A especificação (`series.md`) reconhece só o caso das séries e mostra um aviso no bloco do Hub, sem dizer nada na importação.
- Efeito no dia a dia: no portal, a página do Código Civil mostra o Código Penal como outra versão da mesma obra; o mesmo com todas as partes da Bíblia e com todas as sonatas de um compositor. Não atinge reserva "qualquer edição", que olha a Obra e não o Hub (conferido no código).
- Correção proposta: formar o Hub com `$a $n $p $k $m $r` (sem `$l` e `$f`, que são da versão) e não criar Hub para título coletivo (`Obras`, `Leis, etc.`, `Seleções`), ou marcar para revisão.
- Testes necessários: Bíblia por livro, música, legislação, obras escolhidas, série com número.

#### BIB-8: "org." (organizador) vira "Originador", e "rev." (revisor) vira "Resenhista"

- Classe: defeito confirmado
- Gravidade: média
- Onde: `marc_mapping/work.rs:119` (`contribution`: sem `$4`, o `$e` sem o ponto final passa a ser o código); `crates/elzevir-web/src/concepts.rs:29` (`relator`), usado por `cords.rs:436`, `authority_impact.rs:42` e `record_comparing.rs:207`; `crates/elzevir-app/src/rdf/record.rs:266` (`role_object`)
- O que acontece: a abreviatura brasileira de três letras coincide com um código oficial americano que quer dizer outra coisa. O programa guarda "org" e depois lê "org" como o código da Biblioteca do Congresso.
- Como reproduzir: `p4.rs`, parte J. Resultado real:
```
Lima, Júlia | org | org   -> lido como o papel oficial: originator   (pt-BR: "Originador")
Reis, Ana   | rev | rev   -> reviewer    ("Resenhista")
Silva, Davi | col | col   -> collector   ("Colecionador"; aqui era "colaborador")
RDF: bf:role <http://id.loc.gov/vocabulary/relators/org>
```
  Nos 200 registros de amostra do próprio projeto há `$e rev.` (2 vezes) e `$e org.` (1 vez).
- No Koha: mostra o texto como veio ("org."). Desvio registrado: não. O comentário do código percebeu o risco só para a volta ao MARC (`$4 org`), não para a tela e o RDF.
- Efeito no dia a dia: a coletânea organizada por alguém aparece como "originador"; quem colhe os dados em BIBFRAME recebe o papel errado como fato.
- Correção proposta: `$e` nunca vira código sozinho; uma tabela de abreviaturas em português ("org." = organizador, "rev." = revisor, "col." = colaborador, "trad.", "il.", "coord.", "pref.") dá o papel, e o que não estiver nela fica como texto.
- Testes necessários: cada abreviatura com e sem ponto, com e sem `$4`; tela, comparação e RDF.

#### BIB-9: Procurar pelo ISBN no campo ISBN falha quando o livro tem a outra forma, ou quando o número veio com pontuação

- Classe: defeito confirmado (leitura do caminho inteiro, com todos os chamadores; o valor que vai para o índice foi conferido rodando)
- Gravidade: média
- Onde: `crates/elzevir-search/src/fields.rs:154` (`SearchField::Identifier`), `crates/elzevir-app/src/search.rs:594` (`normalized_identifier`), `marc_mapping/instance.rs:99` (`identifier_of`, que não limpa o `$a`)
- O que acontece: duas falhas. (1) Livros antigos têm ISBN de 10 dígitos; o leitor de código de barras dá o de 13. A caixa de busca geral tenta as duas formas; o campo "ISBN" da busca avançada, o SRU (`dc.isbn`) e o Z39.50 (atributo 7) tentam só a forma digitada. (2) `020 $a 8571642842 :$c R$ 10,00`, pontuação normal do AACR2 quando não há "(broch.)", é guardado como `8571642842 :` e entra no índice, que compara o valor inteiro, como `8571642842:`. Nem a caixa geral acha, e a ficha mostra o número com os dois-pontos.
- Como reproduzir: `p4.rs`, parte K. Resultado real:
```
mostrado: [(Isbn, "8571642842 :")]
no índice (campo de valor exato): ["8571642842:"]
procurado quando se digita 8571642842: "8571642842"
```
- No Koha: indexa todo ISBN válido nas quatro formas (`Koha/SearchEngine/Elasticsearch.pm:783-810`), sem a pontuação. A especificação do mapeamento (`marc21-mapping.md`, §1, regra 1) diz que a pontuação final é retirada de todo valor; o código não faz isso no `020`, `022`, `024` e `035`.
- Efeito no dia a dia: o bibliotecário de outra cidade que copia registros deste catálogo por ISBN não acha o livro; a busca avançada diz "nada encontrado" para um livro que está na estante. O casamento da importação e o aviso de ISBN repetido não são atingidos (usam outra chave, que limpa o número).
- Correção proposta: indexar a forma de 13 e a de 10 de todo ISBN válido, tirando a pontuação; limpar o `$a` na entrada.
- Testes necessários: as duas formas nos quatro caminhos (caixa, avançada, SRU, Z39.50); `$a` com ` :`, ` ;` e `(broch.) :`.

#### BIB-10: A forma de nome que a biblioteca já rejeitou volta com a próxima importação

- Classe: defeito confirmado no caso de substituir; melhoria no caso de registro novo
- Gravidade: média
- Onde: `crates/elzevir-store/src/matching.rs:549` (`replace_description`) e `crates/elzevir-store/src/catalog.rs:749` (`link_contributions_at_from`: procura só o nome igual e os identificadores, nunca a forma variante)
- O que acontece: a biblioteca corrige "Assis, M." para "Assis, Machado de, 1839-1908" e o programa guarda "Assis, M." como forma variante. Se o mesmo arquivo é trazido de novo com "substituir", ou outro livro chega com "Assis, M.", nasce uma autoridade nova "Assis, M." ao lado da corrigida. A lista de duplicados compara só os nomes adotados, então não mostra o par, nem o relatório da importação avisa.
- Como reproduzir: `p2.rs`, parte D. Resultado real:
```
depois de "substituir":  Helena | 2 | Assis, M.
agentes: 2 | Assis, M. |   ;  1 | Assis, Machado de, 1839-1908 | variante: Assis, M.
outro livro importado:   Iaiá Garcia | 2 | Assis, M.
```
- No Koha: o texto do registro importado também chega na forma antiga, mas o vínculo é feito depois pelo `link_bibs_to_authorities`; não há paridade exigida. A biblioteca pode evitar o caso de "substituir" pondo os nomes em "nunca muda" (Política, Catalogação), mas nada na tela sugere isso.
- Efeito no dia a dia: o trabalho de padronizar nomes se desfaz aos poucos, sem aviso.
- Correção proposta: na importação, quando o nome que chega é forma variante de uma única autoridade do mesmo tipo, ligar a ela (ou perguntar na conferência); incluir as variantes na lista de prováveis duplicados.
- Testes necessários: variante única, variante de duas autoridades, variante que também é nome adotado de outra.

#### BIB-13: Exemplar que chega só com CDU ou com a classificação do Congresso fica sem número de chamada

- Classe: melhoria (o que o programa faz está escrito em `marc21-mapping.md`)
- Gravidade: média (muitas bibliotecas brasileiras usam CDU). **Precisa de avaliação de um bibliotecário**
- Onde: `crates/elzevir-app/src/marc_mapping/items.rs:91` (`fallback_call_number`).
- O que acontece: quando o exemplar vem sem número de chamada, a importação tenta o `090` e depois o `082` (CDD). Os campos `080` (CDU) e `050` (Congresso) não são olhados.
- Como reproduzir: cinco registros inventados, com exemplar sem `952 $o`:
```
080 $a 869.0(81)-3      -> sem número de chamada
050 $a PQ9697 $b .M18   -> sem número de chamada
082 $a 869.93           -> 869.93
090 $a 869.3 $b A848d   -> 869.3 A848d
080 e 082 juntos        -> usa o 082
```
- No Koha: não adivinha nada; o campo em branco continua em branco.
- Efeito no dia a dia: o livro entra sem etiqueta e fora da ordem da estante, e ninguém é avisado.
- Correção proposta: contar no resultado da importação quantos exemplares ficaram sem número de chamada, e deixar a biblioteca escolher de qual classificação ele vem (CDD, CDU ou nenhuma). A classificação sozinha não é o número de chamada completo, porque falta a marca do autor: por isso a palavra final é de um bibliotecário.
- Testes necessários: um registro com cada campo, um com dois, e a contagem.

#### BIB-14: Importação grande que para no meio não perde nada, mas as telas não mostram o caminho para continuar

- Classe: melhoria
- Gravidade: média
- Onde: `crates/elzevir-web/src/importing/` (lista de lotes, página do lote) e a página de cada importação em `/equipe/acervo/importacoes/{número}`.
- O que acontece: a gravação em si está certa (veja abaixo). O botão "Continuar" existe, mas só na página da revisão. Quem fechou o navegador quando o servidor caiu não chega nela: a lista de lotes diz "Aguardando revisão", como se nada tivesse sido gravado; a página do lote não fala da parte já feita; e a página da importação diz "não terminou" e oferece só **desfazer**. O lote é apagado sozinho 30 dias depois da última mexida.
- Como reproduzir: 5.000 títulos inventados, programa derrubado à força depois de 1.024, servidor ligado de novo:
```
banco: 1.024 títulos, todos inteiros, e o marcador parado em 1.024
lista de lotes:         "Aguardando revisão"
página da importação 2: "não terminou: parou no meio", 1.024 criados de 5.000, só com "Desfazer"
página da revisão:      "parou sozinha depois de 1024 de 5000 títulos. O que já foi gravado fica." [Continuar]
depois de "Continuar":  5.000 títulos, 5.000 diferentes, nenhum repetido e nenhum faltando
```
- No Koha: também grava em partes, e mandar importar o mesmo lote de novo pula o que já entrou (`C4/ImportBatch.pm:586`, pela leitura do código).
- Efeito no dia a dia: a equipe pode desfazer ou refazer do zero uma importação que faltava só continuar.
- Correção proposta: a lista e a página da importação dizerem "parou em 1.024 de 5.000", com um link para continuar.
- Testes necessários: servidor reiniciado no meio; o link aparece para quem começou e some quando termina.

#### BIB-11: UNIMARC perde o periódico do artigo, a nota de tese, o elenco e o código de barras do produto, sem dizer

- Classe: defeito confirmado
- Gravidade: baixa para o Brasil (MARC21), média para bibliotecas de Portugal e da França
- Onde: `crates/elzevir-app/src/unimarc/fields.rs` (a tabela não tem `773`/`774`, `502`, `508`, `511`, `521`, `538`, `024`, `028`)
- O que acontece: na saída, somem os campos acima. Na entrada, somem `461`/`463` (o periódico e o fascículo de um artigo) e `328` (nota de tese). A especificação (`unimarc.md`, item 14) dá uma lista de perdas e afirma que "tudo o que o modelo expressa e para o que o UNIMARC tem lugar vai e volta"; o hospedeiro está no modelo e o UNIMARC tem o `461`/`463`.
- Como reproduzir: `p3.rs`, parte I. Resultado real: `773 0# $tRevista de história$w(X)345$gv. 12, p. 45` não aparece no UNIMARC gerado; o registro UNIMARC com `461 $t Revista de história` e `328` vira um MARC21 sem nenhum dos dois.
- No Koha: não converte entre as duas famílias; não há comparação. Desvio registrado: não se aplica.
- Efeito no dia a dia: um artigo exportado em UNIMARC fica sem a revista. O menu "Exportar UNIMARC" não avisa.
- Correção proposta: mapear `773`/`774` com `461` a `464`, `502` com `328`, `511` com `323`, `508` com `322`, `521` com `333`, `538` com `336`/`337`, `024` com `073`; listar na tela o que não vai.
- Testes necessários: artigo, tese, filme e música nos dois sentidos.

#### BIB: o que conferi e está certo

Rodando as sondas:
- **Ida e volta sem editar.** Os 11 registros fictícios (livro AACR2, tradução, Bíblia, música, volume, entidade e evento, tese, periódico, livro eletrônico, DVD, escrita não latina com `880`) saem iguais aos que entraram. As perdas dos itens BIB-1 e BIB-2 aparecem ao editar, nas telas e na busca (`p1`).
- **MARCXML e ISO 2709** saem com o mesmo conteúdo, com acentos, `880`, duas séries e `999` (`p4`, parte M).
- **Juntar duas autoridades** muda todas as obras ligadas, e **desfazer** devolve cada registro exatamente como era, inclusive os subcampos que a junção tinha tirado (`p6`, A e B). Enquanto a junção vale, o segundo `$e` some como no BIB-1.
- **Apagar autoridade em uso** é recusado, com o nome (`p6`, A).
- **Registro oculto do portal** não sai no SRU, no Z39.50 nem no mapa do site, e o OAI o dá como apagado (`p6`, C).
- **Ordem de estante** com números brasileiros de CDD e CDU, `v. 2` antes de `v. 10`, e linhas da etiqueta (`p6`, D e E).
- **`020 $z`** (ISBN cancelado) não serve para juntar registros.

Só pela leitura do código:
- "Substituir" é recusado quando o registro não tem procedência ou os identificadores se contradizem, e as notas do exemplar que não vieram são mantidas.
- A reserva de "qualquer edição" segue a obra, não o Hub, então o BIB-7 não entrega o livro errado.
- Renomear recusa um nome já usado e manda reindexar todos os registros ligados.

#### BIB: diferenças propositais conferidas

- DEV-0011 a DEV-0014 (exportação de autoridades com `$0`, `003` preenchido, vínculo com o nome atual, forma antiga guardada como `4XX`): registradas; não rodei.
- DEV-0032 (o que sai do exemplar para o público): registrada e cumprida no `952`; o resto da ficha ficou de fora (BIB-12).
- Substituir uma edição muda a obra compartilhada com as outras edições: está escrito em `record-matching.md`, item 16; rodei e é assim (`p2`, F).
- Duas pessoas com o mesmo nome e sem identificador viram uma só, e a mesma pessoa com `(DLC)n 123` e com o endereço da LC viram duas: está escrito em `bibliographic-model.md`, item 5 (`p4`, L).
- A ordenação da busca por número de chamada usa a chave do Koha, onde `v. 10` vem antes de `v. 2`: está escrito em `shelf-order.md`, seção 4.

### 2.9. Aquisições, periódicos e textos em português

#### ACQ-1: Dá para cancelar um pedido que já foi recebido, e isso apaga da estante os exemplares e o gasto

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-store/src/order_cancellations.rs:120` (`cancel`) e `crates/elzevir-web/src/order_line_cancel.rs:33` (`cancelling`); botão em `crates/elzevir-web-templates/templates/staff_order_line.html:90-102`
- O que acontece: o sistema só recusa cancelar uma linha que já está cancelada. Uma linha recebida por inteiro continua com o botão "Cancelar a linha". Um clique, sem confirmação, apaga os exemplares que chegaram (menos os emprestados ou reservados), tira o valor do gasto do fundo e deixa a linha "cancelada". Funciona até com a nota fiscal fechada, situação em que o próprio sistema se recusa a desfazer o recebimento. A nota fiscal continua somando a linha, então nota e fundo passam a discordar. Quem não tem permissão de recebimento também consegue.
- Como reproduzir: sonda `p1.rs`, caso P1 (2 exemplares a 100,00 + 12% de imposto, nota fechada):
  ```
  P1 itens antes: 1|9001 // 2|9002        P1 fundos antes (id|dado|pedido|gasto): 1|0|0|224
  P1 desfazer com nota fechada: Err(Refused(UndoOnClosedInvoice))
  P1 CANCELAR linha recebida: OK ... "9001", result: Deleted ... "9002", result: Deleted
  P1 itens depois: []                     P1 linha: 1|2|2|cancelled (2 pedidos, 2 recebidos, cancelada)
  P1 fundos depois: 1|0|0|0               P1 nota (linhas): [(1, 2, 112000000)]  (a nota ainda soma 224)
  ```
- No Koha: a página da cesta não oferece cancelar uma linha recebida (`koha-tmpl/intranet-tmpl/prog/en/modules/acqui/basket.tt:971`, `orderstatus != "complete"`) e `acqui/cancelorder.pl` pede confirmação. A rotina interna do Koha (`Koha/Acquisition/Order.pm:131`) também não confere; quem protege é a tela. Não está nos desvios registrados. `docs/specs/acquisitions/orders.md`, item 19, diz só "uma linha que não está cancelada", sem tratar da recebida.
- Efeito no dia a dia da biblioteca: um clique na linha errada tira livros do catálogo e faz o fundo mostrar dinheiro que já foi gasto. Os exemplares podem ser restaurados pela lixeira, mas o recebimento e o gasto não voltam por nenhuma tela.
- Correção proposta: recusar o cancelamento de linha recebida, dizendo que é preciso desfazer o recebimento primeiro; não mostrar o formulário nesse caso; pedir confirmação nos outros.
- Testes necessários: cancelar linha recebida com nota aberta e com nota fechada (recusa, nada muda); cancelar o que falta de uma linha recebida em parte (continua aceito).

#### ACQ-2: Apagar a cesta apaga também os livros já recebidos, e o aviso não diz isso

- Classe: defeito confirmado (falta do aviso e da confirmação); a regra em si é decisão registrada
- Gravidade: alta
- Onde: `crates/elzevir-store/src/baskets.rs:98` (`delete`); `crates/elzevir-web/src/baskets.rs:919` (`deleting_of`, sem olhar se há linhas recebidas nem se a cesta está fechada); texto `basket-delete-hint` (pt-BR `main.ftl:18808`); botão em `staff_basket.html:93-101`
- O que acontece: apagar a cesta cancela todas as linhas, inclusive as recebidas, apaga os exemplares delas e depois as próprias linhas. A nota fiscal fechada fica vazia e o gasto some do fundo. O aviso diz "Apagar cancela cada linha que não está cancelada, como cancelar uma linha faz, e depois apaga a cesta e as linhas. Não pode ser desfeito." e não fala em exemplares nem em recebidos. É um clique só.
- Como reproduzir: sonda `p1.rs`, caso P4 (cesta fechada, linha recebida, nota fechada):
  ```
  P4 fundos antes: 1|0|0|224
  P4 apagar: OK Baskets(Deleted(... "9001", result: Deleted ... "9002", result: Deleted
  P4 itens: []  fundos: 1|0|0|0  nota: 0 (linhas na nota)
  ```
- No Koha: o botão só aparece com a cesta aberta (`basket.tt:83` e `:98`), abre uma janela de confirmação e avisa "If items have been created when ordering or receiving, they will be deleted" (`basket.tt:277-330`). `orders.md`, item 7, permite apagar a cesta "aberta ou fechada" dizendo "como na página da cesta do Koha", o que não confere com essa página. Não está em `known-deviations.md`.
- Efeito no dia a dia da biblioteca: apagar uma cesta antiga "para limpar a lista" some com os livros da estante e com o histórico da compra.
- Correção proposta: recusar quando houver linha recebida (ou exigir uma segunda tela que diga quantos exemplares e quanto dinheiro vão sumir); corrigir o texto; oferecer só com a cesta aberta ou registrar a diferença.
- Testes necessários: cesta com linha recebida; cesta fechada; o texto cita o número de exemplares.

#### ACQ-3: No fechamento do ano, reenviar a página soma a sobra do fundo de novo

- Classe: defeito confirmado (o Koha faz igual)
- Gravidade: alta
- Onde: `crates/elzevir-store/src/budget_line_move.rs:136` (`add_unspent`); `crates/elzevir-web/src/budget_line_move.rs:141` (`save`), cujo comentário afirma o contrário: "Sent again, it finds nothing left to move"
- O que acontece: em "Mover linhas pendentes", com "Somar ao fundo correspondente o que cada fundo deixou de gastar", cada envio soma a sobra outra vez. As linhas só se movem na primeira vez; o dinheiro, em todas. A página é mostrada direto após o envio, então F5 (aceitando o "reenviar" do navegador), clique duplo ou repetir a operação no dia seguinte criam dinheiro.
- Como reproduzir: sonda `p1.rs`, caso P3 (fundo de 1.000 com 224 gastos; fundo novo com 500):
  ```
  P3 1a vez: ... lines: 1, unspent_moved: 776   ->  fundo novo: 1276
  P3 2a vez: ... lines: 0, unspent_moved: 776   ->  fundo novo: 2052
  ```
- No Koha: igual, `C4/Budgets.pm`, `MoveOrders` (perto da linha 1528) soma a sobra a cada execução. Não está registrado como comportamento herdado.
- Efeito no dia a dia da biblioteca: o orçamento novo mostra verba que não existe e a biblioteca compra além do que tem. O fundo antigo continua com o valor cheio, então nada denuncia a repetição.
- Correção proposta: guardar que a sobra daquele fundo já foi levada para aquele orçamento e não somar de novo (ou perguntar, mostrando o valor já levado); redirecionar após o envio; corrigir o comentário. Registrar como desvio, já que o Koha repete.
- Testes necessários: enviar duas vezes; enviar de novo depois de mais um recebimento no ano velho (só a diferença, ou recusa).

#### ACQ-4: Cópias canceladas voltam a ser "pedidas" quando se desfaz um recebimento parcial

- Classe: defeito confirmado
- Gravidade: alta
- Onde: `crates/elzevir-store/src/order_receipt_undo.rs:247` (`grow`) e `:149` (`parent_state`, que trata a linha cancelada como se ainda esperasse)
- O que acontece: pede-se 5, chegam 2, cancelam-se os 3 que faltam. Depois alguém desfaz o recebimento dos 2 para corrigir o preço. O sistema devolve os 2 à linha cancelada e a marca de novo como "pedida", com 5 cópias. O cancelamento fica guardado, mas não vale mais: o fundo volta a reservar os 5, e a linha reaparece para receber e para cobrar do fornecedor.
- Como reproduzir: sonda `p1.rs`, caso P2:
  ```
  P2 cancelar o resto: OK        fundos: 1|0|0|224   (nada pedido, 224 gastos)
  P2 desfazer recebimento: Ok(... awaiting: LineId(1), merged: true)
  P2 linhas depois: 1|5|0|ordered          P2 cancelamento guardado: 1|2027-02-01
  P2 fundos depois: 1|0|560|0              P2 aguardando: [(1, 5)]
  ```
- No Koha: `CancelReceipt` (`C4/Acquisition.pm:1654-1661`) também volta a situação para "ordered", mas o Koha conta o fundo pela data de cancelamento (`C4/Budgets.pm:437, 486, 718, 727`), que continua lá, e por isso não soma a linha. O Elzevir conta pela situação e perde o cancelamento. Não está nos desvios registrados.
- Efeito no dia a dia da biblioteca: dinheiro preso num pedido que ninguém fez e cobrança indevida ao fornecedor.
- Correção proposta: com a linha-mãe cancelada, manter a parte desfeita como linha própria à espera (2 cópias) e deixar as 3 canceladas; ou recusar com explicação.
- Testes necessários: o caso acima, com exemplares criados no pedido e no recebimento; totais do fundo antes e depois.

#### ACQ-5: Salvar um fundo aberto antes apaga, sem aviso, o que outra pessoa mudou

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-store/src/funds.rs:163` (`edit`) e `crates/elzevir-store/src/budgets.rs:161` (`edit_budget`): não recebem a versão lida. Cestas, linhas, notas e ajustes recebem e recusam.
- O que acontece: duas pessoas abrem o mesmo fundo; a segunda a salvar desfaz a primeira em silêncio, porque o formulário regrava todos os campos, inclusive o valor.
- Como reproduzir: sonda `p3.rs`, caso P9:
  ```
  P9 formulario aberto: 91|Livros|500
  P9 outra pessoa fecha o ano -> no banco: 91|Livros|1500
  P9 salvar so o nome no formulario velho: OK -> no banco: 91|Livros e DVDs|500
  ```
- No Koha: também não confere (`C4/Budgets.pm`, `ModBudget`). No Elzevir contraria a pergunta 8 das dez do guia do projeto ("trata o conflito de edição?").
- Efeito no dia a dia da biblioteca: quem só trocou o nome do fundo tirou mil reais dele, e ninguém é avisado.
- Correção proposta: versão em fundos e orçamentos, com a mesma recusa das cestas.
- Testes necessários: edição com versão velha recusada; o fechamento do ano aumenta a versão.

#### ACQ-6: Clique duplo grava duas vezes o ajuste da nota, a linha do pedido e o orçamento

- Classe: defeito confirmado no gravador; o clique duplo em si não foi feito num navegador
- Gravidade: média
- Onde: `crates/elzevir-web/src/invoice_adjustments.rs:369` (`add`), `order_line_pages.rs:1639` (`add`), `budgets.rs:353` (`save`). Por leitura, o mesmo em `baskets.rs:637` (`add`) e nos títulos de doação (`gifts.rs:802`)
- O que acontece: o envio repetido é aceito como novo. Pagamentos, cobranças e caixa têm um código de envio que evita isso (`SendId`, `crates/elzevir-app/src/accounts.rs:31`), e recebimentos reconhecem a repetição; estes não. Também não achei nos scripts da equipe nenhuma trava geral contra o segundo clique.
- Como reproduzir: sonda `p3.rs`, casos P8, P10 e P11:
  ```
  P8 ajustes: 1|50|Frete // 2|50|Frete
  P10 3|Livros 2028 // 4|Livros 2028
  P11 linhas 1|7|10|2|new // 2|7|10|2|new
  ```
- No Koha: também aceita. Não registrado.
- Efeito no dia a dia da biblioteca: frete contado duas vezes no fundo; pedido em dobro (e exemplares em dobro, quando a cesta os cria no pedido).
- Correção proposta: usar o mesmo código de envio nesses formulários.
- Testes necessários: enviar duas vezes o mesmo código em cada formulário grava uma vez só.

#### ACQ-7: "Não sai" marca um fascículo na tela e o sistema pula outro

- Classe: defeito confirmado (o Koha faz igual)
- Gravidade: média
- Onde: `crates/elzevir-domain/src/serial/subscription.rs:362` (`preview_from`, conta 1, 2, 3...) e `crates/elzevir-domain/src/serial/prediction.rs:65` (`position`, recalcula a posição pela data)
- O que acontece: quando o primeiro fascículo é do dia 29, 30 ou 31, o primeiro mês mais curto puxa os seguintes para um dia menor (31, depois 28, 28...), e a conta pela data passa a dar uma posição a menos. A prévia mostra maio como "não sai", mas o sistema espera maio e pula junho.
- Como reproduzir: sonda `p5.rs`, caso P12 (mensal, 5º fascículo marcado):
  ```
  tela (prévia) desde 2027-01-31: ..., 2027-04-28, 2027-05-28 NAO SAI, 2027-06-28, 2027-07-28
  o que o sistema espera depois:  ..., 2027-04-28, 2027-05-28,          2027-07-28, ...
  ```
  Desde 2027-01-05 a tela e o sistema concordam. Em 672 calendários testados com fascículos marcados, 39 pulam o errado, todos com início no dia 29, 30 ou 31.
- No Koha: igual. Rodei as rotinas do próprio Koha (`C4/Serials.pm:2329-2595`) e elas dão as mesmas datas. `docs/specs/serials/prediction.md`, item 8.1, registra a queda para o dia 28, mas não este efeito.
- Efeito no dia a dia da biblioteca: o fascículo que não existe vira "atrasado" e gera cobrança; o que existe não é esperado.
- Correção proposta: guardar a posição do fascículo esperado em vez de recalculá-la pela data; registrar como desvio.
- Testes necessários: início nos dias 29, 30 e 31, mensal, bimestral, trimestral e várias edições por mês; a prévia igual ao que é criado.

#### ACQ-8: Fascículo que a biblioteca marcou como perdido continua na lista do que ela tem, no OPAC e no MARC

- Classe: defeito confirmado na lista; dúvida para o Paulo sobre o que o MARC deve dizer
- Gravidade: média
- Onde: `crates/elzevir-domain/src/serial/receiving.rs:210` (`after_change`); a lista vai para o campo `866 $a` e o RDF em `crates/elzevir-app/src/export/holdings.rs`
- O que acontece: um fascículo que passa de "recebido" para "perdido" ou "atrasado" fica na lista de recebidos. Corrigir o número de um recebido põe o novo e deixa o velho. Copiar isso do Koha está documentado (`docs/specs/serials/receiving.md`, itens 9.1 e 9.4). O que é novo no Elzevir é usar essa lista para declarar o acervo no MARC.
- Como reproduzir: sonda `p2.rs` (`probe_acq_p2.out`):
  ```
  S2 marcado depois como perdido: recebidos=[v. 1, n. 1; v. 1, n. 2; v. 1, n. 3] faltando=[v. 1, n. 3]
  S4 numero corrigido de 'n. 3' para 'n. 3/4': recebidos=[... v. 1, n. 3; v. 1, n. 3/4]
  S6 'nao publicado' salvo duas vezes: faltando=[not issued n. 5; not issued n. 5]
  ```
- No Koha: a lista é igual (`ModSerialStatus`); a exportação para o `866` não existe lá (`history-and-alerts.md`, item 32, diz que é acréscimo do Elzevir).
- Efeito no dia a dia da biblioteca: o leitor vê e outras bibliotecas importam que há um número que sumiu.
- Correção proposta: montar o `866` e a lista do OPAC a partir da situação atual de cada fascículo, usando o texto antigo só para o que veio de antes do sistema.
- Testes necessários: recebido -> perdido, recebido -> atrasado, número corrigido, fascículo duplo; conferir lista, `866` e OPAC.

#### ACQ-9: A data do recebimento aceita qualquer ano e vira a data de aquisição do exemplar

- Classe: defeito confirmado
- Gravidade: média
- Onde: `crates/elzevir-web/src/order_receipt_form.rs:514-517` e `crates/elzevir-store/src/order_receipts.rs:715` (grava `acquired_on` e `last_seen` do exemplar)
- O que acontece: datas no futuro e em outro século passam sem aviso. As doações recusam dia futuro; o recebimento não.
- Como reproduzir: sonda `p1.rs`, caso P5:
  ```
  P5 0026-01-05: aceito   P5 2072-01-05: aceito   P5 1927-01-05: aceito
  ```
- No Koha: não verifiquei se a tela limita a data; nada em `receiving.md` trata disso.
- Efeito no dia a dia da biblioteca: um dígito errado estraga relatórios de novas aquisições e do ano fiscal. Desfazer e receber de novo só é possível com a nota aberta.
- Correção proposta: recusar dia futuro, como nas doações, e avisar quando a data for anterior à do pedido.
- Testes necessários: amanhã, ano 0026, dia anterior ao pedido.

#### ACQ-10: "Retirado", "Baixado" e "Descartado" são a mesma situação do exemplar, e "retirado" também quer dizer outra coisa

- Classe: defeito confirmado (textos)
- Gravidade: média
- Onde: `crates/elzevir-web-templates/locales/pt-BR/main.ftl`
- O que acontece: a mesma palavra em inglês, "withdrawn", tem três nomes em português:
  - "Retirado": `item-status-withdrawn` (11418)
  - "baixados" / "baixado": `queue-out-of-circulation` (3485), `hold-error-out-of-circulation` (7152)
  - "Descartado": `shelf-signal-withdrawn` (12123)

  O glossário do projeto (`data/elzevir/glossary.json`) reserva "retirar" para tirar algo de uma lista e "descartar" para abandonar o que foi digitado. E "O exemplar está retirado, então o empréstimo não pode ser encerrado" (`transfer-error-withdrawn`, 5426) se lê como "está com o leitor".
- Como reproduzir: `grep` das chaves acima.
- No Koha: não se aplica.
- Efeito no dia a dia da biblioteca: quem está no balcão não sabe se as três são a mesma coisa.
- Correção proposta: um nome só (sugiro "Baixado") e um conceito novo no glossário, com as outras palavras proibidas para esse sentido.
- Testes necessários: `cargo xtask check-terms` com o conceito novo.

#### ACQ-11: Vários conceitos têm dois ou três nomes, e o verificador de termos não percebe

- Classe: defeito confirmado (textos fora do glossário)
- Gravidade: baixa
- Onde: `crates/elzevir-web-templates/locales/pt-BR/main.ftl`; `data/elzevir/glossary.json` não traz lista "avoid" para unidade, carteirinha, inscrição, dívida nem restrição, e não tem os conceitos fundo, fiador e exemplar baixado
- O que acontece (o termo do glossário primeiro, quando existe):
  - **unidade**: também "biblioteca" e "filial", em cerca de 70 de 534 mensagens. Ex.: `transfer-error-branch` (5424), `transfer-limits-hint` (5470), `pull-every-branch` (3235), `queue-branch` (3482), `receipt-items-missing` (18734)
  - **carteirinha**: também "cartão", em cerca de 51 de 107. Ex.: `donor-card-hint` (18196)
  - **inscrição**: também "matrícula" (`patron-first-category-hint`, 1243; `registrations-hint`, 929) e "cadastro" (`profile-people-months`, 15817)
  - **restrição**: também "suspensão", que o glossário define como outra coisa (`restriction-lifted`, 5227; `opac-hold-restricted`, 8241)
  - **dívida**: também "débito", em cerca de 12 de 39
  - fundo / "verba": `choice-fund-values-include-tax` (1912), `choice-preview-funds` (1927)
  - orçamento travado / "bloqueado": `order-line-error-fund-closed` (18999), `invoice-error-fund-closed` (18589)
  - perdido / "extraviado": `hold-error-out-of-circulation` (7152), `shelf-signal-out-of-circulation` (12120)
  - crédito estornado / "anulado": `account-void` (5503)
  - reembolso / "devolvida": `checkin-lost-refunded` (9206), que confunde com devolução de livro
  - fiador / "responsável", palavra usada também para quem cuida do fundo e da sugestão
  - exemplar / "cópia": `gift-accept-items-hint` (18342), `receive-items-hint` (17376)
  - "unidade" como tempo, em `serial-frequency-bad-count` (17701): "Fascículos por unidade"
  - "emprestar" no lugar de "pegar emprestado": `checkout-confirm-cannot-borrow` (5030), "As regras não deixam este leitor emprestar esta política de circulação"; `choice-checkout-debt-limit` (1682)
- Como reproduzir: comparação das mensagens em inglês e português que usam o mesmo conceito. As contagens são por busca de palavras, aproximadas.
- No Koha: não se aplica.
- Efeito no dia a dia da biblioteca: treinamento mais difícil e dúvida sobre se são coisas diferentes.
- Correção proposta: acrescentar os conceitos e as listas "avoid" e corrigir as mensagens que o verificador apontar.
- Testes necessários: `cargo xtask check-terms`.

#### ACQ-12: O texto do calendário promete uma regra que a biblioteca pode ter desligado

- Classe: defeito confirmado por leitura (texto)
- Gravidade: baixa
- Onde: `calendar-intro` (pt-BR `main.ftl:4175`); opção `choice-fines-calendar` (2363-2366)
- O que acontece: a página diz sempre "Vencimentos e multas pulam os dias fechados", mas há uma opção em que a multa conta todos os dias, abertos ou fechados.
- Como reproduzir: comparar os dois textos.
- No Koha: a preferência é `finesCalendar`; a página do calendário não faz essa promessa (não conferi a tela inteira).
- Efeito no dia a dia da biblioteca: a equipe explica a multa errado ao leitor.
- Correção proposta: o texto dizer o que vale agora, com link para a opção.
- Testes necessários: a página com cada valor da opção.

#### ACQ-13: Numa cesta reaberta, "retirar" uma linha recebida em parte dá erro cru

- Classe: defeito confirmado
- Gravidade: baixa
- Onde: `crates/elzevir-store/src/order_lines.rs:199` (`remove`); `crates/elzevir-web/src/baskets.rs:96` (`unavailable`, resposta 503 sem texto)
- O que acontece: a linha volta a "nova" ao reabrir a cesta. Retirá-la bate numa trava do banco, porque a parte recebida depende dela. Nada se perde, mas a pessoa recebe uma página de serviço indisponível, sem motivo.
- Como reproduzir: sonda `p3.rs`, caso P11b: `Err(Unavailable("sqlite: FOREIGN KEY constraint failed"))`
- No Koha: a linha é cancelada, não retirada.
- Efeito no dia a dia da biblioteca: parece que o sistema caiu.
- Correção proposta: recusar com texto: "Parte desta linha já foi recebida; cancele o que falta".
- Testes necessários: o caso acima, com a recusa explicada.

#### ACQ-14: Frete ou ajuste sem fundo não entra em conta nenhuma, e a tela não avisa

- Classe: melhoria
- Gravidade: baixa
- Onde: `docs/specs/acquisitions/receiving.md`, item 8; formulário da nota e `staff_invoice_adjustment.html:7`
- O que acontece: o valor aparece na nota, mas nenhum fundo o mostra como gasto. A regra está documentada; falta o aviso.
- Como reproduzir: por leitura.
- No Koha: igual.
- Efeito no dia a dia da biblioteca: a soma dos fundos fica menor que a das notas pagas.
- Correção proposta: aviso na nota: "R$ X não entram em nenhum fundo".
- Testes necessários: nota com frete sem fundo mostra o aviso.

#### ACQ: o que conferi e está certo

Provado por sonda:
- **Recebimento em partes e desfazer:** 200 linhas, 400 recebimentos em quantidades sorteadas, desfeitos em ordem sorteada: quantidade, situação, fundo e valor voltaram iguais em todas (`p5.rs`, P13: 0 diferenças). A única recusa é a documentada: desfazer primeiro a linha-mãe quando ela foi recebida depois.
- **Datas de periódicos:** 1.024 calendários, 14 datas cada, iguais às do código do próprio Koha: dia, semana, mês e ano; dias 29, 30 e 31; 29 de fevereiro; virada de ano; fascículos que não saem. O módulo de datas do Perl não estava instalado e foi substituído por um equivalente escrito para o teste.
- **Números digitados:** "1.234,56", "1234,56", "1,5" e "1 234,56" são lidos certo; "12.50", "R$ 12,50", "-5" e vazio são recusados. Atenção: "1.234" vale mil duzentos e trinta e quatro, como é o costume em português.
- **Nota fechada** recusa desfazer recebimento.

Por leitura, comparado com o código do Koha:
- Preço com e sem imposto, desconto, câmbio e arredondamento no pedido e no recebimento.
- Total pedido e gasto por fundo; frete contado com a nota aberta ou fechada; ajuste contado como pedido ou gasto conforme a nota.
- Fechar, reabrir e juntar notas; nota com linhas não pode ser apagada.
- Copiar orçamento (percentual e arredondamento); transferir e duplicar linhas.
- Recebimento repetido é reconhecido.
- Doações: não mexem em fundo nem em pedido, guardam a origem, recusam dia futuro.
- Assinatura encerrada recusa recebimento; só um fascículo esperado por vez.
- Mensagens: as 17.353 chaves existem nas duas línguas e não achei inglês sobrando nas que li.

#### ACQ: diferenças propositais conferidas

- Recebimento: itens 3, 5, 18 e 20 de `docs/specs/acquisitions/receiving.md`. Estão nas especificações, não em `docs/known-deviations.md`, que só tem o DEV-0024 para aquisições.
- Linha de cesta permanente conta uma cópia por recebimento no fundo, mesmo chegando 3 (P6; `receiving.md`, item 15; igual ao Koha).
- Cancelar em cesta fechada é sempre permitido (`koha-sysprefs.md`, `CancelOrdersInClosedBaskets`).
- Motivos de cancelamento e de ajuste começam vazios e guardam o nome.
- Histórico de periódicos: seção 4 de `history-and-alerts.md`.

---

## 3. Mapa das configurações

**Total no registro: 307 escolhas.** Lista A (dinheiro, prazo, renovação, bloqueio, limite, unidade, segurança ou privacidade): **186**. Lista B: **112**. Fora do escopo (empréstimo entre bibliotecas): **9**. A lista saiu de um programa que lê `data/elzevir/policy-choices.json`, para nada ficar de fora.

Além das escolhas, entram na lista A: **29 linhas do `elzevir.toml`** (de 130 chaves), **48 regras de circulação** (de 66 tipos) e **9 fontes em páginas próprias**.

Os números entre parênteses nos títulos das colunas são os 14 campos pedidos. O que é igual para toda a família está escrito uma vez, no começo dela.

### A. Configurações que mudam dinheiro, prazo, bloqueio, limite, unidade, segurança ou privacidade

#### Família 1: as escolhas da biblioteca (186)

Comum a todas (campos 3, 6, 7, 8, 9 e 10):

- **Onde é definida (3):** `data/elzevir/policy-choices.json` (gera `crates/elzevir-data/src/generated/policy_choices.rs`); o valor fica numa coluna própria de `circulation_settings`, `opac_account_settings`, `staff_settings`, `technical_settings` ou `catalog_settings`. A pessoa muda em Administração > Escolhas da biblioteca.
- **Precedência (6):** valor gravado pela biblioteca > linha do `elzevir.toml`, nas 35 que têm uma > padrão. Quatro aceitam exceção por unidade, que vence o valor da biblioteca: `checkout_debt_limit`, `fines_calendar`, `charge_fines_on_closed_days` e `suspensions_calendar`. `checkout_debt_limit` aceita também por categoria; a da unidade vence a da categoria.
- **Quando falta (7):** coluna vazia no banco; vale o arquivo ou o padrão. Não há aviso, mas a tela diz de onde vem o valor.
- **Quando é inválida (7):** a tela recusa e explica; o banco tem trava na coluna.
- **Valor alternativo (8):** sempre o da coluna "padrão".
- **Efeito nas telas (9):** a pergunta mostra o valor que vale, de onde veio e onde decide; o resto está na coluna "onde o efeito aparece".
- **Como é salva e quando vale (10):** `circulation_settings.save` (ou `catalog_settings`), com versão, histórico e, se mexe com dinheiro ou bloqueio, motivo. Vale na operação seguinte, sem reiniciar. O que já foi registrado não muda.
- **Coluna 12:** "sim" quer dizer que nenhuma gravação do oráculo troca esta preferência; "não" traz o arquivo.
- **"Sem problema"** quer dizer: o código lê a escolha, o padrão é o mesmo em todo lugar e a gravação foi conferida pela sonda. Não quer dizer que a função inteira foi testada aqui.
- **Abreviações:** `store/x.rs` é `crates/elzevir-store/src/x.rs`; `store/t/x.rs` é `crates/elzevir-store/tests/x.rs`; o mesmo para `domain`, `app`, `web`, `sip2` e `elzevir`.
- **Coluna 4:** os cinco primeiros lugares que leem.

##### Prazo, renovação e empréstimo (21)

| nº | identificador (1) e pergunta da tela | padrão (2) | quem lê (4) | onde o efeito aparece (5 e 9) | testes (11) | falta comparar com o Koha? (12) | ponto cego (13) | Paulo? (14) |
|---|---|---|---|---|---|---|---|---|
| A1 | `circulation.due_date.return_before_expiry` (ReturnBeforeExpiry): O vencimento deve parar no fim da validade da inscrição do leitor? | Não (Sim/Não) | `store/due_preview.rs:read`, `store/loan_simulator.rs:due_by_the_rules`, `store/loans/mod.rs:checked`, `store/renewals.rs:apply`, `store/renewals.rs:fees` e mais 1 | balcão, OPAC, API, SIP2, rodada automática | `store/t/checkout_policy_choices/mod.rs`, `store/t/checkout_policy_choices/library_profiles.rs`, `domain/due_date.rs` (+12) | não: `policy_oracle.rs` | sem problema | não |
| A2 | `circulation.loans.renewal_base` (ManualRenewalPeriodBase): A partir de quando a renovação conta o novo prazo? | `date_due` (2 opções) | `store/renewals.rs:fees`, `store/renewals.rs:renew_paid`, `store/renewals.rs:until` | balcão, OPAC, API, SIP2 | `store/t/checkout.rs`, `store/t/koha_migration.rs`, `store/t/checkout_policy_choices/file_values.rs` (+9) | não: `renew_when_paid.pl` | sem problema | não |
| A3 | `circulation.loans.automatic_renewal_base` (AutomaticRenewalPeriodBase): A partir de quando a renovação automática conta o novo prazo? | `date_due` (2 opções) | `store/renewals.rs:auto_renew_loan` | rodada automática | `store/t/auto_renewal.rs`, `store/t/koha_migration.rs`, `app/koha_prefs/mod.rs` (+1) | **sim** | sem problema | não |
| A4 | `circulation.loans.patrons_control_automatic_renewal` (AllowPatronToControlAutorenewal): O leitor pode ligar e desligar a renovação automática dos próprios empréstimos na página da conta? | Não (Sim/Não) | `web/due_notices.rs:set_own_auto_renew`, `web/opac_account.rs:own_auto_renewal` | OPAC | `store/t/koha_migration.rs`, `app/koha_prefs/mod.rs`, `elzevir/config/mod.rs` | **sim** | sem problema | não |
| A5 | `circulation.loans.staff_set_automatic_renewal` (AllowSetAutomaticRenewal): O balcão pode marcar um empréstimo para se renovar sozinho, quando a regra não marca? | Sim (Sim/Não) | `store/loans/mod.rs:renews_itself`, `web/circulation.rs:beside` | balcão | `store/t/checkout_policy_choices/automatic_by_hand.rs`, `elzevir/t/automatic_renewal_box/mod.rs` | **sim** | sem problema | não |
| A6 | `circulation.loans.renew_when_fine_is_paid` (RenewAccruingItemWhenPaid): Quando a multa de um empréstimo atrasado é paga por inteiro, o empréstimo é renovado? | Não (Sim/Não) | `store/renewals.rs:renew_paid` | balcão | `store/t/checkout_policy_choices/renew_when_paid.rs`, `elzevir/t/renew_batch/mod.rs` | não: `renew_when_paid.pl` | sem problema | não |
| A7 | `circulation.loans.on_site_checkouts` (OnSiteCheckouts): O balcão empresta exemplares para uso dentro da biblioteca, com devolução no mesmo dia? | Não (Sim/Não) | `web/circulation.rs:beside`, `web/circulation.rs:lends_on_site` | balcão | `store/t/koha_migration.rs`, `store/t/interlibrary_requests/koha_item.rs`, `store/t/checkout_policy_choices/opac_account.rs` (+5) | não: `high_holds_checkout.pl` | sem problema | não |
| A8 | `circulation.loans.on_site_counts_in_limit` (ConsiderOnSiteCheckoutsAsNormalCheckouts): O exemplar emprestado para uso dentro da biblioteca conta no limite de empréstimos? Com "Não", ele só conta no limite dos empréstimos locais. | Sim (Sim/Não) | `store/loan_simulator.rs:read`, `store/loans/mod.rs:limits`, `store/situation.rs:read` | balcão, SIP2 | `store/t/checkout_policy_choices/on_site.rs`, `domain/policy_on_site_oracle.rs` | não: `policy_on_site_oracle.rs` | Só faz algo com "empréstimo local" ligado; a tela não avisa. | não |
| A9 | `circulation.loans.switch_on_site` (SwitchOnSiteCheckouts): Quando o leitor leva emprestado o exemplar que usa dentro da biblioteca, o empréstimo local termina e o comum começa em um passo só? Com "Não", o balcão devolve o exemplar antes. | Não (Sim/Não) | `store/loans/mod.rs:holder` | balcão, SIP2 | `store/t/checkout_policy_choices/on_site.rs`, `domain/policy_on_site_oracle.rs`, `elzevir/t/on_site_choices/mod.rs` | não: `policy_on_site_oracle.rs` | Só faz algo com "empréstimo local" ligado. | não |
| A10 | `circulation.loans.on_site_when_blocked` (OnSiteCheckoutsForce): Quem está impedido de levar emprestado pode usar um exemplar dentro da biblioteca? Com "Sim", o empréstimo local segue mesmo com o que recusaria o comum, e o balcão é avisado do motivo. | Não (Sim/Não) | `store/loans/mod.rs:checked` | balcão | `store/t/checkout_policy_choices/on_site_use.rs`, `elzevir/t/on_site_choices/mod.rs` | **sim** | Só faz algo com "empréstimo local" ligado. | não |
| A11 | `circulation.high_holds.decrease_loan_high_holds` (decreaseLoanHighHolds): Quando muitos leitores esperam um título, o novo empréstimo dele deve ser mais curto? | Não (Sim/Não) | `store/loans/mod.rs:ask_for_shorter_loan`, `store/loans/mod.rs:shortened_loan` | balcão, SIP2 | `store/t/hold_rules/high_holds.rs`, `store/t/checkout_policy_choices/high_holds.rs`, `elzevir/t/loan_refusal_lines.rs` | não: `high_holds.pl` | Ligada sem os dois números abaixo não encurta nada. | não |
| A12 | `circulation.high_holds.decrease_loan_high_holds_control` (decreaseLoanHighHoldsControl): Como as reservas em espera são comparadas com o número abaixo? | `static` (2 opções) | `store/loans/mod.rs:shortened_loan` | balcão, SIP2 | `store/t/hold_rules/high_holds.rs`, `store/t/checkout_policy_choices/high_holds.rs` | não: `high_holds.pl` | sem problema | não |
| A13 | `circulation.high_holds.decrease_loan_high_holds_value` (decreaseLoanHighHoldsValue): Quantas reservas em espera são aceitas antes de o empréstimo ficar mais curto? | vazio (número inteiro) | `store/loans/mod.rs:shortened_loan` | balcão, SIP2 | `store/t/hold_rules/high_holds.rs`, `store/t/checkout_policy_choices/high_holds.rs`, `app/koha_prefs/mod.rs` (+2) | não: `high_holds.pl` | Vazio = 0. Só vale com a escolha principal ligada. | não |
| A14 | `circulation.high_holds.decrease_loan_high_holds_duration` (decreaseLoanHighHoldsDuration): Quantos dias dura o empréstimo mais curto, onde nenhuma regra de circulação o define? | vazio (número inteiro) | `store/loans/mod.rs:shortened_loan` | balcão, SIP2 | `store/t/hold_rules/high_holds.rs`, `store/t/checkout_policy_choices/high_holds.rs`, `web/circulation_choices/mod.rs` (+1) | não: `high_holds.pl` | Vazio e sem a regra "Prazo menor com muitas reservas", nada encurta. A regra vence esta escolha. | não |
| A15 | `circulation.high_holds.decrease_loan_high_holds_ignore_statuses` (decreaseLoanHighHoldsIgnoreStatuses): Quais exemplares ficam fora da contagem de exemplares reserváveis? | vazio (4 opções) | `store/loans/mod.rs:shortened_loan` | balcão, SIP2 | `store/t/hold_rules/high_holds.rs`, `store/t/checkout_policy_choices/high_holds.rs`, `app/koha_prefs/mod.rs` (+2) | não: `high_holds.pl` | sem problema | não |
| A16 | `circulation.holds.renew_when_copies_fill_holds` (AllowRenewalIfOtherItemsAvailable): Um empréstimo pode ser renovado quando outros exemplares na estante bastam para todos os que esperam pelo título? Com "Não", qualquer reserva que o exemplar poderia atender impede a renovação. | Não (Sim/Não) | `store/renewals.rs:on_hold` | balcão, OPAC, API, SIP2, rodada automática | `store/t/checkout_policy_choices/other_copies.rs`, `domain/policy_other_copies_oracle.rs` | não: `policy_other_copies_oracle.rs` | sem problema | não |
| A17 | `circulation.holds.later_day_blocks_renewal` (FutureHoldsBlockRenewals): A reserva feita para aquele exemplar também impede a renovação dele com essa mesma antecedência? | Não (Sim/Não) | `store/renewals.rs:on_hold` | balcão, OPAC, API, SIP2 | `store/t/checkout_policy_choices/hold_days.rs` | não: `future_holds.pl` | Só faz algo quando "quantos dias antes conta" é maior que zero (dito na pergunta). | não |
| A18 | `circulation.offline.offline_oldest_days` (só Elzevir): Quantos dias pode ter uma linha do arquivo de um balcão sem conexão antes de esperar por uma pessoa? No máximo 365: um número maior vale 365. | `30` (número inteiro) | `store/offline/mod.rs:oldest` | balcão | `store/t/offline.rs`, `elzevir/t/modules.rs`, `elzevir/t/offline_pages.rs` | não se aplica (só existe no Elzevir) | sem problema | não |
| A19 | `opac.account.renewals` (OpacRenewalAllowed): Os leitores renovam os empréstimos pelo OPAC? | Sim (Sim/Não) | `web/opac_closed.rs:gate` | OPAC | `elzevir/t/closed_catalog/mod.rs` | **sim** | A tela diz que decide só no OPAC, mas também fecha a renovação pela API. | não |
| A20 | `circulation.enrolment.enrolment_renewal_base` (BorrowerRenewalPeriodBase): A partir de quando a inscrição renovada conta o novo período? | `now` (3 opções) | `web/opac_self_renewal.rs:read`, `web/opac_self_renewal.rs:renew`, `web/patron_enrolment.rs:renew` | balcão | `store/t/koha_migration.rs`, `store/t/checkout_policy_choices/file_values.rs`, `domain/policy_tests.rs` (+3) | **sim** | A tela diz que decide só no balcão, mas também vale quando o leitor renova a própria inscrição no OPAC. | não |
| A21 | `circulation.enrolment.update_expiry_date_on_category_change` (UpdateExpiryDateOnCategoryChange): Quando um leitor muda de categoria, a inscrição passa a terminar quando a nova categoria determina, contando do dia da mudança? | `softyes` (4 opções) | `elzevir/age_run.rs:moved`, `web/patron_form_rules.rs:category_move` | balcão | `store/t/patron_form.rs`, `elzevir/t/patron_form_page.rs` | **sim** | sem problema | não |

##### Dinheiro (33)

| nº | identificador (1) e pergunta da tela | padrão (2) | quem lê (4) | onde o efeito aparece (5 e 9) | testes (11) | falta comparar com o Koha? (12) | ponto cego (13) | Paulo? (14) |
|---|---|---|---|---|---|---|---|---|
| A22 | `circulation.debt.checkout_debt_limit` (noissuescharge): A partir de qual dívida o leitor não pode emprestar? | 5,00 (valor ou "sem limite") | `domain/situation.rs:of`, `sip2/server/patron.rs:find`, `store/circulation_settings.rs:impact`, `store/loans/mod.rs:checked`, `store/overdue_fines.rs:update_overdue_fine` e mais 2 | balcão, SIP2 | `store/t/self_renewal.rs`, `store/t/checkout_policy_choices/debt_limits.rs`, `store/t/checkout_policy_choices/desk_blocks.rs` (+10) | não: `policy_debt_oracle.rs` | Aceita exceção por unidade e por categoria. Exatamente 5,00 ainda empresta; só acima bloqueia (igual ao Koha). A multa que ainda está crescendo só conta depois da cobrança diária. | Sim: 5,00 é o valor do Koha, não da biblioteca |
| A23 | `circulation.debt.renewal_debt_limit` (FineNoRenewals): A partir de qual saldo devedor o leitor não pode renovar? | 100,00 (valor ou "sem limite") | `domain/situation.rs:of`, `store/circulation_settings.rs:impact`, `store/loan_desk.rs:loans`, `store/renewals.rs:auto_renew_loan`, `store/renewals.rs:check` e mais 3 | balcão, OPAC, API, SIP2, rodada automática | `store/t/checkout_policy_choices/debt_limits.rs`, `store/t/checkout_policy_choices/overdue_ends.rs`, `store/t/checkout_policy_choices/expired_patron.rs` (+9) | não: `policy_automatic_by_hand_oracle.rs` | Sem exceção por unidade ou categoria, ao contrário do teto do empréstimo. | Sim: 100,00 é vinte vezes o teto do empréstimo |
| A24 | `circulation.debt.hold_debt_limit` (maxoutstanding): A partir de qual dívida o leitor não pode fazer reservas no OPAC e na API? | 5,00 (valor ou "sem limite") | `domain/situation.rs:of`, `sip2/server/hold.rs:place`, `store/circulation_settings.rs:impact`, `store/holds.rs:check_rules`, `store/holds.rs:rules_answer` | OPAC, API | `store/t/checkout_policy_choices/debt.rs`, `domain/policy_tests.rs`, `domain/policy_debt_oracle.rs` (+2) | não: `policy_debt_oracle.rs` | Vale para o leitor (OPAC, API e SIP2); no balcão não bloqueia (igual ao Koha). | não |
| A25 | `circulation.debt.overdue_fine_cap` (MaxFine): Qual é o máximo que um leitor pode dever em multas por atraso ao mesmo tempo? | sem teto (valor ou "sem limite") | `domain/situation.rs:of`, `sip2/server/patron.rs:find`, `store/circulation_settings.rs:impact`, `store/loans/mod.rs:checked`, `store/overdue_fines.rs:update_overdue_fine` e mais 1 | balcão, SIP2, rodada automática | `store/t/checkout_policy_choices/debt.rs`, `store/t/checkout_policy_choices/renewal_fines.rs`, `domain/policy_tests.rs` (+3) | não: `policy_debt_oracle.rs` | Nome parecido com a regra "Teto das multas de atraso": esta é por leitor, a regra é por empréstimo. As duas valem juntas, a menor ganha. | não |
| A26 | `circulation.debt.require_payment_method` (RequirePaymentType): O balcão precisa informar a forma ao receber um pagamento? Com "Sim" e nenhuma forma no cadastro, nenhum pagamento é recebido. | Não (Sim/Não) | `store/accounts.rs:pay`, `store/offline/mod.rs:pay` | balcão | `store/t/checkout_payment_methods/mod.rs`, `elzevir/t/sip2_payments/mod.rs`, `elzevir/t/payment_methods_page/mod.rs` | não: `payment_method.pl` | O terminal manda a própria forma; se ela não está no cadastro, o pagamento é recusado. | não |
| A27 | `circulation.debt.receipt_numbering` (AutoCreditNumber): Como os recibos são numerados? O número é dado quando o crédito é registrado, e nenhum número fica em dois recibos. | `line` (4 opções) | `store/receipt_numbers.rs:give`, `web/credit_receipt.rs:print` | balcão, SIP2 | `store/schema_tests.rs`, `store/t/receipt_numbers.rs`, `elzevir/t/koha_cash.rs` (+1) | não: `receipt_number.pl` | sem problema | não |
| A28 | `circulation.debt.numbered_credits` (só Elzevir): Quais créditos levam número próprio, quando os recibos são numerados? Os outros mostram a linha da conta. | `PAYMENT` (13 opções) | `store/receipt_numbers.rs:give` | balcão, SIP2 | `store/schema_tests.rs`, `store/t/receipt_numbers.rs`, `elzevir/t/koha_cash.rs` | não se aplica (só existe no Elzevir) | Sem efeito quando "numeração" é por linha. | não |
| A29 | `circulation.debt.confirm_rental_fee` (RentalFeesCheckoutConfirmation): O balcão confirma antes de emprestar um exemplar que tem tarifa? | Não (Sim/Não) | `store/loans/mod.rs:ask_rental_fee` | balcão, SIP2 | `store/t/checkout_policy_choices/rental_fees.rs`, `elzevir/t/sip2_server.rs`, `elzevir/t/rental_fees/mod.rs` | não: `rental_fees.pl` | sem problema | não |
| A30 | `circulation.debt.list_asks_debt_once` (IssuingInProcess): Quando vários exemplares são emprestados de uma lista, as tarifas deles podem fazer o leitor passar do limite de dívida? Depois do primeiro emprestado, a dívida não é mais verificada para o resto da lista. | Não (Sim/Não) | `store/loans/mod.rs:debts_asked` | balcão | `store/t/checkout_policy_choices/rental_fees.rs`, `elzevir/t/rental_fees/mod.rs` | não: `debt_matrix.pl` | sem problema | não |
| A31 | `circulation.debt.charge_lost_items` (WhenLostChargeReplacementFee): O leitor é cobrado quando perde um exemplar? Com "Sim", o preço de reposição e a tarifa de processamento vão para a conta dele. | Sim (Sim/Não) | `store/item_status.rs:lose`, `store/long_overdue.rs:mark_long_overdue`, `store/lost_found.rs:give_back`, `store/return_claims.rs:claim_choices`, `store/return_claims.rs:make` | balcão, rodada automática | `store/t/return_claims.rs`, `store/t/checkout_policy_choices/lost_items.rs`, `elzevir/t/return_claims_page/mod.rs` | não: `lost_items.pl` | Sem preço no exemplar nem preço padrão na política, e sem tarifa de processamento, a perda não cobra nada. | Sim: vem ligado |
| A32 | `circulation.debt.forgive_lost_item_fine` (WhenLostForgiveFine): Quando um exemplar é dado como perdido, a multa por atraso que ainda se deve por ele é perdoada? | Não (Sim/Não) | `store/item_status.rs:lose`, `store/long_overdue.rs:mark_long_overdue`, `store/lost_found.rs:give_back`, `store/return_claims.rs:make` | balcão, rodada automática | `store/t/return_claims.rs`, `store/t/checkout_policy_choices/lost_items.rs`, `elzevir/t/return_claims_page/mod.rs` | não: `lost_items.pl` | sem problema | não |
| A33 | `circulation.debt.lost_refund_days` (NoRefundOnLostReturnedItemsAge): A partir de quantos dias depois da perda o exemplar que volta não devolve dinheiro? Zero não limita. | vazio (número inteiro) | `store/item_status.rs:lose`, `store/long_overdue.rs:mark_long_overdue`, `store/lost_found.rs:give_back`, `store/return_claims.rs:make` | balcão, SIP2 | `store/t/return_claims.rs`, `store/t/checkout_policy_choices/lost_items.rs` | não: `lost_items.pl` | Zero não limita. Na regra parecida do Koha, vazio também não limita. | não |
| A34 | `circulation.debt.paid_lost_refund_days` (NoRefundOnLostFinesPaidAge): Depois de quantos dias uma reposição já paga deixa de ser devolvida quando o exemplar volta? Zero não limita. | vazio (número inteiro) | `store/item_status.rs:lose`, `store/long_overdue.rs:mark_long_overdue`, `store/lost_found.rs:give_back`, `store/return_claims.rs:make` | balcão, SIP2 | `store/t/checkout_policy_choices/lost_items.rs` | não: `lost_items.pl` | Zero não limita. | não |
| A35 | `circulation.debt.auto_use_credits` (AccountAutoReconcile): Quando um crédito é lançado, uma cobrança é feita ou um exemplar perdido é reembolsado, os créditos do leitor pagam sozinhos o que ele deve? Com "Não", o balcão os usa pela conta. | Não (Sim/Não) | `store/accounts.rs:post_manual`, `store/lost_found.rs:use_credits` | balcão, SIP2 | `store/t/return_claims.rs`, `store/t/checkout_manual_entries/mod.rs`, `store/t/checkout_policy_choices/lost_items.rs` | não: `cash_register.pl` | sem problema | não |
| A36 | `circulation.debt.credits_lower_renewal_debt` (FineNoRenewalsIncludeCredits): O crédito ainda não usado diminui a dívida que impede renovar? Com "Não", o que o leitor deve conta inteiro até o crédito ser usado. | Sim (Sim/Não) | `domain/situation.rs:of`, `store/loan_desk.rs:loans`, `store/renewals.rs:auto_renew_loan`, `store/renewals.rs:check`, `store/renewals.rs:facts` e mais 2 | balcão, OPAC, API, SIP2, rodada automática | `store/t/checkout_policy_choices/expired_patron.rs`, `store/t/checkout_policy_choices/renew_when_paid.rs`, `domain/policy_expired_patron_oracle.rs` | não: `policy_expired_patron_oracle.rs` | sem problema | não |
| A37 | `circulation.debt.debt_blocks_automatic_renewal` (FineNoRenewalsBlockAutoRenew): A renovação automática recusa, antes de qualquer outra coisa, os empréstimos de quem deve mais que o limite para renovar? Com "Sim" e sem limite para renovar, qualquer dívida recusa. Com "Não", o limite continua valendo, depois da data e do número de renovações. | Não (Sim/Não) | `domain/situation.rs:of`, `store/loan_desk.rs:loans`, `store/renewals.rs:auto_renew_loan`, `store/renewals.rs:check`, `store/renewals.rs:facts` e mais 2 | rodada automática | `store/t/checkout_policy_choices/overdue_ends.rs`, `domain/policy_overdue_ends_oracle.rs`, `domain/policy_expired_patron_oracle.rs` (+1) | não: `policy_automatic_by_hand_oracle.rs` | sem problema | não |
| A38 | `circulation.cash.difference_closed_alone` (só Elzevir): Até que diferença quem contou o caixa pode fechá-lo sem outra pessoa? Acima dela, quem dá o motivo tem de ser outra pessoa. Deixe vazio para não haver limite. | vazio (valor ou "sem limite") | `store/cash/mod.rs:second_person` | balcão | `store/schema_tests.rs`, `store/t/cash_register.rs` | não se aplica (só existe no Elzevir) | Vazio = sem limite: quem contou o caixa fecha sozinho com qualquer diferença (dito na pergunta). | Sim, se a biblioteca usar o caixa |
| A39 | `circulation.cash.require_cash_session` (RequireCashRegister): Todo pagamento precisa de um caixa aberto, e não só o pagamento em dinheiro? | Não (Sim/Não) | `store/cash/lines.rs:demand` | balcão | `store/schema_tests.rs`, `store/t/cash_register.rs` | não: `cash_register.pl` | Só vale com o módulo de caixa em uso. | não |
| A40 | `circulation.closed_days.fines_calendar` (finesCalendar): Os dias em que a biblioteca está fechada contam na multa por atraso? | `noFinesWhenClosed` (2 opções) | `store/overdue_fines.rs:overdue_fine`, `store/overdue_fines.rs:update_overdue_fine`, `store/renewals.rs:settle_fine`, `store/returns.rs:fine_late`, `store/returns.rs:suspend_late` | balcão, SIP2, rodada automática | `store/t/checkout_policy_choices/closed_days.rs`, `store/t/checkout_policy_choices/level_exceptions.rs`, `domain/fine.rs` (+6) | não: `policy_fines_oracle.rs` | Aceita exceção por unidade. Vale o calendário da unidade que dá a multa. | não |
| A41 | `circulation.closed_days.fines_include_grace_period` (FinesIncludeGracePeriod): Quando o empréstimo passa da carência, a multa conta também os dias da carência? | Sim (Sim/Não) | `store/overdue_fines.rs:overdue_fine`, `store/overdue_fines.rs:update_overdue_fine`, `store/renewals.rs:settle_fine`, `store/returns.rs:fine_late` | balcão, SIP2, rodada automática | `store/t/checkout_policy_choices/closed_days.rs`, `domain/policy_fines_oracle.rs` | não: `policy_fines_oracle.rs` | sem problema | não |
| A42 | `circulation.closed_days.charge_fines_on_closed_days` (ChargeFinesOnClosedDays): A cobrança diária de multas cobra nos dias em que a biblioteca está fechada? A devolução atrasada sempre cobra a sua multa. | Não (Sim/Não) | `store/overdue_fines.rs:overdue_fine`, `store/overdue_fines.rs:update_overdue_fine`, `store/renewals.rs:settle_fine`, `store/returns.rs:fine_late` | balcão, SIP2, rodada automática | `store/t/checkout_policy_choices/closed_days.rs`, `store/t/checkout_policy_choices/level_exceptions.rs`, `domain/policy_fines_oracle.rs` | não: `policy_fines_oracle.rs` | Aceita exceção por unidade. Só trata da cobrança diária; a devolução em dia fechado cobra sempre (dito na pergunta). | não |
| A43 | `circulation.closed_days.rental_skips_closed_days` (só Elzevir): Os dias em que a biblioteca fecha ficam de graça na tarifa de empréstimo cobrada por dia ou por hora? | Sim (Sim/Não) | `store/rental_fees.rs:fees` | balcão, OPAC, API, SIP2, rodada automática | `store/t/checkout_policy_choices/rental_fees.rs`, `elzevir/t/koha_switch_page.rs` | não se aplica (só existe no Elzevir) | sem problema | não |
| A44 | `circulation.holds.hold_fee_mode` (HoldFeeMode): Quando o leitor paga a tarifa de uma reserva? O valor vem das regras de circulação; sem regra, não há tarifa. | `not_always` (3 opções) | `store/hold_fees.rs:at_checkout`, `store/hold_fees.rs:at_placement`, `store/hold_fees.rs:preview`, `store/hold_requests.rs:fees_of` | balcão, OPAC, API, SIP2 | `store/t/hold_rules/any_edition.rs`, `store/t/checkout_policy_choices/undo.rs`, `store/t/checkout_policy_choices/hold_fees.rs` (+3) | não: `hold_fees.pl` | sem problema | não |
| A45 | `circulation.holds.title_hold_fee` (TitleHoldFeeStrategy): Quando os exemplares de um título têm tarifas de reserva diferentes, qual delas vale para a reserva do título? | `highest` (3 opções) | `store/hold_fees.rs:preview`, `store/hold_requests.rs:fees_of`, `store/holds.rs:place` | balcão, OPAC, API | `store/t/checkout_policy_choices/hold_fees.rs` | não: `hold_fees.pl` | sem problema | não |
| A46 | `circulation.holds.any_edition_fee_each` (só Elzevir): Quando o leitor pede qualquer edição de um título, cobrar a tarifa de reserva uma vez para cada edição? Sem isto, o pedido tem uma tarifa só. | Não (Sim/Não) | `store/hold_requests.rs:fees_of` | balcão, OPAC, API | `store/t/hold_rules/any_edition.rs` | não se aplica (só existe no Elzevir) | sem problema | não |
| A47 | `circulation.enrolment.fee_on_category_change` (FeeOnChangePatronCategory): O leitor que muda de categoria paga a tarifa de inscrição da nova? O valor vem das regras de circulação; sem regra não há tarifa. | Sim (Sim/Não) | `store/enrolment_fees.rs:charge`, `web/enrolment_fee.rs:on_change` | balcão, rodada automática | `store/t/enrolment_fees.rs`, `elzevir/t/enrolment_fee_page.rs` | não: `enrolment_fees.pl` | sem problema | não |
| A48 | `circulation.offline.offline_payments` (só Elzevir): O arquivo de um balcão sem conexão pode trazer pagamentos? | Sim (Sim/Não) | `store/offline/mod.rs:act` | balcão | `store/t/offline.rs` | não se aplica (só existe no Elzevir) | Vem ligado: um arquivo de balcão pode lançar pagamentos. | Sim |
| A49 | `circulation.return_claims.claim_returned_charge_fee` (ClaimReturnedChargeFee): Quando o leitor diz que já devolveu um livro emprestado, a perda do livro é cobrada na hora? | `ask` (3 opções) | `store/return_claims.rs:claim_choices`, `store/return_claims.rs:make` | balcão | `store/t/return_claims.rs`, `elzevir/t/return_claims_page/mod.rs` | não: `return_claims.pl` | sem problema | não |
| A50 | `circulation.return_claims.claim_returned_term_days` (só Elzevir): Quando o leitor diz que devolveu, depois de quantos dias o livro ainda procurado é dado por perdido? Zero espera pela equipe. | vazio (número inteiro) | `store/return_claims.rs:claim_choices`, `store/return_claims.rs:claims_due`, `elzevir/task_works.rs:switch` | balcão | `store/t/return_claims.rs`, `elzevir/t/return_claims_page/mod.rs` | não se aplica (só existe no Elzevir) | Parecida com `[circulation.long_overdue]` do arquivo: as duas dão o livro por perdido e cobram, por caminhos diferentes. | não |
| A51 | `circulation.lost_items.update_item_lost_status_when_paid` (UpdateItemLostStatusWhenPaid): Qual número de situação de perdido o exemplar recebe quando a perda é paga por inteiro? Zero mantém a que ele tem. | `0` (número inteiro) | `store/loss_settled.rs:loss_settled` | balcão | `store/t/return_claims.rs` | não: `return_claims.pl` | sem problema | não |
| A52 | `circulation.lost_items.update_item_lost_status_when_writeoff` (UpdateItemLostStatusWhenWriteoff): Qual número de situação de perdido o exemplar recebe quando a perda é abonada? Zero mantém a que ele tem. | `0` (número inteiro) | `store/loss_settled.rs:loss_settled` | balcão | `store/t/return_claims.rs` | não: `return_claims.pl` | sem problema | não |
| A53 | `technical.acquisitions.fund_values_include_tax` (CalculateFundValuesIncludingTax): As verbas somam os preços com imposto? | Sim (Sim/Não) | `elzevir/verify_cli.rs:run`, `web/budget_line_move.rs:save`, `web/funds.rs:page`, `web/order_line_pages.rs:fund_part`, `web/order_line_pages.rs:include_tax` e mais 11 | acervo | `store/t/checkout_policy_choices/acquisitions.rs`, `app/koha_prefs/mod.rs`, `elzevir/config/mod.rs` | não: `acquisitions-count.sql` | sem problema | não |
| A54 | `technical.acquisitions.price_rounding` (OrderPriceRounding): Como os preços unitários são arredondados antes de multiplicar pela quantidade? | `exact` (2 opções) | `elzevir/verify_cli.rs:run`, `web/basket_group_order.rs:order_of`, `web/baskets.rs:basket_lines`, `web/budget_line_move.rs:save`, `web/funds.rs:page` e mais 18 | acervo | `domain/technical_policy.rs`, `app/koha_prefs/mod.rs`, `elzevir/config/mod.rs` (+1) | não: `acquisitions-count.sql` | sem problema | não |

##### Bloqueios, suspensões e exceções do balcão (34)

| nº | identificador (1) e pergunta da tela | padrão (2) | quem lê (4) | onde o efeito aparece (5 e 9) | testes (11) | falta comparar com o Koha? (12) | ponto cego (13) | Paulo? (14) |
|---|---|---|---|---|---|---|---|---|
| A55 | `circulation.desk_blocks.allow_fine_override` (AllowFineOverride): Acima do teto de dívida para empréstimo, quem tem a permissão de exceção no balcão pode emprestar mesmo assim, dando um motivo? | Não (Sim/Não) | `app/desk_exceptions.rs:block_matrix`, `domain/situation.rs:of`, `sip2/server/patron.rs:find`, `store/loans/mod.rs:checked`, `store/overdue_fines.rs:update_overdue_fine` e mais 1 | balcão, SIP2 | `store/schema_tests.rs`, `store/t/checkout_policy_choices/desk_blocks.rs`, `store/t/checkout_policy_choices/file_values.rs` (+4) | não: `policy_desk_blocks_oracle.rs` | sem problema | não |
| A56 | `circulation.desk_blocks.all_fines_need_override` (AllFinesNeedOverride): Abaixo do teto de dívida para empréstimo, o balcão precisa confirmar antes de emprestar a um leitor que deve algo? Com "Não", o balcão só é avisado. | Sim (Sim/Não) | `app/desk_exceptions.rs:block_matrix`, `domain/situation.rs:of`, `sip2/server/patron.rs:find`, `store/loans/mod.rs:checked`, `store/overdue_fines.rs:update_overdue_fine` e mais 1 | balcão, SIP2 | `store/schema_tests.rs`, `store/t/checkout_policy_choices/desk_blocks.rs`, `store/t/checkout_policy_choices/rental_fees.rs` (+3) | não: `policy_desk_blocks_oracle.rs` | sem problema | não |
| A57 | `circulation.desk_blocks.allow_too_many_override` (AllowTooManyOverride): Quando o leitor já tem todos os empréstimos que as regras permitem, quem tem a permissão de exceção no balcão pode emprestar mesmo assim, dando um motivo? | Sim (Sim/Não) | `app/desk_exceptions.rs:block_matrix`, `domain/situation.rs:of`, `store/loans/mod.rs:checked` | balcão, SIP2 | `store/t/checkout_policy_choices/desk_blocks.rs`, `domain/checkout.rs`, `domain/situation_tests.rs` (+3) | não: `policy_checkout_blocks_oracle.rs` | sem problema | não |
| A58 | `circulation.desk_blocks.allow_not_for_loan_override` (AllowNotForLoanOverride): Quem tem a permissão de exceção no balcão pode emprestar um exemplar não emprestável, dando um motivo? | Não (Sim/Não) | `app/desk_exceptions.rs:block_matrix`, `domain/situation.rs:of`, `store/loans/mod.rs:checked` | balcão, SIP2 | `store/t/interlibrary_requests/sendings.rs`, `store/t/interlibrary_requests/koha_item.rs`, `store/t/checkout_policy_choices/desk_blocks.rs` (+5) | não: `policy_checkout_blocks_oracle.rs` | sem problema | não |
| A59 | `circulation.desk_blocks.allow_hold_policy_override` (AllowHoldPolicyOverride): Quem tem a permissão de exceção no balcão pode fazer uma reserva que as regras recusam, dando um motivo? | Não (Sim/Não) | `app/desk_exceptions.rs:refused_hold_row`, `store/holds.rs:check_rules` | balcão | `store/t/checkout_policy_choices/hold_override.rs`, `app/desk_exceptions.rs`, `elzevir/t/hold_exceptions/mod.rs` | não: `hold_override.pl` | sem problema | não |
| A60 | `circulation.desk_blocks.allow_renewal_limit_override` (AllowRenewalLimitOverride): Quem tem a permissão de exceção no balcão pode renovar além do número de renovações, antes da primeira data ou para um leitor suspenso, dando um motivo? | Não (Sim/Não) | `app/desk_exceptions.rs:renewal_row`, `app/desk_exceptions.rs:restricted_renewal_row`, `domain/situation.rs:of`, `store/loan_desk.rs:loans`, `store/renewals.rs:auto_renew_loan` e mais 4 | balcão | `store/t/checkout_policy_choices/renewal_exceptions.rs`, `domain/policy_renewal_exceptions_oracle.rs`, `app/desk_exceptions.rs` (+1) | não: `policy_renewal_exceptions_oracle.rs` | sem problema | não |
| A61 | `circulation.desk_blocks.allow_renewal_debt_override` (AllowFineOverrideRenewing): Quem tem a permissão de exceção no balcão pode renovar para um leitor que deve mais que o teto de dívida para renovação, dando um motivo? | Não (Sim/Não) | `app/desk_exceptions.rs:renewal_row`, `domain/situation.rs:of`, `store/loan_desk.rs:loans`, `store/renewals.rs:auto_renew_loan`, `store/renewals.rs:check` e mais 3 | balcão | `store/t/checkout_policy_choices/renewal_exceptions.rs`, `domain/policy_renewal_exceptions_oracle.rs`, `app/desk_exceptions.rs` | não: `policy_renewal_exceptions_oracle.rs` | sem problema | não |
| A62 | `circulation.desk_blocks.allow_renewal_on_hold_override` (AllowRenewalOnHoldOverride): Quem tem a permissão de exceção no balcão pode renovar um exemplar que uma reserva espera, dando um motivo? | Não (Sim/Não) | `app/desk_exceptions.rs:renewal_row`, `domain/situation.rs:of`, `store/loan_desk.rs:loans`, `store/renewals.rs:auto_renew_loan`, `store/renewals.rs:check` e mais 3 | balcão | `store/t/checkout_policy_choices/renewal_exceptions.rs`, `domain/policy_renewal_exceptions_oracle.rs`, `app/desk_exceptions.rs` | não: `policy_renewal_exceptions_oracle.rs` | sem problema | não |
| A63 | `circulation.desk_blocks.renewal_exception_passes_rest` (só Elzevir): Quando uma exceção no balcão renova apesar de um motivo, ela também passa pelos outros sem avisar? Com "Não", o balcão é avisado do motivo seguinte, como uma reserva que espera o exemplar, e a exceção só passa por ele se uma resposta acima permitir. | Não (Sim/Não) | `domain/situation.rs:of`, `store/loan_desk.rs:loans`, `store/renewals.rs:auto_renew_loan`, `store/renewals.rs:check`, `store/renewals.rs:facts` e mais 2 | balcão | `domain/policy_renewal_exceptions_oracle.rs` | não se aplica (só existe no Elzevir) | sem problema | não |
| A64 | `circulation.desk_blocks.lost_item_checkout` (IssueLostItem): O que o balcão faz ao emprestar um exemplar marcado como perdido? | `alert` (3 opções) | `app/desk_exceptions.rs:lost_item_row`, `domain/situation.rs:of`, `store/loans/mod.rs:checked` | balcão, SIP2 | `store/t/interlibrary_requests/sendings.rs`, `store/t/checkout_policy_choices/desk_blocks.rs`, `domain/policy_checkout_blocks_oracle.rs` (+1) | não: `policy_checkout_blocks_oracle.rs` | sem problema | não |
| A65 | `circulation.desk_blocks.auto_return_checked_out` (AutoReturnCheckedOutItems): Quando se empresta um exemplar que ainda está com outro leitor, o balcão devolve e empresta sem perguntar? Com "Não", o balcão pede confirmação antes. | Não (Sim/Não) | `app/desk_exceptions.rs:block_matrix`, `domain/situation.rs:of`, `store/circulation_rules.rs:apply`, `store/loan_desk.rs:would_lend`, `store/loans/mod.rs:checked` | balcão | `store/t/checkout_policy_choices/auto_return.rs`, `domain/checkout.rs`, `domain/policy_auto_return_oracle.rs` (+2) | não: `policy_auto_return_oracle.rs` | sem problema | não |
| A66 | `circulation.desk_blocks.allow_several_copies` (AllowMultipleIssuesOnABiblio): O leitor pode levar um segundo exemplar de um título que já está com ele? Com "Não", o balcão pede confirmação. Fascículos de uma assinatura nunca contam. | Sim (Sim/Não) | `app/desk_exceptions.rs:several_copies_row`, `domain/situation.rs:of`, `store/loans/mod.rs:checked` | balcão, SIP2 | `store/t/checkout_policy_choices/previous_loan.rs`, `store/t/checkout_policy_choices/several_copies.rs`, `domain/policy_several_copies_oracle.rs` (+1) | não: `policy_several_copies_oracle.rs` | sem problema | não |
| A67 | `circulation.desk_blocks.overdues_block_checkout` (OverduesBlockCirc): O que o balcão faz quando o leitor tem empréstimo atrasado e quer levar mais um? Um leitor suspenso é recusado antes desta pergunta. | `noblock` (3 opções) | `app/desk_exceptions.rs:overdue_checkout_row`, `domain/situation.rs:of`, `store/loans/mod.rs:checked` | balcão, SIP2 | `store/t/checkout_policy_choices/patron_blocks.rs`, `domain/policy_patron_blocks_oracle.rs`, `app/desk_exceptions.rs` | não: `policy_patron_blocks_oracle.rs` | Padrão do Koha: quem tem livro atrasado continua pegando livros. | Sim |
| A68 | `circulation.desk_blocks.younger_than_audience` (AgeRestrictionMarker): O que o balcão faz quando o leitor é mais novo que o público-alvo da obra, como "14 anos" ou "não recomendado para menores de 16 anos"? Com pergunta ou recusa aqui, a reserva do título também é recusada. Sem data de nascimento, nada é perguntado. | `noblock` (3 opções) | `app/desk_exceptions.rs:too_young_row`, `domain/situation.rs:of`, `store/loans/mod.rs:checked`, `store/loans/mod.rs:younger_than` | balcão, OPAC, API, SIP2 | `store/t/checkout_policy_choices/younger_patron.rs`, `domain/checkout.rs`, `domain/policy_audience_oracle.rs` (+3) | não: `policy_audience_oracle.rs` | Leitor sem data de nascimento passa sem aviso. | Sim, se houver público infantil |
| A69 | `circulation.desk_blocks.ask_previous_loan` (CheckPrevCheckout): O balcão pede confirmação quando o leitor já pegou o título antes? Só pergunta dos leitores que escolheram guardar o histórico de leitura; dos outros a biblioteca não sabe. | `hardno` (2 opções) | `app/desk_exceptions.rs:had_before_row`, `domain/situation.rs:of`, `store/loans/mod.rs:checked`, `store/loans/mod.rs:previous_loan` | balcão, SIP2 | `store/t/checkout_policy_choices/previous_loan.rs`, `domain/checkout.rs`, `app/desk_exceptions.rs` (+1) | não: `previous_loan.pl` | Só pergunta de quem guarda histórico de leitura (dito na pergunta). | não |
| A70 | `circulation.desk_blocks.previous_loan_days` (CheckPrevCheckoutDelay): Quantos dias para trás o balcão procura um título que o leitor já pegou? Com 0, olha todo o histórico de leitura guardado. | `0` (número inteiro) | `store/loans/mod.rs:previous_loan` | balcão, SIP2 | `store/t/checkout_policy_choices/previous_loan.rs` | não: `previous_loan.pl` | Sem efeito quando a pergunta anterior está em "nunca". | não |
| A71 | `circulation.desk_blocks.restriction_blocks_renewing` (RestrictionBlockRenewing): O leitor suspenso é impedido de renovar o que já está com ele? Vale também para a renovação automática e o autoatendimento. Na própria conta, o leitor suspenso sempre é enviado ao balcão. | Não (Sim/Não) | `app/desk_exceptions.rs:restricted_renewal_row`, `domain/situation.rs:of`, `store/loan_desk.rs:loans`, `store/renewals.rs:auto_renew_loan`, `store/renewals.rs:check` e mais 3 | balcão, OPAC, API, SIP2, rodada automática | `store/t/checkout_policy_choices/patron_blocks.rs`, `domain/policy_patron_blocks_oracle.rs`, `domain/policy_renewal_exceptions_oracle.rs` (+1) | não: `policy_patron_blocks_oracle.rs` | sem problema | não |
| A72 | `circulation.desk_blocks.block_withdrawn_returns` (BlockReturnOfWithdrawnItems): O balcão recusa a devolução de um exemplar retirado do acervo? Recusar deixa o empréstimo aberto para o leitor, com a multa correndo. Com "Não", o exemplar é devolvido e o balcão é avisado. | Sim (Sim/Não) | `app/desk_exceptions.rs:block_matrix`, `store/loans/mod.rs:return_first`, `store/offline/mod.rs:take_back`, `store/returns.rs:checkin` | balcão, SIP2 | `store/t/checkout_policy_choices/checkin_blocks.rs`, `domain/policy_checkin_blocks_oracle.rs`, `app/desk_exceptions.rs` (+1) | não: `policy_checkin_blocks_oracle.rs` | sem problema | não |
| A73 | `circulation.desk_blocks.block_lost_returns` (BlockReturnOfLostItems): O balcão recusa a devolução de um exemplar marcado como perdido, que continua perdido e emprestado? Com "Não", ele é devolvido e encontrado, e vale a regra de reembolso. | Não (Sim/Não) | `app/desk_exceptions.rs:block_matrix`, `store/loans/mod.rs:return_first`, `store/offline/mod.rs:take_back`, `store/returns.rs:checkin` | balcão, SIP2 | `store/t/checkout_policy_choices/checkin_blocks.rs`, `domain/policy_checkin_blocks_oracle.rs`, `app/desk_exceptions.rs` | não: `policy_checkin_blocks_oracle.rs` | sem problema | não |
| A74 | `circulation.desk_blocks.overdues_block_renewing` (OverduesBlockRenewing): Quando um leitor tem empréstimos em atraso, quais renovações são recusadas? Uma conta com a permissão Exceções no balcão ainda pode renovar, dando um motivo. | `allow` (3 opções) | `app/desk_exceptions.rs:overdue_renewal_row`, `domain/situation.rs:of`, `store/circulation_settings.rs:impact`, `store/loan_desk.rs:loans`, `store/renewals.rs:auto_renew_loan` e mais 4 | balcão, OPAC, API, SIP2, rodada automática | `store/t/checkout_policy_choices/library_profiles.rs`, `store/t/checkout_policy_choices/overdue_renewals.rs`, `domain/policy_overdue_oracle.rs` (+6) | não: `policy_overdue_oracle.rs` | sem problema | não |
| A75 | `circulation.desk_blocks.restrict_failed_notices` (RestrictPatronsWithFailedNotices): Um leitor fica impedido de pegar emprestado quando um aviso falha porque o e-mail ou o celular dele falta ou está errado? O impedimento dura até a equipe retirar. | Não (Sim/Não) | `store/restrictions.rs:restrict_for_failed_notice` | balcão, OPAC, API, SIP2, rodada automática | `store/t/event_notices/failed.rs` | não: `failed_notice_restrictions.pl` | sem problema | não |
| A76 | `circulation.desk_blocks.overdue_restriction_end` (AutoRemoveOverduesRestrictions): Quando a suspensão feita por um aviso de atraso termina sozinha? | `no` (3 opções) | `store/notices.rs:end_overdue_restriction` | balcão, SIP2, rodada automática | `store/t/return_claims.rs`, `store/t/checkout_policy_choices/overdue_ends.rs`, `domain/policy_overdue_ends_oracle.rs` | não: `policy_overdue_ends_oracle.rs` | sem problema | não |
| A77 | `circulation.desk_blocks.block_withdrawing_when` (PreventWithdrawingItemsStatus): Quando um exemplar não pode ser retirado do acervo? Sem nada marcado, o exemplar é retirado mesmo emprestado ou a caminho de outra biblioteca. | vazio (2 opções) | `app/desk_exceptions.rs:withdrawal_row`, `store/item_status.rs:kept_from_withdrawal` | balcão | `store/t/checkout_policy_choices/withdrawal.rs`, `domain/policy_withdrawal_oracle.rs`, `app/desk_exceptions.rs` | não: `policy_withdrawal_oracle.rs` | sem problema | não |
| A78 | `circulation.desk_blocks.allow_held_item_checkout` (AllowHoldCheckoutOverride): O balcão pode emprestar, depois de confirmar, um exemplar reservado para outro leitor? Com "Não", o empréstimo é recusado enquanto a reserva espera. | Sim (Sim/Não) | `app/desk_exceptions.rs:held_item_row`, `domain/situation.rs:of`, `store/circulation_rules.rs:apply`, `store/loan_desk.rs:would_lend`, `store/loans/mod.rs:checked` | balcão | `store/t/checkout_policy_choices/held_items.rs`, `app/desk_exceptions.rs`, `elzevir/t/sip2_choices/mod.rs` | **sim** | sem problema | não |
| A79 | `circulation.closed_days.suspensions_calendar` (SuspensionsCalendar): Os dias em que a biblioteca está fechada contam nos dias de uma suspensão por atraso? | `noSuspensionsWhenClosed` (2 opções) | `store/returns.rs:suspend_late` | balcão, SIP2 | `store/t/checkout_policy_choices/closed_days.rs`, `store/t/checkout_policy_choices/level_exceptions.rs`, `domain/policy_suspensions_oracle.rs` (+1) | não: `policy_suspensions_oracle.rs` | Aceita exceção por unidade. | não |
| A80 | `circulation.closed_days.cumulative_restriction_periods` (CumulativeRestrictionPeriods): Quando um leitor já suspenso devolve outro empréstimo atrasado, a nova suspensão começa quando a atual termina? | Não (Sim/Não) | `store/returns.rs:suspend_late` | balcão, SIP2 | `store/t/checkout_policy_choices/closed_days.rs`, `domain/policy_suspensions_oracle.rs` | não: `policy_suspensions_oracle.rs` | sem problema | não |
| A81 | `circulation.closed_days.overdue_notice_calendar` (OverdueNoticeCalendar): Os avisos de atraso pulam os dias em que a biblioteca está fechada, tanto para sair quanto para contar os dias de atraso? | Não (Sim/Não) | `store/notices.rs:due_today`, `store/notices.rs:end_overdue_restriction`, `web/own_lists.rs:change` | rodada automática | `store/t/notices.rs`, `domain/policy_notices_oracle.rs`, `domain/policy_overdue_ends_oracle.rs` | não: `policy_notices_oracle.rs` | sem problema | não |
| A82 | `circulation.enrolment.expired_patron_may_not` (BlockExpiredPatronOpacActions): O que o leitor com a inscrição vencida deixa de fazer por conta própria? O balcão continua a atendê-lo. | vazio (3 opções) | `domain/situation.rs:of`, `store/holds.rs:check_rules`, `store/holds.rs:rules_answer`, `store/interlibrary/own.rs:standing`, `store/loan_desk.rs:loans` e mais 6 | OPAC, API, rodada automática | `store/t/interlibrary_requests/own.rs`, `store/t/checkout_policy_choices/expired_patron.rs`, `domain/policy_expired_patron_oracle.rs` (+2) | não: `policy_automatic_by_hand_oracle.rs` | Vazio: a inscrição vencida não tira nada do leitor no OPAC; a categoria pode dizer outra coisa e vence. | não |
| A83 | `circulation.enrolment.patron_age_restriction` (PatronAgeRestriction): Até que idade a biblioteca cadastra alguém? Zero não limita. | vazio (número inteiro) | `store/policy.rs:age_limits`, `web/patron_form_rules.rs:age_limit` | balcão, OPAC | `store/t/patron_form.rs`, `elzevir/t/patron_form_page.rs` | não: `patron_age.pl` | sem problema | não |
| A84 | `circulation.enrolment.patron_self_registration_age_restriction` (PatronSelfRegistrationAgeRestriction): Até que idade alguém se cadastra pelo portal? Zero segue o limite do balcão. | vazio (número inteiro) | `store/policy.rs:age_limits`, `web/patron_form_rules.rs:age_limit` | OPAC | `store/t/patron_form.rs` | **sim** | Zero segue o limite do balcão, e não "sem limite" (dito na pergunta). | não |
| A85 | `circulation.terminals.terminal_lends_held_items` (AllowItemsOnHoldCheckoutSIP): O terminal de autoatendimento empresta um exemplar reservado para outro leitor? A reserva continua no mesmo lugar da fila. | `none` (3 opções) | `sip2/server/circulation.rs:confirmation_refusal` | SIP2 | `elzevir/t/sip2_choices/mod.rs` | em parte: `sip_choices.pl` só passa por ela | sem problema | não |
| A86 | `circulation.terminals.terminal_lends_lent_items` (AllowItemsOnLoanCheckoutSIP): O terminal de autoatendimento empresta um exemplar que ainda consta emprestado a outro leitor? Com "Sim", o exemplar é antes devolvido por esse leitor, com a multa do atraso, se houver. | Não (Sim/Não) | `sip2/server/circulation.rs:confirmation_refusal`, `sip2/server/circulation.rs:lend` | SIP2 | `elzevir/t/sip2_choices/mod.rs` | em parte: `sip_choices.pl` só passa por ela | sem problema | não |
| A87 | `circulation.discharges.discharge_on_date_at_once` (só Elzevir): A declaração "na data" pedida pelo leitor sai na hora, sem esperar uma pessoa? | Não (Sim/Não) | `store/discharges/requests.rs:ask` | balcão, OPAC | `store/t/discharges/requests.rs`, `elzevir/t/discharges_page/mod.rs` | não se aplica (só existe no Elzevir) | Sem efeito enquanto "emite declaração" está em Não. | não |
| A88 | `circulation.discharges.use_discharge` (useDischarge): A biblioteca emite a declaração de que o leitor nada deve? | Não (Sim/Não) | `store/discharges/class.rs:open`, `store/discharges/mod.rs:may_issue`, `web/circulation.rs:beside`, `web/discharge_class.rs:issue`, `web/discharges.rs:page` e mais 2 | balcão, OPAC | `store/t/discharges/main.rs`, `store/t/discharges/class.rs`, `store/t/discharges/closing.rs` (+3) | **sim** | sem problema | não |

##### Reservas e limites (29)

| nº | identificador (1) e pergunta da tela | padrão (2) | quem lê (4) | onde o efeito aparece (5 e 9) | testes (11) | falta comparar com o Koha? (12) | ponto cego (13) | Paulo? (14) |
|---|---|---|---|---|---|---|---|---|
| A89 | `circulation.holds.expire_waiting_holds` (ExpireReservesMaxPickUpDelay): A reserva é cancelada quando passa o último dia para buscar? | Não (Sim/Não) | `store/holds.rs:expire_holds`, `web/notice_center.rs:show` | rodada automática | `store/t/koha_migration.rs`, `store/t/hold_rules/any_edition.rs`, `store/t/checkout_policy_choices/hold_end.rs` (+8) | não: `expired_hold_next.pl` | Desligado: o livro fica no balcão para sempre depois do prazo, sem cancelar nem cobrar a tarifa de reserva expirada. | Sim |
| A90 | `circulation.holds.total_holds_limit` (maxreserves): Quantas reservas o leitor pode ter ao mesmo tempo? Zero não limita. | `50` (número inteiro) | `domain/situation.rs:of`, `store/holds.rs:check_rules`, `store/holds.rs:rules_answer` | balcão, OPAC, API | `store/t/checkout_policy_choices/holds.rs`, `domain/policy_tests.rs`, `domain/policy_holds_oracle.rs` (+1) | não: `policy_holds_oracle.rs` | Três nomes parecidos: esta escolha, a regra "Total de reservas permitidas" e a regra "Reservas permitidas (total)". As três valem juntas. | não |
| A91 | `circulation.holds.default_end` (DefaultHoldExpirationdate): A reserva que ainda está na fila se encerra sozinha depois de um tempo? | Não (Sim/Não) | `store/holds.rs:end_in_queue`, `store/holds.rs:insert`, `store/routing_holds.rs:place` | balcão, OPAC, API | `store/t/checkout_policy_choices/hold_end.rs`, `store/t/checkout_policy_choices/hold_days.rs` | não: `hold_end.pl` | Ligada com o tempo em zero não encerra nada; a tela não avisa. | não |
| A92 | `circulation.holds.default_end_after` (DefaultHoldExpirationdatePeriod): Depois de quantos dias, semanas, meses ou anos? Zero quer dizer nunca | `0` (número inteiro) | `store/holds.rs:end_in_queue`, `store/holds.rs:insert`, `store/routing_holds.rs:place` | balcão, OPAC, API | `store/t/checkout_policy_choices/hold_end.rs`, `store/t/checkout_policy_choices/hold_days.rs` | não: `hold_end.pl` | Zero = nunca (dito na pergunta). | não |
| A93 | `circulation.holds.default_end_unit` (DefaultHoldExpirationdateUnitOfTime): Em que se conta esse tempo? | `days` (4 opções) | `store/holds.rs:end_in_queue`, `store/holds.rs:insert`, `store/routing_holds.rs:place` | balcão, OPAC, API | `store/t/checkout_policy_choices/hold_end.rs` | não: `hold_end.pl` | sem problema | não |
| A94 | `circulation.holds.later_day` (AllowHoldDateInFuture): Uma reserva pode ser feita para um dia futuro, entrando na fila só nesse dia? | Não (Sim/Não) | `store/holds.rs:day_and_note`, `web/circulation.rs:beside`, `web/opac_holds.rs:patron_takes`, `web/opac_holds.rs:suggested_record`, `web/opac_several_holds.rs:asks` e mais 1 | balcão, OPAC, API | `store/t/hold_rules/any_edition.rs`, `store/t/checkout_policy_choices/hold_days.rs`, `store/t/checkout_policy_choices/expired_hold_next.rs` (+1) | não: `future_holds.pl` | sem problema | não |
| A95 | `circulation.holds.patrons_choose_later_day` (OPACAllowHoldDateInFuture): O leitor também pode escolher esse dia futuro, no OPAC e na API? Depende de a resposta acima ser sim | Não (Sim/Não) | `store/holds.rs:day_and_note`, `web/opac_holds.rs:patron_takes`, `web/opac_holds.rs:suggested_record`, `web/opac_several_holds.rs:asks` | OPAC, API | `store/t/checkout_policy_choices/hold_days.rs`, `elzevir/t/hold_last_day/mod.rs` | **sim** | sem problema | não |
| A96 | `circulation.holds.required_days` (OPACMandatoryHoldDates): Que dias o leitor precisa informar ao reservar? | `OFF` (4 opções) | `store/holds.rs:day_and_note`, `web/opac_holds.rs:patron_takes`, `web/opac_holds.rs:suggested_record`, `web/opac_several_holds.rs:asks` | OPAC, API | `store/t/checkout_policy_choices/hold_days.rs`, `elzevir/t/hold_last_day/mod.rs`, `elzevir/t/opac_suggestions_pages.rs` | **sim** | sem problema | não |
| A97 | `circulation.holds.count_days_ahead` (ConfirmFutureHolds): Quantos dias antes do primeiro dia a reserva já conta na devolução e na lista de reservas a separar? | `0` (número inteiro) | `store/hold_designations.rs:answers`, `store/loans/mod.rs:write_loan`, `store/pending.rs:circulation_work`, `store/renewals.rs:on_hold`, `store/returns.rs:checkin_with` e mais 2 | balcão, SIP2 | `store/t/checkout_policy_choices/hold_days.rs` | não: `future_holds.pl` | sem problema | não |
| A98 | `circulation.holds.holds_on_damaged_items` (AllowHoldsOnDamagedItems): Um exemplar danificado pode ser reservado e atender a uma reserva? Com "Não", ele fica de fora até a situação mudar. | Sim (Sim/Não) | `store/hold_designations.rs:on_shelf`, `store/holds.rs:high_holds_record`, `store/holds.rs:kept_out`, `store/holds.rs:shelved_items`, `store/holds_to_pull.rs:items_of_held_instances` | balcão, OPAC, API, SIP2 | `store/t/checkout_policy_choices/hold_subjects.rs`, `domain/policy_other_copies_oracle.rs`, `domain/policy_hold_subjects_oracle.rs` | não: `policy_hold_subjects_oracle.rs` | sem problema | não |
| A99 | `circulation.holds.holds_on_own_loans` (AllowHoldsOnPatronsPossessions): O leitor pode reservar um título que já está com ele? Com "Não", ele devolve primeiro. | Sim (Sim/Não) | `store/holds.rs:already_lent` | balcão, OPAC, API | `store/t/checkout_policy_choices/hold_subjects.rs`, `domain/policy_other_copies_oracle.rs`, `domain/policy_hold_subjects_oracle.rs` | não: `policy_hold_subjects_oracle.rs` | sem problema | não |
| A100 | `circulation.holds.pickup_where_on_shelf` (OPACHoldsIfAvailableAtPickup): O leitor pode escolher retirar a reserva numa biblioteca que tem o título na estante? Com "Não", ele vai até lá e o leva emprestado. | Sim (Sim/Não) | `store/shelf_pickup.rs:closed` | OPAC, API | `store/t/checkout_policy_choices/shelf_pickup.rs`, `domain/policy_shelf_pickup_oracle.rs`, `elzevir/t/shelf_pickup/mod.rs` | não: `policy_shelf_pickup_oracle.rs` | sem problema | não |
| A101 | `circulation.holds.patrons_choose_pickup` (OPACAllowUserToChooseBranch): O leitor pode escolher onde retira a reserva que faz no OPAC e na API? Se não, ela vai para a biblioteca dele, ou para a do exemplar escolhido quando as regras de reserva só o entregam ali. A equipe sempre pode escolher. | Sim (Sim/Não) | `store/hold_requests.rs:hold_any_edition`, `store/holds.rs:place_hold`, `web/api/any_edition.rs:place`, `web/api/patron.rs:place_hold`, `web/opac_any_edition.rs:opened` e mais 2 | OPAC, API | `store/t/hold_rules/any_edition.rs`, `store/t/checkout_policy_choices/fixed_pickup.rs`, `elzevir/t/fixed_pickup/mod.rs` (+1) | não: `fixed_pickup.pl` | sem problema | não |
| A102 | `circulation.holds.patron_changes_pickup` (OPACAllowUserToChangeBranch): Em que situações o leitor pode mudar, pelo OPAC, a unidade de retirada da própria reserva? Nenhuma: só o balcão muda. | vazio (3 opções) | `store/circulation_settings.rs:other_impact`, `store/hold_pickup.rs:change`, `store/hold_pickup.rs:choices`, `store/holds.rs:patron_holds` | OPAC, API | `store/t/patron_loan_log.rs`, `store/t/hold_rules/pickup_change.rs`, `elzevir/t/sip2_holds/mod.rs` (+1) | não: `hold_pickup_change.pl` | sem problema | não |
| A103 | `circulation.holds.patrons_suspend_holds` (SuspendHoldsOpac): O leitor pode suspender e retomar as próprias reservas na página da conta? | Sim (Sim/Não) | `web/api/patron.rs:suspension_target`, `web/opac_account.rs:account`, `web/opac_holds.rs:change_suspension` | OPAC, API | `store/t/koha_migration.rs`, `domain/policy_tests.rs`, `app/koha_prefs/mod.rs` (+1) | **sim** | sem problema | não |
| A104 | `circulation.holds.any_edition` (só Elzevir): O leitor pode pedir qualquer edição de um título, com uma reserva só, e receber o primeiro exemplar que ficar livre? | Não (Sim/Não) | `store/hold_requests.rs:hold_any_edition`, `store/hold_requests.rs:offer`, `web/circulation.rs:beside`, `web/courses/list.rs:act`, `web/courses/list.rs:change` e mais 1 | balcão, OPAC, API | `store/t/courses_end/mod.rs`, `store/t/hold_rules/main.rs`, `store/t/courses_lists/mod.rs` (+6) | não se aplica (só existe no Elzevir) | sem problema | não |
| A105 | `circulation.holds.pass_expired_hold_on` (ExpireReservesAutoFill): Quando uma reserva que esperava a retirada é cancelada por ter passado do último dia, o exemplar passa na hora para a próxima reserva da fila? | Não (Sim/Não) | `store/holds.rs:expire_holds` | rodada automática | `store/t/checkout_policy_choices/expired_hold_next.rs`, `elzevir/t/waiting_holds_expiry/mod.rs` | não: `expired_hold_next.pl` | Só faz algo com "cancelar passado o prazo" ligado. | não |
| A106 | `circulation.holds.terminal_holds_wait` (HoldsNeedProcessingSIP): Quando um exemplar com reserva é devolvido no terminal de autoatendimento, ele espera a equipe ler o código para só então ser separado e o leitor ser avisado? | Não (Sim/Não) | `sip2/server/circulation.rs:take_back` | SIP2 | `elzevir/t/sip2_server.rs` | não: `terminal_hold.pl` | sem problema | não |
| A107 | `circulation.holds.holds_per_item` (HoldRatioDefault): Quantas reservas por exemplar em circulação uma fila pode ter antes de ser longa e pedir a compra de mais? Zero vale como um. | `3` (número inteiro) | `store/circulation_settings.rs:other_impact`, `store/hold_queue.rs:title_queue`, `store/loan_desk.rs:queued_titles` | balcão | `elzevir/t/hold_queue/mod.rs` | **sim** | sem problema | não |
| A108 | `circulation.holds.fill_holds_at_checkin` (HoldsAutoFill): O balcão separa o exemplar para a reserva assim que ele é devolvido? Com "Não", o balcão mostra um botão para apertar. | Não (Sim/Não) | `store/returns.rs:fill_hold` | balcão | `store/t/offline.rs`, `elzevir/t/holds_aside_oracle.rs`, `elzevir/t/holds_filled_at_checkin/mod.rs` | não: `holds_aside_oracle.rs` | sem problema | não |
| A109 | `circulation.terminals.terminal_asks_to_cancel` (HoldCancellationRequestSIP): A reserva que o leitor cancela no terminal de autoatendimento espera a equipe cancelar? | `no` (3 opções) | `sip2/server/hold.rs:cancel` | SIP2 | `domain/hold.rs`, `elzevir/t/sip2_holds/mod.rs`, `elzevir/t/sip2_choices/mod.rs` | em parte: `sip_choices.pl` só passa por ela | sem problema | não |
| A110 | `circulation.closed_days.pickup_skips_closed_days` (ExcludeHolidaysFromMaxPickUpDelay): Os dias em que a unidade está fechada ficam fora do prazo de retirada da reserva? | Não (Sim/Não) | `store/holds.rs:waits_until` | balcão | `store/t/checkout_policy_choices/hold_closed_days.rs`, `domain/policy_hold_closed_days_oracle.rs` | não: `policy_hold_closed_days_oracle.rs` | sem problema | não |
| A111 | `circulation.closed_days.expire_holds_on_closed_days` (ExpireReservesOnHolidays): A reserva que passou do último dia é cancelada em dia em que a unidade está fechada? Com "Não", ela espera o próximo dia aberto. | Sim (Sim/Não) | `store/holds.rs:expire_holds` | rodada automática | `store/t/checkout_policy_choices/hold_closed_days.rs`, `domain/policy_hold_closed_days_oracle.rs` | não: `policy_hold_closed_days_oracle.rs` | Só faz algo com "cancelar passado o prazo" ligado. | não |
| A112 | `opac.account.hold_requests` (OPACHoldRequests): Os leitores fazem reservas pelo OPAC? | Sim (Sim/Não) | `web/opac_closed.rs:gate` | OPAC | `store/schema.rs`, `store/schema_tests.rs`, `store/t/koha_migration.rs` (+5) | **sim** | A tela diz que decide só no OPAC, mas também fecha a reserva pela API. | não |
| A113 | `opac.suggestions.max_open_suggestions` (MaxOpenSuggestions): Quantas sugestões à espera de resposta um leitor pode ter? Zero é qualquer número. | vazio (número inteiro) | `app/purchase_suggestions.rs:of` | OPAC | `app/koha_prefs/t/portal.rs`, `elzevir/t/opac_suggestions_pages.rs` | não: `acquisitions-count.sql` | sem problema | não |
| A114 | `opac.suggestions.max_total_suggestions` (MaxTotalSuggestions): Quantas sugestões um leitor pode fazer no período? Zero é qualquer número. | vazio (número inteiro) | `app/purchase_suggestions.rs:of` | OPAC | `app/koha_prefs/t/portal.rs` | não: `acquisitions-count.sql` | Sem o período, o limite não vale; a tela explica isso junto da pergunta (certo), mas mostra "em vigor: 3". No arquivo a mesma situação é erro. | não |
| A115 | `opac.suggestions.suggestion_period_days` (NumberOfSuggestionDays): Quantos dias tem esse período? | vazio (número inteiro) | `app/purchase_suggestions.rs:of` | OPAC | `app/koha_prefs/t/portal.rs` | não: `acquisitions-count.sql` | Vazio ou zero desliga o limite acima. | não |
| A116 | `opac.suggestions.visitor_suggestions` (AnonSuggestions): Quem não tem conta pode sugerir uma compra? | Não (Sim/Não) | `web/opac_closed.rs:gate` | OPAC | `app/koha_prefs/t/portal.rs`, `elzevir/t/opac_suggestions_pages.rs` | não: `acquisitions-count.sql` | sem problema | não |
| A117 | `opac.suggestions.others_suggestions` (OPACViewOthersSuggestions): O OPAC mostra os títulos que as pessoas pediram para a biblioteca comprar, sem dizer quem pediu? | Não (Sim/Não) | `web/opac_closed.rs:gate` | OPAC | `elzevir/t/opac_suggestions_pages.rs` | não: `acquisitions-count.sql` | sem problema | não |

##### Unidades (25)

| nº | identificador (1) e pergunta da tela | padrão (2) | quem lê (4) | onde o efeito aparece (5 e 9) | testes (11) | falta comparar com o Koha? (12) | ponto cego (13) | Paulo? (14) |
|---|---|---|---|---|---|---|---|---|
| A118 | `circulation.branches.loan_rules_of` (CircControl): Quando o exemplar, o leitor e o balcão são de unidades diferentes, as regras de circulação de qual unidade decidem o empréstimo? Elas dão o vencimento, os limites, as renovações, a multa e a suspensão. | `ItemHomeLibrary` (3 opções) | `store/due_preview.rs:read`, `store/loan_desk.rs:loans`, `store/loan_simulator.rs:read`, `store/loans/mod.rs:checked`, `store/loans/mod.rs:lending_branch` e mais 8 | balcão, OPAC, API, SIP2, rodada automática | `store/t/checkout_policy_choices/rule_branches.rs`, `store/t/checkout_policy_choices/level_exceptions.rs`, `elzevir/t/koha_switch_page.rs` | não: `backdated_returns.pl` | sem problema | não |
| A119 | `circulation.branches.item_branch` (HomeOrHoldingBranch): Qual é a unidade do exemplar, quando as regras dela decidem? | `holdingbranch` (2 opções) | `store/due_preview.rs:read`, `store/loan_branch.rs:of_loss`, `store/loan_desk.rs:loans`, `store/loan_simulator.rs:read`, `store/loans/mod.rs:checked` e mais 11 | balcão, OPAC, API, SIP2, rodada automática | `store/t/checkout_policy_choices/rule_branches.rs`, `store/t/checkout_policy_choices/level_exceptions.rs`, `store/t/checkout_policy_choices/rule_branches_apart.rs` (+12) | não: `backdated_returns.pl` | sem problema | não |
| A120 | `circulation.branches.hold_rules_of` (ReservesControlBranch): Quando o leitor e o exemplar são de unidades diferentes, as regras de circulação de qual unidade decidem a reserva? Elas dizem quem pode reservar, quantas reservas, a tarifa, onde se retira e se um exemplar que volta atende à reserva. | `PatronLibrary` (2 opções) | `store/hold_cancellation_requests.rs:request`, `store/holds.rs:fill_at_checkout`, `store/holds.rs:hold_patron`, `store/holds.rs:instance_queue`, `store/holds.rs:patron_holds` | balcão, OPAC, API, SIP2, rodada automática | `store/t/checkout_policy_choices/rule_branches_of_holds.rs`, `elzevir/t/koha_switch_page.rs` | não: `fixed_pickup.pl` | sem problema | não |
| A121 | `circulation.branches.return_at` (AllowReturnToBranch): Em quais unidades um exemplar pode ser devolvido? Nas outras, o balcão fica sabendo aonde levá-lo, e o empréstimo continua. | `anywhere` (4 opções) | `store/loans/mod.rs:holder`, `store/loans/mod.rs:return_first`, `store/offline/mod.rs:take_back`, `store/returns.rs:checkin` | balcão, SIP2 | `store/t/offline.rs`, `store/t/checkout_policy_choices/rule_branches_of_returns.rs`, `domain/checkin.rs` (+3) | não: `backdated_returns.pl` | Existe também a trava do módulo de unidades; `anywhere` aceita em qualquer uma. | não |
| A122 | `circulation.branches.hold_other_branches` (canreservefromotherbranches): Com as unidades separadas, o leitor pode reservar um exemplar de outra unidade? Se não, a reserva é só de exemplares da unidade do leitor. Não decide nada quando as unidades não ficam separadas. | Sim (Sim/Não) | `store/items_apart.rs:holds` | balcão, OPAC, API | `store/t/checkout_policy_choices/rule_branches_apart.rs`, `elzevir/t/koha_switch_page.rs` | não: `library_groups.pl` | Só vale com as unidades separadas (dito na pergunta). | não |
| A123 | `circulation.branches.return_rules_of` (CircControlReturnsBranch): As regras de circulação de qual unidade dizem para onde vai um exemplar devolvido? Elas dizem se ele volta à unidade a que pertence, à unidade onde estava ou fica onde foi devolvido. | `ItemHomeLibrary` (3 opções) | `store/returns.rs:checkin_with` | balcão, SIP2 | `store/t/checkout_policy_choices/rule_branches_of_returns.rs`, `elzevir/t/koha_switch_page.rs` | não: `library_groups.pl` | sem problema | não |
| A124 | `circulation.branches.send_back_at_once` (AutomaticItemReturn): A devolução que manda o exemplar para outra unidade abre a transferência na hora? Se não, o balcão fica sabendo aonde ele vai e o envia com um botão. | Sim (Sim/Não) | `store/loans/mod.rs:return_first`, `store/offline/mod.rs:take_back`, `store/returns.rs:checkin` | balcão, SIP2 | `store/t/interlibrary_requests/koha_item.rs`, `store/t/checkout_policy_choices/rule_branches_of_returns.rs`, `elzevir/t/sip2_bins/mod.rs` (+2) | não: `library_groups.pl` | sem problema | não |
| A125 | `circulation.branches.loss_rules_of` (LostChargesControl): As regras de circulação de qual unidade dizem quanto custa um exemplar perdido, e em qual unidade a cobrança é registrada? É nas regras que fica a tarifa de processamento. | `ItemHomeLibrary` (3 opções) | `store/loan_branch.rs:of_loss`, `store/long_overdue.rs:loans_out` | balcão, rodada automática | `store/t/checkout_policy_choices/rule_branches_of_losses.rs`, `elzevir/t/koha_switch_page.rs` | não: `return_claims.pl` | sem problema | não |
| A126 | `circulation.branches.refund_rules_of` (RefundLostOnReturnControl): As regras de circulação de qual unidade dizem o que é devolvido ao leitor quando um exemplar perdido é achado? | `CheckinLibrary` (3 opções) | `store/lost_found.rs:give_back` | balcão, SIP2 | `store/t/checkout_policy_choices/rule_branches_of_losses.rs`, `elzevir/t/koha_switch_page.rs` | não: `return_claims.pl` | sem problema | não |
| A127 | `circulation.branches.opac_renewals_for` (OpacRenewalBranch): Para qual unidade conta a renovação que o leitor faz no catálogo público? Só mudam os relatórios do que cada unidade fez. | `checkoutbranch` (4 opções) | `store/loan_renewals.rs:by_patron` | OPAC | `store/t/checkout_policy_choices/rule_branches_of_renewals.rs`, `app/koha_prefs/t/branches.rs`, `elzevir/t/koha_switch_page.rs` | não: `which_branch_rules.pl` | sem problema | não |
| A128 | `circulation.branches.api_renewals_for` (RESTAPIRenewalBranch): Para qual unidade conta a renovação que o leitor faz em um aplicativo, pela API? Só mudam os relatórios do que cada unidade fez. | `apiuserbranch` (5 opções) | `store/loan_renewals.rs:by_patron` | API | `store/t/checkout_policy_choices/rule_branches_of_renewals.rs`, `app/koha_prefs/t/branches.rs`, `elzevir/t/koha_switch_page.rs` | não: `which_branch_rules.pl` | sem problema | não |
| A129 | `circulation.branches.overdue_notice_of` (OverdueNoticeFrom): De qual unidade é o aviso de atraso? As regras dela dizem quando o aviso sai e se ele suspende, e o nome e o texto que o leitor lê são os dela. | `cron` (3 opções) | `store/notices.rs:due_today` | rodada automática | `store/t/notice_branch/mod.rs`, `app/koha_prefs/t/branches.rs` | não: `overdue_from.pl` | sem problema | não |
| A130 | `staff.accounts.ask_branch` (ForceLibrarySelection): Cada pessoa precisa escolher, ao entrar, a unidade em que vai trabalhar? | Não (Sim/Não) | `web/active_branch.rs:asked` | balcão | `elzevir/t/operate_by_code/active_branch.rs` | **sim** | sem problema | não |
| A131 | `staff.accounts.branch_by_network` (StaffLoginLibraryBasedOnIP): A sessão da equipe começa na unidade da rede em que o computador está? A rede de cada unidade fica em Unidades e políticas. | Sim (Sim/Não) | `web/active_branch.rs:starting_rules` | balcão | `elzevir/t/operate_by_code/active_branch.rs` | **sim** | sem problema | não |
| A132 | `staff.accounts.branch_only_from_network` (StaffLoginRestrictLibraryByIP): Uma unidade que tem rede só pode ser usada pelos computadores dela? O computador em que o Elzevir roda é sempre aceito. | Não (Sim/Não) | `web/active_branch.rs:starting_rules` | balcão | **nenhum** | **sim** | **Nenhum teste cita esta escolha pelo nome.** O computador do próprio Elzevir passa sempre (dito na pergunta). | não |
| A133 | `staff.accounts.loan_rules_at_session_branch` (DefaultToLoggedInLibraryCircRules): A página das regras de empréstimo abre com as regras da unidade em que a pessoa está trabalhando? Com "Não", abre com as de todas as unidades. | Não (Sim/Não) | `web/circulation_rules.rs:rules` | balcão | `elzevir/t/operate_by_code/active_branch.rs` | **sim** | sem problema | não |
| A134 | `staff.accounts.overdue_notices_at_session_branch` (DefaultToLoggedInLibraryOverdueTriggers): Os avisos de atraso abrem com os dias da unidade em que a pessoa está trabalhando? Com "Não", abrem com os de todas as unidades. | Não (Sim/Não) | `web/notice_rules.rs:notices` | balcão | `elzevir/t/operate_by_code/active_branch.rs` | **sim** | sem problema | não |
| A135 | `staff.accounts.notice_texts_at_session_branch` (DefaultToLoggedInLibraryNoticesSlips): Os textos dos avisos abrem com os da unidade em que a pessoa está trabalhando? Com "Não", abrem com os da biblioteca. | Não (Sim/Não) | `web/notice_rules.rs:notices` | balcão | `elzevir/t/operate_by_code/active_branch.rs` | **sim** | sem problema | não |
| A136 | `staff.accounts.requests_of_own_branches` (IndependentBranchesPatronModifications): Uma conta que trabalha em algumas unidades encontra só as mudanças de dados pedidas pelos leitores dessas unidades? Com "Não", a conta que pode ver leitores de outras unidades encontra também os pedidos deles. | Não (Sim/Não) | `store/patron_sight.rs:detail_requests` | balcão | `store/t/patron_sight.rs` | **sim** | sem problema | não |
| A137 | `staff.accounts.transfers_need_every_branch` (IndependentBranchesTransfers): Só uma conta que trabalha em todas as unidades pode enviar um exemplar a outra unidade? O que a devolução envia sozinha continua. | Não (Sim/Não) | `store/staff_profiles.rs:check_transfer` | balcão | `store/t/patron_sight.rs` | **sim** | sem problema | não |
| A138 | `staff.accounts.branches_kept_apart` (IndependentBranches): As unidades ficam separadas? Então só uma conta que trabalha numa unidade empresta os exemplares dela e muda os exemplares, as sugestões de compra e as assinaturas dela. A conta que trabalha em todas as unidades faz tudo. | Não (Sim/Não) | `store/items_apart.rs:kept_apart` | balcão | `store/t/courses.rs`, `store/t/branch_work.rs`, `store/t/items_apart.rs` (+2) | não: `hold_pickup_change.pl` | Escolha de grande alcance: empréstimo, reserva, acervo e contas. A conferência das permissões está no relatório de acesso. | Sim, em rede de bibliotecas |
| A139 | `circulation.holds.pull_by` (só Elzevir): Quem separa o exemplar de uma reserva? Com uma unidade só, cada reserva aparece na lista de uma única unidade: a da retirada, se tiver exemplar; depois aquela onde está um exemplar da unidade de retirada; depois a primeira das outras. | `every_branch` (2 opções) | `store/hold_designations.rs:announce`, `store/hold_designations.rs:apply`, `store/hold_designations.rs:one_branch_pulls`, `store/holds.rs:patron_holds`, `store/holds_to_pull.rs:entries` e mais 6 | balcão | `store/t/holds_to_pull.rs`, `elzevir/t/holds_to_pull.rs` | não se aplica (só existe no Elzevir) | sem problema | não |
| A140 | `circulation.holds.pull_skips_closed` (HoldsQueueSkipClosed): Com uma unidade separando cada reserva, a unidade fechada hoje fica de fora? A reserva que só unidades fechadas podem atender espera até uma delas abrir. | Não (Sim/Não) | `store/hold_designations.rs:read` | balcão | `store/t/holds_to_pull.rs` | não: `holds_queue_branches.pl` | Só vale com "uma unidade separa" (dito na pergunta). | não |
| A141 | `circulation.holds.default_pickup` (DefaultHoldPickupLocation): Com que unidade de retirada começa uma reserva feita pela equipe? | `loggedinlibrary` (3 opções) | `web/circulation.rs:beside`, `web/title_holds.rs:page` | balcão | `elzevir/t/hold_default_pickup/mod.rs` | **sim** | sem problema | não |
| A142 | `circulation.transfers.late_after_days` (TransfersMaxDaysWarning): Depois de quantos dias a caminho de outra unidade um exemplar conta como atrasado? | `3` (número inteiro) | `web/network_page.rs:show`, `web/transfers.rs:page` | balcão | **nenhum** | **sim** | Nenhum teste cita esta escolha pelo nome. Só muda a marca "atrasado" na lista. | não |

##### Segurança e acesso (25)

| nº | identificador (1) e pergunta da tela | padrão (2) | quem lê (4) | onde o efeito aparece (5 e 9) | testes (11) | falta comparar com o Koha? (12) | ponto cego (13) | Paulo? (14) |
|---|---|---|---|---|---|---|---|---|
| A143 | `staff.accounts.protect_system_accounts` (ProtectSuperlibrarianPrivileges): Só quem tem a permissão de sistema pode mudar as contas e os perfis que têm essa permissão? | Sim (Sim/Não) | `store/staff_profiles.rs:guard_system` | balcão | `store/t/checkout_policy_choices/staff_access.rs`, `domain/staff_policy.rs`, `elzevir/t/staff_profiles.rs` | **sim** | sem problema | não |
| A144 | `staff.accounts.record_sign_ins` (AuthSuccessLog): Cada entrada da equipe fica registrada no histórico da conta? | Não (Sim/Não) | `store/elzevir.rs:accepted` | balcão | `store/t/checkout_policy_choices/staff_access.rs`, `domain/staff_policy.rs`, `elzevir/t/staff_profiles.rs` | **sim** | Desligado: não há como saber quem entrou e quando. | Sim |
| A145 | `staff.accounts.wrong_passwords_before_wait` (FailedLoginAttempts): Depois de quantas senhas erradas seguidas a equipe e o leitor precisam esperar para tentar de novo? Zero vale cinco. | vazio, que vale 5 (número inteiro) | `web/access_limits.rs:set` | balcão, OPAC, API | `domain/staff_policy.rs`, `elzevir/t/policy_choices_page.rs` | **sim** | Aceita qualquer número, até 4 bilhões: com um número alto a espera nunca começa (achado CFG-10). Vale na equipe, no OPAC e na API; não vale na senha pedida pelo SIP2. | não |
| A146 | `staff.accounts.session_minutes` (timeout): Depois de quantos minutos sem uso a sessão da equipe termina? Zero vale dez. | 480 min (gravado pela instalação; o "do Koha" é 1 dia) (número inteiro) | `web/access_limits.rs:set` | balcão | `domain/staff_policy.rs`, `elzevir/t/init.rs` | não: `perf.py` | **Desfazer leva a 1 dia, e não às 8 horas da instalação** (achado CFG-3). Sem máximo. | não |
| A147 | `staff.accounts.limited_item_fields` (SubfieldsToAllowForRestrictedBatchmod): Quais campos do exemplar pode mudar uma conta que só tem a permissão de mudar alguns campos de exemplares? Sem nada marcado, todos. | vazio (18 opções) | `store/item_list.rs:beyond_the_account`, `web/item_batch_change.rs:fields_for` | balcão | `store/t/item_list.rs`, `app/koha_prefs/mod.rs`, `elzevir/t/limited_items/mod.rs` | **sim** | **Tem 18 opções e a tela só grava 16** (achado CFG-5). | não |
| A148 | `circulation.service.service_idle` (só Elzevir): Por quanto tempo um atendimento em andamento no balcão dura sem atividade? Depois disso, a volta ao leitor some e a carteirinha é lida de novo. | `minutes_15` (5 opções) | `web/service.rs:idle` | balcão | `store/schema_tests.rs`, `store/t/permissions.rs`, `domain/service_idle.rs` (+2) | não se aplica (só existe no Elzevir) | Não confundir com a duração da sessão: aqui é só o atendimento aberto no balcão. | não |
| A149 | `circulation.enrolment.change_staff_password` (ForcePasswordResetWhenSetByStaff): Quando a equipe cria a senha do leitor, ele precisa escolher outra na primeira vez que entra? | Não (Sim/Não) | `store/password_recovery.rs:own_password`, `web/patron_form_rules.rs:with_password_rule` | OPAC, API | `store/t/staff_set_passwords.rs`, `elzevir/t/own_password_page.rs` | **sim** | sem problema | não |
| A150 | `circulation.account_messages.password_change_email` (NotifyPasswordChange): O leitor é avisado por e-mail quando a senha da conta dele muda? | Sim (Sim/Não) | `store/account_messages.rs:queue_message` | balcão, OPAC | `store/t/account_messages.rs` | **sim** | sem problema | não |
| A151 | `opac.account.patron_details` (OPACPatronDetails): O leitor pode pedir a mudança dos próprios dados no OPAC? | Sim (Sim/Não) | `web/opac_account.rs:account`, `web/opac_privacy.rs:own_data`, `web/opac_self_renewal.rs:step`, `web/patron_details.rs:opac_details` | balcão, OPAC | `store/t/patron_form.rs`, `store/t/patron_sight.rs`, `store/t/category_ages.rs` (+4) | **sim** | sem problema | não |
| A152 | `opac.account.approve_details` (AutoApprovePatronProfileSettings): As mudanças que o leitor faz nos próprios dados valem na hora, sem a equipe? | Não (Sim/Não) | `web/patron_details.rs:opac_details` | balcão, OPAC | `domain/opac_policy.rs`, `app/koha_prefs/mod.rs`, `elzevir/opac_config.rs` | **sim** | sem problema | não |
| A153 | `opac.account.password_change` (OpacPasswordChange): O leitor conectado pode trocar a própria senha no OPAC? | Sim (Sim/Não) | `web/opac_account.rs:account`, `web/opac_password_change.rs:serves` | OPAC | `store/t/checkout_policy_choices/opac_account.rs`, `domain/opac_policy.rs`, `app/koha_prefs/mod.rs` (+2) | **sim** | sem problema | não |
| A154 | `opac.account.password_reset` (OpacResetPassword): O leitor que esqueceu a senha pode escolher outra por um link enviado por e-mail? | Não (Sim/Não) | `web/opac_closed.rs:gate` | OPAC | `elzevir/config/mod.rs`, `elzevir/opac_config.rs`, `app/koha_prefs/t/portal.rs` (+2) | **sim** | Sem `[opac] address` certo no arquivo e sem e-mail configurado, fica ligada e não funciona; a página do leitor some com o link. | não |
| A155 | `opac.account.self_registration` (PatronSelfRegistration): As pessoas podem criar a própria conta no OPAC? | Não (Sim/Não) | `web/opac_closed.rs:gate` | OPAC | `store/schema.rs`, `store/t/patron_form.rs`, `store/t/patron_sight.rs` (+13) | **sim** | sem problema | não |
| A156 | `opac.account.self_registration_verify` (PatronSelfRegistrationVerifyByEmail): A pessoa abre um link enviado ao e-mail dela antes de a conta existir? | Não (Sim/Não) | `web/opac_closed.rs:gate` | OPAC | `elzevir/opac_config.rs`, `app/koha_prefs/t/portal.rs`, `elzevir/t/self_registration_page.rs` | **sim** | Precisa de e-mail e de `[opac] address`. | não |
| A157 | `opac.account.self_registration_unique_email` (PatronSelfRegistrationEmailMustBeUnique): O cadastro é recusado quando um leitor já tem o mesmo e-mail? | Não (Sim/Não) | `store/self_registration.rs:email_taken` | OPAC | `store/t/self_registration.rs` | **sim** | sem problema | não |
| A158 | `opac.account.registration_mail` (EmailPatronRegistrations): Quem recebe um e-mail quando alguém se cadastra pelo OPAC? | `none` (4 opções) | `store/registration_mails.rs:queue`, `store/registration_mails.rs:to_tell` | rodada automática | `elzevir/notice_mail.rs` | **sim** | sem problema | não |
| A159 | `opac.account.registration_mail_address` (EmailAddressForPatronRegistrations): Que endereço é avisado de quem se cadastra pelo OPAC? | vazio (texto) | `store/registration_mails.rs:to_tell` | rodada automática | `elzevir/notice_mail.rs` | **sim** | sem problema | não |
| A160 | `opac.account.sign_in_with` (OPACLoginLabelTextContent): O que o leitor digita para entrar no OPAC? | `cardnumber` (4 opções) | `web/opac_closed.rs:gate` | OPAC, API | `elzevir/t/closed_catalog/mod.rs` | **sim** | sem problema | não |
| A161 | `opac.account.virtual_card` (OPACVirtualCard): A conta do leitor mostra o cartão dele com o código, para usar no celular? | Não (Sim/Não) | `web/opac_account.rs:account`, `web/opac_virtual_card.rs:card` | OPAC | `elzevir/t/closed_catalog/mod.rs` | **sim** | sem problema | não |
| A162 | `opac.account.list_sharing` (OpacAllowSharingPrivateLists): Os leitores podem compartilhar suas listas com outros leitores por um link? | Não (Sim/Não) | `elzevir/opac_config.rs:settings`, `web/opac_closed.rs:gate` | OPAC | `elzevir/t/cli.rs`, `elzevir/config/mod.rs`, `elzevir/opac_config.rs` (+1) | não: `catalog-opac-count.sql` | Precisa de `[opac] address`. | não |
| A163 | `opac.portal.library_networks` (RestrictedPageLocalIPs): Quais computadores leem sem entrar na conta as páginas só para quem entrou? | vazio (texto) | `web/opac_closed.rs:gate` | OPAC | `app/koha_prefs/mod.rs`, `elzevir/t/policy_choices_page.rs`, `elzevir/t/restricted_pages/mod.rs` | **sim** | Rede escrita larga demais abre as páginas restritas para fora. Quem chega por túnel ou outro servidor nunca conta como "na biblioteca" (certo). | não |
| A164 | `opac.portal.hidden_records_networks` (OpacSuppressionByIPRange): Quais computadores mostram os registros ocultos do OPAC? | vazio (texto) | `web/opac_closed.rs:gate` | OPAC | `store/t/opac_rules.rs`, `elzevir/t/opac_rules.rs` | **sim** | Igual à linha acima. | não |
| A165 | `opac.portal.maintenance` (OpacMaintenance): O OPAC está fechado para manutenção? | Não (Sim/Não) | `web/opac_maintenance.rs:closed` | OPAC | `app/koha_prefs/mod.rs`, `elzevir/t/opac_maintenance.rs` | **sim** | A API, o OAI-PMH e o SRU continuam abertos (escrito na especificação). | não |
| A166 | `opac.portal.public_catalog` (OpacPublic): Qualquer pessoa pode ver o catálogo, sem entrar com uma conta? | Sim (Sim/Não) | `elzevir/main.rs:catalog_is_public`, `web/opac_closed.rs:gate` | OPAC | `elzevir/t/z3950_server.rs`, `elzevir/t/closed_catalog/mod.rs`, `elzevir/t/restricted_pages/mod.rs` | **sim** | Fecha também API, OAI-PMH, SRU e Z39.50; se a escolha não puder ser lida, fica fechado. | não |
| A167 | `opac.portal.patron_accounts` (opacuserlogin): Os leitores têm uma conta no OPAC? | Sim (Sim/Não) | `web/opac_closed.rs:gate` | OPAC | `elzevir/t/closed_catalog/mod.rs` | **sim** | sem problema | não |

##### Privacidade e apagamento de dados (19)

| nº | identificador (1) e pergunta da tela | padrão (2) | quem lê (4) | onde o efeito aparece (5 e 9) | testes (11) | falta comparar com o Koha? (12) | ponto cego (13) | Paulo? (14) |
|---|---|---|---|---|---|---|---|---|
| A168 | `circulation.privacy.policy_consent` (PrivacyPolicyConsent): A biblioteca pede que os leitores aceitem a sua política de privacidade? O endereço da política é policy_url, em [privacy] no elzevir.toml. Sem ele, ninguém é perguntado. | `not_asked` (3 opções) | `store/account_closing.rs:accounts_to_close`, `store/account_closing.rs:apply`, `store/circulation_settings.rs:other_impact`, `store/policy_answers.rs:asks`, `store/policy_answers.rs:policy_standing` | OPAC, API | `store/t/policy_answers.rs`, `elzevir/t/hold_pickup_change/mod.rs`, `elzevir/t/self_registration_page.rs` (+1) | **sim** | Precisa de `[privacy] policy_url` no arquivo; sem ele nada é perguntado (dito na tela). | não |
| A169 | `circulation.privacy.unsubscribe_reflection_days` (UnsubscribeReflectionDelay): Quantos dias o leitor tem para voltar atrás depois de não aceitar a política de privacidade, ou de pedir que os seus dados sejam apagados? Passado o prazo, a conta é encerrada: a inscrição termina e as reservas são canceladas. Zero nunca encerra. | vazio (número inteiro) | `store/account_closing.rs:accounts_to_close`, `store/account_closing.rs:apply`, `store/patron_erasure.rs:own`, `store/policy_answers.rs:policy_standing` | OPAC, rodada automática | `store/t/policy_answers.rs`, `app/koha_prefs/mod.rs`, `elzevir/t/privacy_page.rs` (+1) | **sim** | sem problema | não |
| A170 | `circulation.privacy.last_borrowers` (StoreLastBorrower): Quantos dos últimos leitores que devolveram um exemplar ficam anotados nele, para danos descobertos depois da devolução? Zero não anota nenhum. A anotação vale mesmo para quem não guarda histórico de leitura, e a página de privacidade da conta do leitor avisa. | `0` (número inteiro) | `store/last_borrowers.rs:note`, `store/last_borrowers.rs:of_item`, `store/last_borrowers.rs:retain`, `web/opac_privacy.rs:own_data` | balcão, OPAC, rodada automática | `store/t/patron_loan_log.rs`, `store/t/last_borrowers/mod.rs`, `elzevir/t/patron_history/kept_of_use.rs` | **sim** | sem problema | não |
| A171 | `circulation.privacy.last_borrowers_days` (AnonymizeLastBorrower): Depois de quantos dias esses nomes são apagados do exemplar? Zero guarda cada um até que devoluções mais novas tomem o lugar. Um exemplar danificado, perdido ou retirado de circulação mantém os nomes. | `0` (número inteiro) | `store/last_borrowers.rs:retain`, `web/opac_privacy.rs:own_data` | OPAC, rodada automática | `store/t/last_borrowers/mod.rs`, `app/koha_prefs/mod.rs` | **sim** | Zero guarda até a próxima devolução empurrar o nome; sem prazo. | não |
| A172 | `circulation.privacy.patron_activity` (TrackLastPatronActivityTriggers): O que conta como uso da biblioteca pelo leitor? O cadastro guarda só o último dia, e quem está com a inscrição vencida não é anonimizado enquanto ainda aparece. Sem nada marcado, o dia não é guardado, e os que já estavam guardados são apagados na próxima execução diária. | vazio (8 opções) | `store/patron_activity.rs:news`, `store/patron_activity.rs:note`, `store/patron_activity.rs:retain`, `web/opac_privacy.rs:own_data` | balcão, OPAC, API, SIP2, rodada automática | `store/t/patron_loan_log.rs`, `store/t/patron_activity/mod.rs`, `elzevir/t/patron_history/kept_of_use.rs` | não: `enrolment_fees.pl` | Alimenta também a anonimização de inscrição vencida: quem usou a biblioteca depois não é apagado. | não |
| A173 | `circulation.privacy.kept_patron_reports` (só Elzevir): Por quanto tempo fica guardado o resultado de um relatório que mostra leitores? Depois ele é apagado. Ele também é esvaziado quando um leitor que está nele é anonimizado. | `days_30` (7 opções) | `store/reports/library/kept.rs:of` | balcão, rodada automática | `store/reports/library/kept_tests.rs`, `domain/kept_for.rs` | não se aplica (só existe no Elzevir) | sem problema | não |
| A174 | `circulation.privacy.kept_reports` (só Elzevir): Por quanto tempo fica guardado qualquer outro resultado de relatório? | `no_limit` (6 opções) | `store/reports/library/kept.rs:of` | balcão, rodada automática | `store/reports/library/kept_tests.rs`, `domain/kept_for.rs` | não se aplica (só existe no Elzevir) | Vem sem prazo; o prazo de 30 dias vale só para relatório que mostra leitores. | não |
| A175 | `staff.privacy.hide_patron_contacts` (HidePersonalPatronDetailOnCirculation): O cadastro do leitor abre com e-mail, telefone e endereço escondidos? Um botão mostra esses dados, e isso fica registrado. | Não (Sim/Não) | `web/staff_reading_history.rs:read` | balcão | `elzevir/t/patron_history/staff_sight.rs` | **sim** | Esconde só na ficha aberta; um botão mostra. Listas e relatórios não mudam (igual ao Koha). | Sim |
| A176 | `staff.privacy.staff_see_history` (intranetreadinghistory): A equipe pode abrir o histórico de leitura do leitor que concordou em guardá-lo? Também é preciso ter a permissão de privacidade dos leitores, e cada abertura fica registrada. | Não (gravado pela instalação; o "do Koha" é Sim) (Sim/Não) | `web/staff_reading_history.rs:read` | balcão | `elzevir/t/init.rs`, `elzevir/t/patron_history/staff_sight.rs` | **sim** | **Desfazer leva a "Sim", e não ao "Não" da instalação** (achado CFG-3). | Sim, confirmar o Não |
| A177 | `circulation.enrolment.copy_to_guarantors` (RedirectGuaranteeEmail): Os avisos por e-mail de um leitor também vão para os responsáveis dele que são leitores? Eles leem ali o que o leitor pegou. Para um leitor sem e-mail, o aviso vai só para os responsáveis. | Não (Sim/Não) | `web/opac_privacy.rs:own_data` | balcão, OPAC, rodada automática | `store/t/patron_second_email.rs`, `elzevir/t/privacy_page.rs` | **sim** | O responsável passa a ler os títulos nos avisos do dependente, também de um adulto. | Sim, ao ligar |
| A178 | `circulation.return_claims.clean_up_return_claims_days` (CleanUpDatabaseReturnClaims): Por quantos dias uma alegação de devolução encerrada é guardada? Zero guarda sempre. | vazio (número inteiro) | `store/return_claims.rs:claims_due`, `store/return_claims.rs:forget`, `elzevir/task_works.rs:switch` | balcão | `store/t/return_claims.rs` | **sim** | sem problema | não |
| A179 | `circulation.enrolment.show_patron_first_name` (ShowPatronFirstnameIfDifferentThanPreferredname): A busca de leitores mostra também o nome de registro de quem usa nome social? | Não (Sim/Não) | `web/patron_form_rules.rs:shows_first_name` | balcão | `store/t/patron_preferred_name.rs`, `elzevir/t/patron_form_page.rs` | **sim** | sem problema | não |
| A180 | `circulation.terminals.terminal_tells_messages` (SIP2AddOpacMessagesToScreenMessage): O terminal de autoatendimento mostra os recados que a biblioteca deixou para o leitor? Quem estiver perto da tela pode ler. | Sim (Sim/Não) | `sip2/server/patron.rs:find` | SIP2 | `elzevir/t/sip2_choices/mod.rs` | não: `enrolment_departure.pl` | Vem ligado: quem estiver perto do terminal lê o recado. | Sim |
| A181 | `staff.interface.last_patrons` (showLastPatron): A quantos dos últimos leitores abertos a barra do topo oferece voltar? Zero não mostra nenhum. O máximo é 50, e cada pessoa vê só a própria lista, até sair do sistema. | `0` (número inteiro) | `web/access_limits.rs:set` | balcão | `domain/staff_policy.rs`, `app/koha_prefs/mod.rs`, `elzevir/t/entries/going_back.rs` | **sim** | sem problema | não |
| A182 | `opac.account.self_registration_waiting_days` (PatronSelfRegistrationExpireTemporaryAccountsDelay): Depois de quantos dias são apagados os dados de quem se cadastrou e ninguém confirmou? Zero é nunca. | `0` (número inteiro) | `elzevir/overdue_run.rs:retain` | OPAC | `app/koha_prefs/mod.rs`, `elzevir/opac_config.rs`, `elzevir/t/self_registration_page.rs` | **sim** | Zero é nunca: dados de quem se cadastrou e não foi confirmado ficam para sempre. | Sim, se o cadastro pelo OPAC for ligado |
| A183 | `catalog.portal.missed_search_days` (só Elzevir): Por quantos dias ficam guardadas as buscas do público sem resultado? | `180` (número inteiro) | `app/catalog_settings.rs:missed_days_in_force` | OPAC, rodada automática | `store/schema_tests.rs`, `app/missed_searches.rs` | não se aplica (só existe no Elzevir) | sem problema | não |
| A184 | `catalog.portal.own_searches` (EnableOpacSearchHistory): Deixar o visitante rever o que buscou durante a visita? | Sim (Sim/Não) | `web/own_searches.rs:keeping` | OPAC | `store/schema_tests.rs`, `elzevir/koha_appearance_cli.rs`, `elzevir/t/hold_pickup_change/mod.rs` | **sim** | sem problema | não |
| A185 | `opac.reading_lists.public_reading_lists` (só Elzevir): Qualquer pessoa pode ver as bibliografias dos cursos, sem entrar com uma conta? | Sim (Sim/Não) | `web/opac_closed.rs:gate` | OPAC | `elzevir/t/courses_pages/lists.rs` | não se aplica (só existe no Elzevir) | sem problema | não |
| A186 | `opac.reading_lists.reading_list_instructors` (só Elzevir): As bibliografias dizem quem ensina o curso? | Sim (Sim/Não) | `web/opac_closed.rs:gate` | OPAC | `elzevir/t/courses_pages/lists.rs` | não se aplica (só existe no Elzevir) | sem problema | não |

#### Família 2: o arquivo `elzevir.toml` (130 chaves)

Comum a todas (campos 3, 6, 7, 8, 9 e 10):

- **Onde é definida (3):** `elzevir.toml` na pasta de dados; a lista completa está em `crates/elzevir-app/src/file_keys.rs:FILE_KEYS` e aparece, só para leitura, na página "Configuração da biblioteca".
- **Precedência (6):** 35 chaves são também uma escolha da tela e 15 só dão o ponto de partida de uma página: o que foi gravado na tela vence, e a linha do arquivo só vale enquanto nada foi gravado. As outras 80 só existem no arquivo.
- **Quando falta (7 e 8):** vale o padrão da coluna "padrão". Se o arquivo inteiro falta, o programa sobe com tudo no padrão, sem avisar.
- **Quando é inválida (7):** o servidor não sobe e mostra erro com o número da linha. Chave desconhecida também é erro (certo). Ver o achado CFG-9 sobre a mensagem.
- **Quando passa a valer (10):** só ao reiniciar o servidor.
- **Quem lê (4):** `crates/elzevir/src/config/mod.rs:from_text`, que entrega o valor ao programa principal.

##### Chaves do arquivo que mudam dinheiro, prazo, segurança ou privacidade (29)

| nº | chave (1) | padrão (2) | quem usa (4 e 5) | valor fora do esperado (7) | testes (11) | falta comparar com o Koha? (12) | ponto cego (13) | Paulo? (14) |
|---|---|---|---|---|---|---|---|---|
| T1 | `library.time_zone`: fuso da biblioteca | o do computador | tudo que usa "hoje": prazo, multa, avisos, rodadas | nome errado: não sobe | `library_zone.rs`, `config/mod.rs` | não se aplica | num servidor alugado o relógio costuma estar em UTC: depois das 21 h de Brasília o "hoje" já é amanhã. O painel do servidor pergunta o fuso nesse caso (certo); quem instala só com `elzevir init` não é perguntado | Sim: `init` também perguntar |
| T2 | `circulation.long_overdue.days`: dias de atraso para dar por perdido | desligado | `store/long_overdue.rs`, rodada de hora em hora | **0 é aceito** | `long_overdue.rs`, `config/mod.rs` | não: tarefa `longoverdue.pl`, casos na loja de testes | ver CFG-9 | não |
| T3 | `circulation.long_overdue.lost_status`: situação de perdido usada | 1 | idem | 0 é recusado (certo); número sem nome cadastrado é aceito | idem | idem | aparece só o número na ficha | não |
| T4 | `circulation.long_overdue.charge`: cobra a reposição | não | idem | — | idem | idem | com `days = 0` cobra todos os atrasos na próxima rodada (CFG-9) | não |
| T5 | `circulation.long_overdue.max_days`: não olhar atrasos mais antigos | 366 | idem | **menor que `days` é aceito e nada acontece** | idem | idem | CFG-9 | não |
| T6 | `circulation.long_overdue.mark_returned`: encerra o empréstimo | não | idem | — | idem | idem | sem problema | não |
| T7 | `circulation.long_overdue.skip_lost_statuses`: situações que não mudam | vazio | idem | número repetido passa | idem | idem | sem problema | não |
| T8 | `privacy.reading_history_days`: tempo do histórico com nome | nunca apaga | `store/patron_retention.rs:apply`, rodada diária; `web/staff_reading_history.rs`; conta do leitor | **0 tira o nome de tudo que foi devolvido até ontem** | `patrons.rs`, `patron_loan_log.rs` | não: `batch_anonymise.pl` | CFG-7 | Sim |
| T9 | `privacy.anonymize_expired_days`: anonimiza inscrição vencida | nunca | idem | **0 anonimiza no dia em que vence** | idem | igual ao Koha por leitura (`Koha/Patrons.pm:350-363`) | CFG-7 | Sim |
| T10 | `privacy.donor_days`: esquece o doador | nunca | `store/donors.rs` | **0 apaga já** | `gifts.rs`, `donors.rs` | só existe no Elzevir | CFG-7 | Sim |
| T11 | `privacy.policy_url`: endereço da política | vazio | pergunta de aceite, OPAC | endereço ruim: não sobe | `config/mod.rs`, `policy_answers.rs` | não se aplica | sem ele, a escolha "pede aceite" não faz nada (dito na tela) | não |
| T12 | `suggestions.keep_days`: apaga sugestões antigas | nunca | rodada diária | 0 é recusado (certo) | `config/mod.rs` | não | sem problema | não |
| T13 | `opac.address`: endereço público | vazio | links de senha, cadastro e listas | **errado é ignorado sem aviso quando a função foi ligada na tela** | `config/mod.rs` | não se aplica | CFG-9 | não |
| T14 | `notices.email.host/port/security/from` | sem e-mail; `starttls` | todos os avisos | não sobe | `config/mod.rs` | não se aplica | sem a seção, os avisos ficam na fila | não |
| T15 | `notices.email.user`, `password_env` | vazio | envio de e-mail | nome de variável que não existe: não sobe | `config/mod.rs` | não se aplica | a senha nunca fica no arquivo (certo) | não |
| T16 | `notices.telegram/whatsapp/sms.token_env` | vazio | avisos no celular | idem | `config/mod.rs` | não se aplica | sem problema | não |
| T17 | `notices.notice_copy_to` | vazio | cópia de todo aviso | endereço inválido: não sobe | `config/mod.rs` | não | quem lê essa caixa lê títulos e nomes de leitores | não |
| T18 | `sip2.listen` | desligado | autoatendimento | endereço ruim: não sobe | `sip2_server.rs` | não se aplica | aceita abrir para a rede toda sem certificado e sem aviso | Sim, ao ligar |
| T19 | `sip2.certificate`, `sip2.key` | vazio | autoatendimento | arquivo que falta: não sobe | `sip2_server.rs` | não se aplica | sem os dois, o cartão e a senha do leitor passam sem cifra | Sim, ao ligar |
| T20 | `sip2.terminals` | nenhum | quem pode entrar, unidade, campos | conta que não existe: o servidor sobe e diz qual terminal ficou de fora (certo) | `sip2_server.rs`, `sip_terminals.rs` | em parte: `sip_choices.pl` | a página de terminais e o arquivo se somam | não |
| T21 | `sip2.currency` | vazio | moeda dita ao terminal | mais de três letras: não sobe | `sip2_server.rs` | em parte | sem problema | não |
| T22 | `sip2.timeout_seconds` | 300 | sessão do terminal | — | `sip2_server.rs` | não se aplica | sem problema | não |
| T23 | `covers.sources` | Open Library, Google, Amazon | busca de capas | nome desconhecido: não sobe | `covers.rs` | não | o ISBN de cada livro novo é enviado para fora por padrão (não há dado de leitor) | Sim |
| T24 | `ai.*`, `ai_profiles`, `ai_daily_limit` | desligado | página de IA | provedor desconhecido é aceito e a IA fica sem funcionar | `ai_config.rs`, `ai_center_page.rs` | não se aplica | a página vence o arquivo; a chave nunca é mostrada (certo) | não |
| T25 | `ai.credential` | vazio | página de IA | idem | `own_ai_key.rs` | não se aplica | sem problema | não |
| T26 | `z3950.listen`, `sru.enabled`, `oai.enabled` | desligados | outros catálogos | não sobe | `z3950_server.rs`, `sru.rs`, `oai.rs` | há gravações | seguem a escolha "qualquer pessoa pode ver o catálogo" (certo) | não |
| T27 | `opac.self_registration_category`, `self_registration_branches` | vazio | cadastro pelo OPAC | nome que não existe: não sobe | `self_registration_page.rs`, `opac_config.rs` | não | **trocar o nome na tela derruba o próximo início** (CFG-6) | não |
| T28 | `import.batch_retention_days`, `source_set_retention_days` | 30 e 30 | limpeza de importações | 0 é recusado (certo) | `import_config.rs` | não se aplica | sem problema | não |
| T29 | `koha_legacy` | vazio | troca do Koha | — | `koha_switch_page.rs` | não se aplica | contém endereço e nome de variável de senha, nunca a senha | não |

As outras chaves do arquivo: 35 são a mesma coisa que uma escolha da Família 1, e o resto está na lista B.

#### Família 3: as regras de circulação (66 tipos)

Comum a todas:

- **Onde é definida (3):** página "Regras de circulação" (`/equipe/admin/regras`), por unidade, categoria e política; também pela instalação (`starting_rules.rs`) e pela troca do Koha.
- **Precedência (6):** unidade > categoria > política > qualquer; valor "vazio" marcado de propósito esconde a regra mais geral. É a mesma ordem do Koha.
- **Quando falta (7 e 8):** coluna "sem regra".
- **Quando é inválida:** **a tela aceita qualquer texto**, menos nas 9 regras de dinheiro conferidas; o programa lê o começo do texto como número, e o que não começa por algarismo vale 0 (achado CFG-1).
- **Tela (9):** a mesma tela mostra o valor que vale e de onde vem.
- **Como é salva (10):** `circulation.set_rules`, uma gravação por formulário, no histórico; vale na operação seguinte. O prazo de um empréstimo já feito não muda. **Duas pessoas no mesmo escopo: a segunda desfaz em silêncio o que a primeira gravou** (achado CFG-4), porque a página não confere versão.
- **Testes (11):** `store/tests/circulation_rules.rs`, `elzevir/tests/circulation_rules.rs`, os cenários do oráculo de empréstimo, devolução e reserva (`checkout_oracle.rs`, `checkin_oracle.rs`, `holds_oracle.rs`). A comparação com o Koha (12) existe para valores bem escritos; **para valores mal escritos não existe**.

##### Regras que decidem (47, sem as 5 de empréstimo entre bibliotecas)

| nº | regra (1) | sem regra (2 e 8) | quem lê (4) | valores certos | texto errado faz (13) | Paulo? (14) |
|---|---|---|---|---|---|---|
| R1 | `issuelength` Prazo do empréstimo | 0: vence no mesmo dia (igual ao Koha) | `domain/checkout.rs:loan_rule` | número | "quatorze" vence hoje; "2 semanas" vira 2 dias | não |
| R2 | `lengthunit` Unidade do prazo | dias | `loan_rule`, `renewal.rs`, `suspension.rs`, `rental_fee.rs` | `days`, `hours` | "horas" ou "Hours" vira dias | não |
| R3 | `daysmode` Cálculo do vencimento | o do Koha (pula dias fechados) | `loan_rule` | `Calendar`, `Datedue`, `Days`, `Dayweek` | nome em português deixa de seguir o calendário escolhido | não |
| R4 | `renewalperiod` Prazo da renovação | **0: a renovação vence no mesmo dia** (igual ao Koha); "vazio" marcado usa o prazo do empréstimo | `loan_rule` | número | texto vale 0 | não |
| R5 | `hardduedate` Data-limite | nenhuma | `loan_rule` | `2026-12-20` | "20/12/2026" é ignorada sem aviso | não |
| R6 | `hardduedatecompare` Comparação com a data-limite | exatamente | `loan_rule` | `-1`, `0`, `1` | "antes" vira "exatamente" | não |
| R7 | `decreaseloanholds` Prazo menor com muitas reservas | a escolha da Família 1 | `store/loans/mod.rs:shortened_loan` | número | texto vale 0 | não |
| R8 | `maxissueqty` Empréstimos simultâneos | **sem esta regra nem a R9, não empresta** ("falta regra", igual ao Koha); "vazio" marcado = sem limite | `checkout.rs:too_many` | número | "cinco" vale 0: todos aparecem como "limite atingido" | não |
| R9 | `patron_maxissueqty` Total de empréstimos simultâneos | sem limite, se houver a R8 | `checkout.rs:patron_limit` | número; "vazio" = sem limite | texto vale 0; nome quase igual ao de cima | não |
| R10 | `maxonsiteissueqty` | sem limite | `too_many` | idem | idem | não |
| R11 | `patron_maxonsiteissueqty` | sem limite | `patron_limit` | idem | idem | não |
| R12 | `renewalsallowed` Renovações permitidas | 0: não renova | `renewal.rs:limits` | número | "três" vale 0 | não |
| R13 | `norenewalbefore` Sem renovação antes de | livre | `renewal.rs:too_soon` | número | texto vale 0 | não |
| R14 | `noautorenewalbefore` | livre | `auto_renewal.rs:soonest_automatic` | número | idem | não |
| R15 | `no_auto_renewal_after` Sem renovação automática depois de | sem limite | `auto_renewal.rs:too_late` | número | texto vale 0: nunca renova sozinho | não |
| R16 | `no_auto_renewal_after_hard_limit` | sem limite | idem | data | data brasileira é ignorada | não |
| R17 | `auto_renew` Renovação automática | não | `auto_renewal.rs:marks_loan` | `0`, `1` | **"não" liga** | não |
| R18 | `fine` Valor da multa | sem multa | `account.rs:fine_rule` | `1.50` | vírgula é recusada com mensagem (certo) | não |
| R19 | `chargeperiod` Intervalo da multa | **sem multa** | `fine_rule` | número | "diário" vale 0: nunca cobra | não |
| R20 | `chargeperiod_charge_at` Quando cobrar | no fim do intervalo | `fine_rule` | `0`, `1` | só `1` muda: "início" não muda | não |
| R21 | `firstremind` Carência | sem carência | `fine_rule`, `suspension.rs` | número | texto vale 0 | não |
| R22 | `overduefinescap` Teto da multa por empréstimo | sem teto | `fine_rule` | `10.00` | recusada (certo) | não |
| R23 | `cap_fine_to_replacement_price` Multa limitada ao preço | não | `fine_rule` | `0`, `1` | só `1` liga: "sim" não liga | não |
| R24 | `finedays` Suspensão em dias | sem suspensão | `suspension.rs:late_suspension` | número | "um" vale 0: não suspende | não |
| R25 | `maxsuspensiondays` Suspensão máxima | sem teto | idem | número | texto vale 0: ninguém é suspenso | não |
| R26 | `suspension_chargeperiod` | 1 | idem | número | texto vira 1 | não |
| R27 | `rental_fee` Tarifa de empréstimo | nenhuma | `rental_fee.rs:rental_fees` | `2.00` | recusada (certo) | não |
| R28 | `rental_fee_daily` | nenhuma | `fee_by_time` | `0.50` | recusada (certo) | não |
| R29 | `rental_fee_hourly` | nenhuma | `fee_by_time` | `0.50` | recusada (certo) | não |
| R30 | `rentaldiscount` Desconto na tarifa (%) | 0 | `rental_fees` | número | texto vale 0 | não |
| R31 | `enrolment_fee` Tarifa de inscrição | nenhuma | `enrolment_fee.rs` | `5.00` | recusada (certo) | não |
| R32 | `hold_fee` Tarifa de reserva | nenhuma | `hold_fee.rs` | `1.00` | recusada (certo) | não |
| R33 | `expire_reserves_charge` Tarifa de reserva expirada | nenhuma | `store/hold_fees.rs:of_expired` | `3.50` | **"3,50" é aceita e cobra 3,00** (CFG-2) | não |
| R34 | `lost_item_processing_fee` Tarifa de exemplar perdido | nenhuma | `store/long_overdue.rs:processing_fee` | `4.50` | **"4,50" é aceita e cobra 4,00** (CFG-2) | não |
| R35 | `lostreturn` Reembolso do perdido que volta | reembolsa | `store/lost_found.rs:policies` | `refund`, `refund_unpaid`, `charge`, `restore`, `0` | qualquer outro texto, até "não", reembolsa | não |
| R36 | `processingreturn` Reembolso da tarifa de processamento | reembolsa | idem | os mesmos | idem | não |
| R37 | `reservesallowed` Reservas permitidas (total) | **0: não reserva** | `hold.rs:check_item` | número | texto vale 0 | não |
| R38 | `holds_per_record` Reservas por registro | 1 | `check_item` | número | texto vale 0: ninguém reserva | não |
| R39 | `holds_per_day` Reservas por dia | sem limite | `check_item` | número | idem | não |
| R40 | `max_holds` Total de reservas permitidas | sem limite | `check_item` | número | idem; nome quase igual ao R37 | não |
| R41 | `holds_pickup_period` Prazo para retirar | 7 dias (Koha: `ReservesMaxPickUpDelay`) | `hold.rs:pickup_days` | número | texto vale 0 | não |
| R42 | `holdallowed` Política de reserva | qualquer unidade | `hold.rs:branch_item_rule` | `not_allowed`, `from_home_library`, `from_any_library`, `from_local_hold_group` | qualquer outro texto, até "não", **libera** a reserva | não |
| R43 | `hold_fulfillment_policy` | qualquer | idem | nomes em inglês do Koha | idem | não |
| R44 | `onshelfholds` Reserva de exemplar na estante | "se algum indisponível" (dito na tela) | `hold.rs:for_item` | `0`, `1`, `2` | texto vale 0 | não |
| R45 | `opacitemholds` Reserva de exemplar específico | `Y` (dito na tela) | `for_item` | `Y`, `N`, `F` | só `N` e `F` maiúsculos valem: "não" ou "n" **libera** | não |
| R46 | `returnbranch` Destino na devolução | unidade de origem | `store/returns.rs:return_policy` | `homebranch`, `holdingbranch`, `noreturn`, `returnbylibrarygroup` | outro texto manda à unidade de origem | não |
| R47 | `waiting_hold_cancellation` | não | `hold.rs:may_ask_to_cancel` | `0`, `1` | **"não" liga** | não |

`fill_other_biblio_holds_policy` também decide (`store/holds.rs:fill_at_checkout`; sem regra: não atende). É a 48ª e segue o mesmo padrão.

Fora desta lista: `note` (só uma anotação), 12 regras de funções que o Elzevir não tem (aparecem com o aviso "guardada") e 5 de empréstimo entre bibliotecas (fora da auditoria).

#### Família 4: configurações que moram em páginas próprias

| nº | o que é (1) | onde fica (3) | quem lê (4) | padrão (2) | quando muda (10) | ponto cego (13) | Paulo? (14) |
|---|---|---|---|---|---|---|---|
| O1 | Categoria de leitor: validade, bloqueio por inscrição vencida, renovação própria, sugestões, mensagens | `/equipe/leitores/categorias` | `store/patrons.rs`, `self_renewal.rs`, `policy_exceptions.rs` | o da categoria | na operação seguinte | uma categoria pode ser mais dura que a escolha geral; a tela da escolha não mostra quais | não |
| O2 | Exceções por unidade (4 escolhas) e por categoria (1 escolha) | página da própria escolha | `store/policy_exceptions.rs:at`, `for_patron` | nenhuma | na operação seguinte | **a exceção continua quando a biblioteca muda o valor geral, e continua quando volta ao padrão** (é o desenho; a página lista as exceções) | não |
| O3 | Calendário: feriados e horários por unidade | `/equipe/admin/calendario` | `domain/calendar.rs`, `store/calendar.rs` | tudo aberto | na operação seguinte; prazo já dado não muda | biblioteca nova sem feriados conta multa em todos os dias | Sim, na instalação |
| O4 | Regras de aviso de atraso por unidade e categoria | `/equipe/admin/avisos` | `store/overdue_notices` | nenhuma | na rodada seguinte | conferido no relatório de avisos | — |
| O5 | Módulos ligados e desligados | `/equipe/admin/modulos` | `app/modules`, `web` | conforme a instalação | na hora | desligar esconde as escolhas do módulo, mas o valor gravado continua | não |
| O6 | Terminais de autoatendimento | `/equipe/admin/autoatendimento` | `sip2/src/server` | nenhum | na próxima entrada do terminal | soma com `[sip2.terminals]` do arquivo | não |
| O7 | Preço de reposição e textos da perda por política | rodapé da página de regras | `store/loss_charges.rs` | vazio | na hora | aqui a vírgula é aceita e lida certo; na tarifa logo acima, não (CFG-2) | não |
| O8 | IA: ligada, provedor, limite por dia | `/equipe/admin/ia` | `app/ai_settings.rs` | desligada | na hora | a página vence o arquivo; a chave fica em arquivo separado | não |
| O9 | Variáveis de ambiente: `ELZEVIR_STAFF_PASSWORD`, `ELZEVIR_KOHA_PASSWORD` e as nomeadas em `*_env` | sistema | `init.rs`, `koha_codes.rs`, `config/mod.rs` | vazio | ao iniciar | nenhuma muda regra de circulação (certo) | não |

### B. As outras configurações, uma linha cada

#### Escolhas do registro (112)

| nº | nome | efeito | padrão | problema |
|---|---|---|---|---|
| B1 | `circulation.loans.loan_count_fields` | Por que campos devem ser divididas as contagens de empréstimos do dia do leitor? Nenhum: só os totais. | `location, itype, ccode` | sem problema |
| B2 | `circulation.loans.automatic_renewal_notices` | O leitor recebe um aviso com o resultado das renovações automáticas? | `preferences` | sem problema |
| B3 | `circulation.loans.keep_on_site` | Depois de um empréstimo local, o balcão mantém marcado "No local" para o próximo exemplar do mesmo leitor? | Não | sem problema |
| B4 | `circulation.loans.record_local_use` | Quando chega à devolução um exemplar que não está emprestado, conta como uso dentro da biblioteca? | Não | sem problema |
| B5 | `circulation.loans.tell_debt_at_checkin` | A devolução avisa o balcão de quanto o leitor deve ao todo, e não só da multa daquela devolução? O nome do leitor não aparece. | Não | sem problema |
| B6 | `circulation.loans.confirm_parts` | O balcão confirma que todas as peças do exemplar estão presentes, ao emprestar e ao devolver? | Não | sem problema |
| B7 | `circulation.loans.barcode_filter` | O que se faz com o código de barras lido antes de procurar o exemplar? | `OFF` | não vale no inventário por leitura na estante, nas bibliografias de curso nem no cadastro rápido do balcão (CFG-8) |
| B8 | `circulation.debt.open_receipt_after_payment` | O recibo vai para a impressora sozinho depois de um pagamento no balcão? O link para abrir o recibo continua na página. | Não | sem problema |
| B9 | `circulation.loans.patron_loan_notes` | O leitor pode escrever, na conta do OPAC, uma nota sobre o livro que está com ele, como uma página rasgada? | Não | sem problema |
| B10 | `circulation.return_claims.claim_returned_lost_value` | Qual número de situação de perdido o exemplar recebe quando o leitor diz que já o devolveu? Zero usa o número 1. | vazio | sem problema |
| B11 | `circulation.return_claims.claim_returned_warning_threshold` | Acima de quantas alegações de devolução a ficha do leitor avisa? Zero avisa já na primeira. | vazio | sem problema |
| B12 | `circulation.holds.pull_shuffled` | Com uma unidade separando cada reserva, a ordem das unidades é sorteada para cada título, para dividir o trabalho? Se não, vale a ordem que a rede cadastrou. | Não | só vale com "uma unidade separa" (dito na pergunta) |
| B13 | `circulation.holds.send_when_cancelled` | Quando a equipe cancela uma reserva na lista das que aguardam retirada, o exemplar de outra unidade já começa a viagem de volta? Sem isso, ele é enviado quando o código de barras é lido. | Não | sem problema |
| B14 | `circulation.holds.can_mark_holds_to_pull_as_lost` | A lista de reservas a separar pode marcar como perdido um exemplar que não está na estante? | `do_not_allow` | sem problema |
| B15 | `circulation.holds.update_item_when_lost_from_hold_list` | Qual número de situação de perdido o exemplar recebe quando não está na estante ao separar? Zero usa o número 1. | vazio | sem problema |
| B16 | `circulation.hold_notices.hold_reminder_days` | Quantos dias antes do último dia para retirada o leitor recebe um lembrete da reserva que ainda espera? Zero não envia lembrete. | vazio | sem problema |
| B17 | `circulation.holds.hold_for_suggester` | O leitor que sugeriu uma compra ganha a reserva do título quando ele é encomendado, ou quando chega, se antes não havia exemplar para reservar? | Não | sem problema |
| B18 | `circulation.holds.tell_waiting_holds_at_checkin` | A devolução avisa o balcão de que o leitor tem reservas esperando retirada naquela biblioteca? O nome do leitor não aparece. | Não | sem problema |
| B19 | `circulation.holds.patron_notes` | O leitor pode escrever uma observação na reserva, no OPAC e na API, e ler a que ela tiver? A equipe sempre pode escrever. | Não | sem problema |
| B20 | `circulation.holds.several_items` | Dá para reservar vários exemplares de um título de uma vez? | Não | sem problema |
| B21 | `circulation.holds.several_titles` | Dá para reservar vários títulos de uma vez, a partir de uma página de resultados ou de uma lista? | Sim | sem problema |
| B22 | `circulation.holds.print_slip_when_set_aside` | Quando a própria devolução separa o exemplar para uma reserva, a papeleta da reserva vai logo para a impressora? | Não | só faz algo com "separar na devolução" ligado; a tela não avisa |
| B23 | `circulation.terminals.terminal_tells_location` | O terminal de autoatendimento recebe a localização do exemplar no lugar da biblioteca de origem? As máquinas que separam por localização precisam dela. | Não | sem problema |
| B24 | `circulation.enrolment.membership_expiry_days_notice` | Quantos dias antes do fim da inscrição o leitor recebe o aviso? Zero não envia aviso. | vazio | nome parecido com `notify_borrower_departure`: esta manda e-mail ao leitor, a outra só avisa na tela |
| B25 | `circulation.enrolment.notify_borrower_departure` | Quantos dias antes do fim da inscrição o cadastro do leitor, a conta dele e o autoatendimento avisam? Zero nunca avisa. | `30` | nome parecido com a de cima |
| B26 | `circulation.enrolment.cardnumber_shortest` | Qual o mínimo de caracteres de uma carteirinha? Zero não limita. | vazio | sem problema |
| B27 | `circulation.enrolment.cardnumber_longest` | Qual o máximo de caracteres de uma carteirinha? Zero deixa só o limite de 32 do cadastro. | vazio | sem problema |
| B28 | `circulation.enrolment.patron_required_fields` | Quais campos todo leitor precisa ter? Carteirinha, sobrenome, unidade e categoria são sempre obrigatórios. | `surname, cardnumber` | mais obrigatórios e escondidos ao mesmo tempo: o obrigatório vence |
| B29 | `circulation.enrolment.patron_hidden_fields` | Quais campos a biblioteca deixa fora do formulário de leitor? O que já está no cadastro fica, e um campo deixado de fora nunca é obrigatório. | vazio | sem problema |
| B30 | `circulation.enrolment.patron_folded_fields` | Quais campos o formulário do balcão deixa recolhidos em "Mais campos"? Um campo obrigatório nunca fica recolhido. | vazio | sem problema |
| B31 | `circulation.enrolment.dependent_prefill_fields` | Ao cadastrar um dependente, quais campos já vêm preenchidos com os dados do fiador? A equipe pode mudá-los antes de salvar. | `phone,email,streetnumber,address,city,state,zipcode,country` | sem problema |
| B32 | `circulation.enrolment.update_messaging_prefs_on_category_change` | Quando um leitor muda de categoria, os avisos que ele recebe passam a ser os da nova categoria? | `softyes` | sem problema |
| B33 | `circulation.enrolment.notice_email` | Para qual dos dois e-mails do leitor vão os avisos? | `first_then_second` | sem problema |
| B34 | `circulation.enrolment.category_change_by_age` | O Elzevir muda sozinho a categoria de quem passou da idade? | Não | sem problema |
| B35 | `circulation.renewal_notices.renewal_notice` | A renovação envia um aviso ao leitor que pediu a mensagem de empréstimo? | Não | sem problema |
| B36 | `circulation.hold_notices.hold_placed_patron_email` | O leitor recebe um e-mail que confirma a reserva nova? | Não | sem problema |
| B37 | `circulation.hold_notices.hold_placed_library_email` | A unidade do leitor recebe um e-mail a cada reserva nova? | Não | sem problema |
| B38 | `circulation.printed_notices.print_notices_max_lines` | Quantos exemplares um aviso de atraso impresso lista, no máximo? Zero lista todos. | `0` | sem problema |
| B39 | `circulation.printed_notices.email_overdues_no_email` | A biblioteca recebe por e-mail quantos avisos de atraso do dia esperam no papel porque o leitor não tem e-mail? | Sim | sem problema |
| B40 | `circulation.account_messages.welcome_email` | O leitor novo recebe um e-mail de boas-vindas? | Não | sem problema |
| B41 | `circulation.account_messages.payment_receipt_email` | O pagamento ou o abono envia o recibo por e-mail? | Não | sem problema |
| B42 | `opac.catalog.opac_search_order` | Em que ordem começa a busca no OPAC? Por relevância, o que mais combina vem primeiro e, sem palavras, a lista segue o título. Cada visitante pode mudar a ordem da busca na página. | `relevance` | sem problema |
| B43 | `staff.catalog.organization_code` | Com que código de organização MARC a biblioteca assina os registros? Ele acompanha os registros e as autoridades feitos aqui quando saem do sistema. Vazio: os registros saem sem assinatura. | `OSt` | "Desfazer" leva a `OSt`, e não ao vazio da instalação (CFG-3) |
| B44 | `staff.catalog.part_order` | Em que ordem aparecem as partes de uma obra que contém outras? O lugar segue o volume, o número e a página que cada parte informa; a parte sem lugar vem no fim. A lista do OPAC segue a mesma ordem. | `title` | sem problema |
| B45 | `staff.catalog.staff_search_order` | Em que ordem começa a busca no catálogo da equipe? Por relevância, o que mais combina vem primeiro e, sem palavras, a lista segue o título. Cada pessoa pode mudar a ordem da busca na página. | `relevance` | sem problema |
| B46 | `catalog.bin.bin_days` | Por quanto tempo a lixeira guarda o que foi apagado, antes de listar para revisão? | `0` | sem problema |
| B47 | `catalog.bin.bin_auto_purge` | Apagar para sempre, sozinho, o que passou do prazo? | Não | sem problema |
| B48 | `catalog.portal.harvest_items` | Enviar os exemplares junto com os registros que outros catálogos coletam? | Não | sem problema |
| B49 | `catalog.portal.opac_on_order` | Dizer no OPAC quantos exemplares de um título foram encomendados e ainda não chegaram? | Não | sem problema |
| B50 | `catalog.portal.record_reports` | Quem pode apontar um erro em um registro do OPAC? | `nobody` | sem problema |
| B51 | `catalog.portal.page_problems` | Quem pode avisar um problema em uma página do OPAC? | `nobody` | sem problema |
| B52 | `catalog.portal.popular_titles` | Ter no OPAC uma página dos títulos mais emprestados e mais reservados? | Não | sem problema |
| B53 | `catalog.portal.next_shelf` | Deixar o público ver o que está ao lado de um exemplar na estante? | `shown,branch,location,collection` | sem problema |
| B54 | `circulation.desk_search.item_barcode_fallback_search` | Quando nenhum exemplar tem o código digitado para emprestar, procurar no catálogo e oferecer os exemplares encontrados? | Não | sem problema |
| B55 | `opac.account.virtual_card_code` | Em que tipo de código o cartão aparece no celular? | `code39` | sem problema |
| B56 | `opac.account.savings` | Onde o leitor vê quanto os empréstimos dele teriam custado? | vazio | sem problema |
| B57 | `opac.portal.author_information` | O que o registro no OPAC conta de quem escreveu a obra, além do nome? | vazio | sem problema |
| B58 | `opac.portal.hidden_notes` | Quais notas o registro no OPAC deixa de fora? | vazio | tem 22 opções e a tela só grava 16 (CFG-5) |
| B59 | `opac.suggestions.purchase_suggestions` | Os leitores podem sugerir compras no OPAC? | Sim | sem problema |
| B60 | `opac.suggestions.suggestion_author` | No formulário de sugestão do leitor, o campo autor: | `optional` | sem problema |
| B61 | `opac.suggestions.suggestion_publisher` | No formulário de sugestão do leitor, o campo editora: | `optional` | sem problema |
| B62 | `opac.suggestions.suggestion_place` | No formulário de sugestão do leitor, o campo lugar de publicação: | `optional` | sem problema |
| B63 | `opac.suggestions.suggestion_series` | No formulário de sugestão do leitor, o campo série: | `optional` | sem problema |
| B64 | `opac.suggestions.suggestion_isbn` | No formulário de sugestão do leitor, o campo ISBN: | `optional` | nenhum teste cita esta escolha pelo nome |
| B65 | `opac.suggestions.suggestion_year` | No formulário de sugestão do leitor, o campo ano de publicação: | `optional` | nenhum teste cita esta escolha pelo nome |
| B66 | `opac.suggestions.suggestion_quantity` | No formulário de sugestão do leitor, o campo número de exemplares: | `optional` | nenhum teste cita esta escolha pelo nome |
| B67 | `opac.suggestions.suggestion_format` | No formulário de sugestão do leitor, o campo tipo de material: | `optional` | nenhum teste cita esta escolha pelo nome |
| B68 | `opac.suggestions.suggestion_reason` | No formulário de sugestão do leitor, o campo motivo, da lista da biblioteca: | `optional` | nenhum teste cita esta escolha pelo nome |
| B69 | `opac.suggestions.suggestion_note` | No formulário de sugestão do leitor, o campo observação: | `optional` | sem problema |
| B70 | `opac.suggestions.suggestion_branch` | No formulário de sugestão do leitor, o campo filial onde é pedido: | `optional` | nenhum teste cita esta escolha pelo nome |
| B71 | `opac.suggestions.new_suggestion_mail` | Quem recebe um e-mail quando chega uma sugestão de compra? | `none` | sem problema |
| B72 | `opac.suggestions.suggestion_mail_address` | Que endereço recebe as sugestões de compra? | vazio | sem problema |
| B73 | `opac.portal.copies_show` | Qual unidade o catálogo público mostra em cada exemplar de um título? | `holding` | sem problema |
| B74 | `opac.portal.results_show` | Na lista de resultados, qual unidade aparece para os exemplares disponíveis? | `homebranch` | sem problema |
| B75 | `opac.portal.branch_facets` | Quais unidades filtram uma busca, no catálogo público e no da equipe? | `holding` | sem problema |
| B76 | `opac.portal.place_looks_at` | Quando a busca fica em uma unidade ou em um grupo de unidades, quais exemplares contam como de lá? | `homebranch` | sem problema |
| B77 | `opac.portal.own_branch_first` | O leitor que entrou na conta busca primeiro na própria unidade? | Não | sem problema |
| B78 | `opac.portal.branch_pages` | O catálogo público tem uma página das unidades, com o lugar de cada uma e como falar com ela? | Sim | sem problema |
| B79 | `opac.portal.news_of_any_branch` | Qualquer pessoa pode ler as notícias de qualquer unidade? | Não | sem problema |
| B80 | `circulation.courses.course_end_notice_days` | Quantos dias antes do último o sistema avisa que o período de um curso está acabando? No máximo 365, e 0 não avisa. | `14` | aceita mais que 365 e trata como 365 (dito na pergunta) |
| B81 | `staff.interface.desk_sounds` | O balcão responde a cada leitura com um som, para as contas que não escolheram nada sobre isso? | Não | sem problema |
| B82 | `staff.interface.first_weekday` | Em que dia começam as semanas do calendário, para as contas que não escolheram nada sobre isso? | `0` | sem problema |
| B83 | `staff.interface.own_branch_items` | O acervo mostra só os exemplares da unidade em que a pessoa está, para as contas que não escolheram nada sobre isso? | Não | sem problema |
| B84 | `staff.interface.browse_results` | O registro aberto no acervo tem botões para o resultado anterior e o próximo? | Não | sem problema |
| B85 | `staff.interface.patron_suggestions` | A busca de leitores sugere nomes enquanto se digita? | Sim | sem problema |
| B86 | `technical.acquisitions.create_items` | Quando os exemplares de um pedido são criados? | `ordering` | sem problema |
| B87 | `technical.acquisitions.orders_from` | De que endereço saem os pedidos enviados aos fornecedores? Vazio é o da própria biblioteca. | vazio | sem problema |
| B88 | `technical.acquisitions.orders_reply_to` | A que endereço os fornecedores respondem os pedidos? Vazio é o da própria biblioteca. | vazio | sem problema |
| B89 | `technical.serials.carry_notes` | O próximo fascículo esperado leva a nota do fascículo recebido antes dele? | Sim | sem problema |
| B90 | `technical.serials.previous_issue_loanable` | Receber um fascículo libera o fascículo anterior para empréstimo? | Não | sem problema |
| B91 | `technical.serials.renewal_adds_suggestion` | Renovar uma assinatura cria uma sugestão de compra para a biblioteca avaliar? | Não | sem problema |
| B92 | `technical.serials.routing_lists` | A biblioteca usa listas de circulação de periódicos? | Sim | sem problema |
| B93 | `technical.serials.routing_adds_holds` | Imprimir a guia de circulação faz as reservas na ordem da lista? | Não | sem problema |
| B94 | `technical.serials.copy_leaves_empty` | Quais campos a cópia de uma assinatura deixa vazios? | vazio | tem 22 opções e a tela só grava 16 (CFG-5) |
| B95 | `technical.serials.staff_issue_count` | Quantos dos últimos fascículos o registro da equipe mostra? | `3` | sem problema |
| B96 | `technical.serials.opac_issue_count` | Quantos dos últimos fascículos o registro do OPAC mostra? | `3` | sem problema |
| B97 | `technical.serials.claims_from` | De que endereço saem as cobranças de fascículos atrasados? Vazio é o da própria biblioteca. | vazio | sem problema |
| B98 | `technical.serials.claims_reply_to` | A que endereço os fornecedores respondem as cobranças? Vazio é o da própria biblioteca. | vazio | sem problema |
| B99 | `technical.cataloging.consider_heading_use` | Os formulários e a ligação de cabeçalhos deixam de fora a autoridade cujo registro indica outro uso? | Não | sem problema |
| B100 | `technical.cataloging.show_heading_use` | As sugestões e a lista de autoridades dizem para que cada cabeçalho pode ser usado? | Não | sem problema |
| B101 | `technical.cataloging.authority_hierarchy` | A árvore de termos mais amplos e mais específicos aparece, no bloco da autoridade e acima dos resultados do OPAC? | Não | sem problema |
| B102 | `technical.cataloging.related_terms_in_search` | A busca também encontra um título pelos termos mais amplos, mais específicos e relacionados das autoridades dele? | Não | sem problema |
| B103 | `technical.cataloging.content_warning_field` | Em que campo MARC os seus arquivos guardam os avisos de conteúdo, além do 520 com primeiro indicador 4? | vazio | sem problema |
| B104 | `technical.cataloging.existing_headings_only` | Quem cataloga só escolhe autoridades que o catálogo já tem? | Não | sem problema |
| B105 | `technical.cataloging.field_help_address` | Que página explica um campo dos formulários de catalogação? Vazio abre a página da ontologia BIBFRAME. | vazio | sem problema |
| B106 | `technical.cataloging.import_protected` | Quais campos do registro que já existe uma importação nunca muda? | vazio | sem problema |
| B107 | `technical.cataloging.import_fills` | Quais campos uma importação só preenche quando o registro que já existe não tem nenhum? | vazio | sem problema |
| B108 | `technical.cataloging.import_joins` | A quais campos uma importação acrescenta o que falta, mantendo o que o registro já tem? Um campo de um só valor é apenas preenchido. | vazio | sem problema |
| B109 | `technical.cataloging.import_keeps_missing` | Quais campos uma importação substitui, mas nunca deixa vazios? | vazio | sem problema |
| B110 | `technical.cataloging.unique_inventory_number` | Cada número de tombo pertence a um exemplar só? | Não | sem problema |
| B111 | `technical.printing.order_columns` | Quais colunas tem o pedido impresso de um grupo de cestas? | `with_taxes` | sem problema |
| B112 | `technical.printing.order_text` | Que texto da biblioteca o pedido impresso traz acima dos títulos? Vazio não imprime nenhum. | vazio | sem problema |

#### Chaves do `elzevir.toml`

As 35 chaves que são também uma escolha estão nas tabelas das escolhas. As 47 restantes:

| chave | efeito | padrão | problema |
|---|---|---|---|
| `catalog.auto_barcode` | Como se numera um exemplar gravado sem código de barras | off | sem problema |
| `call_number.author_table` | A tabela de autores que sugere números de chamada | vazio | sem problema |
| `search.complete_words` | A caixa de busca completa cada palavra digitada? | sim | sem problema |
| `search.cancelled_numbers` | A caixa de busca encontra um registro pelos números cancelados ou errados dele? | não | sem problema |
| `acquisitions.received_item_status` | A situação que o exemplar recebe quando o pedido chega | available | sem problema |
| `acquisitions.undone_receipt_item_status` | A situação que o exemplar recebe quando o recebimento é desfeito | unchanged | sem problema |
| `acquisitions.marc_order` | O que o arquivo MARC do fornecedor preenche no pedido | vazio | sem problema |
| `notices.country` | O código do país de um celular digitado sem ele | 55 | sem problema |
| `notices.area` | O DDD de um celular digitado sem ele | vazio | sem problema |
| `notices.email_reply_to` | Para onde vão as respostas aos e-mails da biblioteca | o remetente do e-mail | sem problema |
| `notices.email_return_path` | Para onde volta o e-mail que não foi entregue | o remetente do e-mail | sem problema |
| `notices.overdue_report_to` | Quem é avisado das cobranças de atraso que esperam em papel | o e-mail da unidade | sem problema |
| `notices.passed_on_report_to` | Quem é avisado dos exemplares que passaram de uma reserva vencida para a seguinte | o e-mail da unidade | sem problema |
| `notices.mistakes_to` | Quem é avisado dos erros apontados nos registros | vazio | sem problema |
| `notices.problems_to` | Quem é avisado dos problemas apontados nas páginas do OPAC | vazio | sem problema |
| `notices.telegram.api` | O endereço do serviço do Telegram | https://api.telegram.org | sem problema |
| `notices.whatsapp.url` | O endereço do serviço do WhatsApp | vazio | sem problema |
| `notices.whatsapp.gateway` | O tipo do serviço do WhatsApp | evolution | sem problema |
| `notices.whatsapp.instance` | A conta no serviço do WhatsApp | vazio | sem problema |
| `notices.sms.url` | O endereço do serviço de SMS | vazio | sem problema |
| `notices.sms.max_chars` | O máximo de caracteres de um SMS | 160 | sem problema |
| `printing.spine_labels` | O modelo próprio de etiquetas de lombada | modelo do Elzevir | sem problema |
| `printing.patron_cards` | O modelo próprio de carteirinhas | modelo do Elzevir | sem problema |
| `printing.receipts` | O modelo próprio de recibos | modelo do Elzevir | sem problema |
| `printing.discharges` | O modelo próprio do nada consta | modelo do Elzevir | sem problema |
| `printing.catalog_card` | O modelo próprio da ficha catalográfica | modelo do Elzevir | sem problema |
| `printing.gift_agreement` | O modelo próprio do termo de doação | modelo do Elzevir | sem problema |
| `printing.gift_thanks` | O modelo próprio da carta de agradecimento | modelo do Elzevir | sem problema |
| `printing.cataloguer` | O bibliotecário que assina a ficha catalográfica | vazio | sem problema |
| `printing.cataloguer_registration` | O registro profissional desse bibliotecário | vazio | sem problema |
| `suggestions.required` | Campos da sugestão que é preciso preencher | vazio | sem problema |
| `suggestions.hidden` | Campos da sugestão que o leitor não vê | vazio | sem problema |
| `suggestions.excluded_categories` | Categorias que não fazem sugestões de compra | vazio | nome de categoria ou unidade trocado na tela impede o servidor de subir (CFG-6) |
| `covers.contact` | O contato informado aos serviços de capas | vazio | sem problema |
| `z3950.database` | O nome da base Z39.50 | biblios | sem problema |
| `z3950.timeout_seconds` | Segundos em que uma conexão Z39.50 calada fica aberta | 300 | sem problema |
| `z3950.max_records` | O máximo de registros de uma resposta Z39.50 | 100 | sem problema |
| `sru.base_url` | O endereço público do servidor SRU | vazio | sem problema |
| `sru.title` | O nome do catálogo informado por SRU | vazio | sem problema |
| `sru.default_records` | Quantos registros tem uma resposta SRU que não pede quantidade | 10 | sem problema |
| `sru.max_records` | O máximo de registros de uma resposta SRU | 50 | sem problema |
| `oai.repository_identifier` | O identificador deste catálogo para quem coleta registros | vazio | sem problema |
| `oai.base_url` | O endereço público em que os registros são coletados | vazio | sem problema |
| `oai.repository_name` | O nome deste catálogo para quem coleta registros | vazio | sem problema |
| `oai.admin_email` | O endereço para o qual escreve quem coleta registros | vazio | sem problema |
| `oai.max_count` | O máximo de registros coletados de cada vez | 50 | sem problema |
| `draft_sources` | Servidores de que se copiam registros | vazio | sem problema |

#### Regras que não decidem nada

`note` (anotação) e 12 guardadas sem efeito, marcadas na tela: `recalls_allowed`, `recalls_per_record`, `on_shelf_recalls`, `recall_due_date_interval`, `recall_overdue_fine`, `recall_shelf_time`, `bookings_lead_period`, `bookings_trail_period`, `article_requests`, `article_request_fee`, `open_article_requests_limit`, `unseen_renewals_allowed`. Sem problema.

### Respostas às oito conferências pedidas

1. **Escolha mostrada que ninguém lê:** nenhuma. As 307 têm leitor no código. Lida só em parte dos lugares: o filtro do código de barras (CFG-8). O contrário, tela que diz menos do que faz: CFG-12.
2. **Padrão diferente entre código, registro, tela e especificação:** nenhum caso. O padrão da tela vem do próprio registro, e o do registro foi comparado com o inventário do Koha (`data/koha-26.05/sysprefs.json`). Três escolhas nascem com valor próprio gravado pela instalação, de propósito, e é aí que o "Desfazer" falha (CFG-3).
3. **Nomes parecidos com sentidos diferentes:**

| nomes | diferença |
|---|---|
| regra "Total de reservas permitidas", regra "Reservas permitidas (total)", escolha "Quantas reservas o leitor pode ter ao mesmo tempo?" | a primeira conta todas as reservas do leitor; a segunda conta as da mesma política; a terceira é o teto da biblioteca. As três valem juntas |
| regra "Empréstimos simultâneos" e regra "Total de empréstimos simultâneos" | por política e no total |
| regra "Teto das multas de atraso" e escolha "Qual é o máximo que um leitor pode dever em multas" | por empréstimo e por leitor |
| `[circulation.long_overdue]` e "Quando o leitor diz que devolveu, depois de quantos dias o livro é dado por perdido" | dois caminhos para dar por perdido e cobrar; não cobram duas vezes (`charged_for_loss`) |
| `membership_expiry_days_notice` e `notify_borrower_departure` | uma envia e-mail, a outra só avisa na tela |
| `session_minutes` e `service_idle` | sessão da pessoa e atendimento aberto no balcão |
| `[privacy] reading_history_days` e `last_borrowers_days` | histórico do leitor e últimos nomes anotados no exemplar |
| "bloqueio por inscrição vencida" na categoria e na escolha geral | a categoria vence |

   Não achei duas configurações que se contradigam sem uma ordem definida.
4. **Valor inválido, em branco ou fora da faixa:** no banco, as travas das colunas recusam (saída `[F]` abaixo) e a tela recusa texto que não é número; no `elzevir.toml`, erro ao ligar, com as falhas do CFG-9; nas regras de circulação, aceita calado (CFG-1 e CFG-2).
5. **Precedência:** exceção da unidade > exceção da categoria > valor gravado pela biblioteca > `elzevir.toml` > padrão. Só quatro escolhas aceitam exceção por unidade e uma delas também por categoria. A exceção **continua** quando a biblioteca muda ou desfaz o valor geral (saída `[E]`).
6. **Quando a mudança passa a valer:** na operação seguinte, porque cada gravação lê as escolhas na mesma transação. Exceções: `elzevir.toml`, só ao reiniciar; nove valores da equipe (senhas erradas, duração da sessão, sons, primeiro dia da semana, ordem da busca, exemplares da própria unidade, botões anterior e próximo, últimos leitores, sugestão de nomes) ficam na memória e são relidos ao gravar pela tela e a cada entrada da equipe. Rodada diária em andamento: cada empréstimo é uma leitura da mesma transação, então a mudança pega a rodada seguinte. Segundo programa no mesmo banco: ver saída `[F]`.
7. **Duas pessoas gravando ao mesmo tempo:** todas as páginas de escolhas recusam a gravação velha (saída `[E]`, `Stale`). A página de regras não (CFG-4).
8. **Padrões que merecem decisão do Paulo:** pergunta 22 da parte 8.

Saídas `[E]` e `[F]` da sonda `probe_cfg_a`:

```
[E] excecao depois de mudar a biblioteca: [ChoiceException { choice: CheckoutDebtLimit, level: Branch(BranchId(2)), value: MoneyLimit(Above(Money(2000))), row_version: 2 }]
[E] excecao depois de voltar ao padrao: [ChoiceException { choice: CheckoutDebtLimit, level: Branch(BranchId(2)), value: MoneyLimit(Above(Money(2000))), row_version: 2 }]
[E] gravar com versao velha: Err(Rejected(CirculationSettings(Stale)))
[F] segundo processo abriu
[F] o outro le Resolved { value: 3, source: Institution { row_version: 2 } }
[F] UPDATE circulation_settings SET fines_calendar = 'xyz' => Err("CHECK constraint failed: fines_calendar IN ('noFinesWhenClosed', 'ignoreCalendar')")
[F] UPDATE circulation_settings SET checkout_debt_limit = -5 => Err("CHECK constraint failed: checkout_debt_limit IS NULL OR checkout_debt_limit >= -1")
[F] UPDATE circulation_settings SET numbered_credits = 'nada' => Ok(1)
[F] UPDATE circulation_settings SET total_holds_limit = -1 => Err("CHECK constraint failed: total_holds_limit BETWEEN 0 AND 4294967295")
[F] DELETE FROM circulation_settings => Ok(1)
[F] INSERT INTO circulation_settings (id) VALUES (2) => Err("CHECK constraint failed: id = 1")
[F] UPDATE circulation_rules SET value = 'abc' WHERE 1 => Ok(1)
[F] UPDATE staff_settings SET first_weekday = '9' => Err("CHECK constraint failed: first_weekday IN ('0', '1', '2', '3', '4', '5', '6')")
[F] UPDATE opac_account_settings SET library_networks = 'qualquer coisa' => Ok(1)
[F] UPDATE opac_account_settings SET savings = 'qualquer' => Ok(1)
[F] UPDATE circulation_settings SET expired_patron_may_not = 'qualquer' => Ok(0)
[F] UPDATE circulation_settings SET patron_activity = 'qualquer' => Ok(0)
[F] politica depois: Ok((Resolved { value: NoFinesWhenClosed, source: KohaDefault }, Resolved { value: Above(Money(500)), source: KohaDefault }, Resolved { value: 50, source: KohaDefault }))
```

---

## 4. Comparação com o Koha

O Koha é referência, não juiz. Em cada caso comparei o resultado, e não a forma.

### 4.1. O que bate

Pela leitura do código do Koha e pelas gravações do Koha que o projeto já guarda:

- **Vencimento:** dias corridos, dias fechados, semanas inteiras fechadas, empréstimo por hora à noite e os quatro modos de cálculo.
- **Limites:** regra geral e por política ao mesmo tempo, uso no local, limite em branco, zero e por unidade. Dois balcões com o mesmo exemplar: só um consegue emprestar.
- **Multa:** carência, período de cobrança, teto por empréstimo, teto pelo preço do livro, multa por hora, domingos e feriados. Seis combinações de "de qual unidade é a regra" dão o mesmo valor na rodada diária e na devolução.
- **Suspensão:** extensão de uma suspensão já existente e teto de dias.
- **Reservas:** qual reserva cada exemplar atende, último dia de retirada, vencimento em dia fechado e fila sem buracos.
- **Autoatendimento, portal e API** passam pela mesma conferência do balcão.
- **Periódicos:** 1.024 calendários com 14 datas cada saíram iguais aos do próprio código do Koha.
- **MARC21 sem edição:** 11 registros variados saem iguais aos que entraram.

### 4.2. O que difere de propósito

`docs/known-deviations.md` tem 52 diferenças numeradas. Comparei com o código as que tocam nas áreas auditadas (estão citadas em cada área da parte 2). Não comparei as DEV-0006, 0015, 0030 e 0043 a 0047, nem as três do empréstimo entre bibliotecas. As comparadas estão coerentes, menos nestes pontos:

| Diferença registrada | O que não fecha |
|---|---|
| DEV-0019: aviso que falha só bloqueia o leitor quando o erro é do endereço dele | A cota de envio esgotada também bloqueia (RES-6) |
| DEV-0020: desfazer um empréstimo deixa o exemplar como antes | A situação e a localização mudadas pelo empréstimo não voltam (EMP-12) |
| DEV-0022: o reembolso só devolve o que alguém deu | O livro achado devolve de novo o que já foi reembolsado (DIN-10) |
| DEV-0032: outros catálogos não recebem o que é da equipe | Vale só para o exemplar; o resto do registro ficou de fora (BIB-12) |
| DEV-0052: o livro da biblioteca parceira só serve a quem o pediu | Consta "aguardando a confirmação do Paulo". É do empréstimo entre bibliotecas, fora desta auditoria |

**Diferenças escritas só nas especificações, fora da lista única.** Sugiro levá-las para `docs/known-deviations.md`: anonimizar vencido sem exigir bloqueio; não existir tipo "não emprestável", tipo pai nem leitor estatístico; conta da equipe bloqueada que chega liberada; tipo do material sempre pelo exemplar; uma renovação automática por dia; segunda reserva da mesma obra pulada na troca.

**Trechos das especificações que sugiro rever:** `account.md` §6 (chama de "troco" a devolução do que foi pago a mais, DIN-1); `holds.md` item 16 (a reserva do outro leitor "fica como estava", RES-1); `check-in.md` item 29 (a viagem vem antes da reserva, RES-8); `koha-patrons.md` item 7 (junta categorias pelo nome, KOH-2); `orders.md` item 7 (apagar cesta fechada, ACQ-2); `patrons.md` item 34 (juntar solta os responsáveis, AUT-7); `series.md` e `bibliographic-model.md` (Hub só pelo título uniforme, BIB-7); `koha-sysprefs.md`, `NoRenewalBeforePrecision` (diz que nunca muda nada, e muda a multa, EMP-10); `unimarc.md` (fala em 28 registros com perda; o teste tem 29).

### 4.3. O que difere por erro

Só os críticos e os altos; os outros estão no índice, com "difere".

- **DIN-1** (crítica): Quem pagou a multa e depois teve a multa diminuída perde o dinheiro, sem nenhum aviso.
- **DIN-2** (crítica): Livro perdido e achado devolve também o pagamento que tinha sido anulado.
- **BIB-12** (crítica): Informação que é só da equipe chega ao público por algumas saídas do registro.
- **EMP-1** (alta): Quando o governo muda o horário de verão, livros emprestados não podem mais ser devolvidos e as multas da biblioteca inteira param.
- **EMP-2** (alta): Data-limite vencida faz o livro sair já atrasado, com multa cheia, sem perguntar nada.
- **DIN-3** (alta): Na devolução de hoje, a multa que passou a valer zero continua sendo cobrada.
- **RES-1** (alta): Livro separado para um leitor é emprestado a outro, e a reserva do primeiro continua "aguardando retirada", vence e é cobrada.
- **RES-2** (alta): Reserva cancelada ou vencida durante a viagem: o livro chega, e o sistema manda guardá-lo na biblioteca errada.
- **RES-4** (alta): Avisos velhos nunca caducam: saem semanas depois, para livro já devolvido e reserva já retirada.
- **RES-5** (alta): Na rede em que uma biblioteca separa cada reserva, a lista esconde reservas com mais de 2 dias.
- **AUT-3** (alta): Os avisos enviados formam um segundo histórico de leitura, sem prazo, até para quem não guarda histórico.
- **AUT-5** (alta): A limpeza automática apaga o responsável de uma criança ativa.
- **CFG-1** (alta): A tela de regras de circulação aceita qualquer texto e troca o sentido sem avisar.
- **CFG-6** (alta): Trocar o nome de uma categoria na tela impede o servidor de ligar de novo.
- **BIB-1** (alta): Corrigir o nome de um autor apaga, no registro exportado, o segundo papel dele e o título da obra contida.
- **BIB-2** (alta): Campos comuns ficam guardados, mas o catálogo não mostra nem encontra, e a importação não avisa.
- **BIB-3** (alta): Um artigo copiado de outra biblioteca aparece "dentro" de um livro que não tem nada a ver.
- **ACQ-1** (alta): Dá para cancelar um pedido que já foi recebido, e isso apaga da estante os exemplares e o gasto.
- **ACQ-2** (alta): Apagar a cesta apaga também os livros já recebidos, e o aviso não diz isso.
- **ACQ-4** (alta): Cópias canceladas voltam a ser "pedidas" quando se desfaz um recebimento parcial.

Na troca do Koha para o Elzevir, tudo o que está em KOH chega diferente por erro ou por falta de aviso.

### 4.4. Erros que o Koha também tem

Nestes, o Elzevir copiou o resultado do Koha, e o resultado prejudica o leitor ou a biblioteca. Corrigir é um desvio, e precisa do seu "aprovo" (pergunta 2).

- **EMP-3** (alta): Renovação automática que não consegue estender o prazo se repete toda noite e cobra os mesmos dias várias vezes.
- **DIN-10** (alta): Reembolso ou desconto dado pela equipe não conta quando o livro é achado: a pessoa recebe duas vezes.
- **RES-3** (alta): Se o computador estiver desligado no dia exato, o aviso de atraso nunca sai e o bloqueio nunca é aplicado.
- **AUT-1** (alta): Quem para de guardar o histórico de leitura continua com os livros antigos ligados ao nome, e a tela diz o contrário.
- **AUT-8** (alta): Mudar em lote a data de fim da inscrição para o passado pode apagar muitos leitores no dia seguinte.
- **CFG-7** (alta): No arquivo, zero dias quer dizer "apagar já"; na tela, zero quer dizer "nunca".
- **CFG-13** (alta): "Dar por perdido" com zero dias tira o livro da pessoa e cobra já no dia seguinte ao vencimento.
- **BIB-4** (alta): O ISBN da coleção faz o volume 2 entrar no registro do volume 1.
- **ACQ-3** (alta): No fechamento do ano, reenviar a página soma a sobra do fundo de novo.
- **EMP-7** (média): Renovar um livro muito atrasado cobra duas vezes os mesmos dias.
- **EMP-8** (média): Servidor desligado por dias: a renovação automática não recupera os dias perdidos e cobra o período todo.
- **EMP-10** (média): Renovação automática com "antes de" em branco sempre custa um dia de multa.
- **EMP-14** (média): Renovar pode encurtar o prazo ou não mudar nada, e a tela diz "renovado".
- **DIN-6** (média): Com o teto de multas atingido, a devolução em dia (caixa) não tira a multa.
- **DIN-7** (média): Exemplar sem preço: a taxa de processamento é cobrada duas vezes.
- **DIN-8** (média): Com a regra "cobrar a multa ao achar", os dias antes da perda são cobrados duas vezes.
- **DIN-9** (média): O prazo para devolver o dinheiro do livro perdido deixa de valer se o exemplar sumir da estante e aparecer.
- **RES-6** (média): Senha do e-mail vencida ou cota diária esgotada: os avisos do dia são dados como falhos, e a tela culpa o endereço do leitor.
- **RES-10** (média): Depois que a rotina cancela a reserva vencida, ninguém é avisado de tirar o livro da estante de reservas.
- **RES-11** (média): Ao separar o livro, a equipe não fica sabendo que o leitor não será avisado.
- **RES-13** (média): A reserva feita no autoatendimento passa por travas que valem para o leitor no site.
- **AUT-2** (média): Juntar cadastros dá histórico de leitura a quem escolheu não ter.
- **AUT-7** (média): Juntar um cadastro duplicado solta os vínculos de responsável dele.
- **CFG-2** (média): Duas tarifas aceitam vírgula e perdem os centavos.
- **CFG-4** (média): Quem salva uma página de regras aberta há mais tempo desfaz a mudança do colega.
- **CFG-9** (média): Valores do `elzevir.toml` que passam sem erro ou com erro que não ajuda.
- **ACQ-5** (média): Salvar um fundo aberto antes apaga, sem aviso, o que outra pessoa mudou.
- **ACQ-6** (média): Clique duplo grava duas vezes o ajuste da nota, a linha do pedido e o orçamento.
- **ACQ-7** (média): "Não sai" marca um fascículo na tela e o sistema pula outro.
- **ACQ-8** (média): Fascículo que a biblioteca marcou como perdido continua na lista do que ela tem, no OPAC e no MARC.
- **EMP-13** (baixa): Uma confirmação vale também para o que apareceu depois da pergunta.
- **EMP-17** (baixa): Renovar tira o bloqueio por atraso, mesmo quando a biblioteca escolheu que só a equipe o tira.
- **DIN-15** (baixa): Anular um reembolso em dinheiro lançado por engano deixa a pessoa devendo, e a gaveta não volta sozinha.
- **RES-12** (baixa): Livro perdido, enviado à mão ou com a viagem cancelada: a reserva separada fica no estado antigo.
- **RES-14** (baixa): Em rede, o fim da restrição por atraso é decidido pela regra da unidade do livro devolvido, e não pela de cada livro que ainda falta.
- **AUT-9** (baixa): Uma mensagem de empréstimo repetida pelo terminal gasta uma renovação.
- **AUT-10** (baixa): Depois de juntar cadastros, a mesma pessoa fica duas vezes na fila do mesmo título.
- **CFG-10** (baixa): Números sem limite máximo nas escolhas da tela.
- **CFG-11** (baixa): A tela de regras não avisa que a multa sem intervalo não cobra nada.
- **ACQ-14** (baixa): Frete ou ajuste sem fundo não entra em conta nenhuma, e a tela não avisa.

### 4.5. O que foi conferido no Koha de teste

O roteiro do apêndice rodou inteiro em 28/12/2026 no Koha de teste, versão 26.05.06, com dados inventados. Ele desfez tudo no fim, e as contagens de antes e depois ficaram iguais. As duas primeiras tentativas pararam no meio por erros meus no roteiro, já corrigidos.

| Caso | O que o Koha fez | O que o Elzevir faz | Achado |
|---|---|---|---|
| Multa de 4,00 e, na devolução de hoje, a conta certa é zero | A multa sumiu | Continua cobrando 4,00 | DIN-3: difere |
| Data-limite de 30/06 já passada | Pergunta antes de emprestar | Empresta sem perguntar | EMP-2: difere |
| Livro separado para Bia, emprestado a Ana, sem escolher o destino da reserva | A reserva fica "aguardando" | Igual | RES-1: o mesmo resultado |
| O mesmo, com a opção que a tela do Koha já traz marcada | A reserva volta ao 1º lugar da fila | Não oferece essa opção | RES-1: difere |
| Livro em viagem é emprestado | A viagem é encerrada | Continua "a caminho" | RES-7: difere |
| Livro chega de viagem e a reserva não existe mais | Encerra a viagem e abre outra, de volta para casa | Manda guardar na unidade errada | RES-2: difere |
| Tipo de material marcado "não emprestar" | Impede | A marca não chega na troca | KOH-3: confirmado |
| Leitor com cartão perdido | Impede | A marca não chega na troca | KOH-6: confirmado |
| Leitor com endereço incorreto | Impede | A marca não chega na troca | KOH-6: confirmado |
| Multa de 8,00 paga, e a devolução mostra que valia 3,00 | Devolve 5,00 como crédito | Os 5,00 somem | DIN-1: difere |
| Multa de 2,00 paga, e o livro tinha voltado no prazo | Devolve 2,00 como crédito | Os 2,00 somem | DIN-1: difere |
| Livro de 45,00 perdido e pago, pagamento anulado, pago de novo, livro achado | Crédito de 45,00, uma vez | Crédito de 90,00 | DIN-2: difere |
| Renovação automática com a data-limite já alcançada, três noites | Renova para a mesma data e cobra 1,00, depois 2,00, depois 3,00 | Igual | EMP-3: o mesmo erro |

Fora desta tabela, "no Koha" quer dizer que li o código dele.

---

## 5. O que não foi verificado, e por quê

- **Empréstimo entre bibliotecas:** fora, por sua ordem. As 9 escolhas e 5 regras dele só foram contadas.
- **Koha em funcionamento:** só os casos da parte 4.5. Nos outros, "no Koha" quer dizer que li o código do Koha.
- **Telas no navegador:** o programa rodou e respondeu por HTTP em parte dos casos (regras, escolhas, cópia pública do registro, simulador, resultado da troca do Koha, configuração em vigor e importação parada). Botões, F5 e clique duplo foram lidos no código, não clicados.
- **Envio de verdade** por e-mail, WhatsApp, SMS e Telegram: não enviei nada. Usei um servidor de e-mail de mentira.
- **Banco real:** a troca do Koha foi feita com bancos inventados, de até 20 leitores. Volume grande e dados reais podem mostrar outros casos.
- **Na troca do Koha:** assinaturas, aquisições, cursos, caixa e histórico antigo só passaram com zero dados.
- **Caixa registradora:** rodei só pagamento, reembolso em dinheiro e reembolso anulado, na mesma sessão. Duas sessões abertas e anulação no dia seguinte não foram simuladas.
- **Balcão sem internet:** só leitura.
- **Dívida da família e dos responsáveis:** li a soma, não montei casos.
- **História longa em rede**, com multa, suspensão, reserva vencida e avisos na mesma sequência: não rodei (pergunta 21).
- **Reserva de "qualquer edição"** combinada com RES-1 e RES-2: só leitura.
- **Muita gente ao mesmo tempo:** não medi.
- **Listas de circulação de periódicos, renovação em lote, contratos, custo de sugestões, arquivos de pedido e impressão:** ficaram de fora por falta de tempo.
- **Textos em português:** cerca de metade das mensagens foi lida.
- **Sugestão de número de chamada e tabela Cutter/PHA:** só as especificações.
- **Precisa de avaliação de um bibliotecário:** até onde um título uniforme junta obras (BIB-7); quais notas trazer para a tela e a busca (BIB-2); etiqueta com `B869.3` em uma ou duas linhas; ordem dos números com letra na frente; volumes oferecidos como "edição da mesma obra".

### Testes do próprio projeto

Rodei, na versão auditada, 17 grupos de testes do próprio projeto ligados às áreas da auditoria (reservas, renovação automática e pelo leitor, calendário, caixa, devolução com data anterior, avisos, transferências, alegação de devolução, regras, leitores, junção de cadastros, troca do Koha, comparação de registros, exportação, pedidos e recebimento): **278 testes, todos passaram**. Ou seja, os achados deste relatório são casos que os testes de hoje não cobrem.

O grupo maior, de empréstimo e escolhas da biblioteca, tem 284 testes e não terminou na minha máquina a tempo da entrega. Olhei então a conferência automática do GitHub para a mesma versão: no Linux passaram todos os testes do projeto, inclusive esse grupo e os de navegador. No Windows comum (x86_64) o trabalho de testes falhou; não investiguei por quê.

---

## 6. Problemas de tela, para o chat 2

Só a lista, sem propor redesenho.

**Balcão**
- Devolução: não diz que a multa diminuiu ou zerou; anuncia "Multa por atraso: 5,00" mesmo quando já foi paga.
- Devolução: com viagem aberta e reserva para retirar aqui, a frase final manda enviar o livro para outra unidade.
- Devolução: de fábrica o livro só é separado se alguém apertar o botão; lendo uma pilha, é fácil passar por cima.
- Separar para reserva: não diz que o leitor não vai receber aviso.
- Renovação: não diz quando o vencimento novo já passou ou não mudou.
- Ficha do leitor: "Renovar automaticamente" não vale para a lista de códigos, e nada avisa.
- Transferências: cancelar a viagem de uma reserva não avisa que há um leitor esperando.
- Central de avisos: diz que a rotina não rodou hoje, mas não que rodadas de dias passados se perderam.

**Leitores**
- Privacidade: a página diz que não guarda histórico com o nome e, acima, lista "Empréstimos devolvidos ligados a você".
- Mesclar cadastros: não fala de responsáveis soltos nem de reservas repetidas; escreve "1 empréstimos".
- Duas páginas da ficha do leitor não deixam "cadastro aberto" no Histórico, e as outras deixam.

**Administração**
- Regras de circulação: todo campo é texto livre, sem dizer a unidade nem o que serve; duas regras de reserva têm nomes quase iguais; a recusa pede "um ponto, como 1.50", o contrário do costume brasileiro.
- "Suspensão em dias" aparece igual para política por hora, onde não vale.
- Escolhas que sozinhas não fazem nada, sem avisar: encurtar empréstimo com muitas reservas, encerrar reserva sozinha, declaração "na data", papeleta ao separar, as três do empréstimo local, dias da pergunta "já pegou antes", passar a reserva vencida adiante, cancelar em dia fechado e as cinco do terminal.
- Calendário: promete sempre que a multa pula dias fechados, mas há uma escolha que desliga isso.
- Regras de circulação: a tabela conta as regras escondidas ("22 regras" onde a página mostra 10).
- Configuração geral: prazo em branco como "Não definido" (CFG-14); formato do código de barras com o valor do arquivo (CFG-15).
- Backup: nenhuma tela diz que a cópia não é criptografada.

**Aquisições**
- "Cancelar a linha", "Apagar a cesta" e "Apagar" o ajuste da nota agem com um clique.
- Orçamento e fundo mostram a página direto após salvar, então F5 oferece reenviar.
- Depois de desfazer um recebimento em cesta reaberta, a linha não pode mais ser editada.

**Catálogo**
- Conferência da importação: mostra o registro encontrado só pelo número, com uma linha técnica em inglês, sem título nem autor.
- O ISBN aparece com " :" no fim quando veio assim.
- Antologia com três obras do mesmo autor mostra o nome dele três vezes, sem dizer de qual obra.
- Importação parada no meio: a lista de lotes diz "Aguardando revisão", e a página da importação só oferece desfazer (BIB-14).

**Troca do Koha**
- O resultado da troca e a conferência saem só em inglês, com nomes internos.
- As 274 linhas de escolhas escondem as poucas que pedem ação.
- A conferência termina em "3 differences without a cause" sem dizer o que fazer.

---

## 7. Plano de PRs

**Aprovado pelo Paulo em 28/12/2026, com ajustes.** Os números continuam os mesmos; o que mudou foi a ordem.

**Ordem:** 4, 13, 1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 14, 15 e 34a. Depois vêm os importantes, na ordem da parte 7.2, e por fim os opcionais, na ordem da parte 7.3: em 28/12/2026 o Paulo decidiu que todos entram.

**Os PRs 12, 21 e 16 são do Codex.** O Paulo passou os três para ele em 28/12/2026, num ramo separado. Eles continuam no plano, com o mesmo escopo e os mesmos testes, e saem desta fila. Nenhum tinha sido começado aqui. Dos que ficam, nenhum depende deles.

**Já na main, em 28/12/2026:** o PR 4 (no GitHub, 2190), o PR 13 inteiro (2191 e 2192), o PR 1 (2197) e, do Codex, o PR 12 (2194).

**Em lotes, desde 28/12/2026 às 18h16.** O Paulo pediu menos PRs, porque um de cada vez estava demorado demais. As 41 correções que faltavam vão em 8 lotes, cada um com um PR e um "aprovo". Dentro do lote, um commit por assunto. Os números das correções continuam os mesmos.

| Lote | Assunto | Correções | Quem faz |
|---|---|---|---|
| 1 | Dinheiro do leitor | 2, 3, 15, 29 e 41 | esta conversa (pronto; espera o "aprovo") |
| 2 | Troca do Koha | 5, 9, 10, 17, 18 e 19 | esta conversa (pronto; espera o "aprovo") |
| 3 | Privacidade e cadastros | 6, 27, 28 e 44 | outra conversa, ao mesmo tempo |
| 4 | Empréstimo e renovação | 7, 8, 20, 22 e 40 | outra conversa |
| 5 | Reservas e avisos | 11, 23, 24, 25, 26 e 42 | esta conversa (pronto; espera o "aprovo") |
| 6 | Aquisições | 14, 30, 38 e 39 | esta conversa (pronto; espera o "aprovo") |
| 7 | Configurações e textos | 34a, 34, 43, 45 e 46 | esta conversa (pronto; espera o "aprovo") |
| 8 | Catálogo | 31, 32, 33, 35, 36 e 37 | esta conversa (31, 32, 35 e 37 prontos, esperam o "aprovo"; o 33 e o 36 esperam a opinião de um bibliotecário) |

Nas perguntas ainda abertas (parte 8), o Paulo decidiu seguir a recomendação do relatório. Cada uma aparece no resumo do lote, antes do "aprovo". O que apaga dados ou muda o banco é perguntado à parte.

- Um PR aberto por vez, começando sempre da main do momento. Antes de abrir cada um eu mostro o que muda e espero o "aprovo", porque PR aberto entra sozinho na main.
- Todos começam pelo teste que mostra o erro.
- Todo desvio do Koha fica registrado em `docs/known-deviations.md` e aparece no resumo do PR.
- Se um PR precisar de um bibliotecário (o 33 e o 36), eu aviso antes de começar.

**Como desfazer:** salvo quando a coluna diz outra coisa, reverter o PR basta, porque ele não muda o banco. O que já foi gravado enquanto ele valeu continua gravado.

### 7.1. Obrigatórios: dinheiro, dados pessoais e segurança

| PR | O que corrige | Escopo | Depende de | Testes | Risco | Como desfazer |
|---|---|---|---|---|---|---|
| 4 | BIB-12 | Toda cópia pública do registro usa a mesma lista fechada do que pode sair, sem filtro próprio em nenhuma | nada | A mesma ficha, com notas internas na obra, na edição e no exemplar, por todas as saídas públicas | Médio: algum campo útil pode deixar de sair | Reverter |
| 13 | AUT-S1 a AUT-S4 | As quatro proteções de acesso. Dois PRs, se passar do tamanho | nada | Um teste por proteção, com a conta limitada | Médio: trava forte demais pode segurar gente certa | Reverter |
| 1 | DIN-1 | Multa que diminui abaixo do que foi pago gera crédito, e a devolução diz isso | nada | Paga inteira, em parte e com perdão; caixa, data anterior e fechamento lançado depois; saldo igual à soma dos movimentos | Médio: mexe na conta do leitor | Reverter; os créditos já dados ficam |
| 2 | DIN-3 | Na devolução, a multa que passou a valer zero vai a zero | PR 1, senão some o que foi pago | Resultado zero e maior que zero, carência, cobrança por semana | Baixo | Reverter |
| 3 | DIN-2, DIN-10 | O livro achado devolve só o que a pessoa pagou: não conta pagamento anulado, desconto nem o que já foi reembolsado | pergunta 2, respondida: sim | Pagar, anular, pagar de novo, achar; desconto de 100% e de parte; reembolso antes de achar; o mesmo com a taxa | Baixo | Reverter |
| 5 | KOH-1, KOH-24 | A troca deixa a anonimização e o "dar por perdido" desligados, conta quantos leitores e livros seriam atingidos e pede a decisão | pergunta 8, respondida: sim | Só um prazo, os dois e zero; o primeiro início não apaga nem cobra ninguém | Baixo | Reverter |
| 6 | AUT-5, CFG-7, CFG-13, CFG-14 | A limpeza poupa quem é responsável por outro leitor e quem tem valor em aberto, a favor ou contra; a tela avisa antes de anonimizar um responsável; zero dias é recusado com explicação, na limpeza e no "dar por perdido"; prazo em branco aparece como "guarda para sempre" | nada | Dependente ativo, vencido e já anonimizado; crédito, débito e os dois; 0 recusado, 1 aceito; dias acima do limite recusados | Baixo; quem escreveu 0 no arquivo precisa mudar a linha | Reverter |
| 7 | EMP-2 | Data-limite já passada pergunta no balcão e é recusada no autoatendimento | nada | Três comparações, balcão, lista de códigos, autoatendimento e simulador | Baixo | Reverter |
| 8 | EMP-3, EMP-14 | Renovação que não aumenta o prazo é recusada, com o motivo | pergunta 2, respondida: sim | Teto alcançado, cadastro vencido, prazo zero, várias noites seguidas | Médio: muda uma regra igual à do Koha | Reverter |
| 9 | KOH-3 | Exemplar de tipo "não emprestar" chega marcado, e o relatório conta quantos. Quem catalogar depois um exemplar novo de um tipo que veio assim do Koha recebe um aviso na hora | pergunta 10, respondida: sim | Tipo marcado com e sem situação própria; empréstimo, reserva e site; exemplar novo de tipo marcado avisa, e de tipo comum não | Baixo | Reverter; quem já trocou precisa desmarcar em lote |
| 10 | KOH-6, KOH-7 | "Cartão perdido" e "endereço incorreto" viram restrição; conta bloqueada chega bloqueada ou listada | nada | Uma marca, as duas, conta bloqueada | Baixo | Reverter |
| 11 | RES-1 | Emprestar a outra pessoa devolve a reserva ao primeiro lugar da fila, e a tela diz | pergunta 5, respondida: sim | Esperando, em viagem, desfazer o empréstimo | Médio: mexe na fila | Reverter |
| 12 (Codex) | CFG-1, CFG-2 | A gravação das regras recusa o que não entende e diz o que serve; vírgula aceita no dinheiro; desconto negativo recusado; tarifa por dia com a unidade em branco vale como "dias" | nada; as listas na tela ficam para o chat 2 | Cada tipo de regra com valor errado, em branco e negativo; o que veio do Koha continua lido | Médio: uma regra antiga mal escrita vai pedir correção quando for editada | Reverter |
| 21 (Codex) | EMP-6 | Número enorme numa regra não derruba o programa | PR 12 | Maior valor aceito em cada modo | Baixo | Reverter |
| 14 | ACQ-1, ACQ-2 | Linha recebida não pode ser cancelada; apagar cesta com recebidos é recusado e explicado | nada | Nota aberta e fechada; recebida em parte | Baixo | Reverter |
| 15 | DIN-4, DIN-5 | Retirar a alegação desfaz só a cobrança daquele empréstimo, e o livro perdido depois é cobrado | PR 3 | Os três caminhos da perda; cobrança antiga de outra pessoa | Baixo | Reverter |
| 34a | CFG-6 | Trocar um nome não impede o servidor de ligar (a parte do PR 34 que virou obrigatória) | nada | Nome trocado, apagado e repetido; o servidor liga e diz o que ficou sem dono | Baixo | Reverter |

### 7.2. Importantes

| PR | O que corrige | Escopo | Depende de | Testes | Risco | Como desfazer |
|---|---|---|---|---|---|---|
| 16 (Codex) | KOH-2, KOH-5 | Categorias com o mesmo nome chegam separadas; a segunda reserva da mesma obra não se perde | nada | Regras diferentes, volumes, rodar a troca duas vezes | Baixo | Reverter |
| 17 | KOH-4 | Exemplar com problema não derruba a obra inteira | nada | 11 registros inventados, com empréstimo e reserva | Médio | Reverter |
| 18 | KOH-8 | Toda coluna do Koha tem destino declarado, a perda aparece no relatório, e a tela da troca mostra tudo o que o terminal mostra, em português; os dois dizem em palavras simples que as multas não vieram e onde ligar | nada | Coluna sem destino faz o teste falhar; terminal e tela com as mesmas linhas | Baixo | Reverter |
| 19 | KOH-9 a KOH-17 | As outras perdas da troca, em PRs pequenos | PR 18 | Um banco com todos os casos | Baixo; KOH-11 e KOH-17 podem pedir coluna nova no banco | Se houver coluna nova, eu pergunto antes |
| 20 | EMP-1 | Mudança na lei do fuso não trava devolução nem rodada | nada | Banco com fuso diferente do da tabela | Baixo | Reverter |
| 22 | EMP-9, EMP-16 | À noite, renovar antes de multar; renovação feita ao pagar a multa entra no histórico e avisa o leitor | nada | Rodada completa com limite de dívida baixo; pagamento inteiro e em parte | Baixo | Reverter |
| 23 | RES-3 | Aviso e bloqueio de atraso recuperam os dias perdidos | pergunta 2, respondida: sim | Desligado 1, 3 e 10 dias; primeira rodada depois da troca | Médio: não pode disparar tudo de uma vez | Reverter |
| 24 | RES-4, RES-6 | Aviso que já não vale não sai; falha do servidor de e-mail não culpa o leitor | nada | Livro devolvido, reserva retirada, senha recusada, cota esgotada | Baixo | Reverter |
| 25 | RES-2, RES-7, RES-8 | Rede: livro que chega sem reserva volta para casa; empréstimo encerra a viagem | PR 11 | Cancelada e vencida na viagem; desfazer | Médio | Reverter |
| 26 | RES-5 | Rede: a lista mostra toda reserva a separar | nada | Quadro e lista com o mesmo número | Baixo | Reverter |
| 27 | AUT-1, AUT-3, AUT-4 | Histórico de leitura não sobra em avisos nem no registro de ações | perguntas 6 e 7 | Quem guarda, quem não guarda, "Esquecer" | Médio: apaga dado de propósito | Não volta. Peço confirmação antes |
| 28 | AUT-2, AUT-7, AUT-10 | Juntar cadastros respeita a privacidade, leva o responsável e não repete reserva | pergunta 7 | Quatro combinações | Médio | Reverter |
| 29 | DIN-6 a DIN-9 | Cobranças e devoluções em dobro que o Koha também tem | pergunta 2, respondida: sim | Um caso por achado, gravado no oráculo | Médio: desvios de valor | Reverter |
| 30 | ACQ-3, ACQ-4, ACQ-5, ACQ-6 | Dinheiro dos fundos: sobra somada uma vez, cancelamento que continua valendo, conflito de edição e envio repetido | pergunta 2, respondida: sim | Enviar duas vezes; desfazer recebimento parcial | Médio; pode pedir coluna nova no banco | Se houver coluna nova, eu pergunto antes |
| 31 | BIB-1 | Corrigir um nome não apaga o segundo papel nem o título da obra contida | nada | Renomear, juntar e separar com campos repetidos | Médio | Reverter |
| 32 | BIB-3, BIB-4 | Artigo só se liga ao periódico certo; ISBN de coleção não junta volumes | nada | Sigla de fora, volumes 1 e 2 | Médio; refazer ligações erradas mexe nos dados | As ligações refeitas não voltam sozinhas |
| 33 | BIB-2 | A importação conta os campos que ficaram só no original, e a busca os encontra | um bibliotecário para a lista de campos | Tese, filme, coletânea | Médio: índice maior | Reverter e reindexar |
| 34 | CFG-3, CFG-4, CFG-5 | "Desfazer" volta ao valor anterior; página velha é recusada; nenhuma caixinha se perde | nada | Um caso por achado | Baixo | Reverter |

### 7.3. Opcionais, que também entram, depois dos importantes

| PR | O que corrige | Risco |
|---|---|---|
| 35 | BIB-5, BIB-6, BIB-8, BIB-9, BIB-10: autor e assunto juntos, número próprio na exportação, abreviaturas em português, ISBN de 10 e 13 dígitos, nome já rejeitado | Baixo a médio |
| 36 | BIB-7, BIB-13: título uniforme e número de chamada tirado da CDU, depois de ouvir um bibliotecário | Médio |
| 37 | BIB-11: UNIMARC sem perdas escondidas | Baixo |
| 38 | ACQ-7, ACQ-8, ACQ-9, ACQ-13, ACQ-14: periódicos, data de recebimento e avisos de fundo | Baixo |
| 39 | ACQ-10, ACQ-11, ACQ-12: um nome só para cada coisa, com o glossário vigiando | Baixo |
| 40 | EMP-7, EMP-8, EMP-10 a EMP-13, EMP-15, EMP-17: ajustes de renovação, confirmação, fim da restrição e adiamento em lote | Baixo a médio |
| 41 | DIN-11 a DIN-15: avisos de suspensão por hora, multa já paga, recibo, reposição e reembolso lançado por engano | Baixo |
| 42 | RES-9 a RES-14: horário dos avisos por telefone, livros a recolher, reserva pelo terminal e restrição em rede | Baixo |
| 43 | CFG-8 a CFG-12: filtro do código de barras, mensagens do arquivo e limites | Baixo |
| 44 | AUT-8, AUT-9, KOH-18 a KOH-23, KOH-25: prévia do lote, repetição do terminal e avisos da troca | Baixo |
| 45 | Levar para a lista única as diferenças que hoje só estão nas especificações | Nenhum: só texto |
| 46 | BIB-14, CFG-15 e textos: caminho para continuar uma importação parada; formato do código de barras certo na página geral; `unimarc.md` com 29 em vez de 28; aviso de backup sem criptografia; perfis "não conferidos" ditos na tela | Baixo |

---

## 8. Perguntas para o Paulo

Cada uma traz a minha recomendação. Pode responder só pelo número.

**Já respondidas em 28/12/2026:** 1, 2, 5, 8 e 10. As outras continuam abertas.

1. **Aprovo a ordem dos PRs obrigatórios?** Recomendo que sim, na ordem da parte 7.1. Cada PR ainda espera o seu "aprovo" antes de abrir. **Resposta: aprovada, com a ordem nova da parte 7.**
2. **Quando o Koha também erra contra o leitor ou contra o caixa, posso corrigir e registrar como desvio?** São os casos da parte 4.4. Recomendo que sim: o Koha é referência, e cobrar os mesmos dias duas vezes não serve a ninguém. **Resposta: sim, com cada desvio registrado e dito no resumo do PR.**
3. **Renovar um livro muito atrasado: o prazo novo conta de quando?** Hoje conta do vencimento antigo e pode nascer vencido, cobrando os mesmos dias de novo (EMP-7). Recomendo contar de hoje quando o vencimento novo já tiver passado.
4. **Renovação automática que sempre custa um dia de multa** quando um campo fica em branco (EMP-10). Recomendo renovar no próprio dia do vencimento nesse caso.
5. **Livro separado para uma pessoa e emprestado a outra: o que acontece com a reserva?** Recomendo devolvê-la ao primeiro lugar da fila, com "cancelar" como segunda opção, igual ao que a tela do Koha já traz marcado. **Resposta: sim, volta ao primeiro lugar.**
6. **Quem para de guardar o histórico quer também apagar o passado?** Recomendo perguntar na hora, com "apagar também" já sugerido.
7. **Por quanto tempo guardar os avisos já enviados, e o que fazer ao juntar cadastros?** Recomendo 30 dias, como o Koha faz de fábrica, sem tocar nas cobranças em aberto. Ao juntar, recomendo levar o responsável e respeitar a escolha de quem fica.
8. **A troca do Koha pode deixar a limpeza de vencidos e a cobrança automática de atraso longo desligadas até alguém confirmar?** Recomendo que sim (KOH-1 e KOH-24). **Resposta: sim.**
9. **Empréstimo por hora deve suspender?** Hoje nunca suspende, e a tela não diz (DIN-11). Recomendo manter assim e escrever isso na tela.
10. **Tipo "não emprestar" do Koha: marcar cada exemplar ou criar uma regra de limite zero?** Recomendo marcar cada exemplar, porque aparece na ficha e vale em todos os lugares. **Resposta: sim, e com aviso para quem catalogar um exemplar novo de um tipo que veio assim do Koha.**
11. **Quem trouxe outro exemplar no lugar do perdido recebe crédito em dinheiro quando o original aparece?** Hoje recebe (DIN-14). Recomendo que não seja automático: a tela avisa e a equipe decide.
12. **O leitor "estatístico" do Koha:** recomendo que chegue com uma restrição e um aviso no relatório, para ninguém emprestar de verdade nele (KOH-16).
13. **Fascículo perdido deve continuar na lista do que a biblioteca tem, inclusive no MARC?** Recomendo que não (ACQ-8).
14. **Horário dos avisos por telefone:** recomendo das 8h às 20h, no fuso da biblioteca (RES-9).
15. **Há um bibliotecário que possa olhar os pontos marcados na parte 5?** Recomendo ouvir um antes dos PRs 33 e 36.
16. **Renovar deve obedecer à escolha "só a equipe tira a restrição por atraso"?** Hoje a renovação tira sempre, como no Koha (EMP-17). Recomendo obedecer.
17. **Reserva feita no autoatendimento deve obedecer às mesmas travas do site?** Hoje aceita carteirinha vencida e unidade de retirada proibida, seguindo o DEV-0039 (RES-13). Recomendo que obedeça.
18. **Backup sem criptografia:** recomendo um aviso claro na tela agora, e a criptografia como opção depois.
19. **"Edição" no portal e no balcão, "Instância" só na catalogação?** Recomendo que sim, no PR 39.
20. **Os quatro perfis de biblioteca nova ainda não foram lidos por um bibliotecário.** Recomendo manter a marca e dizer isso na tela de escolha.
21. **Posso acrescentar uma história longa em rede ao roteiro do Koha de teste?** É mais um envio ao oráculo, desfeito no fim (apêndice A). Recomendo fazer antes do PR 11.
22. **Valores de uma biblioteca nova.** Nada aqui é defeito. Recomendo mudar estes, que hoje seguem o Koha ou vêm desligados:
    - **Prazos de apagamento vêm desligados.** Sem as linhas em `[privacy]`, nenhum leitor vencido é anonimizado. Recomendo que a instalação pergunte e sugira 3 anos para inscrição vencida e 2 anos para histórico, os números do exemplo da especificação.
    - **Fuso horário vem do computador.** Num servidor alugado costuma ser UTC, e depois das 21 h o "hoje" já é amanhã, o que muda vencimento e multa. O painel do servidor já pergunta o fuso nesse caso; a instalação por comando (`elzevir init`) não. Recomendo que ela também pergunte e que a página de saúde avise.
    - **Reserva vencida não é cancelada** (`expire_waiting_holds` = Não). O livro fica parado no balcão. Recomendo Sim em biblioteca nova.
    - **Quem tem atraso continua pegando livros** (`overdues_block_checkout` = não bloqueia). Recomendo "pede confirmação".
    - **Entradas da equipe não são registradas** (`record_sign_ins` = Não). Recomendo Sim: é a única prova de quem entrou com a conta de outra pessoa.
    - **O terminal mostra os recados da biblioteca ao leitor** (`terminal_tells_messages` = Sim). O recado pode ser pessoal e o terminal é público. Recomendo Não.
    - **Contatos do leitor aparecem abertos no balcão** (`hide_patron_contacts` = Não). Recomendo Sim onde o monitor fica voltado para o público.
    - **Cadastro feito pelo OPAC e nunca confirmado fica para sempre** (`self_registration_waiting_days` = 0). O perfil "biblioteca pública" liga o cadastro pelo OPAC, mas não põe esse prazo. Recomendo 30 dias junto com o perfil.
    - **Tetos de dívida 5,00, 5,00 e 100,00.** São números do Koha, sem moeda. Recomendo que a instalação pergunte.
    - **Arquivo de balcão sem conexão pode trazer pagamentos** (`offline_payments` = Sim, só com o módulo ligado). Recomendo manter, com a conferência que já existe.
    - **Capas buscadas fora** (Open Library, Google e Amazon). Sai só o ISBN. Recomendo manter e dizer isso na instalação.

---

## Apêndice A: conferência dos achados de outras auditorias

Outras IAs auditaram o Elzevir separadamente. Tratei cada item como hipótese: abri o código, tentei reproduzir numa cópia com dados inventados e tentei provar que estava errado. A gravidade é pelo meu critério.

### A.1. Lista do Gemini

| Item | Resultado | Gravidade | Diante do Koha | Onde ficou |
|---|---|---|---|---|
| A1. Estorno de reembolso em dinheiro | Confirmado em parte: os números batem, mas é de propósito e a gaveta fecha certo quando o dinheiro saiu. Não contraria o DEV-0041. Falta o caso do reembolso digitado por engano | baixa | igual ao Koha | DIN-15, novo |
| A2. Renovação ao pagar a multa | Confirmado: sem linha no histórico e sem aviso | média | erro só do Elzevir | EMP-16, novo |
| A3. Reserva pelo terminal | Confirmado em parte: passa pela carteirinha vencida, pela unidade de retirada que a biblioteca escolhe e pela trava do DEV-0031. Leitor com restrição é recusado. "Unidades separadas" não testei | média | igual ao Koha; segue o DEV-0039, que você aprovou | RES-13, novo, e pergunta 17 |
| A4. Tarifa por dia que vira zero, e desconto negativo | Confirmado: os dois casos. O PR 12 cobria a palavra errada; não cobria a unidade em branco nem o sinal de menos | alta, com o CFG-1 | o Koha também não cobra, mas a tela dele não deixa gravar assim | CFG-1 e PR 12, ampliados |
| A5. Fim da restrição em rede | Confirmado nos dois sentidos. O problema com itens perdidos não apareceu | baixa | igual ao Koha | RES-14, novo |
| A6. CDU sem número de chamada | Confirmado; está escrito assim na especificação | média, com bibliotecário | o Koha não preenche nenhum | BIB-13, novo |
| A7. Avisos da troca só no terminal | Confirmado | alta, com o KOH-8 | não se aplica | KOH-8 e PR 18, ampliados |
| A8. `ClaimReturnedLostValue = 0` | Confirmado; está escrito assim na especificação | baixa | no Koha o recurso fica escondido | KOH-25, novo |
| A9. Tarifa por dia na renovação | Já estava no meu relatório quando o prazo encurta. Acrescentei os dias já multados | média | igual ao Koha | EMP-14 e EMP-7 |
| A10. Restrição que cai ao renovar | Confirmado | baixa | igual ao Koha | EMP-17, novo, e pergunta 16 |
| B1. Desconto de 100% e livro achado | Já estava (DIN-10), com um caso a mais. Subiu de média para alta e entrou no PR do DIN-2. O prazo vencido (DIN-9) é outra função e continua no PR 29 | alta | igual ao Koha; o DIN-2 é só do Elzevir | DIN-10 e PR 3 |
| B2. Limpeza e anonimização | Já estava (AUT-5, CFG-7, KOH-1), com dois casos a mais: responsável anonimizado pela tela, e quem tem dinheiro a receber | alta | parte é do Elzevir, parte igual ao Koha | AUT-5 e PR 6 |
| B3. Informação da equipe em saída pública | Já estava (BIB-12). A lista fechada passa a cobrir essa saída por escrito | crítica | difere | BIB-12 e PR 4 |
| B4. "Dar por perdido" com zero dias | Já estava (CFG-9, KOH-24). Subiu de média para alta, com número próprio | alta | o zero é igual; no Koha a rotina precisa ser agendada | CFG-13, novo; KOH-24 no PR 5 |
| B5. Aviso perdido e "fiador" | Já estava, sem caso a mais | alta e baixa | igual ao Koha; só do Elzevir | RES-3 e ACQ-11 |

**As três dúvidas dessa lista, com a minha opinião:**

- **Backup sem criptografia:** concordo com o aviso agora. A cópia tem nome, CPF e dívida de todos, e nenhuma tela diz isso. O programa ainda sabe ler cópias antigas criptografadas, então a opção pode voltar depois, desligada, porque uma senha perdida inutiliza a cópia (pergunta 18).
- **"Edição" e "Instância":** concordo. No portal e no balcão "Edição" é a palavra que o leitor e a equipe usam; "Instância" fica na catalogação. O glossário já prevê isso para o portal (pergunta 19).
- **Os quatro perfis de biblioteca:** a marca "não conferido" está certa, porque nenhum bibliotecário leu os valores. Recomendo manter e dizer isso na tela em que a biblioteca escolhe o perfil (pergunta 20).

### A.2. Lista do ChatGPT e do DeepSeek

O DEV-0052 e a tela de novo registro ficaram de fora, a seu pedido.

| Item | Resultado | Gravidade | Diante do Koha | Onde ficou |
|---|---|---|---|---|
| A1. Senha do Z39.50 sem proteção | Confirmado em parte: a senha viaja aberta, porque o protocolo é assim. Mas a tela **avisa** ao lado do campo: "enviam a senha sem criptografia: não use aqui uma senha que abra outra coisa" | nenhuma ação | o Koha também manda aberta, não avisa e mostra a senha no formulário | não vira achado; o aviso basta |
| A2. Importação grande que para no meio | Não confirmado quanto aos dados: derrubei o programa com 1.024 de 5.000 e, ao continuar, chegaram os 5.000, sem repetir nem faltar. Confirmado quanto à tela: ela não mostra o caminho para continuar | média | o Koha também grava em partes e pula o que já entrou | BIB-14, novo |
| A3. Multa desligada no Koha | Confirmado que os valores não vêm, em `off` e em `test`. Não confirmado que falte explicação: a tela da troca diz que o Koha não cobrava e manda escrever o valor nas regras. O terminal diz o motivo, mas não onde ligar | baixa | proposital | ajuste de texto no KOH-8, PR 18 |
| A4. Doze regras sem efeito | Já estava no meu relatório (parte 3), com a mesma lista. A tela de regras não as mostra; a troca lista as 12, no terminal e na tela, com o motivo | nenhuma ação | módulos que o Elzevir não tem | parte 3 |
| A5. Prazo de privacidade em branco | Confirmado: a tela diz só "Não definido" | média | o Koha explica na tela | CFG-14, novo, no PR 6 |
| B1. Circulação longa em rede | O roteiro no Koha de teste não cobre. Veja abaixo | | | pergunta 21 |
| C1. `unimarc.md` | Confirmado: o texto diz 28 registros com perda, e o teste tem 29 | só texto | | PR 46 |
| C2. `automatic-barcodes.md` | Não confirmado: o item 16 diz qual valor vence (o da tela, depois que alguém grava). Mas conferindo achei que outra página mostra o valor errado | baixa | | CFG-15, novo, no PR 46 |
| C3. `rules.md` | Não confirmado: os itens 21 e 23 dizem que a biblioteca nova começa sem multa. `finedays` 1 é verdade em três perfis: pública, escolar e universitária. No perfil especializado e sem perfil, não há suspensão | nenhuma ação | | |

**B1, a história longa em rede: o que já existe e o que falta.** No meu roteiro, cada caso é curto e separado: a multa, a suspensão, a reserva e a viagem nunca aparecem na mesma história. Nas minhas sondas do Elzevir também foram separados. Falta uma história só: duas unidades, feriado em uma, semanas de atraso, multa, suspensão, reserva que vence, a vez que passa ao próximo e os avisos.

O que custa: um roteiro novo no Koha de teste, um pouco maior que o atual, e a mesma história escrita no Elzevir, sem mexer em nada do programa. No oráculo é mais um envio para você liberar, com tudo desfeito no fim. Os avisos são a parte difícil: no Koha eles saem de programas separados, que não enxergam dados ainda não confirmados no banco. Para eles eu compararia só quem recebe e quando, sem gerar nem enviar nada. Recomendo fazer antes do PR 11, porque a história serve de prova para os PRs 11, 23 e 25.

---

## Apêndice B: roteiro para o Koha de teste

Roda dentro do contêiner do oráculo, numa única transação desfeita no fim, com biblioteca, leitores e livros inventados. Não envia nada para fora. O roteiro compara as contagens de antes e depois e escreve "desfeito: SIM".

```perl
# Auditoria do Elzevir: compara 11 casos no Koha de teste. Tudo dentro de UMA transacao desfeita no fim.
# Nada e enviado para fora: sem fila de tarefas, sem indexador, avisos desligados; as linhas criadas somem no rollback.
use Modern::Perl;
use C4::Biblio qw( AddBiblio );
use C4::Circulation qw( AddIssue AddReturn AddRenewal CanBookBeIssued CanBookBeRenewed LostItem );
use C4::Context;
use C4::Items qw( ModItemTransfer );
use C4::Overdues qw( UpdateFine );
use C4::Reserves qw( AddReserve ModReserveAffect );
use Koha::Account::Lines;
use Koha::CirculationRules;
use Koha::Database;
use Koha::DateUtils qw( dt_from_string );
use Koha::Holds;
use Koha::Item;
use Koha::Items;
use Koha::Patron;
use MARC::Record;
{
    no warnings qw( redefine once );
    require Koha::SearchEngine::Zebra::Indexer;
    require Koha::SearchEngine::Elasticsearch::Indexer;
    require Koha::BackgroundJob;
    *Koha::SearchEngine::Zebra::Indexer::index_records         = sub { return };
    *Koha::SearchEngine::Elasticsearch::Indexer::index_records = sub { return };
    *Koha::BackgroundJob::enqueue                              = sub { return };
}
my %pref = (
    SearchEngine => 'Zebra', RealTimeHoldsQueue => 0, EnhancedMessagingPreferences => 0,
    CircControl => 'ItemHomeLibrary', HomeOrHoldingBranch => 'homebranch', finesMode => 'production',
    finesCalendar => 'noFinesWhenClosed', CalculateFinesOnReturn => 1, CalculateFinesOnBackdate => 1, MaxFine => '',
    AllowReturnToBranch => 'anywhere', AutomaticItemReturn => 1, UseBranchTransferLimits => 0, RecordLocalUseOnReturn => 0,
    MarkLostItemsAsReturned => 'moredetail', WhenLostChargeReplacementFee => 1, WhenLostForgiveFine => 0,
    NoRefundOnLostReturnedItemsAge => '', NoRefundOnLostFinesPaidAge => '', AccountAutoReconcile => 0,
    ManualRenewalPeriodBase => 'date_due', AutomaticRenewalPeriodBase => 'date_due', IssuingInProcess => 0, noissuescharge => '',
    AllowNotForLoanOverride => 0, RenewalSendNotice => 0, AutoRenewalNotices => 'never', ConfirmFutureHolds => 0,
);
local @ENV{ map { "OVERRIDE_SYSPREF_$_" } keys %pref } = values %pref;
my $schema = Koha::Database->schema;
my $dbh    = C4::Context->dbh;
my @tables = qw( branches categories itemtypes borrowers biblio items issues old_issues reserves old_reserves accountlines account_offsets branchtransfers circulation_rules message_queue background_jobs );
my $counts = sub { join ' ', map { "$_=" . $dbh->selectrow_array("SELECT COUNT(*) FROM $_") } @tables };
my $before = $counts->();
say "Koha " . C4::Context->preference('Version');
my ( $A, $B, $L, $R ) = qw( FICTAUDA FICTAUDB FICTAUDL FICTAUDR );
my ( $n, $rule ) = (0);
$schema->storage->txn_begin;
eval {
    $dbh->do( q{INSERT INTO branches (branchcode, branchname) VALUES (?, 'Ficticia'), (?, 'Ficticia dois')}, {}, $A, $B );
    $dbh->do( q{INSERT INTO categories (categorycode, description, category_type, enrolmentperiod) VALUES (?, 'Ficticia', 'A', 12)}, {}, $A );
    $dbh->do( q{INSERT INTO itemtypes (itemtype, description, notforloan) VALUES (?, 'Ficticio', 0), (?, 'Ficticio referencia', 1)}, {}, $L, $R );
    C4::Context->set_userenv( 0, 'oracle', 0, 'Oracle', 'Oracle', $A, 'Ficticia', 0, '', '', '' );
    $rule = sub { Koha::CirculationRules->set_rules( { branchcode => $A, categorycode => $A, itemtype => $L, rules => {@_} } ) };
    $rule->( maxissueqty => 50, issuelength => 14, lengthunit => 'days', renewalsallowed => 10, renewalperiod => 7, auto_renew => 1,
        fine => '1.00', chargeperiod => 1, firstremind => 0, overduefinescap => undef, cap_fine_to_replacement_price => 0, finedays => 0, reservesallowed => 9, holds_per_record => 9 );
    Koha::CirculationRules->set_rules( { branchcode => $A, itemtype => $L, rules => { lost_item_processing_fee => 3, returnbranch => 'homebranch' } } );
    Koha::CirculationRules->set_rules( { branchcode => $A, rules => { lostreturn => 'refund' } } );
    my $patron = sub { $n++; Koha::Patron->new( { categorycode => $A, branchcode => $A, surname => 'Ficticio', cardnumber => "FICTAUD$n", dateexpiry => '2099-12-31', @_ } )->store->get_from_storage };
    my $item = sub { $n++; my ($b) = AddBiblio( MARC::Record->new, '' );
        Koha::Item->new( { biblionumber => $b, homebranch => $A, holdingbranch => $A, itype => $L, barcode => "FICTAUD$n", replacementprice => 45, @_ } )->store };
    C4::Context->set_userenv( $patron->()->borrowernumber, 'oracle', 0, 'Oracle', 'Oracle', $A, 'Ficticia', 0, '', '', '' );
    my $lines = sub { join( ' | ', map { join ' ', $_->debit_type_code || $_->credit_type_code, $_->status || '-', sprintf( '%.2f', $_->amount ), 'resta ' . sprintf( '%.2f', $_->amountoutstanding ) }
                Koha::Account::Lines->search( { borrowernumber => $_[0]->borrowernumber }, { order_by => 'accountlines_id' } )->as_list ) || 'nada' };
    my $grow = sub { my ( $p, $i, $issue, $amount ) = @_;
        UpdateFine( { issue_id => $issue->issue_id, itemnumber => $i->itemnumber, borrowernumber => $p->borrowernumber, amount => $amount, due => dt_from_string( $issue->date_due ) } ) };
    my $pay = sub { my ( $p, $type, $amount ) = @_;
        my @l = Koha::Account::Lines->search( { borrowernumber => $p->borrowernumber, debit_type_code => $type } )->as_list;
        $p->account->pay( { amount => $amount, lines => \@l, library_id => $A, interface => 'intranet' } )->{payment_id} };
    my $case = sub { my ( $name, $code ) = @_; my $r = eval { $code->() }; say "$name: " . ( $@ ? "ERRO $@" : $r ) };
    my $loan = sub { my ( $p, $i, $due, $from ) = @_; AddIssue( $p, $i->barcode, dt_from_string($due), undef, dt_from_string($from) ) };

    $case->( '1a multa 8,00 paga, devolvido com data que vale 3,00', sub { my ( $p, $i ) = ( $patron->(), $item->() );
        my $is = $loan->( $p, $i, '2026-12-14 23:59:00', '2026-12-01 10:00:00' ); $grow->( $p, $i, $is, 8 ); $pay->( $p, 'OVERDUE', 8 );
        AddReturn( $i->barcode, $A, 0, dt_from_string('2026-12-17 12:00:00') ); $lines->($p) } );
    $case->( '1b multa 2,00 paga, caixa esvaziada depois, data em dia', sub { my ( $p, $i ) = ( $patron->(), $item->() );
        my $is = $loan->( $p, $i, '2026-12-14 23:59:00', '2026-12-01 10:00:00' ); $grow->( $p, $i, $is, 2 ); $pay->( $p, 'OVERDUE', 2 );
        AddReturn( $i->barcode, $A, 0, dt_from_string('2026-12-14 09:00:00') ); $lines->($p) } );
    $case->( '2 perdido, pago, anulado, pago de novo, achado', sub { my ( $p, $i ) = ( $patron->(), $item->() );
        $loan->( $p, $i, '2026-12-14 23:59:00', '2026-12-01 10:00:00' ); Koha::Items->find( $i->itemnumber )->itemlost(1)->store; LostItem( $i->itemnumber, 'moredetail' );
        my $first = $pay->( $p, 'LOST', 45 ); Koha::Account::Lines->find($first)->void( { interface => 'intranet', staff_id => $p->borrowernumber, branch => $A } );
        $pay->( $p, 'LOST', 45 ); my $b = $lines->($p); Koha::Items->find( $i->itemnumber )->itemlost(0)->store; "antes [$b] depois [" . $lines->($p) . ']' } );
    $case->( '3 multa 4,00 crescida, regra passa a 0, devolvido agora', sub { my ( $p, $i ) = ( $patron->(), $item->() );
        my $is = $loan->( $p, $i, '2026-12-14 23:59:00', '2026-12-01 10:00:00' ); $grow->( $p, $i, $is, 4 ); $rule->( fine => 0 ); AddReturn( $i->barcode, $A ); $rule->( fine => '1.00' ); $lines->($p) } );
    my $asks = sub { my ( $p, $i ) = @_; my ( $imp, $conf ) = CanBookBeIssued( $p, $i->barcode ); 'impede [' . join( ',', sort grep { $imp->{$_} } keys %$imp ) . '] pergunta [' . join( ',', sort grep { $conf->{$_} } keys %$conf ) . ']' };
    $case->( '4 data-limite 2026-06-30 ja passada', sub { $rule->( hardduedate => '2026-06-30', hardduedatecompare => 0 ); my $r = $asks->( $patron->(), $item->() ); $rule->( hardduedate => undef, hardduedatecompare => undef ); $r } );
    $case->( '5 renovacao automatica com teto em 20/12, tres noites', sub { my ( $p, $i ) = ( $patron->(), $item->() );
        my $is = $loan->( $p, $i, '2026-12-20 23:59:00', '2026-12-13 10:00:00' ); $rule->( hardduedate => '2026-12-20', hardduedatecompare => -1 ); my @r;
        for my $late ( 1 .. 3 ) { $is = $is->get_from_storage; $grow->( $p, $i, $is, $late ); my ( $ok, $why ) = CanBookBeRenewed( $p, $is, undef, 1 );
            my $d = AddRenewal( { borrowernumber => $p->borrowernumber, itemnumber => $i->itemnumber, branch => $A, automatic => 1, skipfinecalc => 1 } ); push @r, ( $why // '-' ) . '->' . ( ref $d ? $d->ymd : $d // '?' ) }
        $rule->( hardduedate => undef, hardduedatecompare => undef ); join( ' ', @r ) . ' ' . $lines->($p) } );
    for my $how ( undef, 'revert' ) {
        $case->( '6 esperando Bia, emprestado a Ana, cancelreserve=' . ( $how // 'nada' ), sub { my ( $ana, $bia, $i ) = ( $patron->(), $patron->(), $item->() );
            my $h = AddReserve( { branchcode => $A, borrowernumber => $bia->borrowernumber, biblionumber => $i->biblionumber, priority => 1 } );
            ModReserveAffect( $i->itemnumber, $bia->borrowernumber, 0, $h ); AddIssue( $ana, $i->barcode, undef, $how );
            my $r = Koha::Holds->find($h); $r ? 'situacao ' . ( $r->found // 'fila' ) . ' lugar ' . $r->priority : 'sem reserva' } );
    }
    my $moves = sub { join( ' ; ', map { "$_->{frombranch}->$_->{tobranch} $_->{reason} " . ( $_->{datearrived} ? 'chegou' : $_->{datecancelled} ? 'cancelada' : 'ABERTA' ) }
                @{ $dbh->selectall_arrayref( q{SELECT * FROM branchtransfers WHERE itemnumber = ? ORDER BY branchtransfer_id}, { Slice => {} }, $_[0]->itemnumber ) } ) || 'nenhuma' };
    $case->( '7 em viagem B->A, emprestado em B', sub { my ( $p, $i ) = ( $patron->(), $item->() ); ModItemTransfer( $i->itemnumber, $B, $A, 'ReturnToHome' ); my $b = $moves->($i);
        AddIssue( $p, $i->barcode ); "antes [$b] depois [" . $moves->($i) . ']' } );
    $case->( '8 viagem de reserva A->B chega sem reserva', sub { my $i = $item->(); ModItemTransfer( $i->itemnumber, $A, $B, 'Reserve' );
        my ( $ret, $m ) = AddReturn( $i->barcode, $B ); 'avisos [' . join( ',', map { "$_=" . ( ref $m->{$_} ? 'ref' : $m->{$_} // '' ) } sort keys %$m ) . '] ' . $moves->($i) } );
    $case->( '9 tipo de item nao emprestavel', sub { $asks->( $patron->(), $item->( itype => $R ) ) } );
    $case->( '10 cartao perdido', sub { $asks->( $patron->( lost => 1 ), $item->() ) } );
    $case->( '11 endereco incorreto', sub { $asks->( $patron->( gonenoaddress => 1 ), $item->() ) } );
};
my $failure = $@;
$schema->storage->txn_rollback;
say 'desfeito: ' . ( $before eq $counts->() ? 'SIM, contagens iguais as de antes' : "NAO!\nantes  $before\ndepois " . $counts->() );
say "FALHA GERAL $failure" if $failure;
```
