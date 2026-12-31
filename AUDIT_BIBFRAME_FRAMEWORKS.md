# Estudo de BIBFRAME 3.0, autoridades, exemplares e frameworks personalizáveis (Fase 1)

- **O que é:** um estudo e um plano. Nada foi alterado no programa, nas migrações, nas configurações nem nos dados. O único arquivo novo é este.
- **Situação:** esperando a aprovação do Paulo. Nenhum PR foi aberto.
- **Versão auditada:** `d98f7095` (main de 31/12/2026, 7h36). As linhas citadas são as dela. Depois entrou o PR 2213, de empréstimos e renovações, que não muda nada do que está aqui.
- **Koha de comparação:** 26.05.06, lido no código-fonte que o projeto usa como referência. O oráculo não foi ligado nesta fase: a parte 2.8 diz o que ele deve provar.
- **BIBFRAME de comparação:** os arquivos publicados pela Library of Congress (a "LC"), consultados em 31/12/2026.
- **Como foi testado:** uma biblioteca temporária, fora do repositório, com 15 registros importados e um leitor. Tudo inventado.

O relatório tem cinco partes e três apêndices:

1. [Resumo em linguagem simples](#1-resumo-em-linguagem-simples)
2. [Diagnóstico detalhado](#2-diagnóstico-detalhado)
3. [Proposta de arquitetura](#3-proposta-de-arquitetura)
4. [Plano de implementação](#4-plano-de-implementação)
5. [Perguntas de decisão](#5-perguntas-de-decisão)

Apêndices: [A, campos MARC que o Elzevir não lê](#apêndice-a-campos-marc-que-o-elzevir-não-lê-e-o-destino-oficial-de-cada-um); [B, o que o BIBFRAME 3.0 trouxe](#apêndice-b-o-que-o-bibframe-30-trouxe-e-como-está-aqui); [C, como testei, o que não verifiquei e as fontes](#apêndice-c-como-testei-o-que-não-verifiquei-e-as-fontes).

---

## 1. Resumo em linguagem simples

### 1.1. Em três frases

O Elzevir **já está no BIBFRAME 3.0**: a lista oficial de classes e propriedades que ele usa é a mais nova que a Library of Congress publica. O problema não é a versão, é o caminho do dado: muita coisa entra e fica guardada onde ninguém vê, e muita coisa digitada não chega ao portal, à busca nem ao arquivo MARC. A sua suspeita sobre as autoridades está **confirmada**, e os frameworks que você pediu **são possíveis sem mexer no modelo**, mas mudam uma decisão sua de 14/11, por isso começam por uma pergunta.

### 1.2. O que está bom e não precisa mudar

- **A versão do BIBFRAME.** O arquivo do repositório é a versão 3.0.1, de 03/12/2025, idêntico byte por byte ao que a LC publica hoje.
- **Nada se perde na ida e volta sem editar.** Quinze registros de dez tipos (livro, tese, periódico, artigo, filme, disco, mapa, partitura, recurso eletrônico e obra rara) entraram e saíram iguais, byte por byte.
- **O banco guarda tudo.** Preenchi 224 campos descritivos de um registro pela tela e os 224 foram gravados.
- **Exemplares.** A grade, a edição em lote, o inventário, a lixeira, o histórico e a ligação com compras e periódicos estão completos. Faltam poucos campos.
- **Autoridades, no uso do dia a dia.** Renomear com aviso de alcance, juntar, desfazer, achar duplicadas e copiar de outras bibliotecas funcionam.
- **A proteção contra apagar dado escondido já existe pela metade.** A tela só envia o que a pessoa mudou. É a base dos frameworks.

### 1.3. As dez lacunas e erros que mais importam

Do mais grave para o menos grave:

1. **Editar um leitor pode apagar um dado dele sem avisar.** Se um campo extra vale só para outra categoria, basta mudar o telefone para o valor sumir. O histórico não diz o que havia. No Koha o valor fica. (LEIT-1)
2. **Ligar um "local de publicação" apaga os locais digitados.** No teste, "São Paulo ; Rio de Janeiro" virou "Curitiba (PR)", com a mensagem "Salvo.", e nenhuma ligação foi criada. (AUTOR-2)
3. **A importação não avisa o que ficou de fora.** São 78 campos MARC que têm lugar oficial no BIBFRAME e o Elzevir guarda só no registro original, sem mostrar nem buscar. O resultado da importação diz que deu tudo certo. (BF-1)
4. **Digitar não basta para aparecer.** Dos 224 campos preenchidos pela tela, 9 saíram no MARC21, só o gênero apareceu no portal e nenhum foi achado pela busca. Também sem aviso. (BF-2)
5. **Duas linhas do formulário nunca salvam:** a da gráfica e da distribuidora, e a dos números (disco, editora, código de barras do produto). A mensagem não explica. (BF-3)
6. **A autoridade só se liga à Obra.** A ligação com a edição e com o Hub foi aprovada por você em 13/11 e nunca foi construída. (AUTOR-1)
7. **O portal chama todo mundo de "Autores".** Orientador, tradutora, ilustrador e até a editora aparecem na mesma lista, sem o papel de cada um. (BF-4)
8. **Um formulário só para tudo.** Uma obra nova mostra 255 campos, iguais para livro, tese e disco. (FRAME-1)
9. **As regras do cadastro de leitores valem para todas as categorias.** Não dá para pedir "curso" só de aluno sem que os outros vejam o campo. (LEIT-2)
10. **Obras diferentes viram uma só no topo.** Duas sonatas do mesmo compositor entraram no mesmo Hub, porque só o começo do título é lido. (BF-7)

### 1.4. A solução, em cinco ideias

1. **Um registro único do que cada campo faz.** Uma lista no projeto diz, para cada campo MARC, se o Elzevir lê, se guarda só no original ou se nem a LC converte. A importação, a exportação e o relatório da troca do Koha passam a avisar a partir dela.
2. **Framework é uma lente, não um molde.** Ele decide o que a tela mostra, em que ordem, com que nome e o que cobra. Ele nunca muda o modelo nem a exportação. "Mostrar todos os campos" fica sempre à mão.
3. **Campo escondido com dado sempre avisa.** O formulário diz "este registro tem 3 campos preenchidos que este modelo não mostra" e deixa abrir. Salvar nunca apaga o que não foi mostrado.
4. **A autoridade fica ao lado do texto, nunca no lugar dele.** O que está impresso no livro continua como está; a ligação com a editora, a gráfica ou a cidade é um dado a mais.
5. **O mesmo mecanismo serve ao catálogo, ao exemplar e ao leitor.** No leitor, um modelo "Padrão" vale para todos e cada categoria pode ter o seu.

### 1.5. O que eu recomendo

- **Antes da Beta, cinco PRs pequenos**, sem migração: parar de apagar (itens 1 e 2), avisar na importação (3), consertar as linhas que não salvam (5) e mostrar o papel das pessoas no portal (7).
- **Depois da Beta, nesta ordem:** mostrar, buscar e exportar o que já existe; frameworks do catálogo; perfis de leitores; autoridades na edição; exemplares; materiais especiais.
- **Frameworks fora da Beta.** Eles escondem campos. Esconder antes de o sistema avisar aumentaria as perdas silenciosas em vez de diminuir.
- **Um bibliotecário para uma lista curta de dúvidas**, reunida na [parte 5.2](#52-lista-para-um-bibliotecário).

### 1.6. Palavras usadas aqui

| Palavra | O que é |
|---|---|
| **Obra** (Work) | O conteúdo: "Dom Casmurro" em português |
| **Instância** (Instance) | A edição: a da Editora X, de 2019, com ISBN próprio. No balcão e no portal o sistema diz "edição" |
| **Exemplar** (Item) | O livro na estante, com código de barras |
| **Hub** | O que junta as versões da mesma obra: o original e as traduções |
| **Autoridade** | O nome controlado de uma pessoa, entidade, lugar ou assunto, escrito uma vez só e usado em todos os registros |
| **MARC** | O formato antigo de troca entre bibliotecas, feito de campos numerados: `245` é o título, `502` é a nota de tese |
| **Propriedade** | Cada campo do BIBFRAME: "duração", "escala", "dados da tese" |
| **Framework** | Um modelo de formulário: quais campos aparecem e quais são cobrados para cada tipo de material |
| **Migração** | Uma mudança na estrutura do banco. Só pode entrar uma por vez no projeto inteiro |

---

## 2. Diagnóstico detalhado

### 2.1. Como ler

Cada achado tem um código, uma classe, uma gravidade e o PR do plano que o resolve.

- **Lacuna confirmada:** falta algo que uma biblioteca usa.
- **Defeito:** o sistema faz algo errado, perde um dado ou engana quem usa.
- **Melhoria:** funciona, mas pode ficar melhor.
- **Precisa de avaliação de um bibliotecário:** eu mostro o fato; a escolha certa é de quem tem a formação.

E a prova:

- **Rodando:** fiz acontecer na biblioteca temporária (classe N2 do projeto).
- **Leitura:** vi no código ou na especificação, sem executar (classe N1).

Nenhum achado foi provado no Koha: isso é do oráculo, na Fase 2.

### 2.2. Índice dos achados

| Código | Gravidade | Classe | Em uma frase | Prova | PR |
|---|---|---|---|---|---|
| LEIT-1 | alta | defeito | Editar um leitor apaga, sem avisar, o campo extra que é de outra categoria | rodando | 2 |
| AUTOR-2 | alta | defeito | Ligar um local de publicação troca o texto digitado e não cria ligação | rodando | 1, 30 |
| BF-1 | alta | lacuna confirmada | 78 campos MARC com destino oficial ficam só no original, e a importação não avisa | rodando | 3, 7, 8, 41 a 45 |
| BF-2 | alta | defeito | O que se digita em mais de 200 campos não sai no MARC21, não aparece no portal e não é achado | rodando | 6, 9, 11 |
| BF-3 | alta | defeito | Duas linhas do formulário da Instância nunca salvam | rodando | 4 |
| AUTOR-1 | alta | lacuna confirmada | Autoridade só se liga à Obra | rodando | 28, 29, 31 |
| FRAME-1 | alta | lacuna confirmada | Não existe framework: um formulário só para tudo | rodando | 14 a 20 |
| BF-4 | média | defeito | O portal chama todas as pessoas de "Autores" | rodando | 5 |
| BF-5 | média | lacuna confirmada | A nota de tese não entra no modelo nem volta para o MARC | rodando | 8 |
| BF-6 | média | lacuna confirmada | Mapas, partituras, filmes, discos, periódicos, eletrônicos e raros perdem na tela o que os define | rodando | 41 a 45 |
| BF-7 | média | defeito | Obras diferentes com o mesmo começo de título uniforme caem no mesmo Hub | rodando | 12 |
| BF-8 | média | precisa de avaliação de um bibliotecário | Quatro diferenças entre o mapa do Elzevir e o mapa oficial de 2026 | leitura | 12, 13 |
| BF-9 | média | precisa de avaliação de um bibliotecário | Cada registro importado vira uma Obra nova; edições do mesmo livro só se juntam à mão | rodando | sem PR |
| AUTOR-3 | média | lacuna confirmada | Editora, gráfica e distribuidora não têm autoridade | rodando | 30 |
| AUTOR-4 | média | lacuna confirmada | A tela não cria autoridade nem edita remissivas, relações, notas e dados biográficos | leitura | 32, 33 |
| AUTOR-5 | média | lacuna confirmada | Duas autoridades com registro próprio não se juntam, e a que tem registro não se apaga | leitura | 34 |
| AUTOR-6 | média | lacuna confirmada | A autoridade de título uniforme não conversa com o Hub | leitura | 31 |
| EXEM-1 | média | lacuna confirmada | A fonte de aquisição, o endereço na internet e a data do preço do exemplar ficam para trás | rodando | 37 |
| EXEM-2 | média | lacuna confirmada | Não há localização temporária posta à mão | leitura | 38 |
| EXEM-3 | média | defeito | A linha "Identificador" do exemplar nunca salva | rodando | 4 |
| FRAME-2 | média | lacuna confirmada | O que a biblioteca espera de um registro vale para todos os materiais | leitura | 17 |
| FRAME-3 | média | lacuna confirmada | Os valores padrão são por tipo de conteúdo: livro e tese dividem os mesmos | leitura | 18 |
| FRAME-4 | média | lacuna confirmada | A biblioteca não muda a ordem, o nome nem a ajuda de um campo | leitura | 16, 18 |
| LEIT-2 | média | lacuna confirmada | Obrigatório, oculto e recolhido valem para todas as categorias, e só para dez campos | leitura | 24 |
| LEIT-3 | média | lacuna confirmada | Os campos extras saem em ordem alfabética, sem grupo, dica nem valor padrão | leitura | 23 |
| LEIT-4 | média | lacuna confirmada | Não há regra de formato para um campo extra | leitura | 25 |
| LEIT-5 | média | lacuna confirmada | Não há como marcar um campo como dado sensível | leitura | 26 |
| BF-10 | baixa | defeito | Um artigo criado aqui sai no MARC marcado como livro inteiro | rodando | 13 |
| BF-11 | baixa | defeito | Uma série criada aqui sai no campo `440`, desativado em 2008 | rodando | 13 |
| BF-12 | baixa | defeito | A nota `581` volta como `544` | rodando | 7 |
| BF-13 | baixa | melhoria | Quatro termos de música em desuso aparecem ao lado dos novos, sem marca | leitura | 46 |
| BF-14 | baixa | precisa de avaliação de um bibliotecário | O registro criado aqui sai com a pontuação ISBD pela metade | rodando | 13 |
| BF-15 | baixa | precisa de avaliação de um bibliotecário | Os 455 nomes em português do BIBFRAME esperam revisão; gênero e forma aparecem em inglês | leitura | 46 |
| BF-16 | baixa | melhoria | Documentos ainda dizem "2.0", e nada avisa quando a LC publica versão nova | leitura | 46 |
| AUTOR-7 | baixa | precisa de avaliação de um bibliotecário | Falta o tipo "jurisdição", para governos como autores | leitura | 35 |
| AUTOR-8 | baixa | melhoria | O portal não tem uma página da autoridade; o "veja também" existe, só na busca e desligado | leitura | 36 |
| AUTOR-9 | baixa | melhoria | Não há exportação de autoridades em UNIMARC | leitura | sem PR |
| EXEM-4 | baixa | defeito | Um preço escrito "R$ 45,90" ou "1.234,56" some na importação | rodando | 3, 37 |
| EXEM-5 | baixa | lacuna confirmada | "Restrito" é só sim ou não, sem motivo com nome | leitura | 39 |
| EXEM-6 | baixa | melhoria | O que se descreve no exemplar (encadernação, procedência) não sai no MARC | leitura | 40 |
| EXEM-7 | baixa | melhoria | Dois trechos da documentação de exemplares estão desatualizados | leitura | 37 |
| FRAME-5 | baixa | melhoria | O registro mínimo do balcão tem campos fixos | leitura | 20 |
| LEIT-6 | baixa | lacuna confirmada | Um campo extra vale para uma categoria ou para todas, nunca para duas | leitura | 23 |
| LEIT-7 | baixa | lacuna confirmada | Colunas e opções do cadastro do Koha que não vêm | leitura | 27 |

São 44 achados: 11 defeitos, 21 lacunas confirmadas, 7 melhorias e 5 pontos para um bibliotecário. Sete são de gravidade alta, 20 média e 17 baixa.

**O que já estava na auditoria de regras** (`AUDIT_REGRAS.md`, de outra conversa do projeto): o BF-7 é o BIB-7 de lá, e o BF-1, o BF-5 e parte do BF-6 são o BIB-2. As correções dos dois (33 e 36 daquele plano) estão paradas, à espera de um bibliotecário. Aqui eles foram medidos por material e comparados com a tabela oficial da LC, que responde boa parte da dúvida. A [pergunta 7](#5-perguntas-de-decisão) propõe que passem para este plano, para ninguém fazer duas vezes.

---

### 2.3. Frente 1: BIBFRAME 3.0

#### A versão

| Pergunta | Resposta |
|---|---|
| Qual versão está no Elzevir? | 3.0.1, de 03/12/2025 (`reference/bibframe/bibframe.rdf`) |
| Qual é a mais nova da LC? | A mesma. Baixei o arquivo em 31/12/2026 e comparei: idêntico |
| Quantas classes e propriedades? | 224 classes e 231 propriedades (`data/loc/bibframe.json`, que gera `crates/elzevir-data/src/generated/bibframe.rs`) |
| Quais listas de valores? | 57 listas oficiais da LC, com 2.205 valores, e 2.681 termos de gênero e forma |
| O que ficou velho? | A lista não. Os documentos ainda dizem "2.0" (BF-16), e o mapa de MARC para BIBFRAME foi feito antes das tabelas 3.x da LC (BF-8) |

**Impacto de "atualizar tudo para o 3.0": pequeno na lista e grande no caminho.** Não há migração de versão a fazer. O trabalho é ligar o que a versão 3.0 já oferece ao MARC, ao portal e à busca. O [apêndice B](#apêndice-b-o-que-o-bibframe-30-trouxe-e-como-está-aqui) mostra as novidades da 3.0 uma por uma.

#### O inventário: o que guarda, mostra, troca e exibe

Preenchi pela tela todos os campos descritivos de uma Obra e de uma Instância, cada um com uma palavra única, e procurei essas palavras em cada saída.

| Onde | Quantos dos 224 textos chegaram | Comentário |
|---|---|---|
| (a) Banco (`statements`) | 224 | Nada se perde |
| (b) Formulário, ao reabrir | 224 | Só não entram os das linhas quebradas (BF-3) |
| (c) Exportação BIBFRAME | 224 | Completa |
| (c) Exportação MARC21 | **9** | Gênero e forma, notação, responsabilidade, data de copyright, dimensões, primeiro e último fascículo, periodicidade e histórico de custódia |
| (c) Exportação UNIMARC | no máximo os mesmos 9 | Ela passa pelo MARC21 (`crates/elzevir-app/src/unimarc/`) |
| (d) Ficha da equipe | 220 | Boa |
| (d) Portal (OPAC) | **1** | Só gênero e forma |
| Busca da equipe e do portal | **0** | |

Os campos de coluna própria (título, autor, assunto, editora, ano, ISBN, série, resumo, notas) não entram nessa conta e funcionam em todas as saídas.

#### O que falta por material

Importei um registro bem preenchido de cada material e olhei o que o modelo aproveitou. O que está na segunda coluna fica guardado no registro original e volta na exportação, mas a equipe, o portal e a busca não veem; num registro criado do zero, nem isso existe. A terceira coluna é o lugar oficial, pela tabela de conversão da LC para o BIBFRAME 3.0.

| Material | Fica só no original | Lugar oficial no BIBFRAME 3.0 |
|---|---|---|
| **Livro** | segunda série (`490`), segundo resumo (`520`), prêmio (`586`), título dentro da coletânea (`700 $t`, `730`), série com autor (`800`), responsável pela edição (`250 $b`), idioma do título uniforme (`240 $l`), bibliografia nacional (`015`) | série como Obra relacionada; `summary`; nota do tipo prêmio; Hub relacionado; `editionStatement`; `language` do Hub; `Nbn` |
| **Periódico** | ISSN de ligação (`022 $l`), CODEN (`030`), "indexado em" (`510`), nota de ligação (`580`), códigos de periódico da `008`; numeração da coleção (`853`, `863`, `866`) | `IssnL`; `Coden`; relação "indexed in"; nota na relação. As `853` a `866` nem a LC converte: no Elzevir são o módulo de periódicos |
| **Tese e dissertação** | nota de tese (`502`), restrição de acesso (`506`), licença de uso (`540`), texto do link (`856 $y $z`) | `dissertation` com `degree`, `grantingInstitution` e `date`; `AccessPolicy`; `UsePolicy`; nota do `electronicLocator` |
| **Artigo e parte de livro** | o artigo criado aqui sai como livro (BF-10); número da edição do hospedeiro quando há `773 $g` e `$q` | `partOf`, que já existe e está bem feito |
| **Filme e vídeo** | país (`257`), duração (`306`), características (`346`, `347`), créditos (`508`), elenco (`511`), sistema (`538`), prêmio (`586`), detalhes da `007` | `originPlace`; `duration`; `videoCharacteristic`, `digitalCharacteristic`; notas dos tipos créditos, participantes e prêmio; `systemRequirement` |
| **Disco e áudio** | número do disco (`028`), código de barras do produto (`024`), data e lugar da gravação (`033`, `518`), duração, características do som (`344`), intérpretes (`511`), obras dentro do disco (`700 $t`), "[gravação de som]" (`245 $h`) | `AudioIssueNumber`, `MatrixNumber`; `Upc`; `capture`; `duration`; `soundCharacteristic`; nota de participantes; Hub relacionado |
| **Mapa** | escala, projeção e coordenadas (`255`, `034`), área geográfica (`052`), `007` | `scale`; `cartographicAttributes`; `geographicCoverage` |
| **Partitura** | número de chapa e de editora (`028`), instrumentos (`048`, `382`), opus e número (`383`), tom (`384`), formato (`348`), apresentação (`254`), duração, partes do título uniforme (`240 $m $n $r`) | `MusicPlate`, `MusicPublisherNumber`; `ensemble` com `mediumComponent`; `OpusNumber`, `SerialNumber`; `keyMode`; `musicFormat`; `editionStatement`; `duration` |
| **Recurso eletrônico** | `006` inteira, detalhes da `007`, forma do item na `008`, características do arquivo (`256`, `347`), acesso (`506`), sistema (`538`), licença (`540`), preservação (`583`), texto e tipo do link (`856 $3 $y $z $q $7`) | nota do tipo computador; `digitalCharacteristic`; `AccessPolicy`; `systemRequirement`; `UsePolicy`; nota de ação; `electronicLocator` |
| **Obra rara** | impressão digital tipográfica (`026`), bibliografias que a citam (`510`), procedência (`541`), encadernação (`563`), lugar controlado (`751`, `752`) | `Fingerprint`; nota de referência; `immediateAcquisition` do Exemplar; nota de encadernação; `place` |

Um livro comum e bem preenchido vai e volta quase inteiro. Quem perde são os outros materiais.

#### Os achados

**BF-1. 78 campos MARC com destino oficial ficam só no original, e a importação não avisa**

- *Classe:* lacuna confirmada (os campos) com um defeito dentro (o silêncio). *Gravidade:* alta.
- *Onde:* `crates/elzevir-app/src/marc_mapping/` (o mapa); `crates/elzevir-app/src/import/mod.rs:195` (`ImportReport`, que não tem lugar para "campos não usados").
- *O que acontece:* o Elzevir lê 105 campos MARC. Cruzei os outros com a tabela oficial de conversão da LC: 78 têm destino no BIBFRAME 3.0 (o [apêndice A](#apêndice-a-campos-marc-que-o-elzevir-não-lê-e-o-destino-oficial-de-cada-um) lista um por um) e 66 nem a LC converte. A importação responde só "9 registros lidos, 9 guardados". A importação de autoridades já avisa "campos com informação sem projeção"; a de registros não. O relatório da troca do Koha também não diz.
- *Efeito:* quem troca o Koha pelo Elzevir descobre depois, quando alguém procura um ator ou uma tese e não acha.
- *Proposta:* PR 3 (avisar), depois PRs 7, 8 e 41 a 45 (trazer os campos).

**BF-2. O que se digita em mais de 200 campos não chega a lugar nenhum fora da ficha**

- *Classe:* defeito. *Gravidade:* alta.
- *Onde:* exportação em `crates/elzevir-app/src/marc_mapping/export/`; portal em `crates/elzevir-web/src/opac.rs:1365` (`record_body`), que monta uma lista curta e fixa; busca em `crates/elzevir-search/`.
- *O que acontece:* é o inventário acima. Das 172 relações entre obras, 30 saem no MARC; dos 43 tipos de nota, 22. O resto fica no banco e na exportação BIBFRAME.
- *Efeito:* a pessoa preenche "Dados da tese ou dissertação", vê "Salvo." e acredita que o leitor vai achar. Quem recebe o arquivo MARC recebe um registro mais pobre.
- *Proposta:* PR 6 (avisar o que não vai no MARC), PR 9 (mostrar no portal), PR 11 (buscar). Os PRs de cada material completam a exportação.

**BF-3. Duas linhas do formulário da Instância nunca salvam**

- *Classe:* defeito. *Gravidade:* alta.
- *Onde:* `crates/elzevir-app/src/statement_rows.rs:244` (`new_class`), `crates/elzevir-domain/src/statement.rs:214` (`check`), `crates/elzevir-web/src/record_form.rs:55` (`IDENTIFIERS`), mensagem `edit-error-statement`.
- *O que acontece:* em "Publicação, produção e distribuição" e em "Identificador" a tela oferece "+" e as caixas "Nome" e "IRI", mas não deixa escolher **o tipo** (gráfica? distribuidora? número do disco?). Sem o tipo, o servidor recusa sempre: "Não foi possível armazenar estes valores. Confira cada linha." O campo de identificadores próprio aceita 8 dos 53 tipos oficiais. O curioso é que a Obra e o Hub aceitam os 53, inclusive o número do disco, que é da edição: o único lugar que aceita é o lugar errado.
- *Também recusam sem explicar:* nota sem tipo, e o texto em "material de", "material aplicado de" e "localização eletrônica", que só aceitam endereço.
- *Efeito:* não há como registrar pela tela a gráfica, a distribuidora, o ISRC, o código de barras de um CD, o número de chapa de uma partitura ou a impressão digital de uma obra rara.
- *Proposta:* PR 4.

**BF-4. O portal chama todas as pessoas de "Autores"**

- *Classe:* defeito. *Gravidade:* média.
- *Onde:* `crates/elzevir-web-templates/templates/opac_record_body.html`, `opac-record-contributors = Autores`, e `InstanceView::contributors` em `crates/elzevir-app/src/catalog.rs:1752`, que leva o tipo e o nome da pessoa e deixa o papel para trás.
- *O que acontece:* na tese de teste, o orientador e a universidade aparecem como autores. No livro, a tradutora, o ilustrador e a editora. O filtro "Autor" da busca segue a mesma lista.
- *Efeito:* informação errada ao público.
- *Proposta:* PR 5: mostrar o papel ao lado do nome, com os nomes de papel que o sistema já tem em português.

**BF-5. A nota de tese não entra no modelo nem volta**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-app/src/marc_mapping/notes.rs:74` (`note_type`, que não tem a `502`); `crates/elzevir-app/src/citation/abnt.rs:206`, que monta a referência ABNT a partir da `502` do original.
- *O que acontece:* a propriedade `bf:dissertation` existe no formulário, com grau, instituição e data. A importação não a preenche e a exportação não a lê. Assim, uma tese importada não tem os dados na tela, e uma tese digitada não tem a nota no MARC nem na referência ABNT.
- *Atenção:* o repositório acadêmico (item `U-05` do roteiro, em outra conversa) vai precisar destes mesmos dados. É melhor que os dois usem a mesma propriedade.
- *Proposta:* PR 8.

**BF-6. Os materiais especiais perdem na tela o que os define**

- *Classe:* lacuna confirmada. *Gravidade:* média; sobe para alta numa biblioteca que tenha mapoteca, fonoteca ou acervo raro.
- *Onde:* a tabela por material acima, e `crates/elzevir-app/src/marc_mapping/books.rs:150` (`is_book`): os códigos da `008` só são lidos e escritos para livros.
- *Proposta:* PRs 41 a 45, um por material, na ordem do que a sua biblioteca tiver.

**BF-7. Obras diferentes caem no mesmo Hub** (é o BIB-7 da outra auditoria)

- *Classe:* defeito; a regra final passa por um bibliotecário. *Gravidade:* média.
- *Onde:* `crates/elzevir-app/src/marc_mapping/work.rs:29` (lê só o `$a` do `240`) e `crates/elzevir-store/src/catalog.rs:398` (`titled_hub`).
- *O que acontece:* importei "Sonatas, piano, n. 1" e "Sonatas, piano, n. 2" do mesmo compositor. As duas entraram no Hub "Sonatas", como se fossem versões da mesma obra. A Bíblia, as leis e as "Obras escolhidas" têm o mesmo problema.
- *O que a LC faz:* a tabela oficial (campos `240` e `X30`, versão 3.0) monta o título do Hub com **todos** os subcampos, menos o meio físico (`$h`) e os de controle. Isso separa as duas sonatas.
- *O cuidado:* a LC inclui também o idioma (`$l`), o que separaria a tradução do original. No Elzevir, o Hub existe justamente para juntar os dois ([ADR 0002](docs/adr/0002-hub-relationships-and-category.md)). Recomendo a regra da LC **sem** o idioma. Isso é o que o bibliotecário precisa confirmar.
- *Proposta:* PR 12.

**BF-8. Quatro diferenças entre o mapa do Elzevir e o mapa oficial de 2026**

- *Classe:* precisa de avaliação de um bibliotecário. *Gravidade:* média.

| Campo | No Elzevir | Na tabela da LC (3.x) | O que recomendo |
|---|---|---|---|
| `655`, gênero e forma | assunto do tipo "gênero" (`SubjectKind::GenreForm`), e sai como assunto no BIBFRAME (`crates/elzevir-app/src/rdf/record.rs:122`) | `genreForm` da Obra; só vira assunto quando tem subdivisão | Seguir a LC na exportação BIBFRAME já; no banco, só se o bibliotecário achar que confunde |
| `505`, sumário | nota da Instância | `tableOfContents` da Obra | Manter na Instância: o sumário muda de edição para edição |
| `022`, ISSN | identificador da Instância | identificador da Obra | Manter; o módulo de periódicos usa o ISSN da Instância |
| `700` com `$t`, obra dentro da coletânea | a pessoa entra como mais um autor, e o título some da tela | Hub relacionado, sem virar autor | Seguir a LC: é o que faz "Quincas Borba" ser achado dentro de uma coletânea |

**BF-9. Cada registro vira uma Obra nova**

- *Classe:* precisa de avaliação de um bibliotecário. *Gravidade:* média.
- *O que acontece:* importei a 2ª e a 3ª edição do mesmo livro, com a mesma tradução. Viraram duas Obras, juntas só pelo Hub. Sem título uniforme, nem isso. O modelo permite uma Obra com várias edições, e existem as ferramentas para juntar ([record-merge.md](docs/specs/catalog/record-merge.md) e [moving.md](docs/specs/catalog/moving.md)), mas é trabalho à mão.
- *Por que não proponho PR:* é também o que a conversão da LC faz, um registro para uma Obra, e juntar sozinho erra. O caminho seguro é **sugerir** ("esta edição parece ser da mesma Obra") e a pessoa confirmar. Fica como ideia para depois da resposta do bibliotecário.

**BF-10 a BF-12. Três voltas ao MARC que saem trocadas**

- *Classe:* defeito. *Gravidade:* baixa. Só atingem registros criados aqui ou alterados nesse ponto; o importado e não mexido sai como entrou.
- **BF-10:** um artigo sai com o código de livro inteiro (`m`) no líder, mesmo com o `773` que diz de qual revista ele é. O certo é `a`, parte de livro ou de revista. Onde: `crates/elzevir-app/src/marc_mapping/export/mod.rs:170` (`set_leader_type`).
- **BF-11:** a série sai no `440`, que a LC desativou em 2008; o certo é `490` com `830`. Onde: `crates/elzevir-app/src/marc_mapping/export/relations.rs:57`. A especificação [series.md](docs/specs/catalog/series.md) registra a escolha, por isso o bibliotecário confirma antes.
- **BF-12:** a nota `581` (publicações sobre o material) volta como `544` (outros arquivos). A LC também dá aos dois o mesmo tipo de nota, então falta guardar de qual ela veio. Onde: `crates/elzevir-app/src/marc_mapping/notes.rs:85` e `export/notes.rs:76`.

**BF-13 a BF-16. Acertos menores**

- **BF-13 (melhoria):** a versão 3.0 pôs em desuso `musicKey`, `musicOpusNumber`, `musicSerialNumber` e `musicThematicNumber`. O formulário mostra "Tonalidade" (a velha) e "Tonalidade e modo" (a nova) lado a lado, sem dizer qual usar. A própria tabela da LC ainda usa a velha no título uniforme, então o certo é marcar "em desuso", e não esconder.
- **BF-14 (bibliotecário):** no registro criado aqui, o título e a publicação saem com a pontuação ISBD (`:`, `/`, `;`), e a descrição física, a série e a publicação da gráfica saem sem, enquanto o líder diz que tem.
- **BF-15 (bibliotecário):** os 455 nomes em português das classes e propriedades e cerca de 1.900 nomes das listas estão em `tools/i18n/*-pending.txt`, à espera de revisão. E os termos de gênero e forma aparecem em inglês no portal ("Academic theses"); isso é [decisão registrada](docs/specs/catalog/complete-bibframe.md) (item 27d), que eu não reabro, só aponto o efeito para o leitor.
- **BF-16 (melhoria):** `CLAUDE.md`, a decisão 4 do doc 04 e a visão de arquitetura ainda dizem "BIBFRAME 2.0", enquanto a ADR 0003 fixa a 3.0.1. O `reference/bibframe/README.md` é citado e não existe. E nenhum teste avisa quando a LC publica versão nova.

#### Onde o modelo confunde Hub, Obra, Instância e Exemplar

| Ponto | O que acontece | Achado |
|---|---|---|
| Hub | Junta obras diferentes, porque lê só o começo do título | BF-7 |
| Obra e Instância | Quem trabalhou só numa edição (ilustrador, prefaciador) fica na Obra, e aparece em todas as edições dela | AUTOR-1 |
| Obra e Instância | O número do disco e o da editora só entram na Obra ou no Hub, e são da edição | BF-3 |
| Instância | Um só texto para edição, local, editora, série e resumo: o segundo valor não tem onde ficar | BF-1 |
| Obra | Cada registro vira uma Obra | BF-9 |
| Obra | Gênero em dois lugares: como assunto (`655`) e como gênero (`008` e `380`) | BF-8 |
| Exemplar | Está bem separado: chamada, situação, notas e preço são do Exemplar, e não da edição | bom |

---

### 2.4. Frente 2: autoridades

#### A sua suspeita está confirmada

Hoje a autoridade só se liga à Obra. O código tem três papéis e só dois criam uma ligação de verdade (`AuthorityRole` em `crates/elzevir-app/src/catalog.rs:255`):

| Onde a ligação faria sentido | O BIBFRAME permite? | Existe hoje? |
|---|---|---|
| Quem fez a **Obra** (autor, tradutor) | sim, `contribution` | **sim**, tabela `contributions` |
| Assunto da **Obra** (pessoa, entidade, evento, título, tópico, lugar, período, gênero) | sim, `subject` | **sim**, tabela `work_subjects` |
| Série | sim, relação entre Obras | **sim**: a série é uma Obra, por decisão registrada |
| Quem trabalhou só naquela **edição** (ilustrador, prefaciador, revisor) | sim, `contribution` na Instância | **não** (AUTOR-1) |
| **Lugar de publicação** | sim, `place` dentro da publicação | **não**: o papel existe, mas só troca o texto (AUTOR-2) |
| **Editora, gráfica, distribuidora** | sim, `agent` dentro da publicação | **não** (AUTOR-3) |
| Criador do **Hub** | sim, `contribution` no Hub | **não** (AUTOR-1) |
| **Título uniforme** ligado ao Hub | sim | **não** (AUTOR-6) |
| Antigo dono, encadernador do **Exemplar** | sim, `contribution` no Exemplar | **não**, só texto. Interessa a obras raras |

**Isto já estava aprovado.** A tabela da especificação de interação ([§16.2](docs/UI_BIBFRAME_INTERACTION_SPEC.md)), que você aprovou em 13/11/2026, diz que a contribuição se liga à Obra, à Instância e ao Hub, e o lugar de publicação à Instância, "mantendo o texto da publicação". O plano passou `instance_contributions` da tarefa 2.1 para a 2.5 (doc 03, linha 348) e ela não foi feita. Então não estou reabrindo uma decisão: estou apontando uma que ficou para trás.

#### O que o módulo já tem

| Assunto | Situação |
|---|---|
| Tipos | Pessoa, família, entidade, evento, título uniforme, tópico, lugar, período e gênero. Falta jurisdição (AUTOR-7) |
| Criar | Sim, ao ligar um nome novo a uma Obra. Fora disso, não há "Nova autoridade" (AUTOR-4) |
| Remissivas "ver" (`4XX`) | Guardadas, usadas na busca e na exportação. Nascem de renomear, juntar ou importar; não se digitam (AUTOR-4) |
| Relações (`5XX`: geral, específico, relacionado) | Guardadas, mostradas na ficha, com árvore opcional, e no portal quando a biblioteca liga. Não se editam (AUTOR-4) |
| Notas (`667`, `670`, `678`, `680`) | As fontes (`670`) entram no modelo. As outras ficam no original (AUTOR-4) |
| Dados biográficos (`370` a `374`) | Entram, e o portal pode mostrar "Sobre os autores". Não se editam (AUTOR-4) |
| Renomear | Muito bom: avisa quantas Obras mudam, guarda a forma antiga e atualiza tudo |
| Juntar e desfazer | Bom, com uma exceção (AUTOR-5) |
| Duplicadas, sem uso, sem registro | Três listas de trabalho prontas |
| Importar | MARC21, UNIMARC, planilhas e outras bibliotecas pela internet. Avisa o que não aproveitou |
| Exportar | MARC21, MARCXML e RDF. Falta UNIMARC (AUTOR-9) |

#### Os achados

**AUTOR-1. A autoridade só se liga à Obra**

- *Classe:* lacuna confirmada. *Gravidade:* alta.
- *Onde:* `crates/elzevir-app/src/catalog.rs:255` (`AuthorityRole`) e `crates/elzevir-app/src/authorities.rs:417` (`LinkRoleName`). No banco, só `contributions` e `work_subjects`, as duas presas a `work_id`.
- *O que acontece:* o formulário da edição tem a linha "Contribuição e função", mas ela aceita só texto. Digitei uma ilustradora ali: salvou, e ela não virou autoridade, não apareceu no portal, não foi achada pela busca e não saiu no MARC.
- *Efeito:* enquanto cada registro tem a própria Obra, quase não se nota. Quando alguém junta duas edições na mesma Obra, as contribuições se somam ([record-merge.md](docs/specs/catalog/record-merge.md), item das contribuições), e a ilustradora da 3ª edição passa a valer também para a 2ª. O modelo BIBFRAME existe para evitar justamente isso.
- *No Koha:* não há essa diferença, porque obra e edição são um registro só. O nome vai no `700` da edição e fica certo por acaso.
- *Proposta:* PR 28 (guardar e ligar), PR 29 (MARC, portal e busca), PR 31 (Hub).

**AUTOR-2. Ligar um lugar de publicação apaga o texto digitado**

- *Classe:* defeito. *Gravidade:* alta.
- *Onde:* `crates/elzevir-store/src/authorities.rs:498` (`publication_place`), que faz `UPDATE instances SET place = …`.
- *O que acontece:* numa edição com "São Paulo ; Rio de Janeiro", liguei a autoridade "Curitiba (PR)". O campo virou "Curitiba (PR)", a tela disse "Salvo.", e nenhuma ligação foi guardada: é só o texto novo. Os dois lugares impressos no livro sumiram.
- *Dá para voltar?* Sim, pelo "Desfazer" do histórico, se alguém perceber.
- *Por que é grave:* troca um dado certo por outro sem perguntar, e contraria a regra aprovada de manter o texto da publicação.
- *Proposta:* PR 1, já, na Beta: se há texto diferente, o papel "lugar de publicação" recusa e explica. PR 30, depois: ligação de verdade, ao lado do texto.

**AUTOR-3. Editora, gráfica e distribuidora não têm autoridade**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `instances.publisher` é um texto. Um `710` com o papel de editora (`$4 pbl`), que é como outras bibliotecas ligam a editora, entra como mais uma entidade da Obra, e o portal a chama de "Autores".
- *Efeito:* "Companhia das Letras", "Cia. das Letras" e "Companhia das Letras Ltda." são três editoras. Não dá para listar tudo de uma editora.
- *No Koha:* também não vem de fábrica: o modelo padrão dele não controla o `264 $b`. Aqui seria um ganho sobre o Koha.
- *Um detalhe técnico que muda o desenho:* o `264` **não tem** lugar para o número da autoridade (`$0`); conferi na tabela da LC. Então a ligação precisa sair em `710` com `$4 pbl` (editora), `prt` (gráfica) ou `dst` (distribuidora), e o lugar em `751` com `$4 pup`. A especificação de interação (§10) diz "`264 $a` com `$0`", e isso precisa ser corrigido.
- *Proposta:* PR 30.

**AUTOR-4. A tela não cria autoridade nem edita remissivas, relações, notas e dados biográficos**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-app/src/catalog.rs:309` (`AgentChange`): o que se muda é o nome, os termos de busca e os identificadores. [authorities.md](docs/specs/catalog/authorities.md), item 77, diz que as relações "são só para leitura aqui".
- *Efeito:* a biblioteca que quer escrever "Samuel Clemens, ver Mark Twain", ou "Literatura infantil, termo específico de Literatura", ou uma nota dizendo quando usar um assunto, precisa fazer em outro programa e importar.
- *No Koha:* faz tudo isso, no editor de autoridades por tipo.
- *Proposta:* PR 32 (criar, remissivas, notas, dados) e PR 33 (relações entre termos).

**AUTOR-5. Duas autoridades com registro próprio não se juntam**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-store/src/authority_merge.rs:126` (`MergeBothHaveRecords`) e `crates/elzevir-store/src/authority_unused.rs:112` (`delete_authorities`, que recusa com `AuthorityHasRecord`). As duas recusas estão na especificação, como "fora desta versão".
- *Efeito:* toda autoridade que vem do Koha tem registro próprio. Então, justamente depois da troca, as duplicadas que vieram de lá aparecem na lista e não podem ser juntadas nem apagadas.
- *Proposta:* PR 34. O registro da que sai fica guardado, para o "Desfazer".

**AUTOR-6. A autoridade de título uniforme não conversa com o Hub**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *O que acontece:* uma autoridade `130` ("Bíblia") entra como assunto do tipo título. O Hub "Bíblia" é outra coisa, sem ligação. Renomear uma não muda o outro, e a mesma obra tem dois nomes controlados.
- *Proposta:* PR 31, depois do PR 12, que decide o que é o nome de um Hub.

**AUTOR-7. Falta o tipo "jurisdição"**

- *Classe:* precisa de avaliação de um bibliotecário. *Gravidade:* baixa.
- *O que acontece:* "Brasil. Ministério da Educação" entra como entidade comum. O BIBFRAME tem a classe `Jurisdiction`, e a LC a usa quando o primeiro indicador do `110` é `1`. O MARC que sai está certo; perde-se a diferença no modelo.
- *Proposta:* PR 35, se o bibliotecário disser que a biblioteca usa essa diferença.

**AUTOR-8. O portal não tem uma página da autoridade**

- *Classe:* melhoria. *Gravidade:* baixa.
- *O que já existe:* o portal sugere "Você procurou X; veja Y" e, com a escolha `technical.cataloging.authority_hierarchy` ligada, mostra os termos mais amplos, mais específicos e relacionados acima do resultado. Os dados do autor aparecem no registro, com `opac.portal.author_information`. As duas começam desligadas, como no Koha.
- *O que falta:* uma página da autoridade, com as notas, as relações e os títulos dela, que o portal do Koha tem.
- *Proposta:* PR 36, depois das notas (PR 32).

**AUTOR-9. Não há exportação de autoridades em UNIMARC**

- *Classe:* melhoria. *Gravidade:* baixa. A importação lê UNIMARC. Exportar só interessa a quem manda autoridades para Portugal ou França. Não proponho PR; fica registrado.

---

### 2.5. Frente 3: exemplares

Esta é a frente mais madura. Comparei campo a campo com o `952` do Koha e com o que uma biblioteca faz no dia a dia.

#### O que você pediu para conferir

| Assunto | Situação |
|---|---|
| **Campos do cadastro** | Código de barras, número de tombo, chamada, unidade, unidade atual, localização, coleção, política de circulação, número do exemplar e preço, na grade. Mais 26 campos descritivos no formulário do exemplar. Faltam três (EXEM-1) |
| **Situações** | Completas: não emprestável, danificado, perdido e baixado, com nomes da biblioteca, data e regras de cobrança. "Restrito" não tem nomes (EXEM-5) |
| **Localização permanente e temporária** | A temporária existe em dois casos: a que passa pelo carrinho ou pelo processamento, por regra, na devolução; e a de disciplina, por período ([ADR 0039](docs/adr/0039-course-rules-as-an-overlay.md)). Falta a posta à mão (EXEM-2) |
| **Coleções** | Completas, criadas pela biblioteca, sem código fixo no programa |
| **Inventário e tombo** | Completos: tombo em sequência, contagem na estante, lista do que faltou |
| **Notas públicas e internas** | Separadas: pública, da equipe e de materiais que acompanham |
| **Edição em lote** | Completa: até 1.000 exemplares por vez, com conferência antes de gravar e resultado por exemplar |
| **Histórico** | Completo, com lixeira e restauração |
| **Compras, doações e periódicos** | Ligados: o exemplar sabe de que pedido, doação ou fascículo veio |

#### Os achados

**EXEM-1. Fonte de aquisição, endereço na internet e data do preço ficam para trás**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-app/src/marc_mapping/items.rs:53` (`item_of`), que não lê `952 $e`, `$u` e `$w`; `crates/elzevir-app/src/koha_left_behind/columns.rs`, que lista as colunas que "ficam lá".
- *O que acontece:* importei um exemplar com os três campos preenchidos e nenhum foi para o cadastro. Eles ficam só no registro original. O relatório da troca avisa que essas colunas não vêm.
- *Por que importa:* muitas bibliotecas escrevem "Doação de Fulano" ou o nome do fornecedor no `$e`. É a única notícia de onde o livro veio, para tudo o que é anterior aos módulos de compras e doações.
- *Um cuidado:* o texto do `$e` pode ter **nome de doador**, que é dado pessoal. O campo precisa nascer visível só para a equipe.
- *Ficam também no original:* `$j` (controle de estante), `$2` (tipo de classificação) e `$f`. Poucas bibliotecas usam; não proponho trazer.
- *Proposta:* PR 37.

**EXEM-2. Não há localização temporária posta à mão**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *O que acontece:* para levar 30 livros à "Exposição de outubro" ou ao "Conserto", a equipe troca a localização de cada um e precisa lembrar qual era a antiga para voltar.
- *No Koha:* há `permanent_location` e `location`, e a volta é manual ou pelo carrinho. Reservas de disciplina têm período.
- *O caminho já existe:* a ADR 0039 fez isso para disciplinas: o valor próprio fica guardado e o temporário vale só entre duas datas, sem tarefa que "desfaça" nada. Basta a mesma ideia para uso geral.
- *Proposta:* PR 38.

**EXEM-3. A linha "Identificador" do exemplar nunca salva**

- *Classe:* defeito. *Gravidade:* média. É o mesmo problema do BF-3, na tela do exemplar: não deixa escolher o tipo e recusa sem explicar. Serve a um número de patrimônio dado por outro órgão, por exemplo.
- *Proposta:* PR 4, junto.

**EXEM-4. Um preço escrito com "R$" ou com ponto de milhar some**

- *Classe:* defeito. *Gravidade:* baixa.
- *Onde:* `crates/elzevir-app/src/marc_mapping/items.rs:114` (`cents`).
- *O que acontece:* "45,90", "45.90" e "45,9" entram certo. "R$ 45,90" e "1.234,56" entram **vazios**, e nada avisa. O preço é o que a biblioteca cobra de quem perde o livro.
- *Proposta:* PR 3 (avisar quantos preços não foram entendidos) e PR 37 (entender os dois formatos).

**EXEM-5. "Restrito" é só sim ou não**

- *Classe:* lacuna confirmada. *Gravidade:* baixa.
- *Onde:* [item-batches.md](docs/specs/catalog/item-batches.md), item 15, diz: "ainda não tem nomes no Elzevir". As outras quatro situações têm.
- *Efeito:* não dá para distinguir "consulta com autorização" de "obra rara, só com luvas". Os números vindos do Koha entram, mas sem o nome.
- *Proposta:* PR 39.

**EXEM-6. O que se descreve no exemplar não sai no MARC**

- *Classe:* melhoria. *Gravidade:* baixa.
- *O que acontece:* encadernação, procedência e marcas de uso preenchidas no exemplar saem na exportação BIBFRAME (`crates/elzevir-app/src/rdf/items.rs:131`) e não no MARC. O MARC tem lugar: `541`, `561`, `563` e `583`, com `$5` dizendo de qual biblioteca é.
- *A quem interessa:* obras raras e acervos históricos.
- *Proposta:* PR 40.

**EXEM-7. Dois trechos da documentação estão desatualizados**

- *Classe:* melhoria. *Gravidade:* baixa.
- [gifts.md](docs/specs/acquisitions/gifts.md) diz que a troca do Koha "continua trazendo" o texto do `952 $e`, e ela não traz.
- [items.md](docs/specs/catalog/items.md), no fim da parte dos exemplares novos, diz que a localização permanente ainda está por fazer, e as regras de localização já foram feitas ([lost-items.md](docs/specs/circulation/lost-items.md), item 2b).
- *Proposta:* junto do PR 37.

**O que o Koha tem e eu não recomendo copiar:** o "visto pela última vez" que muda a cada empréstimo (aqui é a data da contagem do inventário, e o resto está no histórico), a coluna livre `more_subfields_xml` (é o MARC plano que você pediu para não copiar) e o "tipo de item" (aqui é a política de circulação, por decisão registrada).

---

### 2.6. Frente 4: frameworks catalográficos personalizados

#### Primeiro, a decisão que isto muda

Em 14/11/2026 você decidiu que o formulário mostra **sempre todos** os campos, sem perfil por tipo de material e sem seção recolhida ([ADR 0003](docs/adr/0003-complete-bibframe.md), decisão 5; [complete-bibframe.md](docs/specs/catalog/complete-bibframe.md), itens 24 e 25). A especificação de qualidade completa: uma regra "nunca esconde um campo nem impede de salvar" ([quality-rules.md](docs/specs/catalog/quality-rules.md), item 2). E o roteiro deixa de fora os "frameworks MARC editáveis" (doc 03, linhas 534 e 604).

Um framework esconde campos e cobra outros. Então ele **muda** a decisão 5 e o item 2, e isso só pode acontecer com o seu sim: é a [pergunta 1](#5-perguntas-de-decisão).

**A minha opinião:** vale a pena mudar, e o motivo da decisão antiga continua respeitado. Ela nasceu para que nenhuma propriedade oficial se perdesse. O que proponho mantém o banco, a exportação e o formulário "Completo" exatamente como estão, com "Mostrar todos os campos" sempre a um clique. O que ficou fora em doc 03 foi o framework **em MARC**, e este não é: ele fala de propriedades do BIBFRAME.

#### O que já existe, e serve de base

| Peça | O que faz | O que falta para ser framework |
|---|---|---|
| **Formulário** (`crates/elzevir-web/src/form_sections.rs`) | Desenha todos os campos em seções fixas, a partir da ontologia | A lista, a ordem e os nomes estão escritos no programa |
| **Valores padrão** (`crates/elzevir-app/src/record_defaults.rs`) | A biblioteca guarda um conjunto por tipo de conteúdo; cada valor aparece marcado até ser confirmado | Livro e tese são os dois "texto", então dividem o mesmo conjunto |
| **O que a biblioteca espera** (`crates/elzevir-domain/src/quality.rs`) | Marca o registro a que falta um campo, com lista e filtro | Uma regra só para todos: exigir "escala" marca todos os livros |
| **Registro mínimo do balcão** (`/equipe/circulacao/registro-minimo`) | Cadastro rápido para emprestar já | Campos fixos |
| **Só envia o que mudou** (e cada linha leva junto o que ela não mostra: `kept`, em `form_sections.rs:512`) | Um campo que a tela não desenha não é apagado | Nada: é a proteção de que os frameworks precisam |

#### O que você pediu, item por item

| Controle | No Koha | No Elzevir hoje | Achado |
|---|---|---|---|
| Quais campos aparecem | sim, por framework | sempre todos | FRAME-1 |
| Ordem e seção | aba e posição | fixas | FRAME-4 |
| Obrigatório, recomendado, opcional, oculto | obrigatório e "importante" | só o título é obrigatório; o resto é uma marca, igual para todos | FRAME-2 |
| Repetir | sim ou não por subcampo | conforme a ontologia | FRAME-1 |
| Valor padrão | por subcampo, com data e nome de quem cataloga | por tipo de conteúdo | FRAME-3 |
| Vocabulário ou autoridade | por subcampo, com código da instalação | fixos e oficiais | FRAME-1 |
| Nome e ajuda próprios | nome para a equipe e para o portal, e um link | não | FRAME-4 |
| Proteger dado escondido | **só em parte**, veja abaixo | sim | bom |
| Separar do modelo | não: o framework **é** o MARC | sim | bom |

#### A armadilha do Koha que não devemos copiar

No Koha, ao salvar, o registro é refeito só com o que estava no formulário (`TransformHtmlToMarc`, em `C4/Biblio.pm`). Um subcampo que o framework não descreve não vai para o formulário e, por isso, **some ao salvar**, a menos que a biblioteca configure regras de sobreposição. Vi isso no código dele; o oráculo pode confirmar. O Koha tem uma proteção boa, que recomendo copiar: um subcampo *oculto* que já tem dado aparece mesmo assim (`Koha/UI/Form/Builder/Biblio.pm`).

O Elzevir já nasce protegido, porque só envia o que a pessoa mudou. O que falta é **avisar** que existe dado fora da tela.

#### Os achados

**FRAME-1. Não existe framework**

- *Classe:* lacuna confirmada, por decisão registrada. *Gravidade:* alta.
- *Onde:* `crates/elzevir-web/src/form_sections.rs:50` (`Layout`) e `:403` (`lay_out`).
- *O que acontece:* uma obra nova com a primeira edição mostra 255 campos. Só a edição tem 139, em 13 seções; "Relações" tem 42 e "Descrição física" 29. São os mesmos para um romance, uma tese e um disco. O trabalho de interface já fez muito: a tela caiu de 22 alturas para menos de 6 ([editing.md](docs/specs/catalog/editing.md), item 64). O que falta é a biblioteca dizer o que usa.
- *Efeito:* catalogar é mais lento, e quem começa não sabe o que preencher.
- *Proposta:* PRs 14 a 20.

**FRAME-2. O que a biblioteca espera vale para todos os materiais**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-domain/src/quality.rs:110` (`offered`): a regra é uma propriedade, sem dizer para qual material. A própria especificação lembra que o Koha tem um conjunto por framework e aqui há um só (item 30).
- *Proposta:* PR 17: "obrigatório" e "recomendado" passam a ser do modelo, e a lista de incompletos continua a mesma.

**FRAME-3. Livro e tese dividem os mesmos valores padrão**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-app/src/record_defaults.rs`: a chave é o tipo de conteúdo oficial.
- *Proposta:* PR 18: o valor padrão passa a ser do modelo. Os conjuntos atuais viram a base dele, sem ninguém redigitar.

**FRAME-4. A biblioteca não muda a ordem, o nome nem a ajuda de um campo**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *O que acontece:* o nome vem do arquivo de idioma. "Dados da tese ou dissertação" não pode virar "Programa e orientador", nem ganhar a dica "copie da folha de rosto".
- *Proposta:* PRs 16 e 18.

**FRAME-5. O registro mínimo do balcão tem campos fixos**

- *Classe:* melhoria. *Gravidade:* baixa. Pede título, código de barras, autor, ISBN e política. Uma escola pode querer "série escolar"; outra, tirar o ISBN.
- *Proposta:* PR 20: ele passa a usar o modelo marcado como "rápido". Sem modelo, fica como está.

---

### 2.7. Frente 5: frameworks do cadastro de leitores

#### O que existe hoje

São dois mecanismos que não conversam:

| | Campos do programa | Campos extras da biblioteca |
|---|---|---|
| **Quais** | Dez: nome, nome social, CPF, identificador externo, nascimento, dois e-mails, telefone, endereço e nota da equipe (`FormField`, em `crates/elzevir-domain/src/patron_form.rs:9`) | Quantos a biblioteca criar, em `/equipe/leitores/campos` (tabela `patron_fields`) |
| **Obrigatório** | `patron_required_fields`, para todos | Por campo |
| **Oculto** | `patron_hidden_fields`, para todos | Só limitando a uma categoria |
| **Recolhido em "Mais campos"** | `patron_folded_fields`, para todos | Nunca |
| **Por categoria** | **não** | Uma categoria ou todas |
| **Ordem, grupo, dica, valor padrão** | **não** | **não**: sempre em ordem alfabética |
| **Formato** | CPF e e-mail são conferidos | Texto, data ou lista; sem outra regra |
| **Dado sensível** | **não** | **não** |
| **Campo escondido com valor** | O valor fica guardado | O valor é **apagado** (LEIT-1) |

O que está bom: a mesma definição vale no balcão, no portal e na planilha, e o servidor confere (no Koha só o navegador confere). O obrigatório já trata bem o cadastro antigo: na próxima edição a equipe é lembrada, e no portal o que já estava vazio não impede de mudar outra coisa ([patron-form.md](docs/specs/circulation/patron-form.md), itens 5 e 7).

#### Os achados

**LEIT-1. Editar um leitor pode apagar um campo extra sem avisar**

- *Classe:* defeito. *Gravidade:* **alta**. É o achado mais urgente do relatório.
- *Onde:* `crates/elzevir-store/src/patron_fields.rs:442` (`write_values`): apaga todos os valores do leitor e grava de volta só os que valem para a categoria dele. A regra está escrita na especificação ([patron-attributes.md](docs/specs/circulation/patron-attributes.md), item 11 e caso 5), e um teste a confirma.
- *Teste 1:* um leitor "Aluno" com "Curso: Letras" passou para "Comunidade". A tela perguntou da validade e dos avisos, e nada disse do curso. Voltando para "Aluno", o campo veio vazio.
- *Teste 2, o pior:* com o campo limitado a outra categoria, mudei **só o telefone** do leitor. A tela disse "Alteração salva." e o valor sumiu.
- *O histórico* diz só "Campos adicionais alterado". Não mostra o que havia, então não dá para refazer.
- *Quem será atingido:* a troca do Koha traz de propósito os valores de outra categoria, porque o Koha os guarda. A primeira edição de cada um desses leitores apaga o valor.
- *No Koha:* o campo some da tela, por JavaScript, mas o valor continua (lido em `members.js`; o oráculo confirma).
- *Dentro do próprio Elzevir há duas regras:* para os campos do programa, o que a tela não mostra é guardado; para os extras, é apagado. Proponho a primeira para os dois.
- *Proposta:* PR 2, na Beta. O valor fica guardado, a tela diz "este leitor tem 1 campo de outra categoria", e só um "Apagar" explícito apaga. A anonimização e a exportação da LGPD continuam pegando tudo.

**LEIT-2. As regras do cadastro valem para todas as categorias**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-domain/src/policy.rs:482`, `:484` e `:506` (as três escolhas) e `crates/elzevir-domain/src/patron_form.rs:131` (`PatronForm`).
- *O que acontece:* se a escola quer nascimento obrigatório para aluno, ele fica obrigatório para professor também. E o formulário de leitor novo mostra "Curso (só para Aluno)" a todos, com o aviso entre parênteses, porque a categoria ainda não foi escolhida.
- *Proposta:* PR 24.

**LEIT-3. Campos extras sem ordem, grupo, dica nem valor padrão**

- *Classe:* lacuna confirmada. *Gravidade:* média. "Responsável" sempre vem antes de "Turma", mesmo que a ficha de papel da escola siga outra ordem. No Koha há `class`, que agrupa. A especificação declara a ordem fora do escopo ([patron-form.md](docs/specs/circulation/patron-form.md), §5).
- *Proposta:* PR 23.

**LEIT-4. Não há regra de formato**

- *Classe:* lacuna confirmada. *Gravidade:* média. Um campo "Registro do aluno" aceita qualquer coisa: letras, espaços, um número a menos. O Koha também não tem, então aqui seria um ganho.
- *Proposta:* PR 25, com uma lista fechada de regras simples, sem código nem fórmula.

**LEIT-5. Não há como marcar um dado sensível**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *O que diz a lei:* a LGPD (Lei 13.709/2018, art. 5º, II) chama de sensível o dado sobre origem racial ou étnica, religião, opinião política, saúde, vida sexual, genética e biometria, e o art. 14 dá cuidado especial a crianças e adolescentes. Uma biblioteca pode querer registrar deficiência, para atender bem, ou raça e cor, para um relatório.
- *O que acontece hoje:* um campo extra "Deficiência" é um campo como outro: aparece inteiro para qualquer atendente que abra a ficha e pode ser marcado como pesquisável e impresso na carteirinha.
- *O que já está certo:* a anonimização apaga os campos extras e a exportação do leitor os inclui ([lgpd.md](docs/specs/circulation/lgpd.md)).
- *Proposta:* PR 26.

**LEIT-6. Um campo extra vale para uma categoria ou para todas**

- *Classe:* lacuna confirmada. *Gravidade:* baixa. "Setor" para professor e funcionário precisa de dois campos iguais.
- *Proposta:* PR 23.

**LEIT-7. O que o cadastro do Koha tem e não vem**

- *Classe:* lacuna confirmada. *Gravidade:* baixa.
- *Colunas:* sexo, pronomes, título, iniciais, outros nomes, fax, endereço e contato alternativos, os dois campos estatísticos (`sort1`, `sort2`), nota para o leitor (`opacnote`) e forma de contato preferida.
- *Opções dos campos extras:* editável e obrigatório no portal, mostrar no empréstimo, pesquisado por padrão, grupo e limite por unidade. O relatório da troca já conta quantos campos usavam cada uma ([patron-attributes.md](docs/specs/circulation/patron-attributes.md), item 18).
- *O que recomendo:* não criar colunas novas. Na troca, oferecer cada coluna **que tenha dado** como campo extra, e a biblioteca escolhe. `sort1` e `sort2` costumam guardar o que alimenta as estatísticas, então são os que mais podem fazer falta.
- *Proposta:* PR 27.

---
