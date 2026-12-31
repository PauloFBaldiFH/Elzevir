# Estudo de BIBFRAME 3.0, autoridades, exemplares e frameworks personalizáveis (Fase 1)

- **O que é:** um estudo e um plano. Nada foi alterado no programa, nas migrações, nas configurações nem nos dados. O único arquivo novo é este.
- **Situação:** esperando a aprovação do Paulo. Nenhum PR foi aberto.
- **Versão auditada:** `d98f7095` (main de 31/12/2026, 7h36). As linhas citadas são as dela. Depois entraram os PRs 2213 (empréstimos), 2214 (câmera) e 2215 (Biblioteca Fácil). Conferi: nenhum muda o que está aqui.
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

- **Antes da Beta, seis PRs pequenos**, sem migração: parar de apagar (itens 1 e 2), avisar ao importar e ao exportar (3 e 4), consertar as linhas que não salvam (5) e mostrar o papel das pessoas no portal (7).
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
| BF-1 | alta | lacuna confirmada | 78 campos MARC com destino oficial ficam só no original, e a importação não avisa | rodando | 3, 7, 8, 10, 41 a 46 |
| BF-2 | alta | defeito | O que se digita em mais de 200 campos não sai no MARC21, não aparece no portal e não é achado | rodando | 6, 9, 11 |
| BF-3 | alta | defeito | Duas linhas do formulário da Instância nunca salvam | rodando | 4 |
| AUTOR-1 | alta | lacuna confirmada | Autoridade só se liga à Obra | rodando | 28, 29, 31 |
| FRAME-1 | alta | lacuna confirmada | Não existe framework: um formulário só para tudo | rodando | 14 a 20 |
| BF-4 | média | defeito | O portal chama todas as pessoas de "Autores" | rodando | 5 |
| BF-5 | média | lacuna confirmada | A nota de tese não entra no modelo nem volta para o MARC | rodando | 8 |
| BF-6 | média | lacuna confirmada | Mapas, partituras, filmes, discos, periódicos, eletrônicos e raros perdem na tela o que os define | rodando | 41 a 45 |
| BF-7 | média | defeito | Obras diferentes com o mesmo começo de título uniforme caem no mesmo Hub | rodando | 12 |
| BF-17 | média | lacuna confirmada | Uma Obra não sai de um Hub, nem entra em outro que já existe | leitura | 12 |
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
| BF-10 | baixa | defeito | Um artigo criado aqui sai no MARC marcado como livro inteiro | rodando | 6 |
| BF-11 | baixa | defeito | Uma série ligada aqui sai no campo `440`, desativado em 2008 | rodando | 6, 13 |
| BF-12 | baixa | defeito | A nota `581` volta como `544` | rodando | 6 |
| BF-13 | baixa | melhoria | Quatro termos de música em desuso aparecem ao lado dos novos, sem marca | leitura | 47 |
| BF-14 | baixa | precisa de avaliação de um bibliotecário | O registro criado aqui sai com a pontuação ISBD pela metade | rodando | 6, 13 |
| BF-15 | baixa | precisa de avaliação de um bibliotecário | Os 455 nomes em português do BIBFRAME esperam revisão; gênero e forma aparecem em inglês | leitura | 47 |
| BF-16 | baixa | melhoria | Documentos ainda dizem "2.0", e nada avisa quando a LC publica versão nova | leitura | 47 |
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

São 45 achados: 11 defeitos, 22 lacunas confirmadas, 7 melhorias e 5 pontos para um bibliotecário. Sete são de gravidade alta, 21 média e 17 baixa. A [parte 4.2](#42-etapa-1-obrigatória-para-a-beta) diz quais deles prendem a Beta, pela escala P0 a P3 do projeto.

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
| **Obra rara** | impressão digital tipográfica (`026`), bibliografias que a citam (`510`), procedência (`541`), encadernação (`563`), lugar controlado (`752`; o `751` nem a LC converte) | `Fingerprint`; nota de referência; `immediateAcquisition` do Exemplar; nota de encadernação; `place` |

Um livro comum e bem preenchido vai e volta quase inteiro. Quem perde são os outros materiais.

#### Os achados

**BF-1. 78 campos MARC com destino oficial ficam só no original, e a importação não avisa**

- *Classe:* lacuna confirmada (os campos) com um defeito dentro (o silêncio). *Gravidade:* alta.
- *Onde:* `crates/elzevir-app/src/marc_mapping/` (o mapa); `crates/elzevir-app/src/import/mod.rs:195` (`ImportReport`, que não tem lugar para "campos não usados").
- *O que acontece:* o Elzevir lê 105 campos MARC. Cruzei os outros com a tabela oficial de conversão da LC: 78 têm destino no BIBFRAME 3.0 (o [apêndice A](#apêndice-a-campos-marc-que-o-elzevir-não-lê-e-o-destino-oficial-de-cada-um) lista um por um) e 66 nem a LC converte. A importação responde só "9 registros lidos, 9 guardados". A importação de autoridades já avisa "campos com informação sem projeção"; a de registros não. O relatório da troca do Koha também não diz.
- *Efeito:* quem troca o Koha pelo Elzevir descobre depois, quando alguém procura um ator ou uma tese e não acha.
- *Proposta:* PR 3 (avisar); depois PRs 7, 8 e 41 a 46 (trazer os campos) e PR 10 (preencher o que já foi importado).

**BF-2. O que se digita em mais de 200 campos não chega a lugar nenhum fora da ficha**

- *Classe:* defeito. *Gravidade:* alta.
- *Onde:* exportação em `crates/elzevir-app/src/marc_mapping/export/`; portal em `crates/elzevir-web/src/opac.rs:1365` (`record_body`), que monta uma lista curta e fixa; busca em `crates/elzevir-search/`.
- *O que acontece:* é o inventário acima. Das 172 relações entre obras, 30 saem no MARC; dos 43 tipos de nota, 22. O resto fica no banco e na exportação BIBFRAME.
- *O único aviso que existe* é uma dica fixa no botão do UNIMARC, com quatro coisas que não cabem nele. Ela termina com "Para guardar tudo, use MARC21", e o teste acima mostra que não é assim.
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
- *O cuidado:* a LC inclui também o idioma (`$l`), a versão (`$s`) e a data (`$f`), o que separaria a tradução do original. No Elzevir, o Hub existe justamente para juntar os dois ([ADR 0002](docs/adr/0002-hub-relationships-and-category.md)). Recomendo a regra da LC **sem** esses três. Isso é o que o bibliotecário precisa confirmar.
- *Proposta:* PR 12.

**BF-17. Uma Obra não sai de um Hub, nem entra em outro que já existe**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* nenhum comando faz isso. A Obra só ganha Hub ao nascer (`crates/elzevir-store/src/catalog.rs:398`, `titled_hub`) ou quando alguém cria outra versão dela (`crates/elzevir-store/src/expression.rs:90`, `join_new_hub`). Duas especificações deixam isso fora do escopo: [moving.md](docs/specs/catalog/moving.md), §6, e [record-creation.md](docs/specs/catalog/record-creation.md), item 28.
- *O que acontece:* dá para juntar dois Hubs, mas não para separar. As duas sonatas do BF-7 continuam juntas mesmo depois que alguém percebe. Importar o registro de novo também não resolve, porque o Hub fica como estava (`replace_description`, em `crates/elzevir-store/src/matching.rs:614`).
- *Como contornar hoje:* criar outra Obra, fora do Hub, e levar a edição para ela com "Mover para…", digitando de novo os autores e os assuntos.
- *Proposta:* PR 12. Esta parte não depende do bibliotecário e pode vir antes, sozinha.

**BF-8. Quatro diferenças entre o mapa do Elzevir e o mapa oficial de 2026**

- *Classe:* precisa de avaliação de um bibliotecário. *Gravidade:* média.

| Campo | No Elzevir | Na tabela da LC (3.x) | O que recomendo |
|---|---|---|---|
| `655`, gênero e forma | assunto do tipo "gênero" (`SubjectKind::GenreForm`), e sai como assunto no BIBFRAME (`crates/elzevir-app/src/rdf/record.rs:122`) | `genreForm` da Obra; só vira assunto quando tem subdivisão | Seguir a LC na exportação BIBFRAME já; no banco, só se o bibliotecário achar que confunde |
| `505`, sumário | nota da Instância | `tableOfContents` da Obra | Manter na Instância: o sumário muda de edição para edição |
| `022`, ISSN | identificador da Instância | identificador da Obra | Manter; o módulo de periódicos usa o ISSN da Instância |
| `700` com `$t`, obra dentro da coletânea | a pessoa entra como mais um autor, e o título some da tela | Hub relacionado, sem virar autor | Seguir a LC: é o que faz "Quincas Borba" ser achado dentro de uma coletânea |

- *Proposta:* PR 12 (a obra dentro da coletânea) e PR 13 (o gênero no BIBFRAME). O sumário e o ISSN ficam como estão.

**BF-9. Cada registro vira uma Obra nova**

- *Classe:* precisa de avaliação de um bibliotecário. *Gravidade:* média.
- *Onde:* `crates/elzevir-store/src/catalog.rs:557` (`add_work`), chamada para cada registro que entra.
- *O que acontece:* importei a 2ª e a 3ª edição do mesmo livro, com a mesma tradução. Viraram duas Obras, juntas só pelo Hub. Sem título uniforme, nem isso. O modelo permite uma Obra com várias edições, e existem as ferramentas para juntar ([record-merge.md](docs/specs/catalog/record-merge.md) e [moving.md](docs/specs/catalog/moving.md)), mas é trabalho à mão.
- *Por que não proponho PR:* é também o que a conversão da LC faz, um registro para uma Obra, e juntar sozinho erra. O caminho seguro é **sugerir** ("esta edição parece ser da mesma Obra") e a pessoa confirmar. Fica como ideia para depois da resposta do bibliotecário.

**BF-10 a BF-12. Três voltas ao MARC que saem trocadas**

- *Classe:* defeito. *Gravidade:* baixa. Só atingem registros criados aqui ou alterados nesse ponto; o importado e não mexido sai como entrou.
- **BF-10:** um artigo sai com o código de livro inteiro (`m`) no líder, mesmo com o `773` que diz de qual revista ele é. O certo é `a`, parte de livro ou de revista. Onde: `crates/elzevir-app/src/marc_mapping/export/mod.rs:170` (`set_leader_type`).
- **BF-11:** a série **ligada**, a que o sistema controla, sai no `440`, que a LC desativou em 2008; o certo é `490` com `830`. O texto da série digitado na edição já sai no `490`. Onde: `crates/elzevir-app/src/marc_mapping/export/relations.rs:57`. A especificação [series.md](docs/specs/catalog/series.md) registra a escolha, por isso o bibliotecário confirma antes.
- **BF-12:** a nota `581` (publicações sobre o material) volta como `544` (outros arquivos). A LC também dá aos dois o mesmo tipo de nota, então falta guardar de qual ela veio. Onde: `crates/elzevir-app/src/marc_mapping/notes.rs:85` e `export/notes.rs:76`.
- *Proposta:* PR 6 conserta o BF-10 e o BF-12, que não têm dúvida. O BF-11 fica registrado como desvio no PR 6 e muda no PR 13.

**BF-13 a BF-16. Acertos menores**

- **BF-13 (melhoria):** a versão 3.0 pôs em desuso `musicKey`, `musicOpusNumber`, `musicSerialNumber` e `musicThematicNumber`. O formulário mostra "Tonalidade" (a velha) e "Tonalidade e modo" (a nova) lado a lado, sem dizer qual usar. A própria tabela da LC ainda usa a velha no título uniforme, então o certo é marcar "em desuso", e não esconder. Onde: `crates/elzevir-data/src/bibframe.rs:54` (`Property`), que não tem lugar para essa marca.
- **BF-14 (bibliotecário):** no registro criado aqui, o título e a publicação saem com a pontuação ISBD (`:`, `/`, `;`), e a descrição física, a série e a publicação da gráfica saem sem, enquanto o líder diz que tem. Onde: `crates/elzevir-app/src/marc_mapping/export/mod.rs:498` (`with_publication_punctuation`) pontua a publicação, e `:217` (`write_titles`) grava a `300` e a `490` como foram digitadas.
- **BF-15 (bibliotecário):** os 455 nomes em português das classes e propriedades e cerca de 1.900 nomes das listas estão em `tools/i18n/*-pending.txt`, à espera de revisão. E os termos de gênero e forma aparecem em inglês no portal ("Academic theses"); isso é [decisão registrada](docs/specs/catalog/complete-bibframe.md) (item 27d), que eu não reabro, só aponto o efeito para o leitor.
- **BF-16 (melhoria):** `CLAUDE.md`, a decisão 4 do doc 04 e a visão de arquitetura ainda dizem "BIBFRAME 2.0", enquanto a ADR 0003 fixa a 3.0.1. O `reference/bibframe/README.md` é citado e não existe. E nenhum teste avisa quando a LC publica versão nova.
- *Proposta:* PR 47. A pontuação (BF-14) fica registrada como desvio no PR 6 e muda no PR 13.

#### Onde o modelo confunde Hub, Obra, Instância e Exemplar

| Ponto | O que acontece | Achado |
|---|---|---|
| Hub | Junta obras diferentes, porque lê só o começo do título, e depois não deixa separar | BF-7, BF-17 |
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
- *Onde:* `crates/elzevir-app/src/marc_mapping/authority.rs:13` (`HEADING_TAGS`, que lê a autoridade `130`) e `crates/elzevir-store/src/catalog.rs:398` (`titled_hub`, que cria o Hub). Um não conhece o outro.
- *O que acontece:* uma autoridade `130` ("Bíblia") entra como assunto do tipo título. O Hub "Bíblia" é outra coisa, sem ligação. Renomear uma não muda o outro, e a mesma obra tem dois nomes controlados.
- *Proposta:* PR 31, depois do PR 12, que decide o que é o nome de um Hub.

**AUTOR-7. Falta o tipo "jurisdição"**

- *Classe:* precisa de avaliação de um bibliotecário. *Gravidade:* baixa.
- *Onde:* `crates/elzevir-domain/src/catalog.rs:91` (`AgentKind`: pessoa, entidade, evento e família).
- *O que acontece:* "Brasil. Ministério da Educação" entra como entidade comum. O BIBFRAME tem a classe `Jurisdiction`, e a LC a usa quando o primeiro indicador do `110` é `1`. O MARC que sai está certo; perde-se a diferença no modelo.
- *Proposta:* PR 35, se o bibliotecário disser que a biblioteca usa essa diferença.

**AUTOR-8. O portal não tem uma página da autoridade**

- *Classe:* melhoria. *Gravidade:* baixa.
- *Onde:* `crates/elzevir-web/src/see_references.rs:74` (`above`), que põe as sugestões acima do resultado da busca.
- *O que já existe:* o portal sugere "Você procurou X; veja Y" e, com a escolha `technical.cataloging.authority_hierarchy` ligada, mostra os termos mais amplos, mais específicos e relacionados acima do resultado. Os dados do autor aparecem no registro, com `opac.portal.author_information`. As duas começam desligadas, como no Koha.
- *O que falta:* uma página da autoridade, com as notas, as relações e os títulos dela, que o portal do Koha tem.
- *Proposta:* PR 36, depois das notas (PR 32).

**AUTOR-9. Não há exportação de autoridades em UNIMARC**

- *Classe:* melhoria. *Gravidade:* baixa.
- *Onde:* `crates/elzevir-app/src/authority_export.rs:234` (`export_authorities`).
- A importação lê UNIMARC. Exportar só interessa a quem manda autoridades para Portugal ou França. Não proponho PR; fica registrado.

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
- *Onde:* `crates/elzevir-domain/src/course_rule.rs:184` (`in_force`): o único lugar temporário com datas, e só para disciplinas.
- *O que acontece:* para levar 30 livros à "Exposição de outubro" ou ao "Conserto", a equipe troca a localização de cada um e precisa lembrar qual era a antiga para voltar.
- *No Koha:* há `permanent_location` e `location`, e a volta é manual ou pelo carrinho. Reservas de disciplina têm período.
- *O caminho já existe:* a ADR 0039 fez isso para disciplinas: o valor próprio fica guardado e o temporário vale só entre duas datas, sem tarefa que "desfaça" nada. Basta a mesma ideia para uso geral.
- *Proposta:* PR 38.

**EXEM-3. A linha "Identificador" do exemplar nunca salva**

- *Classe:* defeito. *Gravidade:* média.
- *Onde:* `crates/elzevir-app/src/statement_rows.rs:244` (`new_class`).
- *O que acontece:* é o mesmo problema do BF-3, na tela do exemplar: não deixa escolher o tipo e recusa sem explicar. Serve a um número de patrimônio dado por outro órgão, por exemplo.
- *Proposta:* PR 4, junto.

**EXEM-4. Um preço escrito com "R$" ou com ponto de milhar some**

- *Classe:* defeito. *Gravidade:* baixa.
- *Onde:* `crates/elzevir-app/src/marc_mapping/items.rs:114` (`cents`).
- *O que acontece:* "45,90", "45.90" e "45,9" entram certo. "R$ 45,90" e "1.234,56" entram **vazios**, e nada avisa. O preço é o que a biblioteca cobra de quem perde o livro.
- *Proposta:* PR 3 (avisar quantos preços não foram entendidos) e PR 37 (entender os dois formatos).

**EXEM-5. "Restrito" é só sim ou não**

- *Classe:* lacuna confirmada. *Gravidade:* baixa.
- *Onde:* `crates/elzevir-app/src/item_status.rs:18` (`StatusKind`: perdido, danificado, baixado e não emprestável). A especificação [item-batches.md](docs/specs/catalog/item-batches.md), item 15, diz: "ainda não tem nomes no Elzevir". As outras quatro situações têm.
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
- *Onde:* `crates/elzevir-app/src/record_defaults.rs:31` (`RecordDefaults`): a chave é o tipo de conteúdo oficial.
- *Proposta:* PR 18: o valor padrão passa a ser do modelo. Os conjuntos atuais viram a base dele, sem ninguém redigitar.

**FRAME-4. A biblioteca não muda a ordem, o nome nem a ajuda de um campo**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-web/src/form_sections.rs:66` (`WORK`) e `:101` (`INSTANCE`), com as seções, a ordem e os nomes fixos.
- *O que acontece:* o nome vem do arquivo de idioma. "Dados da tese ou dissertação" não pode virar "Programa e orientador", nem ganhar a dica "copie da folha de rosto".
- *Proposta:* PRs 16 e 18.

**FRAME-5. O registro mínimo do balcão tem campos fixos**

- *Classe:* melhoria. *Gravidade:* baixa.
- *Onde:* `crates/elzevir-app/src/desk_record.rs:27` (`DeskRecord`).
- *O que acontece:* pede título, código de barras, autor, ISBN e política. Uma escola pode querer "série escolar"; outra, tirar o ISBN.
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

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-store/src/patron_fields.rs:311` (`fields`), que devolve os campos em ordem de nome.
- *O que acontece:* "Responsável" sempre vem antes de "Turma", mesmo que a ficha de papel da escola siga outra ordem. No Koha há `class`, que agrupa. A especificação declara a ordem fora do escopo ([patron-form.md](docs/specs/circulation/patron-form.md), §5).
- *Proposta:* PR 23.

**LEIT-4. Não há regra de formato**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-app/src/patron_fields.rs:20` (`FieldKind`: texto, data ou lista).
- *O que acontece:* um campo "Telefone do responsável" aceita qualquer coisa: letras, ou um número a menos. O Koha também não tem, então aqui seria um ganho.
- *Proposta:* PR 25, com uma lista fechada de regras simples, sem código nem fórmula.

**LEIT-5. Não há como marcar um dado sensível**

- *Classe:* lacuna confirmada. *Gravidade:* média.
- *Onde:* `crates/elzevir-app/src/patron_fields.rs:55` (`PatronFieldSpec`), que não tem essa marca.
- *O que diz a lei:* a LGPD (Lei 13.709/2018, art. 5º, II) chama de sensível o dado sobre origem racial ou étnica, religião, opinião política, saúde, vida sexual, genética e biometria, e o art. 14 dá cuidado especial a crianças e adolescentes. Uma biblioteca pode querer registrar deficiência, para atender bem, ou raça e cor, para um relatório.
- *O que acontece hoje:* um campo extra "Deficiência" é um campo como outro: aparece inteiro para qualquer atendente que abra a ficha e pode ser marcado como pesquisável e impresso na carteirinha.
- *O que já está certo:* a anonimização apaga os campos extras e a exportação do leitor os inclui ([lgpd.md](docs/specs/circulation/lgpd.md)).
- *Proposta:* PR 26.

**LEIT-6. Um campo extra vale para uma categoria ou para todas**

- *Classe:* lacuna confirmada. *Gravidade:* baixa.
- *Onde:* `crates/elzevir-app/src/patron_fields.rs:55` (`PatronFieldSpec`, no `category`: uma ou nenhuma).
- *O que acontece:* "Setor" para professor e funcionário precisa de dois campos iguais.
- *Proposta:* PR 23.

**LEIT-7. O que o cadastro do Koha tem e não vem**

- *Classe:* lacuna confirmada. *Gravidade:* baixa.
- *Onde:* `crates/elzevir-app/src/koha_left_behind/columns.rs:22` (`COLUMNS`), a lista do que fica para trás.
- *Colunas:* sexo, pronomes, título, iniciais, outros nomes, fax, endereço e contato alternativos, os dois campos estatísticos (`sort1`, `sort2`), nota para o leitor (`opacnote`) e forma de contato preferida.
- *Opções dos campos extras:* editável e obrigatório no portal, mostrar no empréstimo, pesquisado por padrão, grupo e limite por unidade. O relatório da troca já conta quantos campos usavam cada uma ([patron-attributes.md](docs/specs/circulation/patron-attributes.md), item 18).
- *O que recomendo:* não criar colunas novas. Na troca, oferecer cada coluna **que tenha dado** como campo extra, e a biblioteca escolhe. `sort1` e `sort2` costumam guardar o que alimenta as estatísticas, então são os que mais podem fazer falta.
- *Proposta:* PR 27.

---

### 2.8. Frente 6: comparação com o Koha e o que o oráculo pode provar

O "oráculo" é o Koha de teste do projeto: a gente repete a mesma ação nos dois sistemas e compara. Nada disto rodou nesta fase. O que está abaixo sobre o Koha foi lido no código dele.

#### Os quatro assuntos, lado a lado

| Assunto | Koha 26.05.06 | Elzevir hoje | Elzevir com este plano |
|---|---|---|---|
| **Framework do catálogo** | Uma tabela por framework, com cada subcampo MARC: aba, ordem, oculto, obrigatório, padrão, valor autorizado, tipo de autoridade | Um formulário para tudo | Um modelo por material, sobre propriedades do BIBFRAME |
| Dado fora do framework | Some ao salvar | Fica, sem aviso | Fica, **com aviso** |
| Campo obrigatório | Conferido na tela | Só o título | Conferido na tela e no servidor; não prende registro antigo |
| Trocar de framework | Refaz o formulário; o que não cabe se perde | Não se aplica | Só muda o que aparece |
| **Autoridade na edição** | Não há diferença entre obra e edição | Só na Obra | Obra, edição, Hub e publicação |
| Editor de autoridades | Completo, em MARC, com framework próprio | Nome, termos de busca e identificadores | Também remissivas, relações, notas e dados |
| **Exemplar** | `952` com 35 subcampos, alguns só de contagem | 21 deles, mais 26 campos do BIBFRAME | Mais fonte, endereço, data do preço e lugar temporário |
| Localização temporária | Carrinho, processamento e disciplina | As mesmas | E a posta à mão, com data para acabar |
| **Campo extra de leitor** | Por categoria, com grupo, e alguns ajustes do portal | Por categoria, sem grupo | Várias categorias, grupo, ordem, dica, padrão, formato e sensível |
| Valor de outra categoria | Fica guardado, escondido | É apagado | Fica guardado, com aviso |
| Obrigatório e oculto por categoria | Não: preferências gerais | Não | Sim |

Em três pontos o plano fica **igual** ao Koha (valor de outra categoria, editor de autoridades, fonte do exemplar). Nos outros ele vai além, de propósito.

#### O que o oráculo deve provar, e em qual PR

| # | Cenário | O que se compara | PR |
|---|---|---|---|
| O1 | Leitor com campo extra de outra categoria: mudar só o telefone; depois mudar a categoria e voltar | O valor continua nos dois | 2 |
| O2 | Exemplar com `$e`, `$u` e `$w`: importar, editar a chamada e exportar | Os três voltam iguais | 3, 37 |
| O3 | Preços "45,90", "R$ 45,90" e "1.234,56" no `952 $g` | Que número cada um guarda | 3, 37 |
| O4 | Registro com `502`, `508` e `511` criado aqui, importado no Koha | Os campos chegam inteiros e aparecem na ficha dele | 7, 8 |
| O5 | Artigo criado aqui, com `773` | O Koha o reconhece como parte de outro título | 6 |
| O6 | Série criada aqui, no `440` (hoje) e no `490` com `830` (depois) | Com qual dos dois a busca por série do Koha acha o registro | 6, 13 |
| O7 | Framework sem um subcampo que o registro tem: abrir e salvar | O Koha perde; aqui fica. **Desvio de propósito** | 16 |
| O8 | Subcampo oculto com dado | O Koha mostra mesmo assim; aqui há o aviso | 16 |
| O9 | Obrigatório vazio, enviado sem passar pela tela | Se o servidor do Koha recusa | 17 |
| O10 | Valor padrão em registro novo, duplicado e importado | Quando cada um preenche | 18 |
| O11 | `710 $4 pbl` e `751 $4 pup` saídos daqui | O Koha importa e liga à autoridade | 30 |
| O12 | Juntar duas autoridades que têm registro, com `4XX` nas duas | O que sobra de cada uma e o que a busca acha | 34 |
| O13 | Localização trocada à mão e a permanente | Qual das duas cada tela mostra | 38 |
| O14 | Registro criado aqui com campos que ainda não voltam ao MARC, importado no Koha | O que chega e o que falta, para o desvio dizer a verdade | 6 |

**Três cuidados.** O oráculo precisa estar ligado na hora de cada um; se não estiver, o PR para e eu aviso, como manda o `CLAUDE.md`. Os cenários usam só registros e leitores inventados, desfeitos no fim. E tudo acontece no Koha de teste, nunca no de produção.

**O que não vale levar ao oráculo:** desenho de tela, nomes em português, o modelo Hub, Obra e Instância, e os perfis por categoria. O Koha não tem com o que comparar.

#### O que registrar como desvio de propósito

O arquivo [known-deviations.md](docs/known-deviations.md) tem duas listas: a das áreas de paridade obrigatória (com número `DEV`) e a tabela "Fora das áreas de paridade".

| Diferença | Onde registrar | PR |
|---|---|---|
| Salvar nunca apaga um campo que o modelo não mostra | Tabela "fora das áreas" | 16 |
| O modelo de cadastro fala de propriedades do BIBFRAME, e não de campos MARC | Tabela "fora das áreas" | 15 |
| O obrigatório vale no servidor e não prende um registro antigo que já estava sem o campo | Tabela "fora das áreas" | 17 |
| A editora, a gráfica e o lugar ligados à autoridade saem em `710` e `751` | `DEV` da área `marc` | 30 |
| Quem contribuiu só com a edição sai no `700` do registro dela e de nenhum outro | `DEV` da área `marc`, se a saída mudar | 29 |
| O que o BIBFRAME guarda e ainda não tem volta no MARC fica de fora do arquivo, com aviso | `DEV` da área `marc`, com o seu sim. A lista diminui a cada PR | 6 |
| Uma série criada aqui sai no `440` | `DEV` da área `marc`, com o seu sim. Acaba no PR 13, se o bibliotecário aprovar o `490` com `830` | 6 |
| A descrição física e a série criadas aqui saem sem a pontuação ISBD | `DEV` da área `marc`, com o seu sim. Acaba no PR 13 | 6 |
| O preço com "R$" ou ponto de milhar é entendido | `DEV` da área `marc`, como o DEV-0089, se o Koha ler outro número | 37 |

O achado LEIT-1 é o contrário: hoje existe uma diferença **não registrada** entre o Elzevir e o Koha, e o PR 2 a desfaz.

---

## 3. Proposta de arquitetura

### 3.1. Cinco regras que valem para tudo

1. **Nada se apaga em silêncio.** O que a tela não mostra fica guardado, e a tela diz que existe.
2. **Tela não muda modelo.** Um modelo de cadastro decide o que se vê e o que se cobra. O banco e as exportações nem sabem que ele existe.
3. **O texto do livro fica.** A ligação com uma autoridade é um dado a mais, ao lado.
4. **Tabela nova só para o que se procura ou se conta.** O resto já cabe na tabela `statements`, que guarda qualquer propriedade do BIBFRAME.
5. **Toda migração só acrescenta.** Nenhuma apaga coluna nem reescreve dado de catálogo. Por isso desfazer um PR é seguro: a tabela nova fica parada, sem uso.

### 3.2. BIBFRAME 3.0

#### O mapa e o registro de cobertura

A versão da ontologia fica como está. O que se atualiza é o **mapa** entre MARC e BIBFRAME, com as tabelas de conversão da LC (série 3.x, de 12/2025 a 10/2026) como referência oficial.

Junto nasce um arquivo só, `data/elzevir/marc-coverage.json`, com uma linha para cada campo e subcampo MARC:

| Campo | O que é | Situação | Vai para |
|---|---|---|---|
| `245 $a` | Título | lido | `title` da Instância |
| `502 $b` | Grau da tese | só no original, até o PR 8 | `dissertation` / `degree` da Obra |
| `853` | Numeração prevista | a LC não converte | módulo de periódicos |

Quem usa: o resultado da importação, a linha de comando, o relatório da troca do Koha e o aviso ao exportar. Um teste importa um registro com cada campo e confere se a linha diz a verdade, para o arquivo nunca envelhecer.

O aviso da importação ficaria assim:

```text
120 registros lidos, 120 guardados.
O que ficou só no registro original (nada se perdeu):
  502  Nota de tese ................ 18 registros
  511  Elenco ou intérpretes ........ 7 registros
  Preço que não entendi ............. 3 exemplares   [ver quais]
```

#### Onde cada dado novo passa a morar

| Dado | Onde fica | Tabela nova? |
|---|---|---|
| Tese, duração, escala, elenco, prêmio, sistema, tom, números de disco e de editora | `statements`, na propriedade oficial | não |
| Segundo resumo, segunda série, segunda edição | o primeiro continua na coluna; os outros em `statements` | não |
| Obra dentro da coletânea (`700 $t`) | relação com um Hub, que já existe | não |
| De onde a nota veio (`581` ou `544`) | um detalhe na própria nota | não |

#### Reler os registros já importados

Quem já importou tem os dados no original (`source_records`). O PR 10 relê cada um e **só acrescenta** o que faltava. Já existe precedente no código (`crates/elzevir-store/src/schema_backfills.rs:382`).

- Antes de gravar, mostra um relatório: quantos registros ganham o quê.
- Se alguém já preencheu o campo à mão, não mexe.
- Cada valor acrescentado fica anotado com o número da releitura (tabela `source_rereads`), para poder desfazer tudo de uma vez.
- **A prova principal:** exportar em MARC antes e depois tem de dar o mesmo arquivo, byte por byte.

#### O nome do Hub

A chave do Hub (`hubs.title_key`, que já existe) passa a juntar todas as partes do título que dizem **qual obra é** (número, parte, tom, instrumentos), e deixa de fora as que dizem **qual versão é** (idioma, versão, data, meio). Os Hubs que hoje juntam obras diferentes aparecem numa lista de conferência, e a pessoa separa, com um comando que hoje não existe: tirar a Obra do Hub ou levá-la para outro (BF-17). Nada é separado sozinho.

### 3.3. Autoridades na edição, no Hub e na publicação

#### No banco

Três tabelas, cada uma no seu PR, com o mesmo desenho das que já existem:

```sql
-- PR 28: quem trabalhou só nesta edição
CREATE TABLE instance_contributions (
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    agent_id    INTEGER NOT NULL REFERENCES agents (id),
    role        INTEGER REFERENCES terms (id),
    role_term   TEXT,
    PRIMARY KEY (instance_id, position)
) STRICT, WITHOUT ROWID;

-- PR 30: a editora, a gráfica ou o lugar, ao lado do texto da publicação
CREATE TABLE publication_links (
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    activity    INTEGER NOT NULL CHECK (activity BETWEEN 1 AND 4), -- publicou, produziu, distribuiu, imprimiu
    agent_id    INTEGER REFERENCES agents (id),
    place_id    INTEGER REFERENCES subjects (id),
    CHECK ((agent_id IS NULL) <> (place_id IS NULL)),               -- um ou outro, nunca os dois
    PRIMARY KEY (instance_id, position)
) STRICT, WITHOUT ROWID;

-- PR 31: hub_contributions, igual a contributions, presa a hub_id
```

As colunas `instances.place` e `instances.publisher` **não mudam**: guardam o que está escrito no livro.

#### O ponto de maior risco, e como fechar

Mais de 60 arquivos do banco leem hoje `contributions` e `work_subjects`: renomear, juntar, desfazer, desligar, listar as sem uso, apagar, exportar, buscar. Se um deles esquecer a tabela nova, uma autoridade ligada só a uma edição vai parecer "sem uso" e pode ser apagada.

A solução é uma regra num lugar só: uma visão `authority_uses`, que junta todas as ligações, e todos perguntam a ela. O mesmo PR que cria a tabela troca as perguntas, e um teste liga uma autoridade **só** a uma edição e passa por todas as operações.

#### Como sai no MARC

| Ligação | Campo | Papel |
|---|---|---|
| Ilustrador ou prefaciador da edição | `700`, só no registro daquela edição | `$4 ill`, `$4 aui` |
| Editora | `710` | `$4 pbl` |
| Gráfica | `710` | `$4 prt` |
| Distribuidora | `710` | `$4 dst` |
| Lugar de publicação | `751` | `$4 pup`, com o número da autoridade em `$0` |

O `264` continua com o texto do livro. Ao **importar**, quase nada muda: o nome vai para a Obra, como a LC faz, porque o MARC não diz se é só da edição, e quem cataloga o move para "só desta edição". A exceção são os papéis de editora, gráfica e distribuidora, que vão direto para a publicação e deixam de aparecer como autores.

#### O editor de autoridades

As tabelas de remissivas, relações, fontes e dados biográficos **já existem** (`authority_variants`, `authority_relations`, `authority_sources`, `authority_facts`); faltam a tela e o comando. Só as notas pedem tabela nova:

```sql
-- PR 32
CREATE TABLE authority_notes (
    node_id  INTEGER NOT NULL REFERENCES authority_nodes (id),
    position INTEGER NOT NULL,
    kind     INTEGER NOT NULL,  -- uso interno (667), histórico (678), nota pública (680)
    text     TEXT NOT NULL CHECK (length(text) BETWEEN 1 AND 6000),
    PRIMARY KEY (node_id, position)
) STRICT;
```

Uma autoridade criada aqui, que ainda não tem registro próprio, ganha um quando recebe a primeira nota ou relação.

#### Na tela

```text
Edição 3, 2024
  Contribuição só desta edição     Souza, Ana (ilustradora)          [desligar]
                                   + Ligar pessoa ou entidade
  Local de publicação              São Paulo ; Rio de Janeiro
     ligado a                      São Paulo (SP) · Rio de Janeiro (RJ)
  Editora                          Cia. das Letras
     ligada a                      Companhia das Letras              [trocar]
```

### 3.4. Exemplares

| O que | Onde fica | Na tela |
|---|---|---|
| Fonte da aquisição | `immediateAcquisition` do exemplar, em `statements` | Campo no formulário do exemplar e coluna opcional na lista; **só a equipe vê** |
| Endereço na internet | `electronicLocator` do exemplar, em `statements` | Campo; o portal mostra o link |
| Data do preço | coluna nova `items.replacement_price_on` | Ao lado do preço de reposição |
| Motivo da restrição | a tabela `item_status_names` passa a aceitar "restrito" | A mesma tela em que se dão nomes a "perdido" e "danificado" |
| Localização temporária | tabela nova, abaixo | Botão "Levar para…", para um exemplar ou uma lista |

```sql
-- PR 38
CREATE TABLE item_temporary_places (
    id             INTEGER PRIMARY KEY,
    item_id        INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    sublocation_id INTEGER NOT NULL REFERENCES sublocations (id),
    reason         TEXT NOT NULL,       -- "Exposição de outubro"
    starts_on      TEXT NOT NULL,
    ends_on        TEXT,                -- vazio: até alguém encerrar
    CHECK (ends_on IS NULL OR starts_on <= ends_on)
) STRICT;
```

O exemplar não é reescrito: a data decide qual lugar vale hoje, na mesma função que já resolve o das disciplinas (`in_force`, em `crates/elzevir-domain/src/course_rule.rs:184`). Quando houver mais de um, vale nesta ordem: carrinho ou processamento, posto à mão, disciplina, próprio. O balcão mostra "Exposição de outubro, até 31/10; volta para Estante 3".

### 3.5. Modelos de cadastro: os frameworks do Elzevir

Proponho o nome **"modelo de cadastro"** na tela, mais claro que "framework".

#### O que um modelo tem

- **Nome e quando usar:** "Tese e TCC", para obras da classe dissertação; ou só quando a pessoa escolhe.
- **Seções**, na ordem e com o nome que a biblioteca quiser, abertas ou recolhidas.
- **Campos** em cada seção. Um campo é uma propriedade do BIBFRAME, da Obra, da Instância ou do Exemplar, ou uma parte dela: "nota de elenco", "editora", "ISBN".
- **Para cada campo:**

| Ajuste | Opções |
|---|---|
| Exigência | **Obrigatório**, **recomendado**, **opcional**, **recolhido**. Oculto é não estar no modelo |
| Repetir | como o BIBFRAME permite, ou "um só" |
| Valor padrão | um valor, "ano atual" ou "data de hoje" |
| De onde vem o valor | lista oficial da LC, lista da biblioteca, busca de autoridade (de quais tipos) ou texto livre |
| Nome | o oficial ou um próprio |
| Ajuda | um texto curto, em português, embaixo do campo |

#### As regras de proteção

1. **"Mostrar todos os campos"** está sempre na tela, para qualquer pessoa que cataloga.
2. **O modelo "Completo"** vem com o programa, é o formulário de hoje, e não se muda nem se apaga. Biblioteca sem modelos trabalha exatamente como agora.
3. **Campo preenchido que o modelo não mostra** aparece num aviso, com o nome dele e o botão para abrir. Salvar não toca nele.
4. **Trocar de modelo** num registro só muda a tela. O registro não ganha versão nova nem entra no histórico por isso.
5. **Obrigatório** impede de criar sem o valor e de **apagar** um que existia. Um registro antigo que já estava sem ele salva normalmente e fica marcado "a completar".
6. **Recomendado** nunca impede. Marca, como as regras de qualidade de hoje.
7. **Importação, lote, junção, API e protocolos** nunca são barrados por um modelo. O registro entra e fica marcado.
8. **O servidor confere**, e não só o navegador.
9. **Uma lista controlada** não recusa um valor que o registro já tinha. Mostra-o com a marca "fora da lista".
10. **O núcleo não conhece modelos.** Os módulos que fazem MARC e BIBFRAME (`marc_mapping` e `rdf`) não podem usá-los, e um teste vigia: trocar o modelo e salvar sem mudar nada não altera um byte da exportação.

#### No banco

```sql
-- PR 15
CREATE TABLE entry_forms (
    id          INTEGER PRIMARY KEY,
    kind        INTEGER NOT NULL CHECK (kind IN (1, 2)),   -- 1 catálogo, 2 leitores
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    is_quick    INTEGER NOT NULL DEFAULT 0 CHECK (is_quick IN (0, 1)),
    is_on       INTEGER NOT NULL DEFAULT 0 CHECK (is_on IN (0, 1)),
    position    INTEGER NOT NULL,
    row_version INTEGER NOT NULL DEFAULT 1,
    UNIQUE (kind, name)
) STRICT;

CREATE TABLE entry_form_uses (          -- quando o modelo vale
    form_id  INTEGER NOT NULL REFERENCES entry_forms (id) ON DELETE CASCADE,
    axis     TEXT NOT NULL,             -- classe da obra, tipo de conteúdo, forma de emissão, categoria de leitor
    value    TEXT NOT NULL,
    PRIMARY KEY (form_id, axis, value)
) STRICT, WITHOUT ROWID;

CREATE TABLE entry_form_sections (
    id       INTEGER PRIMARY KEY,
    form_id  INTEGER NOT NULL REFERENCES entry_forms (id) ON DELETE CASCADE,
    entity   INTEGER NOT NULL CHECK (entity BETWEEN 2 AND 5), -- Obra, Instância, Exemplar, Leitor
    position INTEGER NOT NULL,
    label    TEXT NOT NULL,
    folded   INTEGER NOT NULL DEFAULT 0 CHECK (folded IN (0, 1)),
    UNIQUE (form_id, entity, position)
) STRICT;

CREATE TABLE entry_form_fields (
    form_id    INTEGER NOT NULL REFERENCES entry_forms (id) ON DELETE CASCADE,
    entity     INTEGER NOT NULL,
    field      TEXT NOT NULL,           -- "dissertation", "note/participants", "extra:12"
    section_id INTEGER NOT NULL REFERENCES entry_form_sections (id) ON DELETE CASCADE,
    position   INTEGER NOT NULL,
    demand     INTEGER NOT NULL CHECK (demand BETWEEN 1 AND 4),
    only_one   INTEGER NOT NULL DEFAULT 0 CHECK (only_one IN (0, 1)),
    preset     TEXT CHECK (preset IS NULL OR json_valid(preset)),
    source     TEXT,                    -- lista ou tipo de autoridade
    label      TEXT,
    help       TEXT,
    PRIMARY KEY (form_id, entity, field)
) STRICT, WITHOUT ROWID;
```

E uma coluna em `instances`, vazia para todos no começo: o modelo que aquela edição usa. Vazia quer dizer "o que combinar com o material"; se nenhum combinar, "Completo". Ela é só uma lembrança para abrir a tela certa e não sai em exportação nenhuma.

#### O que ele absorve

- **Valores padrão:** passam a ser do modelo. Os conjuntos atuais continuam valendo onde não houver modelo.
- **O que a biblioteca espera:** a regra ganha "de qual modelo". As de hoje viram "de todos". A lista de incompletos, o filtro e a marca continuam iguais.
- **Registro mínimo do balcão:** usa o modelo marcado "rápido", se houver.

#### Na tela de quem cataloga

```text
Nova obra    Modelo [ Tese e TCC v ]                 Mostrar todos os campos (255)

IDENTIFICAÇÃO
  Título *             [                                        ]
  Autor *              [ buscar autoridade                      ]
  Programa *           [ Mestrado v ]  [ instituição ]  [ ano ]
                       Copie da folha de rosto.
CONTEÚDO
  Resumo               [                                        ]   recomendado
  Assuntos             [ buscar autoridade ]  +
> Mais campos (4)

Este registro tem 3 campos preenchidos que este modelo não mostra:
Série, Escala e Nota de elenco.                                [Ver e editar]
```

#### Na tela de quem administra

```text
Modelo: Tese e TCC      Usar quando: Obra da classe "dissertação"      [ligado]

Seção "Identificação"                                      [renomear] [recolher]
  Título               obrigatório  v   nome [            ]  ajuda [              ]
  Autor                obrigatório  v   nome [            ]  ajuda [              ]
  Dados da tese        obrigatório  v   nome [Programa    ]  ajuda [Copie da folha]
  + campo   (87 campos fora deste modelo)

Prévia: 412 obras usam este modelo. 31 têm campos que ele não mostra.
        12 estão sem um campo obrigatório e ficarão marcadas "a completar".
```

A ordem muda com "subir" e "descer", que funcionam no teclado e no leitor de tela, e não só arrastando.

#### Os modelos que vêm de sugestão

Livro, Tese e TCC, Periódico, Audiovisual, Analítica (artigo ou capítulo) e Catalogação rápida. Vêm **desligados**, como sugestão: a biblioteca copia, muda e liga. Isso respeita a regra "o programa não traz regra nenhuma". A lista de campos de cada um **precisa de avaliação de um bibliotecário**.

### 3.6. Modelos do cadastro de leitores

O mesmo mecanismo, com três diferenças.

**1. Um modelo "Padrão" e um por categoria.** O "Padrão" nasce das três escolhas que você já tem (obrigatórios, ocultos e recolhidos), com resultado idêntico. Aluno, Professor, Comunidade ou Institucional podem ter o seu; quem não tem usa o "Padrão". O formulário de leitor novo passa a pedir a **categoria primeiro**.

**2. Campos do programa e campos extras na mesma lista**, com a mesma ordem, grupo, nome, ajuda e valor padrão. O campo extra ganha:

| Novo | O que faz |
|---|---|
| Várias categorias | tabela `patron_field_categories`, no lugar de "uma ou todas" |
| Formato | lista fechada: só números; letras e números; tamanho mínimo e máximo; e-mail; CPF; CEP; telefone; faixa de datas. Sem fórmula nem código |
| Dado sensível | marca com efeito, abaixo |

**3. A mesma definição no balcão, no portal e na planilha**, como hoje. O obrigatório em cadastro antigo também fica como hoje: o balcão pede na próxima edição, e no portal o que já estava vazio não impede de mudar outra coisa.

#### O que "dado sensível" faz

| Onde | Efeito |
|---|---|
| Ao criar o campo | Pede "Para que a biblioteca precisa disto?", e o texto aparece no formulário e no portal |
| Ficha no balcão | O valor aparece coberto; "Mostrar" pede permissão própria e fica no histórico |
| Pesquisa, carteirinha, portal | Não aparece |
| Relatórios e exportação em lote | Fica de fora, salvo com a permissão |
| Cópia dos dados que o leitor pede | **Sempre inclui** |
| Anonimização | **Sempre apaga** |

#### Quando a categoria muda

```text
Categoria: de Aluno para Comunidade

2 campos não fazem parte do modelo Comunidade e ficam guardados, escondidos:
  Curso (Letras) · Turma (2º B)                         [Manter]  [Apagar os dois]
```

"Manter" é o que vem marcado. O histórico passa a dizer **qual** campo mudou, sem repetir o valor quando ele for sensível.

#### Uma cautela técnica

As três escolhas de hoje moram na política de circulação, um objeto pequeno que o programa copia a cada operação do balcão. Os modelos são maiores e não podem entrar ali, senão o balcão fica lento. Eles terão leitura própria.

### 3.7. Impacto no banco SQLite

São 15 PRs com migração, de 47. Todas só acrescentam; a do PR 12 também recalcula uma chave de busca.

| PR | O que muda no banco |
|---|---|
| 10 | `source_rereads`: o que cada releitura acrescentou |
| 12 | Recalcula `hubs.title_key` (os Hubs não se separam sozinhos) |
| 15 | `entry_forms`, `entry_form_uses`, `entry_form_sections`, `entry_form_fields`; coluna do modelo em `instances` |
| 17 | `quality_rules` ganha "de qual modelo" |
| 19 | Listas de valores da biblioteca (`entry_lists` e `entry_list_values`) |
| 23 | `patron_field_categories`; o modelo "Padrão" criado a partir das escolhas atuais |
| 25 e 26 | `patron_fields` ganha formato, e depois sensível e finalidade |
| 28 | `instance_contributions` e a visão `authority_uses` |
| 30 | `publication_links` |
| 31 | `hub_contributions` |
| 32 | `authority_notes` |
| 37 a 39 | data do preço em `items`; `item_temporary_places`; "restrito" em `item_status_names` |

Só uma migração pode estar em andamento por vez no projeto inteiro, porque são numeradas em sequência (a última na versão auditada é a 489). Isso obriga estes PRs a esperar a vez uns dos outros e das outras conversas do projeto. Dado de leitor novo também precisa entrar em `data/elzevir/personal-data.json`, para a LGPD enxergar.

**Tamanho:** pouco. Um modelo tem umas 60 linhas pequenas. As ligações somam uma linha por editora ou por ilustrador. A releitura é a que mais cresce: algumas linhas por registro em `statements`.

### 3.8. Impacto na interface

| Tela | O que muda |
|---|---|
| Resultado da importação e revisão | O quadro "o que ficou só no original" |
| Exportar em MARC | O aviso do que não vai |
| Registro no portal | Papel de cada pessoa; "Mais detalhes" |
| Formulário da Obra, da edição e do exemplar | Escolha do modelo, "Mostrar todos", aviso de campo escondido, escolha do tipo de publicação e de identificador |
| **Nova:** Administração, "Modelos de cadastro" | Criar, copiar, ordenar, ligar; prévia e histórico |
| Ficha e formulário do leitor | Categoria primeiro; grupos; valores guardados de outra categoria; dado sensível coberto |
| Campos extras do leitor | Várias categorias, formato, sensível |
| Bloco da autoridade | Remissivas, relações, notas, dados; "Nova autoridade" |
| **Nova:** página da autoridade no portal | Notas, veja também e títulos |
| Exemplar no balcão | Lugar temporário e até quando |

Toda tela nova segue o que o projeto já exige: entra no registro de telas, tem nome nas duas línguas, permissão, caminho pelo teclado e página de recusa que explica.

### 3.9. O que não muda

- A versão do BIBFRAME, o SQLite e o jeito de gravar (uma fila só).
- O registro MARC original, guardado como veio.
- A série como relação entre Obras; a coleção como atributo do exemplar; nada de tipo de item.
- O formulário "Completo", com todas as propriedades.
- Nenhum framework do Koha é migrado. O relatório da troca continua a listar os campos que ele exigia, como sugestão.

---

## 4. Plano de implementação

### 4.1. Como o plano foi montado

- **47 PRs pequenos, em 7 etapas**, um por vez, como você pediu. Nada começa sem o seu sim, e você pode aprovar só uma etapa, ou só um PR.
- **A ordem tem um motivo:** primeiro parar de perder e começar a avisar; depois mostrar e exportar; só então esconder campos com os modelos. Ao contrário, os modelos aumentariam as perdas silenciosas.
- **As etapas 3 a 6 não dependem umas das outras** (só a etapa 4 usa as tabelas do PR 15). Dá para trocar a ordem delas.
- **"Migração"** marca os PRs que mudam a estrutura do banco. Só um deles pode estar em andamento por vez no projeto inteiro.
- **Todos** passam pelos testes do projeto inteiro, atualizam a especificação antes do código, trazem os textos em português e inglês e registram o que gravam no histórico. A coluna "Testes" diz só o que é próprio de cada um.
- **Prova:** N2 (o teste roda e passa) para todos; N3 (igual ao Koha) para os que têm cenário na [parte 2.8](#28-frente-6-comparação-com-o-koha-e-o-que-o-oráculo-pode-provar).
- **Onde dá para juntar.** Você costuma preferir PRs maiores, porque a compilação demora. É seguro juntar: 1 com 4; 17 com 18; 25 com 26; 37 com 39. Os outros eu manteria separados.

### 4.2. Etapa 1: obrigatória para a Beta

O projeto tem uma escala de gravidade, de P0 a P3 (doc 03, "Severity"). Quem acha o erro classifica, e só você pode rebaixar. A Beta exige **zero P0 e zero P1**, e um jeito de contornar escrito para cada P2 (critério B2). A minha classificação:

| Escala do projeto | Achados | O que fecha para a Beta |
|---|---|---|
| **P0**, perde dado | LEIT-1, AUTOR-2 | PRs 1 e 2 |
| **P1**, a tela recusa e não há saída | BF-3, EXEM-3 | PR 4 |
| **P1**, erro na exportação MARC. Ali o projeto exige ser igual ao Koha, então todo erro é P1 até ser consertado ou virar desvio aprovado por você | BF-10, BF-12 | PR 6 conserta |
| | BF-2 (a parte do MARC), BF-11, BF-14 | PR 6 avisa e registra os três como desvio, com o seu sim |
| **P2**, falta ou engana, mas há como contornar | BF-1, BF-4, BF-7, EXEM-4, as outras lacunas e os outros pontos para o bibliotecário | PRs 3 e 5. Para o que ficar aberto, o PR 3 leva a lista de contornos |
| **P3**, acabamento | As melhorias | Não prende a Beta |

**Nenhum destes seis PRs tem migração.**

| PR | O que muda | Depende de | Testes | Risco | Como desfazer |
|---|---|---|---|---|---|
| **1** | Ligar um lugar de publicação não troca mais o texto. Se já há outro texto, recusa e diz o que está escrito e onde mudar. Se está vazio, preenche, como hoje (AUTOR-2) | nada | O mesmo teste que fiz, agora esperando a recusa; campo vazio continua preenchendo; "Desfazer" continua funcionando | baixo | Reverter o PR |
| **2** | O valor de um campo extra de outra categoria fica guardado; a ficha mostra que existe; só "Apagar" apaga; o histórico diz qual campo mudou (LEIT-1) | nada | Os meus dois testes ao contrário; mudar em lote; planilha; juntar leitores; anonimizar apaga tudo; a cópia da LGPD traz tudo; cenário O1 no Koha | médio: mexe em gravação de leitor | Reverter. O que ficou guardado continua no banco |
| **3** | O registro de cobertura (`marc-coverage.json`) e o quadro "o que ficou só no original" no resultado da importação, na revisão, na linha de comando e no relatório da troca; e o aviso de preço não entendido (BF-1, EXEM-4) | nada | Um registro de cada material dá a lista exata; um livro comum dá lista vazia; o arquivo bate com o que o leitor de MARC lê; nenhum título ou nome no relatório; tempo de importar 100 mil registros | médio: passa por toda importação | Reverter |
| **4** | As linhas de publicação e de identificador ganham a escolha do tipo, com os 53 identificadores; a recusa diz qual linha e o que falta (BF-3, EXEM-3) | nada | Gravar e reabrir cada tipo; a gráfica sai no `264` certo; recusa aponta a linha; teclado e leitor de tela | baixo | Reverter. O que foi gravado continua válido |
| **5** | O portal mostra o papel de cada pessoa: "Orientador", "Tradutora", "Editora" (BF-4) | nada | Tese, livro e disco; quem não tem papel; português e inglês; API e filtros | baixo | Reverter |
| **6** | A exportação em MARC21 e UNIMARC diz o que daquele registro não vai, e em que formato iria (BF-2). O artigo criado aqui sai como parte (BF-10) e a nota `581` volta como `581` (BF-12). Registra os três desvios que ficam: o que não vai, a série no `440` (BF-11) e a pontuação (BF-14) | 3 | Registro cheio lista tudo, livro comum não lista nada; exportação em lote; importado e não mexido sai igual; cenários O5, O6 e O14 no Koha | médio: muda a saída | Reverter |

**A lista de contornos.** Cada achado P2 que fica aberto ganha uma linha dizendo o que fazer enquanto isso. Quatro exemplos:

- **BF-5 e BF-6:** os campos que a tela não mostra estão no arquivo MARC do registro, que a ficha da edição deixa baixar.
- **BF-7 e BF-17:** criar outra Obra, fora do Hub, e levar a edição para ela com "Mover para…".
- **AUTOR-5:** ligar cada Obra à autoridade certa e desligar da repetida, que fica sem uso.
- **LEIT-5:** não criar campo extra para saúde, religião, raça ou outro dado sensível até o PR 26.

### 4.3. Etapa 2: mostrar, achar e exportar (pós-Beta)

| PR | O que muda | Depende de | Testes | Risco | Como desfazer |
|---|---|---|---|---|---|
| **7** | As notas que faltam, ida e volta: elenco, créditos, prêmio, encadernação, "indexado em" e outras (BF-1) | 3 | Ida e volta de cada uma; importado e não mexido sai igual; par em UNIMARC; cenário O4 | médio | Reverter; as notas ficam como texto |
| **8** | A tese: `502` vira grau, instituição e ano, e volta; a referência ABNT e a ficha leem do modelo (BF-5) | 3 | `502` inteira num texto só, `502` em partes e tese criada aqui; referência ABNT igual à de hoje | médio | Reverter |
| **9** | O portal ganha "Mais detalhes", com o que o registro tem: extensão, duração, escala, elenco, tese (BF-2) | 5, 7, 8 | Nada fora da lista pública; registro simples não muda; leitor de tela | baixo | Reverter |
| **10** | Reler os registros já importados para preencher os campos novos, com relatório antes. **Migração** (BF-1) | 7, 8; melhor ainda depois dos 41 a 46 | Exportar antes e depois dá o mesmo arquivo; não mexe no que foi editado; interromper e continuar; desfazer; 100 mil registros | **alto**: escreve em muitos registros | O botão de desfazer daquela releitura, e a cópia automática |
| **11** | A busca acha o que está nesses campos (BF-2) | 7, 8 | Achar por elenco e por instituição da tese; a ordem dos resultados não piora; tamanho do índice | médio | Reverter e refazer o índice |
| **12** | O nome do Hub usa o título completo; lista de Hubs a conferir; uma Obra pode sair de um Hub ou ir para outro; a obra dentro da coletânea (`700 $t`, `730`) vira um Hub relacionado (BF-7, BF-8, BF-17). **Migração.** *Espera o bibliotecário*, menos a parte de tirar e mover | 3 | As duas sonatas separam; original e tradução continuam juntos; nada se separa sozinho; desfazer a mudança de Hub | médio | Reverter; recalcular a chave |
| **13** | Série em `490` com `830`, pontuação completa, gênero no lugar certo do BIBFRAME (BF-8, BF-11, BF-14). Fecha dois dos três desvios do PR 6. *Espera o bibliotecário* | 6 | Importado e não mexido sai igual; cenário O6 | médio: muda a saída | Reverter |

### 4.4. Etapa 3: modelos de cadastro do acervo (pós-Beta)

| PR | O que muda | Depende de | Testes | Risco | Como desfazer |
|---|---|---|---|---|---|
| **14** | Só papel: a ADR nova, a especificação e a correção da ADR 0003, das duas especificações e do `CLAUDE.md`. Nenhum código | pergunta 1 | Nenhum | nenhum | Reverter |
| **15** | As tabelas e a tela "Modelos de cadastro": criar, copiar, ordenar, ligar, histórico. Nada usa ainda. **Migração** (FRAME-1) | 14 | Permissão; dois editando ao mesmo tempo; tudo pelo teclado; o "Completo" não muda | baixo | Reverter; as tabelas ficam paradas |
| **16** | O formulário é desenhado pelo modelo, com "Mostrar todos" e o aviso de campo escondido com dado (FRAME-1, FRAME-4) | 15 | **O principal:** com 3 campos escondidos e preenchidos, salvar outra coisa não muda nenhum deles; trocar de modelo não muda a exportação; sem modelos, a tela é a de hoje; cenários O7 e O8 | **alto**: é a tela mais usada do acervo | Desligar os modelos volta ao "Completo", sem reverter nada |
| **17** | Obrigatório e recomendado, conferidos no servidor. **Migração** (FRAME-2) | 16 | Criar sem, esvaziar, registro antigo sem; importação e lote passam; a lista "a completar"; cenário O9 | médio | Desligar o modelo |
| **18** | Nome, ajuda e valor padrão por campo; os padrões atuais continuam (FRAME-3, FRAME-4) | 16 | Padrão marcado até confirmar; duas línguas; cenário O10 | baixo | Desligar o modelo |
| **19** | De onde vem o valor: lista oficial, lista da biblioteca ou autoridade; "um só". **Migração** (FRAME-1) | 16 | Valor antigo fora da lista continua; autoridade do tipo certo | médio | Desligar o modelo |
| **20** | Os seis modelos de sugestão, desligados; o balcão usa o "rápido" (FRAME-5). *O bibliotecário confere os campos* | 17, 18 | Cada modelo cria um registro completo do material; o balcão sem modelo fica igual | baixo | Apagar os modelos |
| **21** | O modelo vale também para o formulário e a grade do exemplar | 16 | Colar da planilha; leitura contínua de código de barras | médio | Desligar o modelo |
| **22** | Guardar um modelo num arquivo e trazer de outra biblioteca. *Opcional* | 19 | Arquivo quebrado ou de outra versão é recusado com o motivo | baixo | Reverter |

### 4.5. Etapa 4: modelos do cadastro de leitores (pós-Beta)

| PR | O que muda | Depende de | Testes | Risco | Como desfazer |
|---|---|---|---|---|---|
| **23** | O modelo "Padrão", feito das três escolhas atuais; ordem, grupo, nome, dica e padrão de todos os campos; campo extra em várias categorias. **Migração** (LEIT-3, LEIT-6) | 2, 15 | Antes de alguém mexer, a tela pede e esconde exatamente o que pedia e escondia; portal e planilha iguais | médio | Reverter; as escolhas atuais continuam guardadas |
| **24** | Um modelo por categoria; categoria primeiro; o aviso ao mudar de categoria (LEIT-2) | 23 | Aluno e Professor com regras diferentes no balcão, no portal e na planilha; velocidade do balcão | médio | Desligar os modelos por categoria |
| **25** | Regras de formato. **Migração** (LEIT-4) | 23 | Cada regra; valor antigo fora do formato não trava outra mudança | baixo | Reverter |
| **26** | Dado sensível, com permissão, valor coberto e finalidade. **Migração** (LEIT-5) | 23 | Nenhuma saída mostra: pesquisa, carteirinha, portal, relatório, registro de erros; a cópia da LGPD traz; anonimizar apaga | médio | Reverter volta a **mostrar** o valor: avisar antes |
| **27** | Na troca do Koha, oferecer como campo extra as colunas que tenham dado. *Opcional* (LEIT-7) | 23 | Só contagens no relatório; coluna vazia não aparece | baixo | Reverter |

### 4.6. Etapa 5: autoridades (pós-Beta)

| PR | O que muda | Depende de | Testes | Risco | Como desfazer |
|---|---|---|---|---|---|
| **28** | Ligar pessoa ou entidade à edição; a visão `authority_uses`. **Migração** (AUTOR-1) | 1 | Uma autoridade ligada **só** a uma edição passa por renomear, juntar, desfazer, desligar, sem uso, apagar e exportar | **alto**: toca muitos lugares | Reverter antes de uso; depois, exportar as ligações |
| **29** | A ligação da edição no MARC, no portal e na busca (AUTOR-1). *Papéis: bibliotecário* | 28, 5 | O nome sai só no registro daquela edição; ida e volta | médio | Reverter |
| **30** | Editora, gráfica, distribuidora e lugar ligados à autoridade, ao lado do texto. **Migração** (AUTOR-2, AUTOR-3) | 28 | O texto do livro nunca muda; `710` e `751` certos; cenário O11 | médio | Reverter; o texto continua |
| **31** | Criador do Hub e título uniforme ligado ao Hub. **Migração** (AUTOR-1, AUTOR-6) | 12, 28 | Renomear um muda o outro; a tradução continua no Hub | médio | Reverter |
| **32** | "Nova autoridade", remissivas, notas e dados. **Migração** (AUTOR-4) | nada | Exportar e reimportar dá a mesma; autoridade importada mantém o original | médio | Reverter |
| **33** | Relações: geral, específico e relacionado (AUTOR-4) | 32 | Não deixa fazer círculo; os dois lados se veem | baixo | Reverter |
| **34** | Juntar duas que têm registro; apagar a que não é usada (AUTOR-5) | 32 | Desfazer devolve as duas inteiras; cenário O12 | médio | O "Desfazer" da junção |
| **35** | O tipo "jurisdição" (AUTOR-7). *Só se o bibliotecário pedir* | nada | `110` com indicador `1`, ida e volta | baixo | Reverter |
| **36** | A página da autoridade no portal (AUTOR-8) | 32 | Nenhum dado de pessoa viva sem a biblioteca marcar | baixo | Reverter |

### 4.7. Etapa 6: exemplares (pós-Beta)

| PR | O que muda | Depende de | Testes | Risco | Como desfazer |
|---|---|---|---|---|---|
| **37** | Fonte da aquisição (só a equipe vê), endereço e data do preço; preço com "R$" e com milhar; de onde tirar o número de chamada que faltar (BIB-13 da outra auditoria); os dois trechos de documentação. **Migração** (EXEM-1, EXEM-4, EXEM-7) | 3 | A fonte não aparece no portal, na API nem nos protocolos; cenários O2 e O3 | baixo | Reverter |
| **38** | "Levar para…", com motivo e data para voltar. **Migração** (EXEM-2) | nada | Volta sozinho no dia; junto com disciplina e carrinho; busca e inventário mostram o lugar certo; cenário O13 | médio | Encerrar os lugares temporários |
| **39** | Nomes para "restrito". **Migração** (EXEM-5) | nada | Números vindos do Koha ganham nome | baixo | Reverter |
| **40** | Procedência, encadernação e conservação do exemplar no MARC, com `$5` (EXEM-6) | 7 | Ida e volta; nota interna não sai na cópia pública | médio | Reverter |

### 4.8. Etapa 7: materiais especiais e manutenção (pós-Beta)

Um PR por material, e dois no fim. Cada um lê, mostra, exporta e busca os campos daquele material. Sugiro começar pelo que a sua biblioteca tem.

| PR | O que muda | Depende de | Testes | Risco | Como desfazer |
|---|---|---|---|---|---|
| **41** | Mapas: escala, projeção, coordenadas e área (BF-6) | 3, 7 | O registro de teste do material, ida e volta, no portal e na busca | médio | Reverter |
| **42** | Partituras: instrumentos, opus, tom, formato e números de editora (BF-6) | 3, 4, 7, 12 | O mesmo, com a parte musical do título uniforme | médio | Reverter |
| **43** | Filmes e discos: duração, gravação, som, vídeo e códigos `007` (BF-6) | 3, 4, 7 | O mesmo | médio | Reverter |
| **44** | Periódicos: ISSN de ligação, CODEN, indexadores e códigos da `008` (BF-6) | 3, 7 | O mesmo; o módulo de assinaturas não muda | médio | Reverter |
| **45** | Eletrônicos e raros: acesso, licença, sistema, texto do link, impressão tipográfica e citações (BF-6) | 3, 7 | O mesmo; o link do portal com o texto certo | médio | Reverter |
| **46** | Os campos simples que sobram: bibliografia nacional, depósito legal, número de relatório, classificação médica e de documento oficial, evento e ocupação como assunto, nome sem controle e datas (BF-1) | 3, 4 | Ida e volta de cada um; importado e não mexido sai igual | baixo | Reverter |
| **47** | Marcar os quatro termos em desuso; avisar quando a LC publicar versão nova; trocar "2.0" por "3.0.1" nos documentos; o `README.md` que falta; os nomes em português que o bibliotecário revisar (BF-13, BF-15, BF-16) | nada | Conferência dos nomes | baixo | Reverter |

### 4.9. O caminho das dependências

```text
Beta:      1      2      3 -> 6      4      5
Etapa 2:   3 -> 7, 8 -> 9, 10, 11      3 -> 12      6 -> 13
Etapa 3:   14 -> 15 -> 16 -> 17, 18 -> 20      16 -> 19 -> 22      16 -> 21
Etapa 4:   2 e 15 -> 23 -> 24, 25, 26, 27
Etapa 5:   1 -> 28 -> 29, 30      12 e 28 -> 31      32 -> 33, 34, 36      35
Etapa 6:   3 -> 37      38      39      7 -> 40
Etapa 7:   3 e 7 -> 41 a 45      3 e 4 -> 46      47
```

### 4.10. Riscos do plano inteiro

| Risco | Como evitar |
|---|---|
| Um modelo esconder um campo que alguém precisa | "Mostrar todos" para todos; aviso de campo com dado; "Completo" sempre existe |
| Uma tabela de ligação nova ficar fora de alguma operação | Uma visão só e o teste que passa por todas (PR 28) |
| A releitura estragar registros | Só acrescenta, relatório antes, desfazer, e a prova da exportação idêntica (PR 10) |
| Migrações em fila atrasarem | Agrupar por etapa e combinar a vez com as outras conversas |
| Duas conversas mexerem na mesma tela | Tabela abaixo |
| Dado sensível aparecer onde não devia | A lista de saídas do PR 26 é um teste, e não uma promessa |
| Decidir catalogação sem quem entende | Os PRs 12, 13, 20, 29 e 35, e uma parte do 37, esperam o bibliotecário |

**Para desfazer, em geral:** reverter o PR devolve o comportamento antigo. As tabelas novas ficam no banco, vazias ou paradas, porque o projeto nunca apaga uma migração que já entrou. Antes de cada atualização o sistema faz uma cópia automática.

### 4.11. O que outras conversas do projeto estão fazendo

| Conversa | Encontro | Como combinar |
|---|---|---|
| Câmera, mídia e OPAC | PRs 5 e 9 mexem na página do registro no portal | Combinar a vez antes do PR 5 |
| Login, API e repositório acadêmico | O repositório precisa dos dados de tese | O PR 8 define onde eles ficam; os dois usam o mesmo lugar |
| Importar PHL, Biblioteca Fácil e ISIS | Ganha o aviso do PR 3 sem fazer nada | Avisar quando entrar |
| Buscar, integrações e operação | Também olha a ida e volta do MARC | O [apêndice A](#apêndice-a-campos-marc-que-o-elzevir-não-lê-e-o-destino-oficial-de-cada-um) é a lista completa; não refazer |
| Auditoria de regras | Correções 33 e 36 | [Pergunta 7](#5-perguntas-de-decisão) |

---

## 5. Perguntas de decisão

### 5.1. As treze perguntas

Você pode responder só com os números, por exemplo: "1 a 13, como recomenda", ou "sim, menos a 6". As duas primeiras são as que mais mudam o plano.

**1. Posso criar os modelos de cadastro, que escondem e cobram campos?**
Isso muda uma decisão sua de 14/11/2026 (mostrar sempre todos os campos).
- **Recomendo: sim.** O modelo é só uma lente: "Mostrar todos os campos" fica sempre na tela, o formulário "Completo" continua, e nenhum dado escondido se apaga.
- Se não: saem os PRs 14 a 22. Os modelos de leitores (23 a 27) continuam possíveis.

**2. O que "obrigatório" deve fazer no acervo?**
- **Recomendo:** impedir de **criar** sem o campo e de **apagar** o que havia. Um registro antigo que já estava sem ele salva e fica marcado "a completar". Importação e lote nunca são barrados.
- As outras opções: só avisar sempre (mais leve, mas não garante nada); ou travar qualquer edição até completar (quem só quer corrigir uma vírgula fica preso).
- No cadastro de leitores fica como hoje: o balcão pede na próxima edição.

**3. O que entra na Beta?**
- **Recomendo: só a etapa 1**, os PRs 1 a 6, sem migração. Os modelos ficam para depois.
- Junto vai o seu sim para três desvios registrados, que o PR 6 escreve: o que ainda não vai no MARC, a série no `440` e a pontuação. Sem ele, a regra do projeto os trata como erro P1, e a Beta espera os PRs 7 a 13 e 41 a 46.
- Se você quiser os modelos já na Beta, eles exigem os PRs 14 a 18 e 20, com duas migrações, e adiam a Beta.

**4. O sistema deve vir com modelos prontos?**
- **Recomendo: sim, seis sugestões desligadas** (Livro, Tese e TCC, Periódico, Audiovisual, Analítica e Catalogação rápida), que a biblioteca copia e ajusta depois que um bibliotecário conferir.

**5. Quando o leitor muda de categoria, o que fazer com o campo que não vale mais?**
- **Recomendo: guardar, escondido, e avisar.** Só apaga quem clicar em "Apagar". É o que o Koha faz, menos o aviso.

**6. Ligamos editora, gráfica e lugar a autoridades?**
- **Recomendo: sim, sem obrigar ninguém**, e sempre ao lado do texto do livro, que não muda.
- Se não: sai o PR 30. A ligação com a edição (28 e 29) continua, porque você já a aprovou em 13/11.

**7. As correções 33 e 36 da auditoria de regras passam para este plano?**
Elas estão paradas à espera de um bibliotecário e tratam da mesma coisa que o BF-1 e o BF-7.
- **Recomendo: sim.** A tabela oficial da LC responde boa parte da dúvida, e evita fazer duas vezes.
- A 33 vira os PRs 3, 7, 8, 11, 12 e 13.
- Da 36, o título uniforme vira o PR 12. A outra metade, tirar o número de chamada da CDU (o BIB-13 de lá), entra no PR 37, e a dúvida dela está na lista do bibliotecário (B14).

**8. Posso reler os registros já importados para preencher os campos novos?**
- **Recomendo: sim, só acrescentando**, com um relatório antes e um botão para desfazer. Sem isso, os campos novos só valem para o que for importado depois.

**9. A série criada aqui deve sair no `490` com `830`, em vez do `440`?**
- **Recomendo: sim**, porque o `440` foi desativado em 2008. Como a especificação registra a escolha atual, o bibliotecário confirma antes.

**10. O portal deve mostrar o papel das pessoas e uma parte "Mais detalhes"?**
- **Recomendo: sim.** O papel na Beta (PR 5); os detalhes depois (PR 9), só com o que existe em cada registro.

**11. Localização temporária à mão, com data para voltar?**
- **Recomendo: sim, depois da Beta**, com o mesmo mecanismo das disciplinas.

**12. Quem pode ver um dado sensível do leitor?**
- **Recomendo: uma permissão própria**, desligada para todos no começo, até para quem já edita leitores. Cada consulta fica no histórico.

**13. Você tem um bibliotecário para conferir a lista abaixo?**
- **Recomendo: procurar um antes dos PRs 12, 13 e 20.** A lista cabe numa conversa. Sem ele, faço todo o resto e deixo esses para o fim.

### 5.2. Lista para um bibliotecário

Tudo aqui **precisa de avaliação de um bibliotecário**. Para cada ponto, digo o que eu faria.

| # | Dúvida | O que eu faria | Espera por isto |
|---|---|---|---|
| B1 | Quais campos cada modelo mostra, cobra e recomenda? | Livro, Tese e TCC, Periódico, Audiovisual, Analítica e Catalogação rápida, a partir dos campos que o Koha usa em cada um | PR 20 |
| B2 | O que separa um Hub do outro? Idioma, versão e data ficam fora do nome? | Sim, para a tradução continuar junto do original | PR 12 |
| B3 | E os títulos coletivos ("Obras", "Poemas escolhidos", "Leis")? | Um Hub por autor e título completo; nunca juntar só por "Obras" | PR 12 |
| B4 | Quais papéis são da edição e quais são da Obra? Ilustrador e prefaciador, por exemplo | Tradutor na Obra; ilustrador, prefaciador e capista na edição, com quem cataloga decidindo | PR 29 |
| B5 | Série em `490` com `830`, no lugar do `440`? | Sim | PR 13 |
| B6 | Completar a pontuação ISBD ou tirar toda ela e mudar o código do líder? | Completar, que é o que as bibliotecas daqui esperam | PR 13 |
| B7 | Gênero (`655`) é assunto ou gênero? O sumário (`505`) e o ISSN são da Obra ou da edição? | Gênero como gênero; sumário e ISSN na edição | PR 13 |
| B8 | Uma edição nova deve entrar na mesma Obra da anterior? | O sistema sugere e a pessoa confirma | ideia, sem PR |
| B9 | Manter "[gravação de som]" no título (`245 $h`), para quem ainda usa o AACR2? | Guardar e mostrar só com o AACR2 ligado | PR 43 |
| B10 | A biblioteca usa a diferença entre entidade e jurisdição? | Só fazer se usar | PR 35 |
| B11 | Os 455 nomes em português do BIBFRAME e os 1.900 das listas estão certos? | Conferir primeiro os que aparecem nos seis modelos | PR 47 |
| B12 | Quais campos o portal mostra, e em que ordem, para cada material? | A ordem da ficha da equipe | PR 9 |
| B13 | Traduzir os termos de gênero e forma no portal? A decisão registrada é não | Manter o termo oficial e mostrar uma tradução ao lado | sem PR |
| B14 | Um exemplar que chega sem número de chamada pode recebê-lo da CDU (`080`)? Hoje só vem da CDD | A biblioteca escolhe: da CDD, da CDU ou de nenhuma; e a importação conta quantos ficaram sem | PR 37 |

A lista de dados sensíveis (PR 26) é assunto da lei, e não de catalogação: convém conferir com quem cuida da LGPD na instituição.

### 5.3. O que acontece agora

Nada, até você responder. Este arquivo está num ramo próprio, sem PR, e fica só lá: a `main` pede documentação em inglês, e cada PR leva para ela a sua parte da especificação. Quando você aprovar, começo pelo PR 1 e sigo um por vez, avisando a cada um.

---

## Apêndice A: campos MARC que o Elzevir não lê e o destino oficial de cada um

Nada desta lista se perde no arquivo original: estes campos ficam guardados e voltam na exportação de um registro importado. O que falta é a equipe, o portal e a busca enxergarem.

### A.1. Os 78 que têm lugar oficial no BIBFRAME 3.0

"Lugar" vem das tabelas de conversão da LC (série 3.x). "Sem PR" são os que servem a outros países ou à própria LC: ficam no original, com o aviso do PR 3.

| Campo | Nome | Nível | Lugar no BIBFRAME 3.0 | PR |
|---|---|---|---|---|
| `006` | Características de material adicional | Obra e Instância | as mesmas propriedades da `008`, conforme o material | 41 a 45 |
| `015` | Número na bibliografia nacional | Instância | `identifiedBy` / `Nbn` | 46 |
| `017` | Depósito legal ou direito autoral | Instância | `identifiedBy` / `CopyrightNumber` | 46 |
| `023` | ISSN de agrupamento | Obra | `identifiedBy` / `IssnL` | 44 |
| `025` | Número de aquisição da LC no exterior | Instância | `identifiedBy` / `LcOverseasAcq` | sem PR |
| `026` | Impressão digital tipográfica | Instância | `identifiedBy` / `Fingerprint` | 45 |
| `027` | Número de relatório técnico | Instância | `identifiedBy` / `Strn` | 46 |
| `028` | Número do disco, da matriz, da chapa ou da editora | Instância | `identifiedBy` / `AudioIssueNumber`, `MatrixNumber`, `MusicPlate`, `MusicPublisherNumber`, `VideoRecordingNumber`, `PublisherNumber`, `MusicDistributorNumber` | 42 e 43 |
| `030` | CODEN | Instância | `identifiedBy` / `Coden` | 44 |
| `032` | Registro postal | Instância | `identifiedBy` / `PostalRegistration` | 44 |
| `033` | Data e lugar da gravação, em código | Obra | `capture` | 43 |
| `034` | Escala e coordenadas, em código | Obra | `scale`, `cartographicAttributes` | 41 |
| `036` | Número de estudo de arquivo de dados | Instância | `identifiedBy` / `StudyNumber` | sem PR |
| `037` | Onde se obtém | Instância | `acquisitionSource` | 46 |
| `038` | Quem licencia o registro | Obra | `adminMetadata` | sem PR |
| `042` | Código de autenticação do registro | Obra | `adminMetadata` / `descriptionAuthentication` | sem PR |
| `046` | Datas especiais, em código | Obra | `originDate`, `validDate` | 46 |
| `047` | Forma da composição musical, em código | Obra | `genreForm` | 42 |
| `048` | Instrumentos e vozes, em código | Obra | `ensemble` / `mediumComponent` | 42 |
| `051` | Classificação da LC para o exemplar | Exemplar | `classification` / `ClassificationLcc` | sem PR |
| `052` | Área geográfica, em código | Obra | `geographicCoverage` | 41 |
| `055` | Classificação do Canadá | Obra | `classification` / `ClassificationLcc` | sem PR |
| `060` | Classificação da biblioteca de medicina dos EUA (NLM) | Obra | `classification` / `ClassificationNlm` | 46 |
| `070` | Classificação da biblioteca de agricultura dos EUA | Obra | `classification` / `ClassificationNal` | sem PR |
| `072` | Categoria de assunto, em código | Obra | `subject` | 46 |
| `074` | Número do governo dos EUA | Instância | `identifiedBy` | sem PR |
| `086` | Classificação de documento oficial | Obra | `classification` | 46 |
| `088` | Número de relatório | Instância | `identifiedBy` / `ReportNumber` | 46 |
| `254` | Apresentação da partitura | Instância | `editionStatement` | 42 |
| `255` | Escala, projeção e coordenadas | Obra | nota de escala, `cartographicAttributes` | 41 |
| `256` | Características do arquivo | Instância | nota do tipo computador | 45 |
| `257` | País produtor | Instância | `originPlace` | 43 |
| `263` | Data prevista de publicação | Instância | `projectedProvisionDate` | 46 |
| `306` | Duração | Instância | `duration` | 42 e 43 |
| `340` | Material físico | Instância | `baseMaterial`, `appliedMaterial`, `productionMethod`, `layout`, `bookFormat` e outras | 45 |
| `341` | Recursos de acessibilidade | Obra | `contentAccessibility` | 45 |
| `344` | Características do som | Instância | `soundCharacteristic` | 43 |
| `345` | Características da projeção | Instância | `projectionCharacteristic` | 43 |
| `346` | Características do vídeo | Instância | `videoCharacteristic` | 43 |
| `347` | Características do arquivo digital | Instância | `digitalCharacteristic` | 43 e 45 |
| `348` | Formato da notação musical | Obra | `musicFormat` | 42 |
| `351` | Organização e arranjo de um conjunto | Obra | `collectionArrangement` | 46 |
| `352` | Representação gráfica digital | Instância | `digitalCharacteristic` | 41 |
| `353` | Conteúdo complementar | Obra | `supplementaryContent` | 46 |
| `370` | Lugar associado | Obra | `originPlace` | 46 |
| `377` | Idioma associado | Obra | `language` | 46 |
| `382` | Meio de execução | Obra | `ensemble` / `mediumComponent` | 42 |
| `383` | Número de opus, de série ou de catálogo temático | Obra | `identifiedBy` / `OpusNumber`, `SerialNumber`, `ThematicCatalogNumber` | 42 |
| `384` | Tonalidade | Obra | `keyMode` | 42 |
| `385` | Público | Obra | `intendedAudience` | 46 |
| `386` | Características de quem criou | Obra | `creatorCharacteristic` (extensão da LC) | sem PR |
| `502` | Nota de tese | Obra | `dissertation` com `degree`, `grantingInstitution`, `date` | 8 |
| `506` | Restrição de acesso | Instância | `usageAndAccessPolicy` / `AccessPolicy` | 45 |
| `507` | Escala de material gráfico | Obra | `scale` | 41 |
| `508` | Créditos de produção | Obra | nota do tipo créditos | 7 |
| `510` | Indexado em; citado em | Obra ou Instância | relação "indexado em", ou nota de referência | 7 e 44 |
| `511` | Elenco ou intérpretes | Obra | nota do tipo participantes | 7 |
| `518` | Data e lugar da gravação | Obra | `capture` | 43 |
| `522` | Cobertura geográfica | Obra | `geographicCoverage` | 41 |
| `524` | Como citar | Instância | nota do tipo "como citar" | 7 |
| `525` | Suplementos | Obra | nota do tipo suplemento | 7 |
| `532` | Nota de acessibilidade | Instância | `contentAccessibility` | 45 |
| `538` | Requisitos do sistema | Instância | `systemRequirement` | 43 e 45 |
| `540` | Licença e condições de uso | Instância | `usageAndAccessPolicy` / `UsePolicy` | 45 |
| `541` | Fonte imediata de aquisição | Exemplar | `immediateAcquisition` | 40 |
| `547` | Nota sobre o título anterior | Obra | nota do título anterior | 44 |
| `563` | Encadernação | Instância | nota do tipo encadernação | 7 e 40 |
| `580` | Nota sobre a ligação com outro título | Obra | nota da relação | 44 |
| `583` | Ação de conservação | Instância | nota do tipo ação | 7 e 40 |
| `586` | Prêmio | Obra | nota do tipo prêmio | 7 |
| `587` | Fonte dos dados | Obra | nota | 7 |
| `647` | Evento com nome, como assunto | Obra | `subject` / `Event` | 46 |
| `656` | Ocupação, como assunto | Obra | `subject` | 46 |
| `662` | Lugar em hierarquia, como assunto | Obra | `subject` / `Place` | 41 |
| `720` | Nome sem controle | Obra | `contribution` | 46 |
| `752` | Lugar em hierarquia | Obra | `place` | 41 e 45 |
| `753` | Acesso a arquivo de computador | Instância | `systemRequirement` | 45 |
| `758` | Identificador do recurso | Obra ou Instância | liga ao próprio recurso | sem PR |

O `880` (o mesmo campo em outra escrita, como o japonês) também não é lido, e isso já está declarado na especificação. Os campos `261`, `262` e `265` são locais ou extintos e ficaram fora da conta.

### A.2. Pedaços que faltam em campos que o Elzevir lê

| Campo | O que fica só no original | PR |
|---|---|---|
| `008` | Os códigos próprios de cada material que não é livro | 41 a 45 |
| `007` | Os detalhes: cor, som, formato, redução | 43 e 45 |
| `022 $l` | ISSN de ligação | 44 |
| `024`, código de barras do produto | O código de barras de um CD ou DVD | 43 |
| `240 $k $l $m $n $o $r` e outros | As partes do título uniforme | 12 e 42 |
| `245 $h` | "[gravação de som]", "[recurso eletrônico]" | espera o bibliotecário |
| `250 $b` | O responsável pela edição | 46 |
| `490`, da segunda em diante | A segunda série | 13 |
| `520`, do segundo em diante | O segundo resumo | 7 |
| `700 $t`, `710 $t`, `730` | O título da obra que está dentro | 12 |
| `773 $q` | Volume, número e página em código, quando há `$g` | 13 |
| `800`, `810` | O autor da série | 13 |
| `856 $3 $y $z $q $7` | O texto, a nota, o tipo de arquivo e o acesso do link | 45 |
| `952 $e $u $w` | Fonte, endereço e data do preço do exemplar | 37 |
| `952 $j $2 $f` | Controle de estante, tipo de classificação e outro código | sem PR |

### A.3. Os 66 que nem a LC converte

`013`, `018`, `031`, `044`, `061`, `066`, `071`, `085`, `251`, `258`, `270`, `307`, `342`, `343`, `350`, `355`, `357`, `361`, `363`, `365`, `366`, `381`, `387`, `388`, `514`, `526`, `535`, `542`, `552`, `562`, `565`, `567`, `584`, `654`, `657`, `658`, `688`, `751`, `754`, `788`, `841` a `845`, `850` a `855`, `857`, `864` a `868`, `877`, `878` e `881` a `887`.

Para estes, o registro de cobertura diz "a LC não converte", e o aviso da importação os conta à parte. As `853` a `868` (numeração e coleção de periódicos) já têm casa no Elzevir: o módulo de periódicos.

## Apêndice B: o que o BIBFRAME 3.0 trouxe e como está aqui

A versão 3.0 saiu em 01/12/2025 e a 3.0.1 em 03/12/2025. As novidades são quase todas de música, mais uma de videogame.

"Guarda", "formulário" e "sai em BIBFRAME" valem **sim** para todas as linhas: o Elzevir lê a lista oficial inteira. A última coluna é o que falta.

### B.1. Propriedades novas

| Propriedade | Nome aqui | O que é | No MARC |
|---|---|---|---|
| `mediumComponent` | Componente do meio de execução | "piano", "coro" | `382`, `048`: não lido (PR 42) |
| `mediumOfPerformance` | Meio de execução | O instrumento ou voz | `382`: não lido (PR 42) |
| `mediumComponentQualifier` | Qualificador do componente | "solo", "em si bemol" | `382`: não lido (PR 42) |
| `numberOfHands` | Número de mãos | Piano a quatro mãos | `382`: não lido (PR 42) |
| `ensembleSize` | Tamanho do conjunto musical | Quantos músicos | `382`: não lido (PR 42) |
| `usesMediumOfPerformance` | Usa o meio de execução | O instrumento de um intérprete | só em BIBFRAME |
| `keyMode` | Tonalidade e modo | "ré menor" | `384`: não lido (PR 42) |
| `mode` | Modo musical | Modo sem tom | só em BIBFRAME |
| `tempo` | Andamento | "allegro" | só em BIBFRAME |
| `dramaticRole` | Papel dramático | O personagem de um ator ou cantor | só em BIBFRAME |
| `phonogramDate` | Data de fonograma | O ano do ℗ num disco | `264` com indicador `4`: conferir no PR 43 |

### B.2. Classes novas

`MediumComponent`, `MediumOfPerformance`, `MediumComponentQualifier`, `EnsembleSize`, `KeyMode`, `Mode`, `Tempo` e `DramaticRole` acompanham as propriedades acima. `OpusNumber`, `SerialNumber` e `ThematicCatalogNumber` são tipos novos de identificador: o Elzevir os oferece na Obra e no Hub, que é o lugar certo deles, e não os lê do `383` (PR 42). `VideogamePlatformId` é a plataforma do videogame.

### B.3. O que saiu de uso

| Em desuso | Use | Aqui |
|---|---|---|
| `musicKey` (Tonalidade) | `keyMode` | As duas aparecem lado a lado, sem marca (BF-13, PR 47) |
| `musicOpusNumber` | identificador do tipo `OpusNumber` | idem |
| `musicSerialNumber` | identificador do tipo `SerialNumber` | idem |
| `musicThematicNumber` | identificador do tipo `ThematicCatalogNumber` | idem |

### B.4. O que mudou de definição

`derivativeOf`, `derivedFrom` e `ensemble` tiveram o texto ou o uso revisto. A lista do Elzevir já está com a redação nova, porque sai do arquivo oficial.

### B.5. A extensão da LC, que o Elzevir quase não usa

A LC mantém à parte uma extensão própria, a **BFLC**, e as tabelas de conversão a usam em alguns pontos (o texto da publicação, quem licencia o registro, as características de quem criou). Ela não faz parte do BIBFRAME 3.0. O Elzevir usa um termo só dela, para o assunto sem controle. Recomendo **não** trazer o resto: a decisão do projeto é a ontologia oficial, e onde a tabela pede BFLC o Elzevir já tem o texto em coluna própria.

## Apêndice C: como testei, o que não verifiquei e as fontes

### C.1. Como testei

Compilei a versão auditada e rodei uma biblioteca temporária fora do repositório, pela tela e pela linha de comando. Ela tinha 15 registros e um leitor, todos inventados: livro (duas edições), tese, periódico, artigo, filme, disco, mapa, partituras, recurso eletrônico, obra rara e um livro só para testar preços. Já está desligada.

| Teste | Resultado |
|---|---|
| Comparar a ontologia do repositório com a que a LC publica hoje | Iguais: 228.032 bytes, mesma assinatura |
| Importar e exportar os 15 sem editar | Iguais, byte por byte |
| Preencher 224 campos pela tela e procurar cada um em cada saída | A tabela da [parte 2.3](#23-frente-1-bibframe-30) |
| Cruzar os campos que o Elzevir lê com as 19 planilhas de conversão da LC | 105 lidos; 78 com destino não lidos; 66 que a LC não converte |
| Gravar uma gráfica e um identificador na edição e no exemplar | Recusados sempre |
| Ligar um lugar de publicação a uma edição que já tinha dois | O texto foi trocado |
| Importar duas sonatas do mesmo compositor | Mesmo Hub |
| Importar a 2ª e a 3ª edição do mesmo livro | Duas Obras, mesmo Hub |
| Importar cinco jeitos de escrever um preço | Três entraram, dois ficaram vazios |
| Mudar a categoria de um leitor, e mudar só o telefone de outro | O campo extra sumiu nos dois |

Nada foi escrito no repositório além deste arquivo.

### C.2. O que não verifiquei

- **O oráculo.** O Koha de teste não foi ligado. Tudo o que digo dele foi lido no código.
- **Dados reais.** Não vi nenhum. Quantos registros da sua biblioteca têm `502` ou `511`, só o relatório do PR 3 dirá.
- **Bases grandes.** Não medi tempo nem tamanho com muitos registros.
- **Leitor de tela e celular.**
- **UNIMARC campo a campo.** Ele passa pelo MARC21, então perde pelo menos o que o MARC21 perde. Não testei cada material nele.
- **Se o Koha confere campos obrigatórios no servidor.** É o cenário O9.
- **Os contornos da parte 4.2.** Li na especificação e no código; não executei cada um.
- **A opinião de quem usa.** Nenhuma tela proposta foi mostrada a uma pessoa que cataloga ou atende.

### C.3. Fontes

**Library of Congress**, consultadas em 31/12/2026:

- Ontologia BIBFRAME 3.0.1: <https://id.loc.gov/ontologies/bibframe.rdf> e <https://id.loc.gov/ontologies/bibframe.html>
- Mudanças da versão 3.0: <https://github.com/lcnetdev/bibframe-ontology>
- Tabelas de conversão de MARC para BIBFRAME, série 3.x: <https://www.loc.gov/bibframe/mtbf/index.html>
- Documentação do BIBFRAME: <https://www.loc.gov/bibframe/docs/>
- Extensão BFLC: <https://id.loc.gov/ontologies/bflc.html>
- Campo `440`, fora de uso: <https://www.loc.gov/marc/bibliographic/bd440.html>
- Líder do MARC: <https://www.loc.gov/marc/bibliographic/bdleader.html>

**Lei:** LGPD, Lei 13.709/2018, artigos 5º, 6º e 14: <https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2018/lei/l13709.htm>

**Koha 26.05.06**, no código que o projeto usa como referência: `C4/Biblio.pm`, `cataloguing/addbiblio.pl`, `Koha/UI/Form/Builder/Biblio.pm`, `Koha/UI/Form/Builder/Item.pm` e `koha-tmpl/intranet-tmpl/prog/js/members.js`.

**No repositório:** `CLAUDE.md`; ADRs 0001, 0002, 0003, 0038, 0039 e 0046; `docs/specs/catalog/`; `docs/specs/marc/`; `docs/specs/circulation/patron-form.md` e `patron-attributes.md`; `docs/UI_BIBFRAME_INTERACTION_SPEC.md`; `docs/known-deviations.md`; doc 03; e `AUDIT_REGRAS.md`, do ramo `claude/audit-regras-ge31s1`, só para leitura.
