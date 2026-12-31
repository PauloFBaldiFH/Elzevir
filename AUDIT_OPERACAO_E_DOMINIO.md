# Auditoria de busca, interoperabilidade, negócio, integrações e operação

> **Situação:** fase 1 terminada, só leitura. Nenhum código, configuração ou dado do repositório foi mudado. Este arquivo é a única novidade do ramo, e não há PR aberto. A fase 2 só começa com a sua aprovação.
>
> **Commit auditado:** `d98f709522d93d74c17bbe87164c261f0585501d` (main em 31/12/2026, 8h09 de Brasília).
>
> **Conferência na main atual:** commit `accbaf43` (31/12/2026, 10h15 de Brasília).
>
> **Este repositório é público.** Dos quatro achados que são falhas de segurança (E-8, I-9, N-4 e O-11), aqui ficam só o título e a gravidade. Os detalhes estão na versão completa, entregue na conversa.
>
> **Onde está cada coisa:** 1 resumo · 2 achados · 3 campos MARC · 4 resultados dos testes · 5 o que ficou de fora · 6 lista para outras auditorias · 7 plano · 8 perguntas · anexo com os textos dos testes.

## Como ler

- **Defeito confirmado:** eu reproduzi o problema numa cópia minha do Elzevir.
- **Risco possível:** o código permite o problema, mas eu não o provoquei.
- **Melhoria:** funciona, mas atrapalha ou pode falhar em uso real.
- **Dúvida:** depende de uma escolha sua.
- **Gravidade:** *grave* (perda, dinheiro errado, vazamento ou sistema fora do ar), *alta* (atrapalha todo dia ou engana), *média* (atrapalha às vezes), *baixa*.

**Como foi testado.** Compilei uma cópia separada do commit acima e criei bibliotecas fictícias (382 registros para a busca, 307 com um campo MARC cada, 60 registros muito completos, 6.000 para importação). Nenhum Koha e nenhum serviço de fora foi acessado: servidores Z39.50 e SRU, máquinas de autoatendimento, e-mail, WhatsApp, nuvem, IA, disco cheio e queda de energia foram simulados no meu computador de teste. Os textos dos testes estão no anexo.

# 1. Resumo em uma página

**O Elzevir ainda não está pronto para ser o único sistema de uma biblioteca sem técnico.**

O dia comum funciona bem. Empréstimo, devolução, multas, compras e catálogo passaram por milhares de operações sem erro de conta e sem livro emprestado duas vezes. Sem edição, o MARC entra e sai igual, letra por letra. Nenhum dado de leitor saiu para a IA, para os registros do servidor ou para o catálogo público. Há uma exceção pequena, na recuperação de senha (E-8).

O que falha é o dia ruim: computador quebrado, banco estragado, disco cheio, atualização interrompida, data errada. Nos piores casos a cópia de segurança existe, mas é recusada, ou já foi trocada por uma vazia.

- **Dá para usar hoje** em ensaio acompanhado, com o sistema antigo ainda valendo e uma cópia diária guardada fora do computador.
- **Fica pronto** depois dos seis PRs obrigatórios da seção 7, dos obrigatórios da auditoria de segurança e de uma restauração de verdade, feita em outro computador.
- **Falta testar no Windows:** instalador, serviço e pastas com acento. Aqui só tenho Linux (seção 5).

São 56 achados: 10 graves, 13 altos, 27 médios e 6 baixos (três destes juntam vários itens pequenos). Quatro deles (B-13, I-11, I-12 e I-13) entraram depois da entrega, vindos do relatório do Codex e provados aqui. **Os 10 graves continuam na main de hoje** (seção 4.10).

| | O que acontece | Saída enquanto não corrige |
|---|---|---|
| **1. E-1** | Com e-mail ou WhatsApp configurado, a cópia não volta num computador novo. | Criar a variável da senha com qualquer valor antes de restaurar. |
| **2. O-1** | Banco estragado: a cópia boa é recusada. | Tirar os arquivos `elzevir.db*` da pasta, ligar, desligar e restaurar. |
| **3. O-2** | O arquivo do banco some: o servidor abre vazio, e as cópias vazias expulsam as boas. | Desligar na hora e restaurar. Guardar cópias em outro lugar. |
| **4. B-2** | Livro que chega com acento no formato antigo (MARC-8) só é achado por palavras sem acento, e o autor se repete. | Para importar: converter antes para UTF-8 com acentos juntos. Para o que já entrou, não há. |
| **5. B-1** | Depois de um disco cheio, cada livro emprestado some da busca. | Parar, apagar só a pasta `index`, ligar. |
| **6. N-1** | Livro digitado à mão e perdido: ninguém é cobrado, e o balcão não sabe. | Preencher "Preço de reposição padrão" na política. |
| **7. O-5** | Em servidor alugado, quem devolve à noite, no prazo, paga multa. | Escolher o fuso no painel e reiniciar. |
| **8. O-4** | Computador com data errada lança multas enormes e pode apagar nomes de leitores. | Conferir a data antes de ligar. O que foi lançado fica. |
| **9. B-3** | Um arquivo da busca estragado impede o sistema inteiro de ligar. | Apagar só a pasta `index` e ligar. |
| **10. O-3** | "Recuperar" uma atualização interrompida apaga o trabalho feito depois. | Fazer uma cópia antes de "Recuperar". |

**Logo depois destes:** uma caixa de e-mail cheia segura os avisos de todos (E-2), biblioteca nova não faz cópia sozinha (E-10) e corrigir um autor pode apagar dados vizinhos (I-6).

**Quem corrige:** O-1, O-2, O-3 e E-10 ficam no plano da auditoria de segurança, que os achou ou confirmou por conta própria. Os outros ficam no meu. Ela acrescenta um risco: numa queda de energia podem sumir até uns 30 segundos de trabalho (D1 de lá).

# 2. Achados por área

## 2.1 Busca, índice e relevância

O Elzevir guarda os dados no banco (SQLite) e mantém ao lado um **índice**, que é uma cópia arrumada para a busca. O índice pode sempre ser refeito a partir do banco: basta parar o servidor, apagar só a pasta `index` e ligar de novo (1 segundo para 382 registros). Por isso, nenhum problema desta parte perde dados. O que se perde é a **confiança**: o livro existe e a busca diz que não.

### B-1. Depois de um disco cheio, livros somem da busca e a tela diz que está tudo certo

**Defeito confirmado · grave**

- **Onde:** `crates/elzevir-search/src/lib.rs:804` (`apply`), e a mesma forma em `lone_works.rs:165`, `subscriptions.rs:253`, `acquisitions.rs:460`, `authorities.rs:304` e `pages.rs:197`.
- **O que acontece:** quando gravar no índice falha uma vez, o gravador fica quebrado por dentro e ninguém o reinicia. Ele continua apagando a versão antiga de cada livro mexido, mas não grava a nova.
- **Como reproduzi:** disco de 70 MB cheio, algumas edições (recusadas com aviso, como deve ser), espaço liberado, 10 empréstimos. Dos 10 títulos emprestados, a busca passou a achar **0**. Reiniciar não resolveu. A tela de saúde dizia "Nenhuma: a busca tem todas as mudanças" e, na mesma página, "371 na busca e 382 no banco".
- **Quando acontece:** quando a gravação ainda cabe no banco e já não cabe no índice. Se o disco acaba antes, a edição é recusada e nada quebra. De seis quantidades de espaço livre que testei na main atual, três causaram o problema.
- **No dia a dia:** cada livro emprestado, devolvido ou corrigido depois do problema some da busca da equipe e do público. Um antivírus que trave um arquivo no Windows faria o mesmo.
- **Contorno hoje:** parar o servidor, apagar só a pasta `index`, ligar de novo. Os 10 voltaram.
- **Correção:** chamar `rollback()` quando a gravação falhar, o que recria o gravador, nos seis índices; e registrar a causa no log.
- **Testes:** gravar com a pasta do índice sem espaço, liberar, gravar de novo e conferir que o livro aparece. Um teste por índice.
- **Tentei provar o contrário:** repeti com outro disco e outra ordem de passos, e esperei 12 segundos por tentativa. O resultado foi o mesmo.

### B-2. Registros com acentos em formato separado não são achados

**Defeito confirmado · grave**

- **Onde:** `crates/elzevir-app/src/import/mod.rs:621` (`to_model`) e `crates/elzevir-sources/src/z3950_client.rs:509`; filtros da busca em `crates/elzevir-search/src/schema.rs:285`. A própria especificação lista essa etapa como não feita (`docs/specs/marc/character-conversion.md`, linha 82).
- **O que acontece:** um "ã" pode ser guardado como uma letra só ou como "a" mais "~". Na tela são iguais. Os sistemas antigos usam o MARC-8, e a conversão do Elzevir deixa os acentos separados. A busca não junta as duas formas.
- **Como reproduzi:** importei o mesmo livro em UTF-8 e em MARC-8. O primeiro é achado. O segundo não é achado por "educação ambiental", nem por "educacao ambiental", nem pelo autor "Antônio Gonçalves", na equipe e no catálogo público. Repeti copiando de um servidor Z39.50 de mentira pela tela "Buscar nas fontes": "Contos do sertão" foi salvo e só aparece para quem digita "contos". Um arquivo MARCXML com acentos separados dá no mesmo.
- **No dia a dia:** a pessoa copia o registro de outra biblioteca, salva, vê o livro na tela e depois não o acha mais. Também nascem **autores repetidos** que parecem idênticos na lista ("Antônio Gonçalves Araújo" duas vezes).
- **Koha:** junta os acentos (forma NFC) por padrão, segundo a [documentação do módulo de caracteres](https://perldoc.koha-community.org/C4/Charset.html).
- **Correção em dois passos:** (1) a busca passa a juntar os acentos antes de comparar, o que conserta também o que já está gravado; o índice se refaz sozinho, na ida e na volta (testei); (2) os registros passam a entrar já com os acentos juntos. Arrumar os autores repetidos que já existem mexe no banco e fica como pergunta (seção 8).
- **Testes:** o mesmo registro em MARC-8 e em UTF-8 precisa dar o mesmo título gravado, a mesma autoridade e a mesma busca, por arquivo e por Z39.50.

### B-3. Um arquivo do índice estragado impede o servidor inteiro de ligar

**Defeito confirmado · grave**

- **Onde:** `crates/elzevir/src/main.rs:667` (`open_indexes`) e `crates/elzevir-search/src/lib.rs:124` (`open`).
- **O que acontece:** estraguei o índice de 9 formas. Em 2 (pasta ou arquivo principal sumidos) ele se refez sozinho. Nas outras 7 o Elzevir não liga: balcão, catálogo público e administração ficam fora do ar por causa de um arquivo que pode ser refeito em segundos. Basta estragar o índice das páginas do portal.
- **Como reproduzi:** apaguei, cortei, zerei ou embaralhei um arquivo da pasta `index` de cada vez, e liguei de novo.
- **No dia a dia:** a biblioteca inteira para até alguém descobrir qual pasta apagar.
- **O que a pessoa vê:** uma linha em inglês técnico, como `Data corrupted: Meta file cannot be deserialized`. O log diz só `server.failed`. Como serviço, ele tenta de novo a cada 5 segundos para sempre. A tela de saúde diz "Quem cuida do servidor refaz o índice da busca", mas não há comando nem passo a passo escrito.
- **Correção:** ao abrir, se um índice estiver estragado, pôr a pasta de lado, refazer a partir do banco e registrar isso no log e na tela de saúde. Escrever os passos em `docs/operations.md`.
- **Regra escrita que muda:** `search.md`, casos de borda, item 3, manda dar erro quando a marca do índice está ilegível, em vez de recomeçar calado. A correção recomeça, mas avisa no registro e na tela.
- **Testes:** as 9 formas de estrago, com o servidor ligando em todas.

### B-4. Depois de uma queda de energia, a busca pode ficar atrasada em silêncio

**Defeito confirmado · alta**

- **Onde:** `crates/elzevir-app/src/search.rs:1282` (`index_pending_until`) e a tabela `effect_outbox` em `crates/elzevir-store/src/schema.rs:38`.
- **O que acontece:** por uma decisão já registrada, o banco pode perder os últimos segundos numa queda de energia. O índice pode ter guardado esses segundos. Aí o índice acha que está à frente e ignora as próximas mudanças, tantas quantas foram perdidas.
- **Como reproduzi:** simulei a perda das 5 últimas gravações de 25. A busca continuou mostrando um título que não existe mais no banco. A primeira edição feita depois da "queda" não entrou na busca nem depois de reiniciar. Só voltou ao normal após mais 5 edições. A saúde disse o tempo todo que estava tudo em dia.
- **No dia a dia:** o livro cadastrado ou corrigido depois da queda não aparece na busca, e nada avisa.
- **Correção:** ao ligar, comparar a posição do índice com a do banco. Se o índice estiver à frente, refazê-lo. É uma verificação rápida.
- **A causa:** a auditoria de segurança (D1) propõe que o banco grave no disco antes de confirmar na tela. Com isso, este caso deixa de acontecer no uso normal.
- **Testes:** o mesmo corte do arquivo de gravações, conferindo que a primeira edição depois aparece.

### B-5. Procurar pelo título original não acha a tradução

**Defeito confirmado · alta**

- **Onde:** campos montados para a busca (`docs/specs/catalog/search.md`, item 2, e `crates/elzevir-search`). O título uniforme (`130`, `240`, `730`), o título original no elo de tradução (`765`) e o título de uma obra contida (`700 $t`) não entram.
- **Como reproduzi:** "O velho e o mar" com `240 The old man and the sea`. Procurar "old man and the sea" dá zero na equipe e no público. O mesmo com `130`, `730`, `765` e `700 $t`. Quando o título original está em nota (`500`) ou em outro título (`246`), a busca acha.
- **No dia a dia:** as regras de catalogação mandam pôr o título original justamente nesses campos. O leitor que conhece o livro pelo nome original conclui que a biblioteca não tem.
- **Correção:** incluir esses títulos no campo de "outros títulos" da busca. O índice se refaz sozinho.
- **Testes:** um registro por campo, achado na equipe e no público.

### B-6. Plurais irregulares não se encontram

**Defeito confirmado · alta**

- **Onde:** `crates/elzevir-search/src/schema.rs:285` (`register_tokenizers`).
- **O que acontece:** de 26 pares de singular e plural, só 10 se encontram. "Gato" acha "gatos", mas "ação" não acha "ações", "animal" não acha "animais", "papel" não acha "papéis", e o mesmo com pão, leão, canção, coração, nação, jovem, homem, fácil, difícil, imóvel, lençol, hotel e sol.
- **Como reproduzi:** dois livros para cada palavra, um com o singular no título e outro com o plural, e as duas buscas.
- **No dia a dia:** quem procura "animal" não vê "Animais da caatinga", e nada avisa. São palavras muito comuns em português.
- **Correção:** somar um passo que troca o plural pelo singular (`ões`→`ão`, `ais`→`al`, `éis`→`el`, `ens`→`em`) antes dos que já existem. A decisão registrada, de tirar o acento antes de reduzir a palavra (`search.md`, §4), foi medida, está certa e continua. Numa simulação, esse passo simples levou de 10 para pelo menos 21 dos 26 pares.
- **Testes:** os 26 pares, e a lista de comparação com o Koha que o projeto já tem, para não piorar o resto.

### B-7. O livro aparece por último quando existem guias de estudo sobre ele

**Defeito confirmado · alta**

- **Onde:** `crates/elzevir-search/src/lib.rs:689` (`run`, ordem por relevância).
- **Como reproduzi:** 5 clássicos, cada um com 2 edições e 6 livros sobre ele. Procurando o título exato, com ou sem o autor, o livro ficou **sempre nas posições 7 e 8 de 8**. Em primeiro vinha "Vidas secas comentado". Entre aspas, o livro sobe.
- **No dia a dia:** quem procura o livro vê primeiro seis guias de estudo. Num celular, pode nem chegar a ele.
- **Motivo:** o livro *sobre* a obra repete o título também no assunto e na nota, e soma mais pontos.
- **Correção:** dar um peso forte para o título igual ao que foi digitado, e um peso médio para o título que começa assim.
- **Testes:** os 10 casos acima, com o livro nas duas primeiras posições.

### B-8. Ao virar a página, livros se repetem e outros são pulados

**Defeito confirmado · média**

- **Onde:** `crates/elzevir-search/src/lib.rs:712`. A especificação (`search.md`, item 6) promete desempate pelo número da edição. O código faz isso em todas as ordens, menos na de relevância.
- **Como reproduzi:** 240 livros com a mesma relevância. Com um leitor sozinho, tudo certo. Com **um** empréstimo no balcão a cada virada de página, em 12 páginas 6 livros apareceram duas vezes e 6 nunca apareceram, em 4 de 4 tentativas. Com 3 empréstimos por virada, foram 26 e 26. Em leituras curtas, de 3 páginas, não aconteceu.
- **No dia a dia:** quem lê uma lista longa pode concluir que a biblioteca não tem um livro que ela tem.
- **Correção:** desempatar pelo número da edição, como já está escrito.
- **Vizinho:** a lista de trabalho da equipe também ordena sem desempate (`crates/elzevir-store/src/worklist.rs:116`). A auditoria de código achou, e se corrige junto.
- **Testes:** ler 12 páginas com empréstimos no meio, sem repetição e sem falta.

### B-9. Um registro ilegível para a busca de todos os outros

**Defeito confirmado · média (raro)**

- **Onde:** `crates/elzevir-app/src/search.rs:1330`.
- **O que acontece:** se um registro não puder ser lido (dano no banco ou volta a uma versão antiga), nenhuma mudança posterior entra na busca. A tela de saúde avisa que falhou, mas o log não diz qual registro nem por quê. A lista da equipe que contém esse registro responde erro.
- **Como reproduzi:** estraguei o título de um registro direto no banco e editei outro. A edição do outro não entrou na busca.
- **No dia a dia:** a equipe cadastra e corrige, e nada novo aparece na busca até alguém achar o registro ruim.
- **Correção:** pular o registro, dizer o número dele no log e na saúde, e seguir com os outros.
- **Testes:** um registro estragado de propósito e uma edição em outro, que precisa aparecer.

### B-10. Zero resultados por uma palavra pequena trocada ou pelo ano

**Melhoria · média**

- **Onde:** `crates/elzevir-search/src/lib.rs:439` (`query`), que exige todas as palavras.
- **O que acontece:** "capitães **de** areia", "história **da** brasil", "memórias póstumas **do** brás cubas", "**o** iracema", "**livro** iracema" e "iracema **2001**" dão zero, sem sugestão. A sugestão de grafia só corrige palavras que não existem.
- **No dia a dia:** o leitor lembra o título quase certo e sai achando que a biblioteca não tem o livro.
- **Correção:** quando der zero, tentar de novo sem as palavras de ligação e sem o ano, avisando na tela: "Nada com todas as palavras. Mostrando resultados sem 'de'". A regra de exigir todas as palavras (`search.md`, item 5) continua valendo na primeira tentativa.
- **Testes:** as seis buscas acima, com o livro certo no topo e o aviso na tela.
- **O que já está bom:** erros comuns de digitação. 33 de 37 foram resolvidos ou sugeridos.

### B-11. Junções, hífens e números escritos de outro jeito

**Melhoria · baixa**

- **Onde:** `crates/elzevir-search/src/schema.rs:285` (`register_tokenizers`) e `lib.rs:439` (`query`).
- **O que acontece:** não se encontram guardachuva e guarda-chuva, autoajuda e auto-ajuda, micro-organismo e microrganismo, wifi e wi-fi, "dom pedro 2" e "Dom Pedro II", "século 20" e "século XX". Já "ISBN 978…" com a palavra ISBN na frente e o código de barras em minúsculas (no público) dão zero. "C++" traz 295 resultados, com o certo em 1º ou 2º.
- **No dia a dia:** acontece pouco, e quase sempre outra palavra do título resolve.
- **Correção:** tirar a palavra "ISBN" da frente e aceitar minúsculas no código de barras é simples. O resto pode ficar para uma lista de equivalências.
- **Testes:** cada par da lista acima.

### B-12. O filtro do catálogo público conta famílias, e a lista conta edições

**Melhoria · média (a contagem é uma decisão registrada)**

- **Onde:** `crates/elzevir-search/src/lib.rs:897` (`facets`).
- **O que acontece:** na mesma tela aparece "13 resultados" e, ao lado, "4 famílias". O filtro "Português (4)" leva a 9 resultados, e o do autor "(1)" leva a 10. A decisão está em `facets.md`, item 2, e não a reabro.
- **No dia a dia:** o leitor acha que o número está errado.
- **Correção:** escrever "4 obras" no filtro ou mostrar os dois números. Na equipe a conta fecha, porque a lista também é por família.
- **Testes:** cada filtro, com a palavra certa ao lado do número.

### B-13. A busca aproximada não acha uma palavra longa com um erro só

**Defeito confirmado · média** · apontado pelo relatório do Codex, provado aqui na main de 31/12 (`2f92e826`)

- **Onde:** `crates/elzevir-search/src/fields.rs:212` (`approximate`).
- **O que acontece:** na busca avançada, modo "Aproximada", a regra escrita promete até dois erros em palavras de oito letras ou mais (`advanced-search.md`, item 42). O programa conta os erros sobre a palavra já reduzida ("computador" em vez de "computadores"). Erro no fim da palavra impede a redução, e a conta passa de dois.
- **Como reproduzi:** "computadorez" não acha "computadores", "bibliotexaz" não acha "bibliotecas" e "microbibliotexaz" não acha "microbibliotecas". "microbibliotexas", com a troca no meio, acha.
- **No dia a dia:** quem escolheu a busca que perdoa erros recebe zero resultados e conclui que o livro não existe.
- **Correção:** comparar também com a palavra inteira, sem reduzir.
- **Testes:** um e dois erros no começo, no meio e no fim de palavras longas, no singular e no plural.

### O que foi bem na busca

- Com e sem acento, maiúsculas e minúsculas: 14 de 14 buscas iguais.
- ISBN com e sem hífen, com espaço, ISBN-10, autor na ordem direta ou invertida: tudo certo.
- Filtros: 226 combinações clicadas e conferidas sem erro de conta (fora a diferença do B-12).
- **Desligar no meio do trabalho:** 4.640 operações ao acaso com 25 cortes bruscos do servidor. O índice ficou igual a um refeito do zero em 120 comparações. Parada normal em 0,1 segundo.

## 2.2 Interoperabilidade (MARC21, Z39.50, SRU, OAI-PMH, SIP2 e API)

A base é boa: **sem edição, o MARC entra e sai igual, byte por byte**. Foram 307 campos MARC21 e 3.278 subcampos, sem nenhuma perda. O registro original fica guardado inteiro. Os problemas aparecem em três momentos: quando o arquivo não vem perfeito, quando alguém edita, e quando um dado importado não tem lugar na tela.

### I-1. Um registro com defeito impede o arquivo inteiro de entrar pela tela

**Defeito confirmado · alta**

- **Onde:** importação pela tela, `crates/elzevir/src/import_service/` (preparação do lote).
- **Como reproduzi:** 10 registros, o quinto com o tamanho errado. Pela linha de comando entram 9, e o programa diz qual falhou. Pela tela, nada entra: "A origem ou as escolhas precisam de revisão. Detalhes: record 5 at byte 672: leader declares 175 bytes but the record has 168", em inglês, sem opção de pular.
- **Outros formatos:** o mesmo acontece com MARCXML e com o texto do MarcEdit. E um MARCXML sem o endereço do padrão (*namespace*) no começo é recusado com "unsupported or inconclusive input", que não diz o que falta.
- **No dia a dia:** numa biblioteca sem técnico, um registro ruim em 5.000 trava a migração.
- **Correção:** listar os registros ilegíveis na prévia, com número e motivo em português, e permitir seguir sem eles.
- **Testes:** os 9 arquivos com defeito do anexo, pela tela.

### I-2. Arquivos com uma quebra de linha entre os registros são recusados

**Defeito confirmado · alta**

- **Onde:** `crates/elzevir-marc/src/reader.rs:80`.
- **Como reproduzi:** 10 registros separados por quebra de linha. Só o primeiro entra pela linha de comando, e nenhum entra pela tela.
- **Por que importa:** muitos programas salvam assim. A biblioteca Perl que o Koha usa joga fora esses caracteres antes de ler cada registro (`$usmarc =~ s/^[ \x00\x0a\x0d\x1a]+//`, em [MARC::File::USMARC](https://cpancover.com/latest/MARC-Record-2.0.7/blib-lib-MARC-File-USMARC-pm.html)). Ou seja, o arquivo que entra no Koha não entra no Elzevir.
- **Correção:** ignorar espaços, zeros e quebras de linha antes de cada registro, como o Koha.
- **Testes:** o arquivo acima com `\n`, com `\r\n` e com `\x1a` no fim.

### I-3. Uma nota longa faz o registro sair como "apagado" para as outras bibliotecas

**Defeito confirmado · alta**

- **Onde:** `crates/elzevir-web/src/catalog.rs:1110`, exportação completa e OAI-PMH (`docs/specs/opac/oai-pmh.md`, item 18, que manda devolver "apagado").
- **O que acontece:** o formato antigo do MARC não aceita campo acima de 9.999 bytes nem registro acima de 99.999. O Elzevir aceita salvar uma nota de sumário maior que isso, sem avisar. Depois:
  - quem coleta pelo OAI-PMH recebe o registro marcado como **apagado**, e o catálogo coletivo o remove, embora o livro exista;
  - baixar o MARC21 dá erro 500 em inglês, e o **MARCXML também**, embora ele não tenha esse limite;
  - a exportação completa deixa o registro de fora;
  - na entrada, um MARCXML com uma nota dessas é recusado inteiro.
- **Como reproduzi:** 12 notas de sumário em um registro e uma nota de 12.000 letras em outro.
- **No dia a dia:** a biblioteca parceira para de mostrar o livro, e ninguém daqui fica sabendo.
- **Correção:** repartir sumário e resumo longos em campos repetidos, o que o MARC permite; tirar o limite do MARCXML; e, no OAI-PMH, pular o registro em vez de dizer que foi apagado.
- **Testes:** os dois registros, em todos os formatos.

### I-4. Dados importados que não aparecem em tela nenhuma nem na busca

**Defeito confirmado · alta**

- **Onde:** `crates/elzevir-app/src/marc_mapping/instance.rs` e `notes.rs`, que leem só os campos com lugar no modelo.
- **O que acontece:** testei 87 campos comuns com um texto reconhecível em cada um. Todos voltam na exportação, mas **39 não aparecem** na ficha da equipe, no catálogo público nem na busca, e não podem ser editados. A importação não avisa. Ao copiar um registro de outra biblioteca, um aviso existe ("Não veio, porque este catálogo não tem lugar para isso"), mas na importação de arquivo não.
- **Os que mais fazem falta:** `502` (nota de tese, dissertação e TCC), `508` e `511` (equipe técnica e elenco de filmes), `518` (data e local de gravação), `586` (prêmios), `255` (escala de mapas), `506` e `540` (restrições de acesso e de uso), `538` (requisitos do sistema), `730`, `800` e `810` (entradas por título e por série de autor), `720`, `752`, `028`, `088` e `086`. A lista completa está na seção 3.
- **No dia a dia:** a biblioteca de uma faculdade importa as dissertações e o leitor não acha nenhuma pelo nome da universidade.
- **Correção:** (1) na importação, contar e listar os campos sem lugar; (2) dar lugar primeiro às notas `502`, `508`, `511`, `518`, `586`, `506`, `538` e `540`, que têm classe no BIBFRAME; (3) enquanto isso, mostrar na ficha da equipe "Outros dados do registro original", só para leitura.
- **Dependência:** o repositório acadêmico (U-05), que está sendo feito em outro chat, deve usar a `502`. Convém combinar antes.
- **Testes:** a tabela da seção 3 vira teste automático, e só pode encolher.

### I-5. Arquivos em Latin-1 entram com letras trocadas

**Defeito confirmado · alta**

- **Onde:** `Record::marc21_to_utf8`, usado em `crates/elzevir-app/src/import/mod.rs:621`.
- **Como reproduzi:** um arquivo em ISO-8859-1, comum em sistemas brasileiros antigos. "Educação ambiental na praça" vira "Educaȯ̂ ambiental na praȧ". A tela de importação não deixa escolher a codificação, só a de planilhas deixa. O Koha faz a mesma confusão quando não sabe, mas oferece a escolha.
- **No dia a dia:** a biblioteca traz o acervo do sistema antigo e só percebe com tudo já dentro. Dá para desfazer a importação, mas para repetir do jeito certo é preciso converter o arquivo em outro programa.
- **Correção:** campo "Acentos do arquivo: descobrir sozinho, UTF-8, MARC-8, Latin-1", e um aviso quando o texto convertido tiver combinações que não existem em português.
- **Testes:** as seis combinações da seção 4.2.

### I-6. Corrigir um campo pela tela apaga dados vizinhos sem avisar

**Defeito confirmado · alta** (não é grave porque o registro original continua guardado)

Fiz 58 edições pela tela, uma por registro, e comparei o MARC antes e depois. O campo editado muda como pedido, e nenhum outro campo de dado é tocado. O que se perde fica **dentro do mesmo campo**, e a tela não mostra que existia:

- **Corrigir o nome de um autor na ficha da obra** apaga o segundo papel dele (`$e ilustradora`, `$4 ill`). A especificação (`marc21-mapping.md`, §1.5, item 4a) promete que não. Corrigir pela coluna de Autoridades funciona bem: 40 de 40 registros mantiveram tudo. Causa: a ficha não envia o termo do papel, e `renamed.rs:21` (`contribution`) entende que o papel mudou.
- **Trocar só o papel** apaga o número de autoridade (`$0`), embora o nome seja o mesmo.
- **Mudar qualquer idioma** troca o indicador de "é tradução" (`041 1_`) para "não é tradução" (`0_`), mesmo com o idioma original presente. Causa: `export/mod.rs:667` (`write_languages`) grava sempre `0`. A especificação diz o contrário.
- **Mudar lugar, editora ou data** quando há dois lugares e duas editoras desfaz os pares: "São Paulo : Farol ; Lisboa : Cais" vira "São Paulo ; Lisboa : Farol : Cais".
- **Trocar o código de barras** de um exemplar apaga a origem (`952 $e`, fornecedor), entre outros.
- **ISBN:** mudar "(brochura)" apaga o preço (`$c`).
- **Nome de entidade:** corrigir "Editora Farol. Departamento de Arte" junta a unidade ao nome.

O registro original continua guardado no banco, então nada disso se perde de vez. Mas não há tela para recuperar.

- **Onde:** `crates/elzevir-app/src/marc_mapping/export/`, nos arquivos citados acima.
- **No dia a dia:** quem corrige uma letra no nome perde, sem saber, a informação de que a pessoa também ilustrou o livro.
- **Correção:** começar pelos três primeiros itens, que contrariam a especificação e são pequenos.
- **Testes:** as 58 edições viram teste, cada uma dizendo o que pode mudar.

### I-7. A exportação completa termina com "sucesso" mesmo quando faltam registros, e escreve por cima do arquivo bom

**Defeito confirmado · média**

- **Onde:** `crates/elzevir/src/catalog_cli.rs` (`export`).
- **Como reproduzi:** exportei por cima de um arquivo anterior com 2 registros que não cabem no MARC. O arquivo antigo foi substituído por um com 58 de 60, e o programa terminou com código 0. Quem agenda essa exportação não fica sabendo.
- **No dia a dia:** a biblioteca acha que guardou o catálogo inteiro, e faltam livros.
- **Correção:** gravar em arquivo temporário, trocar só no fim, e terminar com um código próprio quando faltar registro.
- **Testes:** exportar com falha no meio e conferir que o arquivo antigo continua lá.

### I-8. Se o servidor cair durante a confirmação de um lote, parte entra e não há como continuar

**Defeito confirmado · média**

- **Onde:** `crates/elzevir/src/import_service/` e a página do lote em `/equipe/acervo/importar`.
- **Como reproduzi:** 3.000 livros confirmados pela tela, servidor derrubado depois de um segundo. Entraram 160, todos inteiros. O lote fica em "Confirmação interrompida", não diz quantos entraram, e a única saída é apagar o lote.
- **O que a pessoa tenta em seguida:** importar o mesmo arquivo de novo. É recusado, porque 160 códigos de barras já existem (I-1).
- **A saída que existe:** em "Ver as importações já feitas", a importação aparece como "Não terminou; 160 registros entraram", com o botão de desfazer. Desfaz-se e começa-se de novo. A página do lote não aponta para lá.
- **Correção:** o lote dizer quantos entraram e oferecer "Continuar", como já existe na importação de planilhas e outras origens. No mínimo, um link para desfazer.
- **Testes:** cair no começo, no meio e no fim, e continuar sem repetir.

### I-9. Conexões das máquinas de autoatendimento

**Risco possível · média**

Detalhes só na conversa, porque é uma falha de segurança.

### I-10. Registro novo sai sem a data de entrada e, sem a sigla da biblioteca, sem número

**Melhoria · baixa**

- **Onde:** `crates/elzevir-app/src/marc_mapping/export/admin.rs` (`write`).
- **O que acontece:** no MARC de um registro criado aqui, as 6 primeiras posições do `008` saem em branco. Sem a sigla da biblioteca configurada, não há `001`, `003` nem `040`.
- **No dia a dia:** quem recebe não reconhece o registro numa segunda remessa e pode ficar com o livro duas vezes.
- **Correção:** gravar a data de criação, e a tela de exportar avisar que falta a sigla.
- **Testes:** exportar um livro criado na tela, com e sem a sigla.

### I-11. Em arquivo Latin-1, a palavra que termina em letra com acento perde a letra

**Defeito confirmado · alta** · apontado pelo relatório do Codex, provado aqui na main de 31/12 (`2f92e826`)

- **Onde:** `crates/elzevir-marc/src/charset/marc8.rs:82` (`run`).
- **O que acontece:** é o mesmo engano do I-5, mas aqui o texto some. O programa lê o "é" como um acento à espera da letra seguinte. No fim do campo não há letra seguinte, e ele joga o sinal fora sem contar o problema.
- **Como reproduzi:** "Café" virou "Caf", "Sofá" virou "Sof" e "Maré, José" virou "Mar,̌ Jos". A cópia guardada do registro e a exportação saem iguais. A prévia diz "0 problemas" e deixa o lote pronto.
- **No dia a dia:** títulos e nomes entram mutilados, e o original correto fica só no arquivo de origem. Guarde esse arquivo. Dá para desfazer a importação.
- **Saída enquanto não corrige:** converter o arquivo para UTF-8 antes de importar, por exemplo no MarcEdit.
- **Correção:** contar o acento que ficou sem letra como sinal de que o texto não é MARC-8, e avisar na prévia.
- **Testes:** palavras terminadas em á, é, ã e ç, sozinhas e no meio do campo, junto com as seis combinações do I-5.

### I-12. Comparar por número de controle não avisa quando a ficha não diz de que biblioteca veio

**Melhoria · média** · apontado pelo relatório do Codex, provado aqui na main de 31/12 (`2f92e826`)

- **Onde:** `crates/elzevir-store/src/matching.rs:203` (`by_control_number`).
- **O que acontece:** sem o campo `003`, o número do `001` não vale para comparar, porque duas bibliotecas podem ter o mesmo número. Isso é de propósito e está certo. O que falta é dizer: tudo entra como novo, e o relatório não conta quantas fichas ficaram sem a chave.
- **Como reproduzi:** importei cinco fichas duas vezes, com "comparar por número de controle". Sem `003`, ficaram dez livros. Com `003`, cinco.
- **No dia a dia:** a pessoa acha que se protegeu dos repetidos e fica com o acervo em dobro.
- **Correção:** a prévia e o relatório dizem "5 fichas sem a sigla da biblioteca (003): não foram comparadas".
- **Testes:** arquivo com todas, algumas e nenhuma ficha com `003`.

### I-13. Confirmar de novo um lote que já entrou dá um erro de arquivo

**Defeito confirmado · baixa** · apontado pelo relatório do Codex, provado aqui na main de 31/12 (`2f92e826`)

- **Onde:** `crates/elzevir/src/import_batches/mod.rs:762` (`io_error`).
- **O que acontece:** a segunda confirmação responde "cannot access private import files: No such file or directory", em inglês. Nada entra duas vezes. Provei pela linha de comando.
- **No dia a dia:** quem não tem certeza se o lote entrou lê um erro e pode mandar tudo de novo por outro caminho.
- **Correção:** responder "este lote já entrou, é a importação número tal".
- **Testes:** confirmar duas vezes, e confirmar um lote que nunca existiu.

### O que foi bem na interoperabilidade

- **Fontes externas com defeito:** 21 comportamentos ruins simulados (lenta, muda, cortada no meio, lixo, resposta gigante, erros 404, 429, 500 e 503). Todos terminaram no prazo, com o motivo e sem deixar nada pela metade.
- **SIP2:** 640 empréstimos e devoluções ao mesmo tempo, por 8 máquinas e 4 balcões, sem nenhum exemplar emprestado duas vezes. Mensagens quebradas não derrubam a conexão. O mesmo pagamento mandado duas vezes, com número, é lançado uma vez só.
- **API pública:** 400 pedidos bons e ruins, todos dentro do contrato, nenhum erro interno.
- **Servidor Z39.50 e SRU da biblioteca:** 150 mensagens de lixo e 12 buscas malformadas, e ele seguiu respondendo.
- **Arquivos perigosos:** um MARCXML feito para ler arquivos do servidor e outro feito para esgotar a memória foram recusados.
- **UNIMARC**, usado em Portugal e na França, entra com os acentos certos, em UTF-8 e no código antigo dele (ISO 5426).
- **Privacidade nas cópias públicas:** doador, preço, fornecedor, notas internas e campos locais **não saem** por SRU, OAI-PMH, API nem pela tela. Conferi 15 dados sigilosos em 6 saídas.

## 2.3 Multas, aquisições, patrimônio e relatórios

**As contas estão certas.** Foi a parte mais sólida da auditoria:

- **Dinheiro:** 2.834 operações sorteadas nas contas dos leitores (cobrar, pagar em partes, perdoar, dar desconto, reembolsar, estornar), com 163 cliques repetidos de propósito. Comparei cada linha com um cálculo meu, feito à parte: nenhuma diferença e nenhuma cobrança dobrada.
- **Multas por atraso:** 5.208 comparações com o relógio adiantado dia a dia, com dias fechados, carência, teto, períodos e pagamentos no meio do atraso: nenhuma diferença.
- **Bloqueio:** quem deve 5,00 passa com confirmação; quem deve 5,01 não leva. Pagou, liberou na hora.
- **Aquisições:** recebimento em partes, clique duplo, desfazer e verba bateram com as minhas somas.
- **Arquivos:** a lista de 150.120 exemplares sai em 2,6 segundos, com 20 MB, sem atrasar o balcão.

Os problemas são de aviso e de apresentação, com uma exceção séria, a N-1.

### N-1. Livro cadastrado à mão e perdido: ninguém é cobrado e o balcão não fica sabendo

**Defeito confirmado · grave** (já avisado)

- **Onde:** `crates/elzevir-web/src/items.rs:88` (colunas da grade de exemplares) e `crates/elzevir-web/src/item_status.rs`, `rule_notices`.
- **O que acontece:** o exemplar tem dois preços, "Preço" e "Preço de reposição". A cobrança do perdido usa só o segundo, que a grade não mostra nem deixa preencher. Ele só é gravado na importação, no recebimento de uma compra ou na alteração em lote. Para o livro digitado à mão, marcar como perdido encerra o empréstimo e diz apenas "Salvo. O empréstimo foi encerrado."
- **Como reproduzi:** exemplar com "Preço" 45,00, emprestado e marcado como perdido. O leitor não ficou devendo nada.
- **No dia a dia:** a biblioteca fica sem o livro e sem o dinheiro, e só descobre se alguém conferir a conta do leitor.
- **Tentei me provar errado:** com o preço de reposição preenchido, ou com um preço padrão na política, a cobrança sai certa. O defeito é só a falta do campo e do aviso.
- **Contorno que testei:** em Administração › Regras de circulação, escolher a política e preencher "Preço de reposição padrão".
- **Correção:** mostrar "Preço de reposição" na grade e, quando nada for cobrado, dizer: "Nada foi cobrado: este exemplar não tem preço de reposição e a política não tem preço padrão", com o caminho para cobrar.
- **Testes:** exemplar com um preço, com o outro, com os dois, com o padrão da política e sem nenhum.

### N-2. O Histórico não mostra valor nem motivo do reembolso, do desconto e do estorno

**Defeito confirmado · média**

- **Onde:** páginas de Histórico do leitor e da linha da conta, `crates/elzevir-app/src/trail/`.
- **O que acontece:** pagamento e perdão aparecem com valor e unidade ("admin · BAI, Pago 6,00"). Já "Reembolso de uma cobrança", "Desconto em uma cobrança", "Crédito estornado" e "Cobrança manual lançada" aparecem sem valor e sem motivo. O mesmo vale para permissões: "Perfil salvo" não diz quais foram dadas ou tiradas. O banco guarda tudo, só a tela não mostra.
- **Como reproduzi:** fiz uma ação de cada tipo e comparei o Histórico com o banco.
- **No dia a dia:** são as ações que mais precisam de conferência. Hoje, para saber quem ganhou o direito de perdoar multa, é preciso abrir o banco.
- **Correção:** escrever o valor, o motivo e a unidade nessas linhas, e a lista "ganhou" e "perdeu" nos perfis.
- **Testes:** uma linha de cada tipo, com o texto esperado.

### N-3. Planilhas dos relatórios abrem tortas no Excel brasileiro

**Defeito confirmado · média** (simulado no LibreOffice com as regras do Excel em português; não testei no Excel)

- **Onde:** `crates/elzevir-web/src/inventory.rs:400` e `crates/elzevir-web/src/reports.rs:655`.
- **O que acontece:** esses arquivos usam vírgula entre as colunas e não avisam que são UTF-8. O Excel em português [espera ponto e vírgula](https://learn.microsoft.com/en-us/archive/blogs/calvin_hsia/export-your-data-to-excel-using-csv-and-all-data-appears-in-one-column). Tudo cai numa coluna só, com "Ação" virando "AÃ§Ã£o".
- **Quais:** relatórios fixos, lista de exemplares, inventário, conferência de números de chamada, pedidos atrasados e histórico de leitura. O estúdio de relatórios e as etiquetas já fazem certo.
- **No dia a dia:** quem presta contas arruma a planilha à mão, toda vez.
- **O que já está bom:** aspas, vírgulas e quebras de linha nos títulos, proteção contra fórmulas e os mesmos números da tela.
- **Correção:** usar nesses arquivos o mesmo gravador do estúdio de relatórios.
- **Regra escrita que muda:** `inventory.md`, item 12, pede vírgula no arquivo do inventário.
- **Testes:** abrir cada arquivo com as regras brasileiras e comparar as colunas.

### N-4. Proteção da trilha

**Risco possível · média**

- **O que está bom:** toda ação sensível que testei deixou registro, na mesma gravação da própria ação: cobrança, pagamento, reembolso, perdão, desconto, estorno, exclusão de exemplar e de registro, perfil, senha, conta desligada, regra, e tentativa de entrada com senha errada (com o endereço de origem). Senhas não aparecem. Nenhuma tela apaga a trilha.
- **O que falta:** detalhes só na conversa, porque é uma falha de segurança.

### N-5. Estornar um pagamento que já foi reembolsado deixa crédito a mais

**Risco possível · média** (igual ao Koha)

- **Onde:** `crates/elzevir-store/src/accounts.rs:978` (`void`).
- **O que acontece:** o leitor paga 10,00, a biblioteca devolve 10,00 como crédito e depois alguém estorna o pagamento. O crédito fica. "Usar créditos" então quita a cobrança com um dinheiro que a biblioteca não tem.
- **Correção:** avisar antes de estornar ("este pagamento já teve 10,00 reembolsados"). Mudar o cálculo seria um desvio do Koha (pergunta 6).
- **No dia a dia:** é raro. Quando acontece, a biblioteca perde o valor sem perceber.
- **Testes:** os três passos, com o aviso, e um estorno comum, sem ele.

### N-6. O pedido em PDF para o fornecedor sai com o título em pé e por cima do ISBN

**Defeito confirmado · média**

- **Onde:** `crates/elzevir-print/templates/basket-group-order.typ:42`. A coluna do título fica com a sobra da largura, e com as colunas de imposto não sobra quase nada.
- **Como reproduzi:** um pedido com dois livros. Sai uma palavra por linha, com o ISBN impresso por cima da primeira. Em inglês sai igual.
- **No dia a dia:** é o papel que a livraria recebe.
- **Correção:** largura mínima para o título, ISBN embaixo dele, ou folha deitada quando houver imposto.
- **Testes:** título de 120 letras, com e sem imposto, lendo o texto do PDF.

### N-7. Outros, de gravidade baixa

**Os três primeiros são defeitos confirmados; os outros, melhorias · baixa**

- **Depois de reembolso e estorno, o desconto é recusado com uma conta errada:** "O desconto é maior do que a cobrança deve: 0,00", com 10,00 em aberto. Perdoar funciona (`crates/elzevir-domain/src/account.rs:284`, `most`).
- **Mais de 200 linhas marcadas** na conta de um leitor dão "unknown field", em inglês (`crates/elzevir-web/src/patron_account.rs:197`).
- **Depois de apagar um exemplar,** as cobranças dele ficam sem título e sem código. Ninguém sabe mais de que livro era a multa (`crates/elzevir-store/src/item_deletion.rs`). Correção: guardar título e código na cobrança ao apagar.
- **Tombo repetido entra sem aviso.** Existe a escolha "Cada número de tombo pertence a um exemplar só?", desligada como no Koha (pergunta 7). Código de barras repetido é sempre recusado, mas `t1` e `T1` contam como diferentes, o que no Koha não acontece.
- **Desfazer um recebimento** deixa os exemplares criados no pedido como disponíveis, embora o livro não esteja na casa. É o padrão registrado, igual ao Koha, e pode ser mudado no arquivo de configuração.
- **Exemplar baixado e ainda emprestado:** a devolução é recusada e a multa continua correndo. É o padrão do Koha, e a tela explica o que fazer.
- **Importar direto pela linha de comando** grava no Histórico sem dizer quem foi (`crates/elzevir/src/catalog_cli.rs:200`). Pela tela e pelo lote preparado, o nome fica. Apontado pelo relatório do Codex, provado aqui. Correção: pedir o operador, como o lote preparado já faz.
- **Testes:** um para cada item que for corrigido. No dia a dia, são dúvidas ou trabalho a mais no balcão, de vez em quando.

## 2.4 Cópia de segurança, nuvem, e-mail e IA

**O que está bem feito:**

- **Cópias inteiras:** 16 cópias cortadas no meio não estragaram nenhuma cópia boa. Três cópias feitas com o balcão gravando sem parar voltaram inteiras, sem vínculo quebrado e sem buraco na trilha.
- **Restauração cautelosa:** 11 arquivos estragados de jeitos diferentes foram recusados antes de tocar nos dados. Cortada no meio, a restauração volta ao estado anterior com um comando.
- **Nuvem sem duplicar:** testei pasta WebDAV e serviço do tipo S3 (Amazon e parecidos). Repetir o envio não grava nada de novo e nunca passa por cima de um arquivo bom. Religar o servidor no mesmo dia não repete a cópia.
- **Balcão e portal não sentem:** com e-mail, nuvem e IA mudos ou fora do ar, o tempo de resposta ficou igual (de 17 a 42 milésimos de segundo).
- **IA discreta:** conferi 89 valores pessoais de uma biblioteca fictícia (nome, CPF, telefone, e-mail, endereço, observação). Nenhum saiu. Sobre o leitor vão só contagens e datas, e a foto da folha de rosto sai sem o local e o aparelho em que foi tirada.

### E-1. A cópia não volta num computador novo sem a senha do e-mail ou do WhatsApp

**Defeito confirmado · grave** (já avisado)

- **Onde:** `crates/elzevir/src/config/mod.rs:462` e `:691`, lidos ao ligar e também ao restaurar.
- **O que acontece:** a senha do e-mail e a chave do WhatsApp, do SMS ou do Telegram ficam fora dos arquivos, numa variável do sistema. Isso é bom. Mas, se a variável faltar, o Elzevir não liga, e a restauração recusa a cópia: `notices.email: the variable SENHA_CORREIO of password_env is not set`.
- **Como reproduzi:** restaurei a mesma cópia em dois lugares, com e sem a variável.
- **Por que é grave:** acontece justo no dia em que o computador quebrou. E o ensaio de restauração do próprio servidor não percebe: ele roda onde a variável existe e diz "concluída". A mesma cópia, em outro computador, foi recusada.
- **Contorno que testei:** criar a variável com qualquer valor, restaurar, ligar e trocar depois pela senha certa. Voltaram os 60 registros e as contas.
- **Correção:** ligar com aquele canal desligado e um aviso na Saúde do sistema ("o e-mail está parado: falta a senha"). Restaurar nunca deve depender de senha. E escrever, no guia de instalação, como dar a variável ao serviço: não achei isso em nenhum documento.
- **Testes:** ligar e restaurar sem cada uma das quatro variáveis.

### E-2. Uma caixa de e-mail cheia segura os avisos de todos

**Defeito confirmado · alta**

- **Onde:** `crates/elzevir/src/notice_mail.rs`, `send_pending`.
- **O que acontece:** os avisos saem do mais antigo para o mais novo. Se o servidor de e-mail responde "tente mais tarde" para um leitor, o Elzevir para a fila inteira e recomeça pelo mesmo leitor 15 minutos depois. Caixa cheia é o caso comum. Um endereço com o fim errado (`gmial.con`) também pode dar essa resposta, conforme o servidor ([450, no Postfix](https://go.mail-archive.com/postfix-users@postfix.org/msg61983.html)), e essa nunca se resolve sozinha.
- **Como reproduzi:** 12 avisos, e só o primeiro com a caixa cheia. Em três rodadas, nenhum dos outros 11 saiu.
- **No dia a dia:** os lembretes de devolução param, e a multa começa a correr sem aviso. A Saúde do sistema mostra "há aviso esperando há mais de duas horas", sem dizer o motivo. No registro também não há motivo.
- **Regra escrita que muda:** `notices.md`, item 21, e `message-preferences.md`, item 20, mandam parar a fila. Isso faz sentido quando o problema é do servidor ou da conta da biblioteca. Discordo só do caso em que a recusa é de um endereço, e mudar depende da sua aprovação.
- **Correção:** pular aquele aviso e seguir com os outros. Parar a fila só quando o problema for da conexão ou da conta. Desistir do endereço depois de 5 dias, mostrando no centro de avisos. A auditoria de código recomenda o mesmo (B2 de lá) e chama este achado de grave.
- **Testes:** caixa cheia no começo, no meio e no fim da fila; servidor fora do ar, que continua parando tudo; endereço abandonado depois do prazo.

### E-3. Chave do WhatsApp vencida: os avisos são dados como perdidos, com o conselho errado

**Defeito confirmado · média**

- **Onde:** `crates/elzevir/src/notice_phone.rs`, `answer`.
- **O que acontece:** quando a chave vence ou é cancelada (resposta 401), os 12 avisos da fila falharam de vez. Cada um diz "Nenhum canal de telefone aceitou o número… confira com o leitor, corrija a ficha". O número estava certo. Para mandar de novo, só um por um.
- **Como reproduzi:** 12 avisos na fila e um WhatsApp de mentira que recusa a chave.
- **No dia a dia:** 12 leitores sem aviso, e a equipe corrigindo telefones que estavam certos.
- **O mesmo no e-mail:** quando o servidor recusa o remetente por suspeita de spam (554), os 12 avisos também falham de vez.
- **O que já está bom:** com senha de e-mail errada, conexão fechada ou serviço fora do ar, os avisos esperam. E a Saúde do sistema acerta: "os últimos avisos falharam, e não por causa do endereço dos leitores".
- **Regra escrita que muda:** os mesmos dois itens do E-2 mandam dar por perdido o aviso que o provedor recusa. Para número ou endereço errado, está certo. Um 401 diz outra coisa: a chave da biblioteca não vale.
- **Correção:** tratar 401 e 403 como problema da biblioteca. Os avisos esperam e o texto diz para trocar a chave. Oferecer "enviar de novo todos os que falharam por esse motivo".
- **Testes:** chave vencida, chave trocada em seguida, e número realmente inválido.

### E-4. Em rede movimentada, a cópia pode recomeçar até desistir

**Defeito confirmado · média** (alta em rede grande)

- **Onde:** `crates/elzevir-store/src/backup.rs:108`.
- **O que acontece:** a cópia anda em pedacinhos, e cada gravação feita no meio a faz voltar ao começo. Há um limite de 15 minutos.
- **Como reproduzi:** banco de 410 MB. Parado, ou com uma gravação por segundo, cerca de 10 segundos. Com cinco gravações por segundo, não terminou em um minuto. Abrir a ficha de um leitor também grava, porque a consulta fica na trilha.
- **No dia a dia:** uma biblioteca só não chega lá. Uma rede com muitos balcões, uma importação ou uma alteração em lote na hora da cópia, sim.
- **Correção:** ler tudo de uma fotografia única do banco. Testei fora do Elzevir: meio segundo, mesmo com 50 gravações por segundo.
- **Testes:** cópia terminando com gravação contínua.
- **Onde se corrige:** no plano da auditoria de segurança, que achou o mesmo (D4) e mediu com acervos maiores.

### E-5. Queda de energia durante a cópia deixa o banco inteiro largado na pasta

**Defeito confirmado · média**

- **Onde:** `crates/elzevir/src/backup_archive.rs:42`, `private_scratch`.
- **O que acontece:** a cópia usa uma pasta escondida. Se a energia cai, ela fica lá. Nada limpa ao ligar, e os comandos de limpeza não a enxergam.
- **Como reproduzi:** derrubei o programa seis vezes no meio da cópia, com a conta comum do serviço. Sobraram seis pastas, 284 MB.
- **No dia a dia:** ocupa disco sem ninguém saber.
- **Correção:** ao ligar, apagar as sobras que o próprio Elzevir criou.
- **Testes:** cortar a cópia, ligar e conferir que a pasta sumiu. E que uma pasta alheia continua.

### E-6. Cópia na nuvem não funciona com internet lenta, e a explicação engana

**Defeito confirmado · média**

- **Onde:** `crates/elzevir/src/object_storage/mod.rs:576`.
- **O que acontece:** cada pedaço de 8 MB tem um minuto para subir. Abaixo de mais ou menos 1,1 megabit por segundo de envio, a cópia nunca sai. A mensagem é "The object or folder was not found", que não tem nada a ver.
- **Como reproduzi:** uma pasta remota de mentira, com a velocidade limitada.
- **No dia a dia:** a cópia fora do prédio não existe, e a equipe procura uma pasta que não está faltando.
- **O mesmo texto aparece** quando a conta da nuvem está cheia. E um pedaço que ficou pela metade no servidor impede novas tentativas, sem dizer qual arquivo apagar.
- **Correção:** dar o tempo conforme o tamanho do pedaço, e um texto para cada caso: internet lenta, conta cheia, pedaço estragado.
- **Testes:** velocidades de 0,5, 1 e 2 megabits; conta cheia; pedaço cortado.

### E-7. Sem os certificados do sistema, o Elzevir não liga

**Defeito confirmado · média**

- **Onde:** `crates/elzevir/src/http_client.rs:23`.
- **O que acontece:** em Linux mínimo, sem o pacote de certificados, o servidor recusa ligar ("no system TLS certificates available"), mesmo sem nenhum serviço de fora configurado.
- **Como reproduzi:** liguei o programa num ambiente sem esse pacote.
- **No dia a dia:** quem instala conclui que o Elzevir não funciona naquele computador.
- **Correção:** ligar assim mesmo e recusar só o que precisa de internet, dizendo qual pacote instalar.
- **Testes:** ligar sem certificados e usar o balcão.

### E-8. Recuperação de senha do leitor

**Defeito confirmado · média** (na auditoria de segurança, baixa)

Detalhes só na conversa, porque é uma falha de segurança. **Onde se corrige:** no plano da auditoria de segurança (S8).

### E-9. Os e-mails saem sem o número de identificação que o Gmail exige

**Risco possível · média** (não testei com servidor de verdade)

- **Onde:** `crates/elzevir/src/notice_mail.rs:353` e os outros lugares que montam mensagens.
- **O que acontece:** toda mensagem de e-mail deveria levar um número próprio, o "Message-ID". As do Elzevir não levam. O [Gmail recusa mensagens sem ele](https://knowledge.workspace.google.com/admin/support/troubleshooting/gmail-smtp-errors-and-codes) (erro 550 5.7.1).
- **Como conferi:** li as mensagens que chegaram ao servidor de mentira. Nenhuma tem o número.
- **Quando dá problema:** se o servidor de envio da biblioteca completa o número sozinho, nada acontece. Se não completa, os leitores com Gmail não recebem, e o Elzevir marca "enviado", porque a recusa vem depois.
- **Correção:** criar o número a partir do aviso, sempre o mesmo. Isso também ajuda a caixa do leitor a perceber um aviso repetido.
- **Testes:** toda mensagem com número válido, e o mesmo número quando o aviso é reenviado por queda de conexão.

### E-10. Biblioteca nova não faz cópia sozinha, e a tela inicial não avisa

**Melhoria · alta**

- **Onde:** `crates/elzevir/src/operations_config.rs:20`, a escolha de fábrica.
- **O que acontece:** nada é copiado até alguém escolher os dias no painel do servidor. Só a Saúde do sistema diz "Nenhuma cópia de segurança foi feita até hoje". A Administração mostra "1 parte do sistema precisa de atenção", sem dizer qual. A tela inicial não diz nada.
- **Como reproduzi:** criei uma biblioteca, liguei e li cada tela.
- **Por que importa:** quem não tem técnico não abre a Saúde do sistema por conta própria. É a falta mais comum e a mais cara.
- **Correção:** ligar a cópia diária em biblioteca nova e avisar na tela inicial quem administra, enquanto não houver cópia recente.
- **Testes:** biblioteca nova com cópia no primeiro dia, e o aviso na tela inicial quando ela falta.
- **Custo:** baixo. O agendamento e o texto já existem.
- **Onde se corrige:** no plano da auditoria de segurança (D3 e pergunta 2 de lá). Concordo com a recomendação deles.

### E-11. Pequenos

**Defeitos confirmados · baixa**

- **A cópia não saiu, mas por quê?** A Saúde do sistema diz que a cópia de fora falhou, sem dizer se foi senha recusada, conta cheia ou falta de rede. O registro do servidor também não guarda a falha.
- **Leitura de fotos pela IA:** chave recusada, conta sem crédito e serviço fora do ar dão o mesmo texto ("Não foi possível obter a transcrição"). A conversa do assistente já separa os casos.
- **Aviso em dobro:** se a conexão cai logo depois de o servidor aceitar um e-mail, o mesmo leitor recebe de novo a cada rodada. É raro, e o padrão de e-mail não permite evitar de todo.
- **Dois pedidos de cópia ao mesmo tempo:** só um é feito, o que está certo. O outro recebe "backup job refused", sem motivo (`crates/elzevir/src/admin/mod.rs:478`).
- **Cópia estragada conta como cópia:** com o limite de duas, o sistema apagou uma boa mais antiga e manteve uma estragada. A mais nova estava boa.
- **Cópia feita com o servidor desligado** não aparece na Saúde do sistema, que continua dizendo que nenhuma foi feita. O ensaio de restauração usa essa mesma cópia.
- **Restaurar em pasta que ainda não foi preparada:** responde só "file unavailable" (`crates/elzevir/src/backup_archive.rs:130`). Falta dizer para criar a biblioteca antes.
- **Relógio errado e nuvem:** a Amazon e parecidos recusam quem está com a hora errada. O texto manda conferir a conta e as permissões.
- **Nuvem configurada pelo terminal** aceita chave errada ou pasta que não existe, sem dizer nada até a primeira cópia. Pelo código, o painel confere na hora.
- **Mensagens em inglês** nos comandos de cópia, restauração e nuvem.
- **Testes:** um para cada item que for corrigido. No dia a dia, são minutos perdidos tentando entender o que houve.

### O que sai da biblioteca, e para quem

| Para | O que vai | O que não vai |
|---|---|---|
| Servidor de e-mail | endereço, nome do leitor, títulos, códigos dos exemplares e datas | documento, telefone, valores de outras contas |
| WhatsApp, SMS, Telegram | número, sigla da unidade, títulos (texto de fábrica) | nome do leitor |
| Nuvem | a cópia inteira, **sem criptografia** (decisão registrada, com aviso na tela), com nome de arquivo sem significado | senha da nuvem e chave da IA (abri a cópia e procurei) |
| IA, conversa | a pergunta como foi escrita, fichas do acervo, contagens e datas do leitor escolhido | nome, documento, contato, valores, títulos emprestados |
| IA, fotos | a imagem refeita, sem dados escondidos | local, aparelho, autor da foto |
| Registros do servidor (logs) | códigos do que aconteceu | chaves, telefones, perguntas, textos do provedor |

O que a pessoa digita na pergunta para a IA vai como foi escrito. A tela avisa para não escrever dados de leitores.

## 2.5 Operação: ligar, desligar, registros, serviço e recuperação

**O que está bem feito:**

- **Desligar é seguro:** com quatro navegadores gravando sem parar, o servidor parou em 0,1 s. As 225 cobranças respondidas como feitas estavam no banco, e nenhuma ficou sem resposta. Uma importação de 3.000 livros foi até o fim antes de desligar (4,8 s).
- **Serviço no Linux:** testei com o systemd de verdade, em pasta com espaço e acento. Ele liga com o computador e, derrubado à força, voltou sozinho em 5 s. A pasta dos dados fica fechada para outras contas.
- **Atualização que não funciona volta sozinha:** instalei versões falsas que não ligavam. Uma delas ainda estragava o banco. Nas três vezes a versão anterior e os dados voltaram.
- **Registros:** são organizados, trocam de arquivo todo dia e guardam 7 dias. O pacote para pedir ajuda não leva dados pessoais (conferi 179 valores).
- **Memória estável:** 51.089 pedidos em quatro minutos, sem erro. A memória oscilou entre 500 e 600 MB, sem crescer.
- **Duas bibliotecas não se misturam:** ligar o servidor duas vezes na mesma pasta é recusado com texto claro.

### O-1. Com o banco estragado, a cópia de segurança é recusada

**Defeito confirmado · grave** (já avisado)

- **Onde:** `crates/elzevir/src/backup_cli.rs:937-944`.
- **O que acontece:** antes de restaurar, o Elzevir copia o banco atual, para poder voltar atrás. Se o banco atual está estragado, essa cópia falha, e a restauração para: `cannot create restore safety image`. Ou seja, a cópia boa é recusada justamente porque o banco estragou.
- **Como reproduzi:** cinco estragos (três páginas zeradas, começo zerado, arquivo cortado, vazio e sumido). A cópia boa foi recusada nos cinco.
- **No dia a dia:** no pior dia da biblioteca, a tela faz parecer que a cópia não presta.
- **Contorno que testei:** tirar os arquivos `elzevir.db*` da pasta (guardando em outro lugar), ligar o servidor uma vez, desligar e restaurar. Funcionou nos cinco. Nenhum documento conta isso.
- **Correção:** se a cópia do banco atual falhar, guardar os arquivos estragados como estão e seguir com a restauração.
- **Testes:** restaurar por cima de cada um dos cinco estragos.
- **Onde se corrige:** no plano da auditoria de segurança, que repetiu e confirmou. Voltar à versão anterior do Elzevir para no mesmo ponto (D6 de lá), e a correção serve aos dois.

### O-2. Se o arquivo do banco some, o servidor liga vazio e as cópias boas são expulsas

**Defeito confirmado · grave** (já avisado)

- **Onde:** `crates/elzevir/src/main.rs:489`, `open_store_with`, que cria o que falta.
- **O que acontece:** se `elzevir.db` ou a pasta inteira some (disco externo solto, pasta movida, antivírus), o servidor cria uma biblioteca nova e vazia, sem avisar. A equipe lê "Conta ou senha inválidas", e o portal fica sem livros.
- **Como reproduzi:** apaguei o arquivo, liguei e fiz três cópias, com o limite em 3.
- **No dia a dia:** a equipe acha que errou a senha, e cada dia de espera gasta uma cópia boa.
- **O pior:** as cópias continuam, agora vazias. Com o limite em 3, depois de três cópias as três boas tinham sumido. O limite de fábrica é 7: uma semana de cópia diária.
- **Correção:** só `init` cria uma biblioteca. Ligar sem o banco deve parar e dizer o que fazer. E nunca apagar a última cópia que tem livros quando a nova está vazia.
- **Testes:** ligar sem o arquivo, com o arquivo vazio e sem a pasta.
- **Onde se corrige:** no plano da auditoria de segurança, que achou o mesmo por conta própria (D2).

### O-3. "Recuperar" uma atualização interrompida apaga o que foi feito depois dela

**Defeito confirmado · grave** (já avisado)

- **Onde:** `crates/elzevir/src/update_recovery.rs:113`, `recover_with`.
- **O que acontece:** se a luz cai ou a janela é fechada no fim de uma atualização, a biblioteca liga e trabalha normalmente, mas o painel diz "Uma instalação parou no meio. Escolha Recuperar". Se a pessoa faz isso dias depois com o servidor desligado, o Elzevir volta à cópia de antes da atualização. Tudo o que foi feito nesse meio tempo some, sem aviso e sem guardar o banco substituído.
- **Como reproduzi:** cortei a atualização, liguei, lancei 5 cobranças, desliguei e recuperei. As 5 sumiram. Aconteceu também com o servidor ligado, quando o corte pega a volta à versão anterior.
- **No dia a dia:** é raro, mas a própria tela conduz ao erro: a próxima atualização só é aceita depois de "Recuperar". A Saúde do sistema não fala do assunto.
- **Contorno:** fazer uma cópia de segurança antes de "Recuperar".
- **Correção:** com o servidor desligado, ligar a versão nova e ver se ela responde, como a documentação já promete. Antes de trocar dados, comparar com a cópia: se houve trabalho depois, perguntar. E guardar sempre o banco substituído, como a restauração comum já faz.
- **Testes:** cortar em cada fase, trabalhar, recuperar com o servidor ligado e desligado.
- **Onde se corrige:** no plano da auditoria de segurança, que repetiu e confirmou, também com o servidor ligado.

### O-4. Computador com a data errada: multas enormes e leitores apagados

**Defeito confirmado · grave** (já avisado)

- **Onde:** as tarefas automáticas ao ligar, e `crates/elzevir-store/src/system_health.rs:168`, `last_change`.
- **Data no futuro:** liguei por alguns segundos em 2036. Seis empréstimos ganharam R$ 19.698,00 de multa. Com a opção de apagar leitores antigos ligada (vem desligada), 34 de 40 leitores perderam o nome para sempre. Acertar a data não desfaz nada.
- **Data no passado:** um empréstimo feito com o computador em 2009 venceu em 2009. Ao acertar a data, a multa automática foi de R$ 6.559,00, e cresce R$ 1,00 por dia.
- **O aviso existe, mas não aparece:** a Saúde do sistema deveria avisar quando o relógio está errado. Ela compara com a última linha da trilha, e o próprio servidor escreve uma nova assim que liga.
- **No dia a dia:** computador antigo com a pilha da placa-mãe gasta liga com data velha. Data no futuro é mais rara: erro de digitação ou relógio de máquina virtual.
- **Correção:** ao ligar, comparar com a maior data já gravada, antes de qualquer tarefa. Se a data voltou, ou pulou mais de 90 dias, segurar multas, avisos e apagamentos até alguém confirmar, e avisar no balcão.
- **Testes:** ligar em 2009 e em 2036, acertar e conferir contas, leitores e avisos.

### O-5. Em servidor alugado, o dia vira às 21h, e quem devolve à noite no prazo paga multa

**Defeito confirmado · grave** (já avisado)

- **Onde:** `crates/elzevir/src/config/mod.rs:1233` e `install.sh:288`.
- **O que acontece:** sem fuso escolhido, vale o do computador. Servidor alugado quase sempre vem em UTC, três horas à frente de Brasília. O dia da biblioteca passa a virar às 21h.
- **Como reproduzi:** livro para 15/3, devolvido em 15/3 às 21h30 de Brasília: multa de R$ 1,00. Com o fuso de São Paulo escolhido: nenhuma multa. E o que é emprestado depois das 21h ganha um dia.
- **No dia a dia:** o leitor que devolveu no dia certo reclama no balcão, e tem razão.
- **Quem avisa hoje:** só o painel do servidor. A instalação por comando não pergunta, e nem o começo, nem a Administração, nem a Saúde do sistema mostram o fuso.
- **Quem não é afetado:** computador próprio com o Windows no horário do Brasil.
- **Contorno que testei:** escolher o fuso America/Sao_Paulo no painel do servidor e reiniciar. As multas já lançadas ficam.
- **Correção:** a instalação pergunta o fuso e grava. A Administração mostra o fuso e avisa quando ninguém escolheu e o computador está em UTC.
- **Testes:** devolver às 21h30 no dia do vencimento, com e sem fuso.

### O-6. Banco estragado no meio passa despercebido

**Defeito confirmado · média**

- **Onde:** `crates/elzevir/src/health.rs:140` (`integrity`): a conferência existe, mas só o `diagnose` a chama.
- **O que acontece:** com páginas estragadas no meio do arquivo, o servidor liga, as telas abrem e a Saúde do sistema diz que está tudo bem. Só o comando `elzevir diagnose` percebe.
- **Como reproduzi:** zerei três páginas no meio do arquivo e liguei.
- **No dia a dia:** o estrago só aparece quando alguém abre justo aquela ficha.
- **O que já protege:** a cópia de um banco estragado falha, então ela não substitui uma boa. Mas a tela diz só "a última cópia falhou", sem o motivo.
- **Correção:** uma conferência por dia, de madrugada, com uma linha própria na Saúde do sistema.
- **Regra escrita que muda:** `diagnostics.md`, item 4, manda conferir o banco só quando alguém pede, para a Saúde do sistema continuar leve. Por isso proponho uma vez por dia, de madrugada.
- **Testes:** estragar uma página e ler o aviso depois da conferência.

### O-7. Um comando com `sudo` trava as cópias, ou o servidor

**Defeito confirmado · média**

- **Onde:** `crates/elzevir/src/backup_cli.rs:300` e `operations.rs:155` (`read_history`).
- **O que acontece:** `sudo elzevir backup now` com o serviço parado cria a pasta de cópias em nome do administrador. Dali em diante, toda cópia automática falha. `sudo elzevir serve`, uma vez só, deixa um arquivo que impede o serviço de ligar: `operational history unavailable`.
- **Como reproduzi:** rodei seis comandos com `sudo` e liguei o serviço depois de cada um. Só esses dois atrapalham.
- **No dia a dia:** quem seguiu um conselho da internet fica sem cópia, ou sem sistema, e sem saber por quê.
- **Correção:** criar pastas e arquivos em nome do dono da biblioteca. O programa já faz isso em outros comandos.
- **Testes:** os mesmos seis comandos, conferindo de quem são os arquivos.

### O-8. Alarme falso permanente na Saúde do sistema

**Defeito confirmado · média**

- **Onde:** `crates/elzevir-store/src/system_health.rs:30`.
- **O que acontece:** quem importa registros com palavra-chave livre (campo 653) passa a ler para sempre "Uma busca não confere com o banco de dados. Quem cuida do servidor refaz o índice". Refazer não adianta: a conta inclui palavras que, por regra, não entram naquela busca. No meu teste: 69 na busca, 72 no banco.
- **Por que importa:** é o mesmo aviso que denunciaria os livros sumidos do B-1. Com alarme falso, ninguém mais olha. E a frase não diz como refazer o índice.
- **Correção:** contar só o que deve estar na busca, e pôr no aviso os passos (ou um botão).
- **Testes:** livros com o campo 653, sem aviso; um livro tirado da busca à força, com aviso.

### O-9. "Serviço iniciado", mas ele não ligou

**Defeito confirmado · média**

- **Onde:** `crates/elzevir/src/service/systemd.rs:239`.
- **O que acontece:** quando a configuração tem um erro, `elzevir service start` responde "completed" e o serviço cai logo depois. O sistema tenta de novo a cada 5 s, para sempre, e a situação mostrada é "starting". O motivo, bem escrito, fica só no registro do Linux.
- **Como reproduzi:** pus um erro na configuração e mandei iniciar.
- **No dia a dia:** quem instala lê que deu certo e vai embora.
- **No Windows:** pelo código, o motivo não vai para lugar nenhum (`service/windows.rs`, `run_service`). Não pude testar.
- **Correção:** esperar o servidor responder, como a atualização já faz, e mostrar o motivo.
- **Testes:** configuração com erro, e porta já ocupada.

### O-10. O registro diz que falhou, mas não por quê

**Melhoria · média**

- **Onde:** `crates/elzevir/src/logging.rs:432` e `:477`, entre outros.
- **O que acontece:** `indexing failed`, `notices not sent`, `backup failed`: nenhum diz a causa. O envio para a nuvem que falha não deixa nem linha.
- **Como reproduzi:** provoquei cada falha e li o registro.
- **No dia a dia:** quem cuida do servidor fica sem saber se foi senha, disco cheio ou internet.
- **Por que é assim:** o projeto decidiu não gravar textos de fora, para não vazar dado pessoal. A decisão é boa.
- **Correção:** um código curto, que não vaza nada: `senha_recusada`, `disco_cheio`, `sem_conexao`.
- **Testes:** cada falha com o seu código, e nenhum dado pessoal no registro.

### O-11. Tamanho do registro do servidor

**Risco possível · média**

Detalhes só na conversa, porque é uma falha de segurança.

### O-12. Pequenas

**Defeitos confirmados · baixa**

- Quando a atualização do serviço falha e volta, o texto é "host operation failed; inspect the recovery files" (`crates/elzevir/src/host_jobs.rs:699`). Assusta à toa: voltou tudo certo.
- Cada atualização do serviço deixa ao lado do programa a versão anterior inteira, e uma cópia do banco. Nada apaga as antigas.
- Fechar a janela do terminal no meio de `elzevir update` corta a atualização. Pelo painel, não.
- As mensagens de quando o servidor não liga estão só em inglês e sem o próximo passo.
- **Testes:** um para cada item que for corrigido.

### Como voltar ao ar, hoje

Passos que eu testei, com o que falta em cada um:

| Problema | O que fazer hoje | Funciona? |
|---|---|---|
| Queda de energia | ligar de novo | sim; o banco e a busca se acertam sozinhos, salvo um caso raro (B-4). Confira os últimos empréstimos: até uns 30 segundos podem faltar (D1 da auditoria de segurança) |
| Disco cheio | liberar espaço, desligar, apagar só a pasta `index`, ligar | sim; sem apagar a pasta, faltam livros na busca (B-1) |
| Busca estragada | desligar, apagar só a pasta `index`, ligar | sim; ninguém ensina (B-3) |
| Banco estragado | tirar os arquivos `elzevir.db*`, ligar, desligar, restaurar a cópia | sim; o caminho direto é recusado (O-1) |
| Banco sumiu | desligar logo e restaurar a cópia | sim, se for antes de as cópias boas saírem (O-2) |
| Atualização ruim | nada | sim, volta sozinha |
| Atualização cortada | cópia de segurança e depois "Recuperar" | sim; sem a cópia, pode perder trabalho (O-3) |
| Computador quebrou | instalar em outro e restaurar | sim; com e-mail ou WhatsApp, só criando a variável da senha antes (E-1) |
| Data errada | acertar a data e corrigir as contas uma a uma | **não** desfaz multas nem leitores apagados (O-4) |

## 2.6 O que outras auditorias já diziam

Só li os outros relatórios depois de fechar a minha lista. São quatro: regras (`AUDIT_REGRAS.md`), código (`AUDIT_CODIGO.md`), catalogação (`AUDIT_BIBFRAME_FRAMEWORKS.md`) e segurança, dados e velocidade (`AUDIT_SEGURANCA_COMPLETO.md`). O de segurança ficou pronto hoje, junto com este. Os dois acharam alguns problemas iguais, cada um por conta própria.

De código, há dois relatórios de hoje. A tabela abaixo usa a numeração do primeiro (ramo `audit/qualidade-codigo`). O segundo (ramo `claude/project-thread-j1v7t5`) terminou depois desta entrega, e já combinamos: a fila de avisos (E-2, B2 de lá) e a busca (B-9) se corrigem aqui; a lista de causas das falhas (O-10, B3 de lá) começa no PR 3 de lá.

**Também na auditoria de segurança**

| Achado meu | Lá | O que muda aqui |
|---|---|---|
| O-2, banco some e abre vazio | D2 | o mesmo. **Corrige-se lá** |
| E-10, biblioteca nova sem cópia | D3 | o mesmo. **Corrige-se lá** |
| E-4, cópia que recomeça | D4 | o mesmo. **Corrige-se lá** |
| E-8, recuperação de senha | S8 | o mesmo. **Corrige-se lá** |
| O-1, cópia recusada por cima do banco | D6 | mesma linha do programa. Eles repetiram e confirmaram. **Corrige-se lá** |
| O-3, recuperar uma atualização dias depois | D10 | eles repetiram e confirmaram, também com o servidor ligado. **Corrige-se lá** |
| B-4, busca atrasada depois de queda de energia | D1 | lá está a causa |
| O-6 e O-12, banco estragado e textos em inglês | D7 | parecido. Os textos ficam lá |
| E-11, "file unavailable" ao restaurar | D9 | o mesmo. **Corrige-se lá** |
| I-9, conexões do autoatendimento | S4 | parecido |

**Nas outras três**

| Achado meu | Já estava em | O que muda aqui |
|---|---|---|
| I-4, dados importados que ninguém vê | regras, BIB-2; catalogação, BF-1, BF-2 e BF-5 | mesma causa. O plano da catalogação já cobre |
| I-6, corrigir um campo apaga vizinhos | regras, BIB-1 | lá é a autoridade, que hoje já mantém tudo; aqui é a ficha da obra |
| I-8, importação interrompida | regras, BIB-14 | lá são outras origens, que têm "Continuar"; o arquivo MARC não tem |
| I-10, registro sem número | regras, BIB-6 | acrescento a data de entrada em branco |
| N-5, dinheiro devolvido duas vezes | regras, DIN-2, DIN-10 e DIN-15 | mesma família, por outro caminho |
| E-3, aviso falho culpando o leitor | regras, RES-6 | lá era a senha do e-mail, já corrigida; aqui, WhatsApp e recusa por spam |
| O-5, fuso do servidor | regras, KOH-9 | lá é a troca do Koha; aqui é a multa do dia a dia |
| E-11, e-mail repetido depois de uma queda | código, 3.1-B | lá era risco por leitura; reproduzi |
| B-9, um registro ruim trava a busca | código, 3.1-C e PR-09 | lá era risco por leitura; reproduzi |
| O-10, falha sem motivo no registro | código, 3.1-C e PR-09 | mesma causa, em mais lugares |

**Relatório do Codex (conferido em 31/12).** Dos oito pontos que ele tinha a mais, cinco se confirmaram: B-13, I-11, I-12, I-13 e a importação sem autor (dentro do N-7). Três caíram:

- **Importação com fichas recusadas termina com código 0:** acontece, mas é regra escrita (`command-line.md`, item 5). O programa lista cada ficha recusada e o total.
- **A busca pela linha de comando pergunta de novo a um servidor que pediu espera:** é regra escrita (`copy-cataloging.md`, item 16b), e não existe busca agendada desse tipo. Na tela o servidor descansa.
- **Um teste dos relatórios passa ou falha conforme a base:** o teste cria sempre a mesma base e passou. Só falhou quando eu forcei estatísticas do banco nessa base minúscula, onde ler a tabela inteira é normal. Não é defeito do programa.

**Todos os outros são novos.** Dos dez mais graves, sete nasceram aqui: E-1, B-1, B-2, B-3, N-1, O-3 e O-4.

**Divisão combinada entre as duas auditorias, se você concordar:** banco, cópia de segurança e atualização se corrigem lá (O-1, O-2, O-3, E-4, E-10 e E-8). Busca, dinheiro, datas, importação, avisos e o resto se corrigem aqui. Assim, nenhum PR sai em dobro.

**Correções a mim mesmo.** A comparação e os testes de novo mostraram dois erros meus, já corrigidos: eu dizia que uma importação interrompida não gravava nada (I-8), e que a Administração não dava sinal nenhum da falta de cópia (E-10).

# 3. Campos MARC21/BIBFRAME que se perdem ou mudam

### 3.1 Importar e exportar sem mexer

Nada se perde e nada muda de lugar: 307 campos com 3.278 subcampos saíram **idênticos byte por byte**. Editar só o título também não toca em nenhum outro campo (307 de 307).

### 3.2 Depois de uma edição pela tela

| O que a pessoa edita | Antes | Depois | O que se perde ou muda | Está avisado na documentação? |
|---|---|---|---|---|
| Nome do autor, na ficha da obra | `100 $a…,$eautora,$eilustradora.$4aut$4ill$0…` | `100 $a…$4aut` | segundo papel, termos `$e`, número da autoridade | Não: a especificação promete manter |
| Papel do autor | `700 …$etradutor,$erevisor.$4trl$0(viaf)222` | `700 …$4edt` | segundo papel (avisado) e `$0` (não avisado) | Em parte |
| Nome de entidade | `710 $aEditora Farol.$bDepartamento de Arte` | `710 $aEditora Farol. Departamento de Artes` | a unidade (`$b`) entra no nome | Em parte |
| Qualquer idioma | `041 1_ $apor$heng$hlat` e `041 _7 $apt-BR$2bcp47` | `041 0_ $apor$aptb$aeng$heng$hlat` | indicador "é tradução"; o segundo `041` some | Não: a especificação diz o contrário |
| Lugar, editora ou data, com dois pares | `264 $aSão Paulo :$bFarol ;$aLisboa :$bCais,$c2020$cc2019.` | `264 $aRio de Janeiro ;$aLisboa :$bFarol :$bCais,$c2020.` | par lugar e editora; segunda data | Em parte |
| ISBN: qualificador | `020 $a…$q(brochura)$cR$ 45,00$z978…` | `020 $a…$q(encadernado)` e `020 $z978…` | preço `$c`; o ISBN cancelado vai para outro campo | Não |
| Nota geral ou procedência | `500 …$5BR-FIC`, `561 1_ …$5BR-FIC` | `500 …`, `561 __ …` | `$5` (de quem é a nota) e o indicador de privacidade | Não |
| Nota de bibliografia | `504 …$b120` | `504 …` | número de referências | Não |
| Sumário detalhado | `505 00 $g…$t…$r…` | `505 0_ $a…` | a divisão em título e responsável | Esperado: o texto mudou |
| Número de classificação | `082 04 …$223$qBR-FIC` | `082 04 …$223` | `$q` (quem atribuiu) | Não |
| Tipo de conteúdo | `336 …$3volume` | `336 …` | `$3` (a que parte se refere) | Não |
| Título, edição, série, descrição física | `300 …:$b…;$c…+$e…` | `300 …$b…$c…$e…` | a pontuação entre as partes | Sim (§1.5, item 7) |
| Apagar o resumo ou a edição | `520 $a…$bResumo ampliado…` | `520 $bResumo ampliado…` | o `$b` **fica**, e continua saindo para fora | Em parte |
| Código de barras do exemplar | `952 …$eLivraria…$w…$9…` | `952 …` sem esses | fornecedor `$e`, datas e números do Koha | Não |
| Título da obra | `240`, `245` | iguais | a mudança **não sai** no MARC | Em parte |
| Outros dados do exemplar | `952` | só o dado muda | nada (soma `$50`) | Sim |
| Autoridade, pela coluna de Autoridades | `700 …$etradutor,$erevisor.$4trl$0…` | só o nome muda | nada (40 de 40 registros) | Sim |

### 3.3 Duplicar com "+ Como esta"

A cópia leva o que está no modelo. Ficam de fora, sem aviso, todos os campos da lista 3.4, e também: o número e o nome da parte (`245 $n $p`), que viram parte do título; as séries de autor (`800`); a ligação com a obra maior (`773`); e o segundo papel das pessoas.

### 3.4 Importados, guardados e exportados, mas invisíveis

De 87 campos comuns testados com dados realistas, 39 não aparecem em tela nenhuma nem na busca:

`013` patente; `015` número na bibliografia nacional; `027` número de relatório técnico; `028` número de gravadora ou editora; `037` onde adquirir; `045` período do conteúdo; `074` número de publicação oficial; `086` classificação de documento oficial; `088` número de relatório; `255` escala e dados de mapa; `256` tipo de arquivo de computador; `306` duração; `340` suporte físico; `344` características do som; `382` instrumentos e vozes; `385` público; `386` grupo do criador; `502` nota de tese ou dissertação; `506` restrição de acesso; `508` equipe técnica; `510` citado em; `511` elenco ou intérpretes; `518` data e local do evento; `522` cobertura geográfica; `524` como citar; `526` programa de estudo; `535` onde estão os originais; `538` requisitos do sistema; `540` condições de uso; `541` como foi adquirido; `547` nota de título anterior; `580` nota de ligação; `583` nota de ação (restauro); `586` prêmios; `720` nome sem controle; `730` título uniforme secundário; `752` lugar hierárquico; `800` série de autor; `810` série de entidade.

Outros 13 aparecem em alguma tela, mas a busca pública não os usa: `043`, `052`, `130`, `250`, `310`, `380`, `521`, `561`, `590`, `740`, `765`, `776` e `856`. Para `561` e `590` isso é o certo, porque são dados internos. Para `130`, `740` e `765` é o achado B-5.

# 4. Resultados dos testes

### 4.1 Busca e português

| Teste | Resultado |
|---|---|
| Mesma busca com e sem acento, em maiúsculas e minúsculas | 14 de 14 iguais |
| Singular e plural se encontram | 10 de 26 pares |
| Título exato em primeiro, sem guias de estudo no acervo | certo em quase todos ("Dom Casmurro" punha um estudo na frente) |
| Título exato em primeiro, com guias de estudo | 0 de 10 |
| ISBN com hífen, sem hífen, com espaço, na forma de 10 ou de 13, gravado com pontuação | certo, também pelo SRU |
| ISBN com a palavra "ISBN" na frente | não acha |
| Autor "Machado de Assis", "Assis, Machado de" | certo |
| Erros de digitação comuns (37) | 33 resolvidos ou com sugestão |
| Palavra de ligação trocada ("capitães de areia") | não acha |
| Título original em `240`, `130`, `730`, `765`, `700 $t` | 0 de 5 |
| Título original em nota (`500`) ou outro título (`246`) | acha |
| Paginação com um leitor sozinho (240 livros empatados) | sem repetição |
| Paginação com 1 empréstimo por virada, 12 páginas | 6 repetidos e 6 pulados |
| Filtros: número mostrado e lista aberta | iguais na equipe; no público, ver B-12 |

### 4.2 Acentos em arquivos

O mesmo livro, "Educação ambiental na praça de São João", em seis arquivos:

| Arquivo | Como fica gravado | A busca acha? |
|---|---|---|
| UTF-8 certo | certo | sim |
| UTF-8 dizendo ser MARC-8 | certo | sim |
| MARC-8 certo | igual na tela, com acentos separados | **não** |
| MARC-8 dizendo ser UTF-8 | igual na tela, com acentos separados | **não** |
| Latin-1 dizendo ser MARC-8 | "Educaȯ̂ ambiental na praȧ de Sô Joô" | **não** |
| Latin-1 dizendo ser UTF-8 | "Educaȯ̂ ambiental na praȧ de Sô Joô" | **não** |

### 4.3 Arquivos com defeito (10 registros, o quinto ruim)

| Defeito | Linha de comando | Tela |
|---|---|---|
| Último registro cortado | entram 9 e diz qual falhou | recusa tudo |
| Lixo entre dois registros | entram 9 (o seguinte ao lixo se perde, com aviso) | recusa tudo |
| Quebra de linha entre registros | entra 1 | recusa tudo |
| Tamanho errado, para mais ou para menos | entram 9 | recusa tudo |
| Sem título (`245`) | entram 9 | mostra na prévia, dá para excluir |
| Falta o sinal de fim do quinto | entram 8 (o sexto vai junto) | recusa tudo |
| Arquivo vazio | diz que leu zero | diz que leu zero |
| Arquivo que não é MARC | recusa com explicação | recusa com explicação |

Os outros formatos, pelo mesmo caminho da tela:

| Arquivo | Resultado |
|---|---|
| MARCXML certo, com marca no começo (BOM) ou com prefixo `marc:` | entram os 10 |
| MARCXML com acentos separados | entram os 10, mas a busca não acha (B-2) |
| MARCXML sem o *namespace* | recusa tudo, sem dizer o que falta (I-1) |
| MARCXML em Latin-1 | recusa tudo ("unsupported feature: encoding") |
| MARCXML com o quinto registro ruim (`&` solto, sem leader, sem indicadores) ou cortado | recusa tudo (I-1) |
| MARCXML com nota de 12.000 letras | recusa tudo (I-3) |
| MARCXML que tenta ler arquivo do servidor, ou bomba de repetição | recusado, como deve ser |
| Texto do MarcEdit certo, também do Windows | entram os 10 |
| Texto do MarcEdit em Latin-1, ou com o quinto registro ruim | recusa tudo |
| UNIMARC em UTF-8 ou em ISO 5426 | entram os 10, com acentos certos |
| UNIMARC em Latin-1, sem dizer | recusa, com o motivo de cada registro |

### 4.4 Provedores externos instáveis

| Simulação | SRU | Z39.50 |
|---|---|---|
| Não responde, ou responde uma letra por vez | desiste no prazo (5 s no teste) e diz isso | desiste no prazo e diz isso |
| Conexão cortada no meio | "a conexão fechou antes da resposta" | igual |
| Página de manutenção, lixo, vazio | recusa e diz por quê | recusa e diz por quê |
| Resposta gigante | recusa ("grande demais") | recusa |
| Erros 404, 429, 500, 503 | recusa e mostra o número | não se aplica |

**Correção de 31/12:** eu tinha escrito que o Elzevir não lê o "volte daqui a 30 segundos" de um 429 ou 503. Isso só vale para a linha de comando, que testei e que sempre pergunta de novo, por regra escrita (`copy-cataloging.md`, item 16b). Na tela, a regra (item 18) é deixar o servidor descansar o tempo pedido. Essa parte eu li no código, não rodei.

### 4.5 Dinheiro, bloqueio e compras

| Teste | Resultado |
|---|---|
| 2.834 operações sorteadas nas contas, com 163 envios repetidos | nenhuma diferença |
| Multas dia a dia: 5.208 comparações, 157 devoluções, 80 pagamentos parciais | nenhuma diferença |
| Deve 5,00, com limite de 5,00 | pede confirmação |
| Deve 5,01 | recusa, com o valor, o limite e a origem da regra |
| Suspenso até 07/03 | recusa em 06/03, empresta em 07/03 |
| Valores `10`, `10,5`, `10.50`, `1.234,56`, `1,234.56`, `1 234,56` | aceitos com o valor certo |
| Valores `R$ 10`, `10,555`, `-5`, `0`, `1e3`, `12.345`, vazio | recusados com explicação |
| Receber mais do que falta, ou clicar duas vezes em receber | recusado, ou gravado uma vez só |
| Desfazer recebimento com exemplar emprestado | recusado; aceita depois da devolução |
| Somas das verbas em 67 operações sorteadas de compra | iguais às minhas |
| Relatório e tela com as mesmas linhas | sim, nos quatro comparados |
| Texto que começa com `=` numa planilha | protegido |
| Planilha com 150.120 exemplares | 2,6 s; memória +170 MB; balcão no mesmo ritmo |
| Apagar exemplar emprestado | recusado |
| Emprestar exemplar baixado | recusado |

### 4.6 Trilha de auditoria

| Ação | Fica no banco | Aparece no Histórico |
|---|---|---|
| Pagamento, perdão | quem, quando, valor, unidade | com valor e unidade |
| Cobrança manual, reembolso, desconto | quem, quando, valor, motivo, unidade | sem valor, motivo ou unidade |
| Estorno | quem, quando, motivo, unidade | sem valor nem motivo |
| Perfil de permissões | quem, quando, lista completa | só "Perfil salvo" |
| Troca de senha, conta desligada | quem, quando (sem a senha) | sim |
| Exemplar ou registro apagado | quem, quando, quais | sim, mesmo depois de apagado |
| Regra de circulação | quem, quando, valor novo | sem o valor |
| Senha errada na entrada | conta, endereço, contagem | sim |
| Linha apagada direto no banco | detalhes só na conversa (N-4) | detalhes só na conversa |

### 4.7 Falhas simuladas de e-mail, telefone, nuvem e IA

Servidores de mentira no meu computador. Nenhum serviço de fora foi usado.

**E-mail e WhatsApp, com 12 avisos na fila**

| Situação | O que acontece | Certo? |
|---|---|---|
| Servidor normal | 12 enviados em 0,2 s | sim |
| Um endereço não existe (550) | 1 falha, 11 enviados | sim |
| Uma caixa cheia (450) | nenhum enviado, para sempre | **não** (E-2) |
| Senha errada, servidor ocupado, conexão fechada | todos esperam | sim |
| Recusado por spam (554) | os 12 falham de vez | **não** (E-3) |
| Cai depois de aceitar | o mesmo leitor recebe de novo | aceitável (E-11) |
| Servidor mudo | espera; balcão normal | sim, com uma exceção (E-8) |
| WhatsApp com chave vencida (401) | os 12 falham de vez, culpando o número | **não** (E-3) |
| WhatsApp fora do ar (503) | todos esperam | sim |

**Nuvem** (pasta WebDAV e serviço do tipo S3, com o mesmo resultado onde os dois foram testados)

| Situação | O que acontece | Certo? |
|---|---|---|
| Enviar duas vezes | não grava de novo | sim |
| Senha recusada (401, 403) | para e pede para conferir a conta | sim |
| Erro 500, 429 ou fora do ar | não confirma a cópia e avisa | sim |
| Servidor mudo | desiste em 60 s | sim |
| Conta cheia (507) | diz "não encontrado" | **não** (E-6) |
| Internet a 1,0 megabit | desiste, diz "não encontrado" | **não** (E-6) |
| Internet a 1,3 megabit | envia 8 MB em 50 s | sim |
| Queda ao baixar | não deixa arquivo pela metade | sim |
| Arquivo trocado no servidor | recusado | sim |
| Cópia diária, religando no mesmo dia | uma cópia só | sim |
| S3: hora do computador errada | recusa, e manda conferir a conta | em parte (E-11) |
| S3: chave errada ou pasta que não existe, configurando pelo terminal | aceita calado; só a cópia falha | em parte (E-11) |

**IA**

| Situação | O que a pessoa lê | Tempo |
|---|---|---|
| Chave recusada (401, 403) ou modelo que não existe | "recusou a chave ou o modelo. Avise quem cuida da Central de IA" | 0,2 s |
| Sem crédito ou perguntas demais (402, 429) | "sem crédito ou chegou ao limite" | 0,2 s |
| Fora do ar, erro 500 | "não respondeu. A pesquisa do acervo funciona como sempre" | 0,2 s |
| Resposta sem sentido | "não pôde ser usada" | 0,2 s |
| Cai no meio da resposta | guarda o que chegou e avisa | 0,6 s |
| Muda | desiste sozinha | 60 s |
| Botão Parar | para e fecha a conexão com o provedor | na hora |

Em todos os casos houve um pedido só ao provedor, sem repetição escondida. O balcão ficou no mesmo ritmo (41 ms com a IA muda, 42 ms sem IA).

### 4.8 Cópia e restauração

| Teste | Resultado |
|---|---|
| Copiar com o balcão gravando | gravação de 18 para 24 ms; a pior, 77 ms |
| Três dessas cópias restauradas | inteiras, sem vínculo quebrado |
| Copiar banco de 410 MB, parado | 12,7 s |
| O mesmo, com 5 gravações por segundo | não terminou em 60 s (E-4) |
| 16 cortes no meio da cópia | cópias boas intactas; seis pastas largadas (E-5) |
| Dois pedidos ao mesmo tempo | uma cópia só |
| Guardar só as 2 mais novas | cumpre |
| 11 arquivos estragados | todos recusados, dados intactos |
| Restaurar com o servidor ligado | recusado |
| 8 cortes no meio da restauração | todos voltaram ao estado anterior ou terminaram |
| Restaurar em computador novo, sem e-mail | funciona |
| O mesmo, com e-mail configurado | **recusado** (E-1) |

### 4.9 Operação e recuperação

**Desligar e ligar**

| Situação | Tempo para parar | O que sobrou |
|---|---|---|
| Parado, sem uso | 0,1 s | tudo certo |
| Quatro navegadores gravando | 0,1 s | 225 respostas "feito", 225 no banco |
| Importação de 3.000 livros confirmada 1 s antes | 4,8 s | os 3.000 entraram, sem repetir |
| Indexação de 6.000 registros, cinco vezes seguidas | até 0,7 s | busca completa |
| Lote de avisos em servidor de e-mail lento | 22,9 s | fila certa |
| Cópia de segurança em andamento | 8,6 s | cópias boas intactas |
| Foto esperando uma IA muda | 30,1 s | pedido abandonado |

O serviço do Linux espera até 45 s antes de derrubar, então todos cabem.

**Uso contínuo:** quatro navegadores por quatro minutos, 51.089 pedidos, nenhum erro. A memória começou em 337 MB e oscilou entre 500 e 600 MB, sem crescer. É a versão de desenvolvimento, que gasta mais.

**Serviço com systemd de verdade (versão 255, pasta com espaço, "ç" e "ã")**

| Teste | Resultado |
|---|---|
| Instalar, ligar com o computador | funciona |
| Derrubar à força | volta em 5,1 s |
| Parar pelo comando | 0,1 s, e continua parado |
| Ligar com erro na configuração | diz "completed", mas não ligou (O-9) |
| Dar a senha do e-mail num arquivo à parte do systemd | funciona; falta escrever no guia |
| Atualizar para versão que não liga | volta sozinho em 63 s |
| Atualizar para versão boa | 4,7 s fora do ar |

**Atualização cortada no meio (pessoal)**

| Corte na fase | Liga depois? | "Recuperar" logo em seguida |
|---|---|---|
| Baixada e conferida | sim, versão antiga | certo |
| Cópia feita | sim, versão antiga | certo |
| Trocando o programa | sim | certo |
| Ligando a versão nova, boa | sim, versão nova | certo |
| Ligando a versão nova, que não funciona | não | certo, pelo programa anterior que fica ao lado |
| Qualquer uma acima a partir da troca, com trabalho feito depois | sim | **apaga o trabalho** (O-3) |

**Banco e pasta de dados**

| Estrago | Liga? | Alguém avisa? | Restaurar por cima |
|---|---|---|---|
| Páginas zeradas no meio | sim | só `diagnose` (O-6) | recusado (O-1) |
| Começo zerado ou arquivo cortado | não, mensagem em inglês | sim | recusado (O-1) |
| Arquivo vazio ou sumido | **sim, vazio** (O-2) | não | recusado (O-1) |
| Pasta inteira sumida | **sim, vazio** (O-2) | não | não se aplica |
| Pasta `index` apagada | sim, refaz sozinho | não precisa | não se aplica |
| Pasta só de leitura | não, mensagem em inglês | sim | não se aplica |

**Data e fuso**

| Situação | Resultado |
|---|---|
| Ligar em 2036 por alguns segundos | 6 multas, R$ 19.698,00; 34 leitores apagados, se a opção estiver ligada (O-4) |
| Emprestar em 2009 e acertar a data | multa de R$ 6.559,00, crescendo (O-4) |
| Devolver às 21h30 no dia certo, sem fuso escolhido, servidor em UTC | multa de R$ 1,00 (O-5) |
| O mesmo, com o fuso de São Paulo | sem multa |

### 4.10 Os 10 mais graves na main atual

Repeti os testes em 31/12/2026 com a main no commit `accbaf43`, compilada à parte. Depois do commit auditado entraram cinco PRs (2213 a 2217). Nenhum mexe nestes pontos.

| Achado | O que aconteceu na main atual | Ainda existe? |
|---|---|---|
| E-1 | restauração recusada: "variable SENHA_CORREIO … is not set"; também não liga | **sim** |
| O-1 | cópia boa recusada nos cinco estragos | **sim** |
| O-2 | ligou vazio; em três cópias, as três boas saíram | **sim** |
| B-2 | MARC-8 não achado por título, autor nem sem acento | **sim** |
| B-1 | 0 de 10 títulos achados, com 120, 200 e 300 KB livres | **sim** |
| N-1 | livro de 45,00 perdido, conta do leitor vazia | **sim** |
| O-5 | multa de 1,00 às 21h30 do dia certo | **sim** |
| O-4 | R$ 19.698,00 em multas e 34 leitores apagados em 2036; R$ 6.559,00 a partir de 2009 | **sim** |
| B-3 | não ligou em 7 dos 9 estragos | **sim** |
| O-3 | 5 cobranças sumiram ao recuperar | **sim** |

O B-1 depende de quanto espaço sobra. Na primeira tentativa, as edições foram todas recusadas e nada quebrou. Com 450 KB ou mais, a gravação coube e também não quebrou.

Conferi ainda o E-2, o primeiro da fila depois destes: continua igual.

Enquanto eu escrevia, entraram os PRs 2218, 2220 e 2221. Conferi o que eles mudam: nenhum mexe nestes pontos. Não compilei de novo.

# 5. O que não foi verificado, e por quê

| O que ficou de fora | Por quê |
|---|---|
| Comparação com um Koha de verdade | você pediu para não acessar nenhum. Usei as regras escritas e os desvios já aprovados |
| Servidores reais de e-mail, WhatsApp, nuvem, IA, Z39.50 e SRU | também por pedido seu. Simulei todos no meu computador de teste |
| Google Drive | o endereço dele é fixo no programa e não dá para simular. Pasta WebDAV e S3 eu simulei; o código do envio é comum aos três |
| Windows: serviço, instalador, bandeja, pastas com acento | não tenho Windows aqui. Só li o código do serviço, que liga com o computador e volta depois de uma queda |
| Aplicativo de computador, aplicativo de celular e macOS | mesma razão |
| Queda de energia de verdade | derrubei o programa e cortei à mão as últimas gravações. Um disco velho pode se comportar pior |
| Acervo muito grande | fui até 6.000 registros completos, 150.000 exemplares nos relatórios e um banco de 410 MB. A sua produção pode ser maior |
| Velocidade final | testei a versão de desenvolvimento, mais lenta que a publicada. Os tempos servem para comparar, não como promessa |
| Semanas ligado sem parar | o teste contínuo durou quatro minutos (51.089 pedidos). A memória não cresceu, mas isso não prova semanas |
| Saída em UNIMARC, arquivos de autoridade, empréstimo entre bibliotecas (ISO 18626) | tempo. Só testei a entrada de UNIMARC. A auditoria de regras (BIB-11) tratou das perdas dele |
| Gravação pela API, caixa registradora e periódicos | tempo. A API de leitura foi testada |
| Excel | abri os arquivos com o LibreOffice nas regras brasileiras. Falta confirmar no Excel |
| Bateria de testes do próprio projeto | não mudei nada do programa, então não havia o que ela pudesse acusar. Ela roda a cada PR |

**Em construção, deixado de fora de propósito:** entrada pela conta da instituição e segundo fator (U-01 e U-02), API da equipe (U-04), repositório acadêmico (U-05), visual novo das telas e os demais itens do roteiro que outras conversas estão construindo. Não testei esses e não os conto como falta.

# 6. Lista curta para as outras auditorias

**Segurança**

- Quatro achados meus são falhas de segurança: recuperação de senha do leitor (E-8, que lá é o S8), conexões das máquinas de autoatendimento (I-9), proteção da trilha (N-4) e tamanho do registro do servidor (O-11). Detalhes só na conversa.

**Código**

- Mensagens em inglês chegam à equipe: conta do leitor com mais de 200 linhas marcadas, download de MARC grande demais, e todos os erros de ligar, copiar e restaurar.
- `init` sem `--lang` cria uma biblioteca que responde à equipe em inglês.
- Uma família com 60 edições faz cada gravação levar uns 4 s na versão de desenvolvimento.
- O programa ocupa uns 400 MB de memória ao ligar com 60 registros, também na versão de desenvolvimento. Vale medir na publicada.
- Documentos com trechos em português fora do lugar: `sip2.md` (item 1), `draft-sources.md` e `lgpd.md`. E `backup.md` diz que a pasta de trabalho fica fora dos dados, o que não vale para uma conta comum (E-5).

**Telas**

- "1 exemplares recebidos".
- "Próximo passo" aparece duas vezes na devolução de um exemplar baixado.
- A página de uma importação interrompida diz "1 registro no arquivo" para um arquivo de 3.000.
- O arquivo de pedidos atrasados se chama `late-orders.csv`.

# 7. Plano de correções

**Como funciona.** Um PR por vez, nesta ordem. Em cada um: atualizo com a main, confiro se o problema ainda existe e se outra conversa está mexendo no mesmo lugar, escrevo primeiro o teste que mostra o erro, corrijo e mostro a você o que muda. Só abro o PR depois do seu "aprovo".

**O que não está aqui.** Seis achados meus se corrigem no plano da auditoria de segurança, que os achou ou confirmou por conta própria: O-1, O-2, O-3, E-4, E-10 e E-8. Combinei essa divisão com ela: banco, cópia e atualização lá, o resto aqui. **O-1, O-2, O-3 e E-10 são obrigatórios também na minha conta.** Se você preferir outra divisão, eu ajusto.

**Tamanho.** Juntei no mesmo PR o que mexe no mesmo lugar, porque a compilação demora. O que mexe em restauração ou em datas ficou separado, para poder voltar atrás sozinho.

**Custo** é a minha estimativa do tamanho da mudança, com os testes: pequeno (até umas 150 linhas), médio (até 500) ou grande (mais que isso).

**Banco e índice.** Nenhum PR abaixo muda o banco, menos o 16. Se no meio do caminho eu descobrir que precisa, paro e pergunto. Os PRs 3 e 11 mudam o formato do índice da busca. Ele é refeito sozinho ao ligar, tanto na versão nova quanto ao voltar para a antiga. Testei isso.

**Regras já escritas.** Cinco PRs mudam uma regra que está nas especificações do projeto: o 2 (`search.md`), o 6 (`notices.md` e `message-preferences.md`), o 8 (`diagnostics.md`), o 10 (`oai-pmh.md`) e o 13 (`inventory.md`). O achado de cada um explica qual e por quê. Aprovar o PR é aprovar a mudança, e a especificação muda junto. Os outros cumprem o que já está escrito ou acrescentam o que faltava.

## Obrigatórios: antes de uso real

**PR 1. A cópia volta em qualquer computador** (E-1)
- **Muda:** restaurar e ligar não dependem mais da senha do e-mail ou do WhatsApp. O canal sem senha fica parado, com um aviso na Saúde do sistema. O guia de instalação passa a ensinar onde pôr a senha.
- **Depende de:** nada.
- **Testes:** ligar e restaurar sem cada uma das quatro senhas; depois, com a senha posta, o canal volta.
- **Risco:** baixo. **Custo:** médio. **Desfazer:** reverter o PR.

**PR 2. A busca não perde livros e se conserta sozinha** (B-1, B-3, B-4, B-9)
- **Muda:** depois de um erro de gravação, o índice recomeça do ponto certo. Índice estragado ou adiantado é refeito ao ligar. Um registro ilegível é pulado, com o número dele na Saúde do sistema.
- **Depende de:** nada. A auditoria de código deixou esta parte inteira aqui.
- **Testes:** disco cheio, nove estragos, corte das últimas gravações, registro ilegível.
- **Risco:** médio: é o coração da busca. **Custo:** médio. **Desfazer:** reverter o PR.

**PR 3. Acentos em formato separado** (B-2)
- **Muda:** a busca junta os acentos antes de comparar, e os registros novos entram com eles juntos.
- **Depende de:** PR 2. O que já está gravado passa a ser achado, mas os autores repetidos ficam para a **pergunta 1**.
- **Testes:** os seis arquivos de acento e um MARCXML, na busca, nos filtros e nas autoridades.
- **Risco:** baixo. **Custo:** pequeno. **Desfazer:** reverter o PR; o índice se refaz.

**PR 4. Data errada e fuso** (O-4, O-5)
- **Muda:** ao ligar, compara a data com a maior já gravada. Se voltou ou pulou demais, segura as tarefas automáticas e avisa no balcão até alguém confirmar. A instalação pergunta o fuso, e a Administração mostra.
- **Depende de:** **pergunta 8**.
- **Testes:** ligar em 2009 e em 2036; servidor em UTC; férias longas com o servidor desligado.
- **Risco:** médio: férias não podem virar alarme. **Custo:** médio. **Desfazer:** reverter o PR.

**PR 5. Livro perdido cobra ou avisa** (N-1)
- **Muda:** "Preço de reposição" aparece na grade do exemplar. Quando nada é cobrado, o balcão lê o motivo e o caminho.
- **Depende de:** **pergunta 5**.
- **Testes:** livro digitado, importado e comprado, com e sem preço padrão.
- **Risco:** baixo. **Custo:** pequeno. **Desfazer:** reverter o PR.

**PR 6. Fila de e-mail e telefone** (E-2, E-3, E-9)
- **Muda:** uma caixa cheia não segura as outras, e o Elzevir desiste do endereço depois de 5 dias, avisando a equipe. Chave vencida ou recusa geral deixa os avisos esperando, com botão para reenviar. Os e-mails levam número de identificação.
- **Depende de:** a sua aprovação, porque muda uma regra escrita. É a mesma pergunta P2 da auditoria de código.
- **Testes:** as nove situações da tabela 4.7.
- **Risco:** médio: errar aqui repete aviso para o leitor. **Custo:** médio. **Desfazer:** reverter o PR.

## Importantes

**PR 7. Cópia sem sobras e com o dono certo** (E-5, O-7)
- **Muda:** ao ligar, o Elzevir apaga as sobras que ele mesmo deixou de uma cópia cortada. Comandos com `sudo` respeitam o dono da pasta.
- **Depende de:** avisar a auditoria de segurança, que mexe na cópia.
- **Testes:** cópia cortada, pasta alheia que não pode sumir, comando com `sudo`.
- **Risco:** médio: apaga pastas, então só as que ele reconhece como suas. **Custo:** pequeno. **Desfazer:** reverter o PR.

**PR 8. Saúde do sistema que diz a verdade** (O-6, O-8, O-9, O-10, O-11)
- **Muda:** conferência diária do banco; fim do alarme falso das autoridades; motivo curto em cada falha; "serviço iniciado" só quando ligou; teto de tamanho do registro.
- **Depende de:** PR 2. Convém vir depois do PR 3 da auditoria de código, que cria a lista de causas. Os textos em inglês ficam no plano de segurança (D7).
- **Testes:** banco estragado, palavras-chave livres, serviço que não liga, registro no teto.
- **Risco:** baixo. **Custo:** médio. **Desfazer:** reverter o PR.

**PR 9. Importar sem emperrar** (I-1, I-2, I-5, I-8, I-11, I-12, I-13 e a importação sem autor do N-7)
- **Muda:** registro ruim é listado e pulado; quebra de linha entre registros é aceita; escolha dos acentos do arquivo; aviso quando uma letra com acento se perderia; contagem das fichas que não puderam ser comparadas; resposta clara para lote que já entrou; autor da importação pela linha de comando; "Continuar" depois de uma queda.
- **Depende de:** combinar com a conversa que constrói a importação de outros sistemas e a coleta OAI-PMH, que usam os mesmos lotes.
- **Testes:** os arquivos com defeito do anexo e cortes no meio.
- **Risco:** baixo. O "Continuar" pode precisar guardar no banco até onde foi; nesse caso, pergunto antes. **Custo:** grande. **Desfazer:** reverter o PR.

**PR 10. Exportar sem perder nem enganar** (I-3, I-7)
- **Muda:** nota longa é repartida; MARCXML sem o limite; o registro que não couber não sai como "apagado"; a exportação escreve num arquivo provisório e avisa quando falta algo.
- **Depende de:** **pergunta 3**.
- **Testes:** notas longas em todos os formatos; disco cheio no meio.
- **Risco:** baixo. **Custo:** médio. **Desfazer:** reverter o PR.

**PR 11. Busca mais esperta** (B-5, B-6, B-7, B-8, B-10, B-11, B-12, B-13)
- **Muda:** título original achado; livro acima dos guias sobre ele; plurais irregulares; páginas sem repetição, na busca e na lista de trabalho da equipe; segunda tentativa quando dá zero; busca aproximada que perdoa os dois erros prometidos; filtro que diz o que conta.
- **Depende de:** PR 2 e PR 3; **pergunta 2**.
- **Testes:** os 382 registros fictícios viram um teste fixo, com a posição esperada de cada busca.
- **Risco:** médio: melhorar uma busca pode piorar outra. **Custo:** grande. **Desfazer:** reverter o PR; o índice se refaz.

**PR 12. Corrigir sem apagar o vizinho** (I-6)
- **Muda:** ficam guardados o segundo papel do autor, o número de autoridade, "é tradução", os pares de lugar e editora e a origem do exemplar.
- **Depende de:** combinar com o plano da catalogação, que mexe nas mesmas telas.
- **Testes:** as 58 edições do anexo.
- **Risco:** médio. **Custo:** médio. **Desfazer:** reverter o PR.

**PR 13. Planilhas, pedido em PDF e Histórico** (N-2, N-3, N-6)
- **Muda:** planilha abre em colunas no Excel brasileiro; título inteiro no pedido; valor e motivo no Histórico.
- **Depende de:** nada.
- **Testes:** abrir cada arquivo com regras brasileiras; pedido com título longo e imposto.
- **Risco:** baixo. Quem lê as planilhas com outro programa vai notar o separador novo. **Custo:** pequeno. **Desfazer:** reverter o PR.

**PR 14. Nuvem com internet lenta e certificados** (E-6, E-7)
- **Muda:** tempo de envio conforme o tamanho; texto certo para conta cheia, hora errada e pedaço estragado; ligar mesmo sem os certificados do sistema.
- **Depende de:** nada.
- **Testes:** internet de 0,5, 1 e 2 megabits; conta cheia; Linux sem certificados.
- **Risco:** baixo. **Custo:** médio. **Desfazer:** reverter o PR.

## Opcionais

**PR 15. Pequenos** (I-9, I-10, N-4, N-5, N-7, E-11, O-12)
- **Muda:** consertos curtos, sem relação entre si. Os textos em inglês e o "file unavailable" ficam no plano de segurança (D7 e D9).
- **Depende de:** **perguntas 6 e 7**, só para o N-5 e o tombo.
- **Testes:** um por item.
- **Risco:** baixo. **Custo:** médio, no total. **Desfazer:** reverter o PR.

**PR 16. Juntar autores repetidos por causa do acento** (resto do B-2)
- **Muda:** um comando que faz uma cópia, mostra a lista e só junta se você confirmar.
- **Depende de:** PR 3 e **pergunta 1**.
- **Testes:** autores iguais na tela e diferentes por dentro; autores parecidos que não devem ser juntados.
- **Risco:** alto se feito sem olhar a lista: **mexe no banco**. **Custo:** médio. **Desfazer:** restaurar a cópia feita na hora. Reverter o PR não separa os autores de novo.

**Sem PR aqui:** I-4, dados que ninguém vê. O plano da catalogação já cobre (**pergunta 4**).

# 8. Perguntas para você

Se responder só "sigo suas recomendações", eu entendo todas.

**1. Arrumar os acentos do que já está gravado?** O PR 3 faz a busca achar tudo sem tocar no banco. Mas um autor pode já existir duas vezes, iguais na tela e diferentes por dentro.

- **Recomendo** um comando à parte (PR 16), depois do PR 3: faz uma cópia, mostra a lista do que vai juntar e só age se você confirmar. Mexe no banco; para voltar, restaura-se a cópia.

**2. No catálogo público, o filtro diz "Português (4)" e abre uma lista com 9 livros. O que escrever?** O 4 conta obras, e o 9 conta edições.

- **Recomendo** manter a conta, que já é decisão registrada, e escrever "4 obras" no filtro.

**3. Registro que não cabe no MARC antigo sai como "apagado" na coleta OAI-PMH. Mudar?** É uma regra escrita no projeto, e faz o catálogo coletivo apagar o livro.

- **Recomendo** mudar: pular o registro e mostrar o caso na Saúde do sistema.

**4. Dados importados que ninguém vê (tese, elenco, prêmios): corrijo aqui?**

- **Recomendo** deixar com o plano da catalogação, que já tem lugar para a nota de tese (PR 8 de lá, à espera da sua resposta). Assim ninguém faz duas vezes.

**5. Livro perdido sem "Preço de reposição", mas com "Preço": cobrar pelo preço?** No Koha são dois campos separados, e só o de reposição cobra.

- **Recomendo** não cobrar sozinho. O balcão avisa e sugere o valor, e uma pessoa confirma.

**6. Estornar um pagamento que já foi reembolsado: avisar?**

- **Recomendo** avisar e manter o cálculo do Koha.

**7. Biblioteca nova já nasce recusando tombo repetido?** Hoje aceita, como o Koha.

- **Recomendo** que sim, só nas novas. Nas que já existem, nada muda.

**8. Se a data do computador voltar, ou pular mais de 90 dias, o que fazer?**

- **Recomendo** deixar o balcão funcionando, segurar multas, avisos e apagamentos, e pedir que alguém confirme a data.

**9. O que você aprova agora?** Tudo, só os obrigatórios (PR 1 a 6) ou uma lista sua?

- **Recomendo** os obrigatórios, começando pelo PR 1, com a divisão combinada com a auditoria de segurança. Depois deles, conversamos sobre os outros.

Duas perguntas já estão nas outras auditorias, e recomendo o mesmo que elas:

- **Cópia diária ligada de fábrica** (pergunta 2 da de segurança): sim.
- **Fila de avisos** (P2 da de código): pular só o endereço recusado e desistir dele depois de 5 dias, mostrando à equipe. É o PR 6 daqui.

# Anexo: textos dos testes

Todos rodaram fora do repositório, em `/home/user/audit/py`, contra uma cópia compilada do commit auditado e bibliotecas fictícias. São programas de verificação, não testes prontos para o projeto. Os da fase 2 serão escritos em Rust, no lugar certo.

Seis programas ficam só na versão completa, entregue na conversa, porque mostram falhas de segurança: `exp_gaps.py`, `exp_logsize.py`, `exp_mail2.py`, `exp_sip3.py`, `exp_tamper.py`, `exp_tmpleft.py`.

## Peças comuns a todos os testes

<details><summary><code>h.py</code>: liga o servidor, entra como equipe, lê o banco</summary>

````python
"""Audit harness: starts the audited binary on its own data directory and talks HTTP to it."""
import os, re, signal, socket, subprocess, sys, time, json, sqlite3, shutil
import requests
from bs4 import BeautifulSoup
sys.path.insert(0,'/home/user/audit/py')
BIN=os.environ.get('ELZ_BIN','/home/user/audit/bin/elzevir-d98f7095')
PW='Auditoria-ficticia-2026'
os.environ['no_proxy']=os.environ['NO_PROXY']='localhost,127.0.0.1,::1'
def run(*args, env=None, inp=None, timeout=600, check=False):
    e=dict(os.environ); e.update(env or {})
    p=subprocess.run([BIN,*map(str,args)],input=inp,capture_output=True,text=True,env=e,timeout=timeout)
    if check and p.returncode: raise RuntimeError(p.stdout+p.stderr)
    return p
def port():
    s=socket.socket(); s.bind(('127.0.0.1',0)); p=s.getsockname()[1]; s.close(); return p
class Server:
    def __init__(self, data, *extra, env=None, listen=None, wait=90, cfg=None, wrap=None):
        self.data=data; self.port=listen or port(); self.log=os.path.join(os.path.dirname(data.rstrip('/')),os.path.basename(data.rstrip('/'))+'.out')
        e=dict(os.environ); e.update(env or {})
        self.f=open(self.log,'ab')
        self.f.write(b'\n=== start %s\n'%time.strftime('%H:%M:%S').encode()); self.f.flush()
        a=[*(wrap or []),BIN,'serve','--listen','127.0.0.1:%d'%self.port]
        if cfg: a+=['--config',cfg]
        else: a+=['--data-dir',data]
        if '--lang' not in extra: extra=(*extra,'--lang','pt-BR')
        self.p=subprocess.Popen([*a,*extra],stdout=self.f,stderr=self.f,env=e)
        self.base='http://127.0.0.1:%d'%self.port
        t=time.time()
        while time.time()-t<wait:
            if self.p.poll() is not None: break
            try:
                r=requests.get(self.base+'/',timeout=5)
                if r.status_code<500: break
            except requests.RequestException: pass
            time.sleep(0.1)
        self.ready=time.time()-t
    def alive(self): return self.p.poll() is None
    def out(self): return open(self.log,errors='replace').read()
    def term(self, wait=60):
        t=time.time(); self.p.send_signal(signal.SIGTERM)
        try: self.p.wait(wait)
        except subprocess.TimeoutExpired: self.p.kill(); self.p.wait(); return None
        return time.time()-t
    def kill(self): self.p.kill(); self.p.wait()
class Client:
    def __init__(self, base, login=None, password=PW, lang='pt-BR'):
        self.base=base; self.s=requests.Session(); self.s.trust_env=False
        self.s.headers['Accept-Language']=lang; self.csrf=None
        if login: self.login(login,password)
    def url(self,p): return p if p.startswith('http') else self.base+p
    def get(self,p,**k): k.setdefault('timeout',60); return self.s.get(self.url(p),**k)
    def soup(self,p,**k): return BeautifulSoup(self.get(p,**k).text,'lxml')
    def login(self,login,password=PW,page='/equipe/login'):
        r=self.get(page); c=re.search(r'name="csrf" value="([^"]+)"',r.text).group(1)
        r=self.s.post(self.base+page,data={'login':login,'password':password,'csrf':c},allow_redirects=False,timeout=60)
        if r.status_code!=303: raise RuntimeError('login refused %s %s'%(r.status_code,BeautifulSoup(r.text,'lxml').get_text(' ',strip=True)[:400]))
        self.refresh()
        return r
    def refresh(self,p='/equipe'):
        r=self.get(p); m=re.search(r'name="csrf" value="([^"]+)"',r.text)
        self.csrf=m.group(1) if m else None
    def post(self,p,data=None,follow=True,**k):
        k.setdefault('timeout',60)
        d=data
        if isinstance(d,dict) and 'csrf' not in d: d={**d,'csrf':self.csrf}
        elif isinstance(d,list) and not any(a=='csrf' for a,_ in d): d=[*d,('csrf',self.csrf)]
        elif d is None: d={'csrf':self.csrf}
        return self.s.post(self.url(p),data=d,allow_redirects=follow,**k)
def text(html): return re.sub(r'\s+',' ',BeautifulSoup(html,'lxml').get_text(' ',strip=True))
def db(data, ro=True):
    c=sqlite3.connect('file:%s/elzevir.db%s'%(data,'?mode=ro' if ro else ''),uri=True,timeout=20); c.row_factory=sqlite3.Row; return c
def q(data,sql,*a):
    c=db(data)
    try: return [tuple(r) for r in c.execute(sql,a)]
    finally: c.close()
````

</details>

<details><summary><code>setup_lib.py</code>: cria uma biblioteca fictícia</summary>

````python
"""Creates a fictional library: init + branches + staff; usage: setup_lib.py DIR NAME"""
import sys, os, shutil
sys.path.insert(0,'/home/user/audit/py')
from h import *
def make(d, name='Biblioteca Fictícia Aurora', files=(), create_codes=True):
    if os.path.exists(d): shutil.rmtree(d)
    os.makedirs(os.path.dirname(d),exist_ok=True)
    cfg=d+'.toml'
    if os.path.exists(cfg): os.remove(cfg)
    p=run('init','--name',name,'--data-dir',d,'--config',cfg,'--login','admin','--listen','127.0.0.1:%d'%port(),'--insecure-cookies','--password-stdin',inp=PW+'\n')
    print(p.returncode,p.stdout.strip()[:600],p.stderr.strip()[:600])
    for f in files:
        t=time.time(); a=['import','--data-dir',d]+(['--create-codes'] if create_codes else [])+[f]
        p=run(*a); print('import',os.path.basename(f),p.returncode,'%.1fs'%(time.time()-t),p.stdout.strip()[-400:],p.stderr.strip()[:600])
    return cfg
if __name__=='__main__': make(sys.argv[1],*(sys.argv[2:3] or ['Biblioteca Fictícia Aurora']),files=sys.argv[3:])
````

</details>

<details><summary><code>consist.py</code>: lê a tela de saúde e espera a busca ficar em dia</summary>

````python
"""Index against database: helpers for the crash experiments."""
from searchlib import *
import shutil, threading
def health(c):
    s=c.soup('/equipe/admin/saude'); t=s.get_text(' ',strip=True); t=re.sub(r'\s+',' ',t)
    m=re.search(r'O que a busca tem(.*?)(Avisos aos leitores)',t); return (m.group(1) if m else t[:1500]).strip()
def waiting(c):
    s=c.soup('/equipe/admin/saude'); t=re.sub(r'\s+',' ',s.get_text(' ',strip=True))
    m=re.search(r'(Nenhuma: a busca tem todas as mudanças|[\d.]+ mudanças? a caminho)',t); return m.group(1) if m else '?'
def idle(c,limit=40):
    t=time.time()
    while time.time()-t<limit:
        w=waiting(c)
        if w.startswith('Nenhuma'): return round(time.time()-t,1)
        time.sleep(0.3)
    return None
def clone(src,dst):
    for p in (dst,): shutil.rmtree(p,ignore_errors=True)
    shutil.copytree(src,dst)
    cfg=open(src+'.toml').read().replace(src,dst); open(dst+'.toml','w').write(cfg)
    return dst
def compare(c,data,ids=None):
    """Every Instance of the database is asked of the OPAC by its number of the source (001) or ISBN; returns those that search does not find."""
    rows=q(data,"SELECT id FROM instances ORDER BY id"); return [r[0] for r in rows]
````

</details>

<details><summary><code>edit.py</code>: edita como o formulário edita</summary>

````python
"""Edits through the same address the record form uses."""
from consist import *
def work_of(data,inst): return q(data,'select work_id from instances where id=?',inst)[0][0]
def version(data,table,i): return q(data,'select row_version from %s where id=?'%table,i)[0][0]
def change(c,kind,i,ver,changes):
    r=c.s.post(c.base+'/equipe/acervo/%s/%d'%(kind,i),json={'version':ver,'changes':changes},headers={'x-elzevir-csrf':c.csrf},timeout=60); return r
def retitle(c,data,inst,title):
    w=work_of(data,inst)
    r=change(c,'instancia',inst,version(data,'instances',inst),[{'Title':title}])
    return r
````

</details>

<details><summary><code>desk.py</code>: leitores fictícios, empréstimo e devolução</summary>

````python
"""Fictional patrons and desk operations over the web forms."""
from consist import *
def patrons(data,n=30):
    c=sqlite3.connect(data+'/elzevir.db')
    with c:
        b=[r[0] for r in c.execute('select id from branches order by id')]
        if not c.execute('select 1 from patron_categories').fetchone(): c.execute("INSERT INTO patron_categories (id,name,enrolment_months) VALUES (1,'Leitor',12)")
        for i in range(1,n+1):
            c.execute("INSERT INTO patrons (id,cardnumber,surname,first_name,branch_id,category_id,enrolled,expires) VALUES (?,?,?,?,?,1,'2020-01-31','2099-12-31')",(i,'L%05d'%i,'Fictícia %d'%i,'Ana',b[0]))
        c.execute("DELETE FROM circulation_rules WHERE kind='maxissueqty'"); c.execute("INSERT INTO circulation_rules (kind,value) VALUES ('maxissueqty','500')")
    c.close(); return b
def lend(c,patron,barcode,desk,**k):
    r=c.post('/equipe/leitores/%d/circulacao'%patron,{'op':'lend','barcode':barcode,'desk':desk,**k},follow=False); return r
def give_back(c,barcode,desk,**k):
    return c.post('/equipe/circulacao/devolucao',{'barcode':barcode,'desk':desk,**k},follow=False)
````

</details>

<details><summary><code>marcgen.py</code>: monta e lê MARC</summary>

````python
"""Tiny MARC21 (ISO 2709) writer/reader used only by the audit (fictional data)."""
SF='\x1f'; FT='\x1e'; RT='\x1d'
class Rec:
    def __init__(self, leader='00000nam a2200000 a 4500'):
        self.leader=leader; self.fields=[]
    def c(self, tag, data): self.fields.append((tag, data)); return self
    def d(self, tag, ind, *subs):
        assert len(ind)==2
        assert len(subs)%2==0,(tag,subs)
        s=ind+''.join(SF+subs[i]+subs[i+1] for i in range(0,len(subs),2))
        self.fields.append((tag,s)); return self
    def bytes(self, enc='utf-8'):
        d=b''; body=b''
        for tag,data in self.fields:
            b=(data if isinstance(data,bytes) else data.encode(enc))+b'\x1e'
            d+=('%s%04d%05d'%(tag,len(b),len(body))).encode(); body+=b
        d+=b'\x1e'; body+=b'\x1d'
        base=24+len(d); ln=base+len(body)
        l=self.leader
        L=('%05d'%ln+l[5:12]+'%05d'%base+l[17:24]).encode()
        assert len(L)==24
        return L+d+body
def split(b):
    out=[];i=0
    while i<len(b):
        if len(b)-i<24: break
        try: n=int(b[i:i+5])
        except ValueError: break
        out.append(b[i:i+n]); i+=n
    return out
def parse(r):
    base=int(r[12:17]); d=r[24:base-1]; f=[]
    for i in range(0,len(d),12):
        e=d[i:i+12]; tag=e[:3].decode(); ln=int(e[3:7]); st=int(e[7:12])
        f.append((tag, r[base+st:base+st+ln-1]))
    return r[:24], f
def show(r):
    l,f=parse(r); out=['LDR '+l.decode('latin-1')]
    for t,b in f: out.append(t+' '+b.decode('utf8','backslashreplace').replace('\x1f','$'))
    return '\n'.join(out)
def isbn13(n):
    s='978658%06d'%n
    c=(10-sum(int(x)*(1 if i%2==0 else 3) for i,x in enumerate(s))%10)%10
    return s+str(c)
````

</details>

<details><summary><code>searchlib.py</code>: lê os resultados da busca</summary>

````python
import sys, re, json, unicodedata
from urllib.parse import urlencode
sys.path.insert(0,'/home/user/audit/py')
from h import *
IDX=json.load(open('/home/user/audit/data/search_idx.json'))
NAME={v:k for k,v in IDX.items()}
def opac(c,q,page=1,**k):
    p={'q':q}; 
    if page>1: p['page']=page
    p.update(k)
    r=c.get('/search?'+urlencode(p,doseq=True),allow_redirects=False)
    if r.status_code in(302,303): return dict(redirect=r.headers['location'],rows=[int(r.headers['location'].split('/')[-1])],titles=['->'+r.headers['location']],total=1,dym=None,status=r.status_code)
    s=BeautifulSoup(r.text,'lxml'); sec=s.select_one('#results')
    rows=[int(a['href'].split('/')[-1]) for a in s.select('a.result-title')]
    titles=[a.get_text(' ',strip=True) for a in s.select('a.result-title')]
    m=re.search(r'([\d.]+)\s+(?:resultado|record|registro|título)',sec.get_text(' ',strip=True) if sec else '')
    head=s.select_one('.opac-results-head p'); head=head.get_text(' ',strip=True) if head else ''
    t=re.search(r'[\d.]+',head); d=s.select_one('.did-you-mean, .spelling, [class*=mean], [class*=spell]')
    return dict(rows=rows,titles=titles,total=int(t.group().replace('.','')) if t else 0,head=head,dym=d.get_text(' ',strip=True) if d else None,status=r.status_code,html=r.text)
def staff(c,q,**k):
    p={'q':q}; p.update(k)
    r=c.get('/equipe/acervo?'+urlencode(p,doseq=True))
    s=BeautifulSoup(r.text,'lxml')
    return r,s
def nfd(s): return unicodedata.normalize('NFD',s)
def plain(s): return ''.join(ch for ch in nfd(s) if not unicodedata.combining(ch))
def names(rows): return [NAME.get(r,str(r)) for r in rows]
````

</details>

## Dados fictícios

<details><summary><code>gen_search.py</code>: 382 registros para a busca</summary>

````python
import random, sys, unicodedata
sys.path.insert(0,'/home/user/audit/py')
from marcgen import *
random.seed(20261231)
N=[0]
def book(title, author=None, sub=None, year=2000, pub='Editora Farol', place='São Paulo', subjects=(), cdd=None, note=None, summ=None, resp=None, other=None, edition=None, added=(), lang='por', items=1, cn=None, nfd=False, contents=None, series=None, uniform=None, isbn=True, itype='LIV'):
    N[0]+=1; n=N[0]
    r=Rec()
    r.c('001','AUD%06d'%n); r.c('005','20261231080000.0')
    r.c('008','261231s%04d    bl            000 0 %s d'%(year,lang))
    if isbn: r.d('020','  ','a',isbn13(n))
    if cdd: r.d('082','04','a',cdd,'2','23')
    if author: r.d('100','1 ','a',author)
    if uniform: r.d('240','10','a',uniform)
    t=['a',title+(' :' if sub else ' /' if resp else '')]
    if sub: t+=['b',sub+(' /' if resp else '')]
    if resp: t+=['c',resp]
    r.d('245','1'+str(next((len(a)for a in('O ','A ','Os ','As ','Um ','Uma ','The ') if title.startswith(a)),0)),*t)
    if other: r.d('246','3 ','a',other)
    if edition: r.d('250','  ','a',edition)
    r.d('260','  ','a',place+' :','b',pub+',','c',str(year))
    r.d('300','  ','a','%d p. ;'%random.randint(60,600),'c','21 cm')
    if series: r.d('490','1 ','a',series)
    if note: r.d('500','  ','a',note)
    if contents: r.d('505','0 ','a',contents)
    if summ: r.d('520','  ','a',summ)
    for s in subjects:
        p=s.split(' -- '); r.d('650',' 4','a',p[0],*sum((['x',x] for x in p[1:]),[]))
    for a in added: r.d('700','1 ','a',a)
    for i in range(items):
        b='CEN' if i%2==0 else 'BAI'
        r.d('952','  ','a',b,'b',b,'o',cn or ((cdd or '000')+' '+(author or title)[0]+'%03d'%n),'p','AUD%07d'%(n*10+i),'y',itype)
    if nfd: r.fields=[(t,unicodedata.normalize('NFD',d)) for t,d in r.fields]
    return n,r
R=[]
def add(*a,**k):
    n,r=book(*a,**k); R.append(r); return n
MA='Assis, Machado de, 1839-1908'
# studies FIRST so that instance order does not help the book itself
idx={}
idx['estudo1']=add('A retórica do ciúme em Dom Casmurro','Teles, Arminda',sub='leituras de Dom Casmurro',year=2004,subjects=['Assis, Machado de, 1839-1908. Dom Casmurro -- Crítica e interpretação','Dom Casmurro (Personagem)'],note='Estudo sobre Dom Casmurro, de Machado de Assis.',summ='Dom Casmurro lido por Dom Casmurro: o narrador Dom Casmurro e a construção de Capitu.',cdd='869.93')
idx['estudo2']=add('Dom Casmurro','Prado, Otávio do',sub='roteiro de leitura',year=1998,subjects=['Dom Casmurro','Assis, Machado de, 1839-1908 -- Crítica e interpretação'],note='Roteiro de Dom Casmurro para o vestibular.',summ='Resumo de Dom Casmurro.',cdd='869.93')
idx['estudo3']=add('Capitu e a mulher fatal','Lemos, Rute',sub='análise de Dom Casmurro',year=2007,subjects=['Dom Casmurro','Mulheres na literatura'],note='Sobre Dom Casmurro.',cdd='869.93')
idx['dc1']=add('Dom Casmurro',MA,year=1995,pub='Ática',subjects=['Romance brasileiro'],cdd='869.33',items=3)
idx['dc2']=add('Dom Casmurro',MA,year=2016,pub='Penguin',subjects=['Ficção brasileira'],cdd='869.33',items=2)
idx['dc3']=add('Dom Casmurro',MA,year=2010,pub='L&PM',subjects=['Literatura brasileira'],cdd='869.33')
idx['mabio']=add('Machado de Assis','Pereira, Lúcia',sub='estudo crítico e biográfico',year=1988,subjects=['Assis, Machado de, 1839-1908 -- Biografia'],cdd='928.699')
idx['mabio2']=add('O enigma de Machado de Assis','Sena, Ivo',year=2001,subjects=['Assis, Machado de, 1839-1908 -- Crítica e interpretação'],note='Inclui bibliografia de Machado de Assis.',cdd='869.93')
for t,y in [('Memórias póstumas de Brás Cubas',2001),('Quincas Borba',1999),('O alienista',2008),('Esaú e Jacó',1997),('Helena',2003),('A mão e a luva',1996),('Iaiá Garcia',1994),('Contos fluminenses',2002),('Papéis avulsos',2011),('Memorial de Aires',2005)]:
    idx[t]=add(t,MA,year=y,pub='Ática',subjects=['Literatura brasileira'],cdd='869.33',items=2)
AL='Alencar, José de, 1829-1877'
for t,y in [('Iracema',2001),('O guarani',1999),('Senhora',2003),('Lucíola',1998),('Til',2012)]:
    idx[t]=add(t,AL,year=y,pub='Ática',subjects=['Romance brasileiro'],cdd='869.33')
GR='Ramos, Graciliano, 1892-1953'
for t in ['Vidas secas','São Bernardo','Angústia','Infância']:
    idx[t]=add(t,GR,year=2009,pub='Record',subjects=['Romance brasileiro'],cdd='869.33')
JA='Amado, Jorge, 1912-2001'
for t in ['Capitães da areia','Gabriela, cravo e canela','Mar morto','Tenda dos milagres']:
    idx[t]=add(t,JA,year=2008,pub='Companhia das Letras',subjects=['Romance brasileiro'],cdd='869.33')
CL='Lispector, Clarice, 1920-1977'
for t in ['A hora da estrela','Perto do coração selvagem','Laços de família','Água viva']:
    idx[t]=add(t,CL,year=1998,pub='Rocco',place='Rio de Janeiro',subjects=['Literatura brasileira'],cdd='869.33')
idx['gsv']=add('Grande sertão',"Rosa, João Guimarães, 1908-1967",sub='veredas',year=2001,pub='Nova Fronteira',place='Rio de Janeiro',subjects=['Romance brasileiro'],cdd='869.33')
idx['sertoes']=add('Os sertões','Cunha, Euclides da, 1866-1909',year=2002,subjects=['Canudos, Guerra de, 1897'],cdd='981.05')
idx['cortico']=add('O cortiço','Azevedo, Aluísio, 1857-1913',year=1997,pub='Ática',subjects=['Romance brasileiro'],cdd='869.33')
idx['policarpo']=add('Triste fim de Policarpo Quaresma','Barreto, Lima, 1881-1922',year=1995,subjects=['Romance brasileiro'],cdd='869.33')
# Generic
for i in range(1,4):
    idx['port%d'%i]=add('Português','Cereja, Wanda',sub='linguagens, volume %d'%i,year=2013,subjects=['Língua portuguesa -- Estudo e ensino'],cdd='469.07')
idx['hb']=add('História do Brasil','Fausto, Beto',year=2006,subjects=['Brasil -- História'],cdd='981')
idx['hgb']=add('História geral do Brasil','Linhares, Marta',year=2000,subjects=['Brasil -- História'],cdd='981')
idx['hsp']=add('História da cidade de São Paulo','Porta, Paula',year=2004,subjects=['São Paulo (SP) -- História'],cdd='981.61')
idx['sp3']=add('São Paulo','Toledo, Benê',sub='três cidades em um século',year=2007,subjects=['São Paulo (SP) -- História'],cdd='981.61')
idx['spcid']=add('A cidade de São Paulo','Morse, Rick',year=1970,subjects=['Urbanização'],cdd='981.61')
idx['spapost']=add('Vida de São Paulo Apóstolo','Holz, Jos',year=1994,subjects=['Paulo, Apóstolo, Santo'],cdd='225.92')
# plurals / accents
P=[('acao1','Ação cultural para a liberdade'),('acao2','Ações afirmativas no ensino superior'),('acao3','Pesquisa-ação na escola'),
('animal1','O animal que logo sou'),('animal2','Animais da caatinga'),
('papel1','O papel da escola'),('papel2','Papéis de parede do século XIX'),
('cancao1','Canção do exílio'),('cancao2','Canções de ninar'),
('leao1','O leão e a savana'),('leoes1','Leões do deserto'),
('pao1','O pão nosso'),('paes1','Pães caseiros'),
('mulher1','A mulher na república'),('mulher2','Mulheres operárias'),
('flor1','A flor do ipê'),('flor2','Flores do cerrado'),
('luz1','Luz sobre o porto'),('luz2','Luzes da cidade'),
('jovem1','O jovem leitor'),('jovem2','Jovens leitores'),
('pais1','O país do sol'),('pais2','Países do sul'),
('dificil1','Um caso difícil'),('dificil2','Casos difíceis'),
('imovel1','O imóvel urbano'),('imovel2','Imóveis rurais'),
('mes1','O mês das chuvas'),('mes2','Meses de seca'),
('cidadao1','O cidadão e a lei'),('cidadao2','Cidadãos do mundo'),
('coracao1','O coração do boi'),('coracao2','Corações valentes'),
('homem1','O homem do norte'),('homem2','Homens do mar'),
('facil1','Álgebra fácil'),('facil2','Receitas fáceis'),
('lencol1','O lençol azul'),('lencol2','Lençóis maranhenses'),
('irmao1','O irmão do meio'),('irmao2','Irmãos de armas'),
('aluno1','O aluno e o mestre'),('aluno2','Alunos do campo'),
('pessoa1','A pessoa do outro'),('pessoa2','Pessoas da rua'),
('nacao1','A nação imaginada'),('nacao2','Nações unidas'),
('hotel1','O hotel da praia'),('hotel2','Hotéis do Brasil'),
('sol1','O sol da manhã'),('sol2','Sóis distantes'),
('mal1','O mal na filosofia'),('mal2','Males do corpo')]
for k,t in P: idx[k]=add(t,'Autor%s, Teste'%k.capitalize().replace('1','').replace('2','').replace('3',''),year=2010,subjects=['Assunto geral'],cdd='300')
# hyphens / apostrophes / symbols
H=[('gc','Guarda-chuva amarelo'),('pm','Pós-modernismo e política'),('ea','Ensino-aprendizagem de línguas'),('afro','Cultura afro-brasileira'),('bem','O bem-te-vi'),
('seg','Segunda-feira sem falta'),('auto1','Auto-ajuda e mercado'),('auto2','Autoajuda no trabalho'),('copo',"Tempestade em copo d'água"),('copo2','Pingo-d’água e outras flores'),
('sb',"Santa Bárbara d'Oeste em fotos"),('1984','1984'),('f451','Fahrenheit 451'),('cpp','Programação em C++'),('csharp','Aprenda C# em 21 dias'),('net','O livro do .NET'),
('dp2','Dom Pedro II'),('dp1','Dom Pedro I'),('dj','D. João VI no Brasil'),('sxx','História do século XX'),('micro','Micro-organismos'),('micro2','Microrganismos do solo'),
('contra','Contra-ataque'),('ultra','Ultrassom na prática'),('exaluno','Ex-alunos ilustres'),('wifi','Wi-Fi para todos'),('at','Marketing & vendas'),('obra','Obras completas'),('cartas','Cartas'),('poemas','Poemas'),('poesias','Poesias'),('contos','Contos')]
for k,t in H: idx[k]=add(t,'Silva, Hifenila',year=2011,subjects=['Assunto geral'],cdd='400')
# NFD records
idx['nfd1']=add('Educação ambiental na praça','Gonçalves, Antônia',year=2015,subjects=['Educação ambiental'],cdd='363.7',nfd=True)
idx['nfd2']=add('Memória e sociedade','Bosi, Éclea',year=1994,subjects=['Velhice -- Aspectos sociais'],cdd='155.67',nfd=True)
idx['nfc1']=add('Educação ambiental no rio','Gonçalves, Antônio',year=2015,subjects=['Educação ambiental'],cdd='363.7')
# foreign
idx['oldman']=add('The old man and the sea','Hemingway, Ernest, 1899-1961',year=1952,place='New York',pub='Scribner',lang='eng',subjects=['American fiction'],cdd='813.52')
idx['cien']=add('Cien años de soledad','García Márquez, Gabriel, 1927-2014',year=1967,place='Buenos Aires',pub='Sudamericana',lang='spa',subjects=['Novela colombiana'],cdd='863')
idx['cem']=add('Cem anos de solidão','García Márquez, Gabriel, 1927-2014',year=1996,place='Rio de Janeiro',pub='Record',subjects=['Romance colombiano'],cdd='863')
# books about books: generic word relevance
idx['freire1']=add('Pedagogia do oprimido','Freire, Paulo, 1921-1997',year=1987,pub='Paz e Terra',place='Rio de Janeiro',subjects=['Educação popular'],cdd='370.1')
idx['freire2']=add('Educação como prática da liberdade','Freire, Paulo, 1921-1997',year=1980,pub='Paz e Terra',place='Rio de Janeiro',subjects=['Educação popular'],cdd='370.1')
idx['freire3']=add('Paulo Freire','Gadotti, Moa',sub='uma biobibliografia',year=1996,subjects=['Freire, Paulo, 1921-1997'],cdd='923.7',note='Sobre Paulo Freire e a Pedagogia do oprimido.')
# ties
for i in range(1,241):
    k='tie%03d'%i; idx[k]=add('Caderno de exercícios','Souza, Tiê',year=2018,pub='Didática',subjects=['Exercícios'],cdd='372',items=1)
with open('/home/user/audit/data/search.mrc','wb') as f:
    for r in R: f.write(r.bytes())
import json
json.dump(idx,open('/home/user/audit/data/search_idx.json','w'))
print(len(R),'records')
````

</details>

<details><summary><code>gen_fields.py</code>: um registro para cada campo MARC21</summary>

````python
"""One rich MARC21 record per tag of the framework: every subfield carries a unique token."""
import json, sys
sys.path.insert(0,'/home/user/audit/py')
from marcgen import *
F=json.load(open('/home/user/audit/elz/data/koha-26.05/marc21_framework.json'))['fields']
names={}; recs=[]; tokens={}
std={'000','001','003','005','006','007','008'}
def tok(tag,code,occ=1):
    t='zq%sx%s%s'%(tag,code if code.isalnum() else 'z',occ); return t
SPECIAL={('041','a'):'por',('041','h'):'eng',('041','b'):'spa',('041','j'):'fre',('041','d'):'ita',('044','a'):'bl',('043','a'):'s-bl---',('022','a'):'0100-879X',('020','a'):'9786580000012'}
n=0
for f in F:
    tag=f.get('tag') or f.get('tagfield')
    if tag is None or not tag.isdigit() or tag in std or tag>='900' or tag=='245': continue
    if tag in ('880',): continue
    n+=1
    r=Rec(); r.c('001','CAMPO%s'%tag); r.c('003','BR-FIC'); r.c('005','20260101000000.0'); r.c('008','260101s2020    bl            000 0 por d')
    subs=[]
    for s in f['subfields']:
        c=s['code']
        if not (c.isalnum() and len(c)==1): continue
        v=SPECIAL.get((tag,c)) or (tok(tag,c))
        if c=='8': v='1\\a' and '1.1'
        if c=='6': continue
        if c=='9': continue
        if c=='0': v='(BR-FIC)'+tok(tag,'0')
        if c=='2': v=tok(tag,'2')
        if c=='u' : v='http://exemplo.invalid/'+tok(tag,'u')
        subs+= [c,v]; tokens.setdefault(tag,{})[c]=v
    subs0=subs
    if not subs: continue
    fields=[(tag,'  ',subs0)]
    done=False
    if tag<'245': r.d(tag,'  ',*subs0); r.d('245','00','a','Registro do campo %s'%tag)
    else: r.d('245','00','a','Registro do campo %s'%tag); r.d(tag,'  ',*subs0)
    recs.append((tag,r)); names[tag]=f['label']
with open('/home/user/audit/data/fields.mrc','wb') as o:
    for t,r in recs: o.write(r.bytes())
json.dump({'tokens':tokens,'names':names},open('/home/user/audit/data/fields.json','w'))
print(len(recs),'tags;',sum(len(v) for v in tokens.values()),'subfields')
````

</details>

<details><summary><code>gen_rich.py</code>: 60 registros muito completos</summary>

````python
"""Realistic, very rich fictional MARC21 records to compare field by field after each edit."""
import sys
sys.path.insert(0,'/home/user/audit/py')
from marcgen import *
def rich(n, title='O rio das águas claras'):
    r=Rec('00000cam a2200000 i 4500')
    r.c('001','RICO%05d'%n); r.c('003','BR-FIC'); r.c('005','20250102030405.6'); r.c('007','ta'); r.c('008','200115t20202019spba     b    001 0 por d')
    r.d('010','  ','a','  20200%05d'%n)
    r.d('015','  ','a','B2020-%05d'%n,'2','bnb')
    r.d('020','  ','a',isbn13(500000+n),'q','(brochura)','c','R$ 45,00','z','9788500000000')
    r.d('020','  ','a',isbn13(600000+n),'q','(capa dura)')
    r.d('024','7 ','a','10.5555/fict.%d'%n,'2','doi')
    r.d('035','  ','a','(OCoLC)99%06d'%n,'z','(OCoLC)88%06d'%n)
    r.d('040','  ','a','BR-FIC','b','por','e','rda','c','BR-FIC','d','BR-OUT','d','BR-MAIS')
    r.d('041','1 ','a','por','h','eng','h','lat')
    r.d('041','17','a','pt-BR','2','bcp47')
    r.d('043','  ','a','s-bl---','a','s-bl-sp')
    r.d('082','04','a','869.35','2','23','q','BR-FIC')
    r.d('082','04','a','981.03','2','22')
    r.d('090','  ','a','869.35','b','L557r')
    r.d('100','1 ','a','Lemos, Teodora,','d','1950-','e','autora,','e','ilustradora.','4','aut','4','ill','0','(viaf)000111%d'%n,'1','http://exemplo.invalid/id/%d'%n)
    r.d('240','10','a','River %d of clear waters.'%n,'l','Português','f','2019')
    r.d('245','12','a',title+' :','b','romance em três partes =','n','Livro 1,','p','As nascentes /','c','Teodora Lemos ; tradução de Ivo Reis ; prefácio de Ana Sá.')
    r.d('246','11','a','River %d of clear waters'%n)
    r.d('246','3 ','i','Título da capa:','a','Rio das águas claras','5','BR-FIC')
    r.d('250','  ','a','2. ed. rev. /','b','revista por Ivo Reis')
    r.d('264',' 1','a','São Paulo :','b','Editora Farol ;','a','Lisboa :','b','Cais Editora,','c','2020','c','c2019.')
    r.d('264',' 3','a','Barueri :','b','Gráfica Norte,','c','2020.')
    r.d('264',' 4','c','©2019')
    r.d('300','  ','a','2 v. (xii, 340 p., [8] p. de estampas) :','b','il. (algumas color.) ;','c','23 cm +','e','1 mapa')
    r.d('336','  ','a','texto','b','txt','2','rdacontent','3','volume')
    r.d('337','  ','a','sem mediação','b','n','2','rdamedia')
    r.d('338','  ','a','volume','b','nc','2','rdacarrier')
    r.d('490','1 ','a','Coleção Horizonte ;','v','v. 12')
    r.d('490','1 ','a','Biblioteca do rio,','x','1234-5678 ;','v','3')
    r.d('500','  ','a','Título original: River of clear waters.','5','BR-FIC')
    r.d('500','  ','3','v. 2:','a','Inclui errata.')
    r.d('504','  ','a','Inclui referências bibliográficas (p. 320-330) e índice.','b','120')
    r.d('505','00','g','v. 1.','t','As nascentes /','r','T. Lemos --','g','v. 2.','t','A foz.')
    r.d('506','1 ','a','Uso restrito à consulta local.','5','BR-FIC')
    r.d('520','  ','a','Uma família atravessa o rio em três gerações.','b','Resumo ampliado com contexto histórico.','c','Editora')
    r.d('520','1 ','a','Resenha: narrativa segura e poética.')
    r.d('521','1 ','a','14-18.','b','Editora')
    r.d('530','  ','a','Também disponível em formato digital.','u','http://exemplo.invalid/rio')
    r.d('538','  ','a','Requer leitor de PDF.')
    r.d('546','  ','a','Texto em português, com trechos em latim.','b','Alfabeto latino')
    r.d('561','1 ','a','Doação da família Reis em 1998.','5','BR-FIC')
    r.d('583','1 ','a','restaurado','c','20210503','k','Oficina de papel','5','BR-FIC')
    r.d('586','  ','a','Prêmio Cidade Imaginária, 2020')
    r.d('590','  ','a','Exemplar 2 com dedicatória.')
    r.d('600','14','a','Lemos, Teodora,','d','1950-','x','Crítica e interpretação','v','Ensaios')
    r.d('650',' 0','a','Rivers','z','Brazil','v','Fiction','0','(lcsh)sh85114250')
    r.d('650',' 7','a','Rios','x','Aspectos sociais','z','Brasil','y','Século XX','v','Ficção','2','larpcal','0','(BR-FIC)777')
    r.d('651',' 4','a','São Francisco, Rio (Brasil)','x','História')
    r.d('653','  ','a','águas','a','família','a','travessia')
    r.d('655',' 7','a','Romance histórico','2','lcgft')
    r.d('690','  ','a','Assunto local da casa')
    r.d('700','1 ','a','Reis, Ivo,','d','1960-','e','tradutor,','e','revisor.','4','trl','0','(viaf)222')
    r.d('700','12','i','Contém (obra):','a','Sá, Ana.','t','A margem.','l','Português','f','2018')
    r.d('710','2 ','a','Editora Farol.','b','Departamento de Arte','e','designer')
    r.d('740','02','a','Mapa do rio')
    r.d('765','08','i','Tradução de:','a','Lemos, Teodora','t','River of clear waters','w','(OCoLC)555','z','9780000000002')
    r.d('773','0 ','t','Obras reunidas de Teodora Lemos','g','v. 3, p. 10-90','w','(BR-FIC)999')
    r.d('776','08','i','Versão eletrônica:','a','Lemos, Teodora','t','Rio das águas claras','z','9786580000999','w','(OCoLC)666')
    r.d('800','1 ','a','Lemos, Teodora,','d','1950-','t','Obras ;','v','v. 3')
    r.d('830',' 0','a','Coleção Horizonte ;','v','v. 12')
    r.d('830',' 0','a','Biblioteca do rio','x','1234-5678 ;','v','3')
    r.d('856','42','3','Sumário','u','http://exemplo.invalid/rio/sumario','z','Acesso livre','y','Ver sumário')
    r.d('880','1 ','6','100-01/$1','a','レモス, テオドラ')
    r.d('901','  ','a','campo local 901','b','segundo valor')
    r.d('942','  ','c','LIV','2','ddc')
    r.d('952','  ','0','0','1','0','2','ddc','4','0','7','0','9','%d'%(9000+n),'a','CEN','b','CEN','c','EST','d','2020-03-01','e','Livraria Fictícia','g','45.00','i','T%05d'%n,'l','4','o','869.35 L557r v.1','p','RICO%05dA'%n,'r','2024-01-01','t','1','v','60.00','w','2020-03-01','y','LIV','x','nota interna','z','nota pública')
    r.d('952','  ','0','0','1','0','2','ddc','4','0','7','0','9','%d'%(9500+n),'a','BAI','b','CEN','d','2020-03-01','o','869.35 L557r v.2','p','RICO%05dB'%n,'t','2','y','LIV')
    return r
if __name__=='__main__':
    with open('/home/user/audit/data/rich.mrc','wb') as f:
        for i in range(1,61): f.write(rich(i,'O rio %d das águas claras'%i).bytes())
    print(len(rich(1).bytes()),'bytes each')
````

</details>

<details><summary><code>gen_bulk.py</code>: arquivos grandes</summary>

````python
import sys; sys.path.insert(0,'/home/user/audit/py')
from marcgen import *
def bulk(n,start=0,items=True,tag='BLK'):
    out=[]
    for i in range(start,start+n):
        r=Rec(); r.c('001','%s%06d'%(tag,i)); r.c('003','BR-FIC'); r.c('008','261231s%04d    bl            000 0 por d'%(1950+i%75))
        r.d('020','  ','a',isbn13(700000+i)); r.d('100','1 ','a','Autora %d, Fictícia'%(i%900)); r.d('245','10','a','Título fictício número %d sobre matéria %d /'%(i,i%200),'c','Autora %d.'%(i%900))
        r.d('260','  ','a','Recife :','b','Editora %d,'%(i%50),'c',str(1950+i%75)); r.d('300','  ','a','%d p.'%(50+i%500)); r.d('650',' 4','a','Assunto %d'%(i%200))
        if items: r.d('952','  ','a','CEN','b','CEN','o','%03d F%d'%(i%1000,i),'p','%s%07d'%(tag[0],i),'y','LIV')
        out.append(r.bytes())
    return b''.join(out)
if __name__=='__main__':
    n=int(sys.argv[1]); open(sys.argv[2],'wb').write(bulk(n))
````

</details>

## Parte 1: busca

<details><summary><code>exp_full3.py</code>: B-1, disco cheio com várias sobras de espaço</summary>

````python
"""B-1 again, with the free space left as a parameter: the first edit must fit in the database and not in the index.
usage: exp_full3.py KB... ; each value uses its own small disk."""
from edit import *; from desk import patrons,lend,give_back
SRC='/home/user/audit/lib/busca'
def once(kb,mb=70):
    M='/home/user/audit/small_%s_%d'%(os.path.basename(BIN)[-6:],kb); D=M+'/lib'; os.makedirs(M,exist_ok=True); subprocess.run(['mount','-t','tmpfs','-o','size=%dm'%mb,'tmpfs',M],check=True); sv=None
    free=lambda: (lambda s:s.f_bavail*s.f_frsize//1024)(os.statvfs(M))
    def counts(c): h=health(c); return h[h.find('Registros'):h.find('Obras')].strip()
    try:
        clone(SRC,D); B=patrons(D); sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); idle(c)
        ks=['Senhora','O guarani','Lucíola','Quincas Borba','O alienista','Angústia','Infância','Mar morto','A hora da estrela','Vidas secas']; found=lambda: sum(IDX[k] in opac(c,k)['rows'] for k in ks)
        f=open(M+'/enche','wb')
        while free()>kb+32: f.write(b'\0'*((min(free()-kb,4096) if free()>4500 else 32)*1024)); f.flush()
        r=[retitle(c,D,IDX['Iracema'],'Iracema disco cheio %d'%k).status_code for k in range(3)]; time.sleep(2.2); f.close(); os.remove(M+'/enche'); time.sleep(2.5); a=counts(c)
        for k in ks: lend(c,1,'AUD%07d'%(IDX[k]*10),B[0])
        time.sleep(2.5); print('livres %4d KB: edições %s | depois de liberar: %s | 10 empréstimos no banco: %d, achados na busca: %d de 10 | %s'%(kb,r,a,q(D,'select count(*) from loans')[0][0],found(),counts(c)),flush=True); return found()<10
    finally:
        sv and sv.alive() and sv.term(); time.sleep(.3); subprocess.run(['umount','-l',M]); os.rmdir(M)
for kb in map(int,sys.argv[1:]): once(kb)
````

</details>

<details><summary><code>exp_full2.py</code>: B-1, a primeira versão, que também reinicia e refaz o índice</summary>

````python
"""After a full disk is freed: does each title lent from then on stay in the search?"""
from edit import *; from desk import patrons,lend,give_back
SRC='/home/user/audit/lib/busca'; M='/home/user/audit/small2'; D=M+'/lib'
os.makedirs(M,exist_ok=True); subprocess.run(['mount','-t','tmpfs','-o','size=70m','tmpfs',M],check=True)
sv=None
def free(): s=os.statvfs(M); return s.f_bavail*s.f_frsize//1024
def counts(c):
    h=health(c); return h[h.find('Registros'):h.find('Obras')].strip(), waiting(c), ('confere com o banco' in h)
try:
    clone(SRC,D); B=patrons(D); sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); idle(c)
    ks=['Senhora','O guarani','Lucíola','Quincas Borba','O alienista','Angústia','Infância','Mar morto','A hora da estrela','Vidas secas']
    print('antes: achados',sum(IDX[k] in opac(c,k)['rows'] for k in ks),'de',len(ks),counts(c))
    f=open(M+'/enche','wb')
    while free()>120: f.write(b'\0'*((min(free()-100,4096) if free()>4500 else 32)*1024)); f.flush()
    r=[retitle(c,D,IDX['Iracema'],'Iracema disco cheio %d'%k).status_code for k in range(3)]; print('edicoes com o disco cheio',r); time.sleep(2.2)
    f.close(); os.remove(M+'/enche'); print('espaco liberado; livre KB',free()); time.sleep(2.5); print('   ',counts(c))
    for k in ks: 
        r=lend(c,1,'AUD%07d'%(IDX[k]*10),B[0]); 
        if r.status_code!=303: print(k,r.status_code)
    print('10 emprestimos feitos depois de liberar o espaco; no banco',q(D,'select count(*) from loans')[0][0]); time.sleep(2.5)
    print('depois: achados',sum(IDX[k] in opac(c,k)['rows'] for k in ks),'de',len(ks),counts(c))
    print('titulo novo:'); 
    sv.term(); sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); time.sleep(1.5); print('apos reiniciar: achados',sum(IDX[k] in opac(c,k)['rows'] for k in ks),'de',len(ks),counts(c))
    for k in ks[:3]: give_back(c,'AUD%07d'%(IDX[k]*10),B[0])
    time.sleep(1.8); print('3 devolvidos depois de reiniciar: achados',sum(IDX[k] in opac(c,k)['rows'] for k in ks),'de',len(ks),counts(c))
    sv.term(); shutil.rmtree(D+'/index'); sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); idle(c); time.sleep(0.5); print('apagando a pasta index e reiniciando: achados',sum(IDX[k] in opac(c,k)['rows'] for k in ks),'de',len(ks),counts(c))
    sv.term()
finally:
    try: sv and sv.alive() and sv.kill()
    finally: time.sleep(0.3); subprocess.run(['umount',M])
````

</details>

<details><summary><code>exp_enc.py</code>: B-2 e I-5, acentos em seis arquivos</summary>

````python
"""Encodings: MARC-8, UTF-8, Latin-1, mislabelled; what is stored and what the search finds."""
from consist import *; import marcgen as M, shutil, unicodedata as U, searchlib as S
ANSEL={'\u0303':b'\xe4','\u0301':b'\xe2','\u0300':b'\xe1','\u0302':b'\xe3','\u0308':b'\xe8','\u0327':b'\xf0'}
def marc8(s):
    out=b''; d=U.normalize('NFD',s); i=0
    while i<len(d):
        base=d[i]; j=i+1; marks=b''
        while j<len(d) and U.combining(d[j]): marks+=ANSEL[d[j]]; j+=1
        out+=marks+base.encode('ascii'); i=j
    return out
def rec(n,enc,flag,title='Educação ambiental na praça de São João',author='Antônio Gonçalves Araújo'):
    r=M.Rec('00000nam %s2200000 a 4500'%flag); t='%s %s'%(title,n)
    f=lambda s:(marc8(s) if enc=='marc8' else s.encode(enc))
    r.c('001','ENC'+n); r.c('008','260101s2020    bl            000 0 por d')
    r.fields.append(('100',b'1 \x1fa'+f(author))); r.fields.append(('245',b'10\x1fa'+f(t))); return r.bytes()
cases={'marc8 certo (posicao 09 em branco)':('Aa','marc8',' '),'utf-8 certo':('Bb','utf-8','a'),'latin-1 dizendo marc8':('Cc','latin-1',' '),'latin-1 dizendo utf-8':('Dd','latin-1','a'),'utf-8 dizendo marc8':('Ee','utf-8',' '),'marc8 dizendo utf-8':('Ff','marc8','a')}
from setup_lib import make
D='/home/user/audit/lib/enc'; shutil.rmtree(D,ignore_errors=True); fs=[]
for k,(n,e,fl) in cases.items():
    p='/home/user/audit/data/enc_%s.mrc'%n; open(p,'wb').write(rec(n,e,fl)); fs.append(p)
make(D,files=fs)
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); o=Client(sv.base)
print('%-36s %-52s %-10s busca publica / equipe'%('arquivo','titulo gravado','forma'))
for k,(n,e,fl) in cases.items():
    r=q(D,"select title from instances where title like '% "+n+"'"); 
    if not r: print('%-36s NAO ENTROU'%k); continue
    t=r[0][0]; form='composto' if U.normalize('NFC',t)==t and any(ord(x)>127 for x in t) else 'separado' if U.normalize('NFD',t)==t and any(ord(x)>127 for x in t) else '?'
    a='educação ambiental %s'%n; pub=c.get('/search',params={'q':a}).text; st=c.get('/equipe/acervo',params={'q':a}).text
    aut=c.get('/search',params={'q':'antônio gonçalves %s'%n}).text; noac=c.get('/search',params={'q':'educacao ambiental %s'%n}).text
    print('%-36s %-52s %-10s %s / %s | autor %s | sem acento %s'%(k,t[:52],form,'acha' if ('praça de São João '+n) in U.normalize('NFC',pub) else 'NAO ACHA','acha' if ('praça de São João '+n) in U.normalize('NFC',st) else 'NAO ACHA','acha' if n in aut and 'praça' in U.normalize('NFC',aut) else 'NAO ACHA','acha' if ('praça de São João '+n) in U.normalize('NFC',noac) else 'NAO ACHA'))
sv.term()
print('autores:',q(D,'select id,heading from agents'))
````

</details>

<details><summary><code>exp_corrupt.py</code>: B-3, índice estragado de nove formas</summary>

````python
"""A damaged index: does the server start, what does it say, does search answer, does it heal alone?"""
from consist import *; from concurrent.futures import ThreadPoolExecutor
import glob
SRC='/home/user/audit/lib/busca'
def seg(d,ext): return sorted(glob.glob(d+'/index/*'+ext))[0]
def w(p,b): open(p,'wb').write(b)
def garble(p):
    b=bytearray(open(p,'rb').read()); 
    for i in range(0,len(b),7): b[i]^=0x5a
    w(p,bytes(b))
CASES={
 'a_sem_pasta': lambda d: shutil.rmtree(d+'/index'),
 'b_meta_vazio': lambda d: w(d+'/index/meta.json',b''),
 'c_meta_sumiu': lambda d: os.remove(d+'/index/meta.json'),
 'd_term_truncado': lambda d: w(seg(d,'.term'),open(seg(d,'.term'),'rb').read()[:3000]),
 'e_store_sumiu': lambda d: os.remove(seg(d,'.store')),
 'f_idx_embaralhado': lambda d: garble(seg(d,'.idx')),
 'g_paginas_meta_vazio': lambda d: w(d+'/index/pages/meta.json',b''),
 'h_managed_vazio': lambda d: w(d+'/index/.managed.json',b''),
 'i_store_embaralhado': lambda d: garble(seg(d,'.store')),
}
def one(k):
    d='/home/user/audit/lib/cor_'+k; clone(SRC,d); CASES[k](d); o='/home/user/audit/lib/cor_'+k+'.out'
    if os.path.exists(o): os.remove(o)
    out=[]
    sv=Server(d,cfg=d+'.toml',wait=12); code=sv.p.poll()
    out.append('%s: %s em %.1fs'%(k,'SUBIU' if code is None else 'NAO SUBIU (codigo %s)'%code,sv.ready))
    if code is None:
        c=Client(sv.base,'admin'); t=time.time()
        while time.time()-t<6 and opac(c,'casmurro')['total']!=6: time.sleep(0.3)
        r=opac(c,'casmurro'); out.append('   busca "casmurro": http %s, %s (esperado 6)'%(r['status'],r['total'])); out.append('   saude: '+health(c)[:300]); sv.term()
    txt=[l for l in sv.out().splitlines() if l.strip() and not l.startswith('===')]
    out+=['   diz: '+l[:260] for l in txt[-4:]]
    lg=[]
    for f in glob.glob(d+'/logs/*.jsonl'):
        for l in open(f):
            try: j=json.loads(l)
            except Exception: continue
            if j.get('level') in('ERROR','WARN','error','warn'): lg.append(l.strip()[:220])
    out+=['   log: '+l for l in lg[-3:]]
    shutil.rmtree(d,ignore_errors=True); return '\n'.join(out)
with ThreadPoolExecutor(3) as ex:
    for r in ex.map(one,CASES): print(r)
````

</details>

<details><summary><code>walcut.py</code>: B-4, corta as últimas gravações do banco</summary>

````python
"""Simulates a power loss: drops the last N committed transactions of a WAL that never reached the disk.
usage: walcut.commits(path) -> list of end offsets of each commit; walcut.cut(path, keep_commits)"""
import struct
def commits(p):
    b=open(p,'rb').read()
    if len(b)<32: return [],0
    page=struct.unpack('>I',b[8:12])[0]; salt=b[16:24]; out=[]; o=32
    while o+24+page<=len(b):
        h=b[o:o+24]
        if h[8:16]!=salt: break
        o+=24+page
        if struct.unpack('>I',h[4:8])[0]: out.append(o)
    return out,page
def cut(p,keep):
    c,_=commits(p); end=c[keep-1] if keep else 32
    with open(p,'r+b') as f: f.truncate(end)
    return len(c),keep
````

</details>

<details><summary><code>exp_wal.py</code>: B-4, queda de energia</summary>

````python
"""Power cut: the last commits of the database never reached the disk, but the index kept them."""
from edit import *; import walcut
SRC='/home/user/audit/lib/busca'; D='/home/user/audit/lib/luz'; clone(SRC,D)
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); idle(c)
a,b,e=IDX['Helena'],IDX['Iracema'],IDX['Til']
print('efeitos antes',q(D,'select max(id) from effect_outbox'))
r=retitle(c,D,a,'Helena gravada antes da queda'); print('edicao 1',r.status_code,r.text[:80])
time.sleep(1.5)
for k in range(5):
    r=retitle(c,D,b,'Iracema mudança perdida %d'%k); 
    if r.status_code!=200: print(r.status_code,r.text[:120])
print('idle',idle(c)); print('efeitos',q(D,'select max(id) from effect_outbox'),'busca "perdida":',opac(c,'perdida')['total'])
sv.kill()
p=D+'/elzevir.db-wal'; cs,_=walcut.commits(p); print('transacoes no WAL',len(cs))
# find how many commits to drop so that only the first edit stays
keep=len(cs)
import sqlite3
def edit_seen(keep):
    t='/home/user/audit/lib/luz_t'; shutil.rmtree(t,ignore_errors=True); os.makedirs(t); shutil.copy(D+'/elzevir.db',t); shutil.copy(p,t+'/elzevir.db-wal'); walcut.cut(t+'/elzevir.db-wal',keep)
    c2=sqlite3.connect(t+'/elzevir.db'); v=(c2.execute('select title from instances where id=?',(a,)).fetchone()[0],c2.execute('select title from instances where id=?',(b,)).fetchone()[0]); c2.close(); return v
while keep>0 and edit_seen(keep)[1]!='Iracema': keep-=1
print('mantendo',keep,'de',len(cs),'->',edit_seen(keep)); walcut.cut(p,keep)
try: os.remove(D+'/elzevir.db-shm')
except FileNotFoundError: pass
print('--- a luz volta')
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); time.sleep(2.5)
print('efeitos no banco',q(D,'select max(id) from effect_outbox'),'titulos no banco:',q(D,'select title from instances where id in (?,?)',a,b))
print('busca "perdida" (nao existe mais no banco):',opac(c,'perdida')['titles']); print('saude:',waiting(c),'|',health(c)[:200])
r=retitle(c,D,e,'Til novo título depois da queda'); print('edicao depois da queda',r.status_code); time.sleep(3)
print('busca "depois da queda":',opac(c,'til novo título')['total'],'(esperado 1)'); print('efeitos',q(D,'select max(id) from effect_outbox')); print('saude:',waiting(c),'|',health(c)[:200])
sv.term(); sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); time.sleep(2); print('apos reiniciar, busca:',opac(c,'til novo título')['total'],'(esperado 1)'); 
n=0
for k in range(8):
    r=retitle(c,D,e,'Til novo título depois da queda %d'%k); time.sleep(1.3); n+=1
    if opac(c,'til novo título')['total']: break
print('edicoes a mais ate a busca voltar a acompanhar:',n,'->',opac(c,'til novo título')['total']); print('stop',sv.term())
````

</details>

<details><summary><code>t11.py</code>: B-5, título original</summary>

````python
import sys; sys.path.insert(0,'/home/user/audit/py')
from consist import *; import marcgen as M
from setup_lib import make
D='/home/user/audit/lib/tituni'; fs=[]
C=[('240','10',['a','The old man and the sea.','l','Português'],'O velho e o mar','old man and the sea'),('130','0 ',['a','Beowulf saga original.'],'Beovulfo traduzido','beowulf saga original'),('730','0 ',['a','Mil e uma noites arabicas.'],'Contos escolhidos do oriente','mil e uma noites arabicas'),('765','0 ',['t','Winter in Sokcho'],'Inverno coreano','winter in sokcho'),('246','3 ',['a','Titulo da lombada azulada'],'Livro azul','lombada azulada'),('500','  ',['a','Título original: Norwegian wood.'],'Bosque da Noruega','norwegian wood'),('700','12',['a','Assis, Joaquim','t','A cartomante especial'],'Antologia de contos','cartomante especial'),('505','00',['t','Uma galinha preta','r','C. Lispector'],'Antologia dois','galinha preta')]
o=open('/home/user/audit/data/tituni.mrc','wb')
for n,(t,i,s,ti,w) in enumerate(C):
    r=M.Rec(); r.c('001','TU%d'%n); r.c('008','260101s2020    bl            000 0 por d'); L=[(t,i,s),('245','10',['a',ti]),('100','1 ',['a','Autor %d, Fulano'%n])]
    for a,b,c in sorted(L,key=lambda x:x[0]): r.d(a,b,*c)
    o.write(r.bytes())
o.close(); make(D,files=['/home/user/audit/data/tituni.mrc']); sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin')
for t,i,s,ti,w in C: print('%s  procura "%s" (no livro "%s"): publica %s | equipe %s'%(t,w,ti,'acha' if ti in text(c.get('/search',params={'q':w}).text) else 'NAO ACHA','acha' if ti in text(c.get('/equipe/acervo',params={'q':w}).text) else 'NAO ACHA'))
sv.term()
````

</details>

<details><summary><code>exp_search2.py</code>: B-6 e B-11, plurais, hífens e acentos</summary>

````python
"""Accents, case, NFD, plural/singular, hyphen and symbol queries in the OPAC."""
from searchlib import *
D='/home/user/audit/lib/busca'
sv=Server(D); print('ready %.1fs'%sv.ready)
try:
    c=Client(sv.base)
    for _ in range(100):
        if opac(c,'iracema')['total']: break
        time.sleep(0.2)
    print('== 1 variants of the same query must give the same set')
    for q in ['Ação','São Paulo','educação ambiental','memória','sertões','cortiço','coração','Gonçalves','Lúcia','Antônia','Éclea','papéis','difíceis','lençóis']:
        base=opac(c,q); out=[]
        for lab,v in [('sem acento',plain(q)),('MAIUSC',q.upper()),('minusc',q.lower()),('NFD',nfd(q)),('NFD maiusc',nfd(q.upper()))]:
            r=opac(c,v); out.append('%s=%d%s'%(lab,r['total'],'' if set(r['rows'])==set(base['rows']) else ' DIFERENTE'))
        print('%-20s total=%d | %s'%(q,base['total'],' | '.join(out)))
    print('== 2 singular/plural: does each form find both titles?')
    pairs=[('ação','ações',['acao1','acao2']),('animal','animais',['animal1','animal2']),('papel','papéis',['papel1','papel2']),('canção','canções',['cancao1','cancao2']),('leão','leões',['leao1','leoes1']),('pão','pães',['pao1','paes1']),('mulher','mulheres',['mulher1','mulher2']),('flor','flores',['flor1','flor2']),('luz','luzes',['luz1','luz2']),('jovem','jovens',['jovem1','jovem2']),('país','países',['pais1','pais2']),('difícil','difíceis',['dificil1','dificil2']),('imóvel','imóveis',['imovel1','imovel2']),('mês','meses',['mes1','mes2']),('cidadão','cidadãos',['cidadao1','cidadao2']),('coração','corações',['coracao1','coracao2']),('homem','homens',['homem1','homem2']),('fácil','fáceis',['facil1','facil2']),('lençol','lençóis',['lencol1','lencol2']),('irmão','irmãos',['irmao1','irmao2']),('aluno','alunos',['aluno1','aluno2']),('pessoa','pessoas',['pessoa1','pessoa2']),('nação','nações',['nacao1','nacao2']),('hotel','hotéis',['hotel1','hotel2']),('sol','sóis',['sol1','sol2']),('mal','males',['mal1','mal2'])]
    ok=0; bad=[]
    for s,p,keys in pairs:
        res=[]
        for q in (s,p):
            r=opac(c,q); f=[k for k in keys if IDX[k] in r['rows']]
            # ask for all pages if many
            pg=2
            while r['total']>20*(pg-1) and pg<4: r2=opac(c,q,pg); f+= [k for k in keys if IDX[k] in r2['rows'] and k not in f]; pg+=1
            res.append(len(f)); 
        (bad.append((s,p,res)) if res!=[2,2] else None); ok+=res==[2,2]
    print('pares certos: %d de %d'%(ok,len(pairs))); 
    for b in bad: print('  FALHA %s/%s: singular acha %d de 2, plural acha %d de 2'%(b[0],b[1],*b[2]))
    print('== 3 hyphen, apostrophe, symbols')
    for q,k in [('guarda-chuva','gc'),('guarda chuva','gc'),('guardachuva','gc'),('pós-modernismo','pm'),('pos modernismo','pm'),('pósmodernismo','pm'),('ensino-aprendizagem','ea'),('ensino aprendizagem','ea'),('afro-brasileira','afro'),('afrobrasileira','afro'),('bem-te-vi','bem'),('bem te vi','bem'),('segunda-feira','seg'),('auto-ajuda','auto2'),('autoajuda','auto1'),("copo d'água",'copo'),('copo d’água','copo'),('copo dagua','copo'),('copo d agua','copo'),("pingo d'água",'copo2'),('1984','1984'),('fahrenheit 451','f451'),('c++','cpp'),('programação em c++','cpp'),('c#','csharp'),('.net','net'),('dom pedro ii','dp2'),('dom pedro 2','dp2'),('d. joão vi','dj'),('d joao vi','dj'),('dom joão vi','dj'),('século xx','sxx'),('seculo 20','sxx'),('micro-organismos','micro2'),('microrganismos','micro'),('contra-ataque','contra'),('ultra-som','ultra'),('ex-alunos','exaluno'),('wifi','wifi'),('wi-fi','wifi'),('marketing e vendas','at'),('marketing & vendas','at'),('old man','oldman'),('garcia marquez','cem'),('garcía márquez','cien'),('machado, joaquim',None)]:
        r=opac(c,q); 
        if k: print('%-24s total=%-3d %s pos=%s'%(q,r['total'],'acha' if IDX[k] in r['rows'] else 'NAO ACHA '+k,r['rows'].index(IDX[k])+1 if IDX[k] in r['rows'] else '-'))
finally: print('stop',sv.term())
````

</details>

<details><summary><code>exp_rank.py</code>: B-7, livro e guias de estudo</summary>

````python
"""Ten study guides with the book's name in the title, and the book: where does the book come?"""
from searchlib import *; import gen_search as G; from setup_lib import make
D='/home/user/audit/lib/rank'; G.N[0]=0; R=[]; want={}
books=[('Vidas secas',G.GR),('O cortiço','Azevedo, Aluísio, 1857-1913'),('Capitães da areia',G.JA),('A moreninha','Macedo, Joaquim Manuel de'),('Iracema',G.AL)]
for t,a in books:
    for k,(tt,sub) in enumerate([(t,'roteiro de leitura'),(t,'guia de estudo'),(t+' em quadrinhos',None),('Análise de '+t,None),('Resumo de '+t,'para o vestibular'),(t+' comentado',None)]):
        R.append(G.book(tt,'Guia, Autor %d'%k,sub=sub,year=2005+k,subjects=[t,a+'. '+t+' -- Crítica e interpretação'],note='Estudo de '+t+'.',summ='Sobre '+t+'.')[1])
    n,r=G.book(t,a,year=2002,subjects=['Romance brasileiro']); R.append(r); want[t]=n
    n,r=G.book(t,a,year=2012,subjects=['Romance brasileiro']); R.append(r); want[t+'/2']=n
open('/home/user/audit/data/rank.mrc','wb').write(b''.join(r.bytes() for r in R)); make(D,files=['/home/user/audit/data/rank.mrc'])
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base); time.sleep(1)
for t,a in books:
    for q in (t,t+' '+a.split(',')[0]):
        r=opac(c,q); pos=[r['rows'].index(want[k])+1 if want[k] in r['rows'] else None for k in (t,t+'/2')]; print('%-32s total=%d  o livro aparece nas posicoes %s; 1o resultado: %s'%(q,r['total'],pos,r['titles'][0]))
sv.term()
````

</details>

<details><summary><code>exp_paging.py</code>: B-8, peças</summary>

````python
"""Paging: ties, duplicates and skipped records while the desk lends and returns items between pages."""
from searchlib import *
from collections import Counter
def pages(c,q,between=None,maxp=60,**k):
    out=[]; p=1
    while p<=maxp:
        r=opac(c,q,p,**k)
        if not r['rows']: break
        out.append(r['rows'])
        if 'rel="next"' not in r['html']: break
        if between: between(p)
        p+=1
    return out,r['total']
def report(tag,pg,total,expected=None):
    flat=[x for p in pg for x in p]; c=Counter(flat); dup=[k for k,v in c.items() if v>1]
    miss=sorted(set(expected or [])-set(flat))
    print('%-46s paginas=%d mostrados=%d distintos=%d total=%s repetidos=%d faltando=%d'%(tag,len(pg),len(flat),len(c),total,len(dup),len(miss)),'ex.:',names(dup[:4]),names(miss[:4]))
    return flat
````

</details>

<details><summary><code>exp_paging1.py</code>: B-8, com três empréstimos por página</summary>

````python
"""Reader pages through 240 results while the desk lends and returns other items."""
from exp_paging import *; from desk import *
SRC='/home/user/audit/lib/busca'; D='/home/user/audit/lib/pag'; clone(SRC,D); B=patrons(D)
sv=Server(D,cfg=D+'.toml')
try:
    c=Client(sv.base); a=Client(sv.base,'admin'); ties=[v for k,v in IDX.items() if k.startswith('tie')]
    print('filiais',B,'ready',round(sv.ready,1))
    p,t=pages(c,'caderno de exercícios'); f=report('leitor sozinho',p,t,ties)
    p2,t2=pages(c,'caderno de exercícios'); print('mesma ordem na segunda vez:',p==p2)
    r=lend(a,1,'AUD%07d'%(ties[0]*10),B[0]); print('emprestimo teste',r.status_code,r.headers.get('location'), text(r.text)[:160] if r.status_code!=303 else '')
    print('emprestimos no banco',q_(D) if 0 else [x for x in __import__('h').q(D,'select count(*) from loans')])
    r=give_back(a,'AUD%07d'%(ties[0]*10),B[0]); print('devolucao teste',r.status_code, __import__('h').q(D,'select count(*) from loans'))
    n=[0]
    def between(pg):
        # one loan and one return of titles already seen or still to come, as on a busy desk
        for _ in range(3):
            i=ties[(n[0]*7)%240]; n[0]+=1; b='AUD%07d'%(i*10); x=lend(a,1+n[0]%20,b,B[0])
        time.sleep(1.3)
    p3,t3=pages(c,'caderno de exercícios',between); report('com 3 emprestimos entre paginas',p3,t3,ties); print('emprestimos feitos',n[0],__import__('h').q(D,'select count(*) from loans'))
finally: print('stop',sv.term())
````

</details>

<details><summary><code>exp_paging3.py</code>: B-8, com um empréstimo por página</summary>

````python
from exp_paging import *; from desk import *
seed=int(sys.argv[1]); SRC='/home/user/audit/lib/busca'; D='/home/user/audit/lib/pag3_%d'%seed; clone(SRC,D); B=patrons(D)
sv=Server(D,cfg=D+'.toml')
try:
    c=Client(sv.base); a=Client(sv.base,'admin'); idle(a); ties=[v for k,v in IDX.items() if k.startswith('tie')]
    # a day of work before the reader arrives: 15*seed loans, one by one as the desk makes them
    for r in range(15*seed): i=ties[(r*37+seed)%240]; lend(a,1+r%30,'AUD%07d'%(i*10),B[0]); time.sleep(0.25)
    idle(a)
    def between(p): i=ties[(p*53+seed*11)%240]; lend(a,1+p%20,'AUD%07d'%(i*10),B[0]); time.sleep(1.1)
    pg,t=pages(c,'caderno de exercícios',between); report('dia %d: 1 emprestimo por virada de pagina'%seed,pg,t,ties)
finally: sv.term(); shutil.rmtree(D,ignore_errors=True)
````

</details>

<details><summary><code>exp_poison.py</code>: B-9, registro ilegível</summary>

````python
"""One record the program cannot read: does the search keep up with all the others?"""
from edit import *; import glob
from collections import Counter
SRC='/home/user/audit/lib/busca'; D='/home/user/audit/lib/ilegivel'; clone(SRC,D)
c0=sqlite3.connect(D+'/elzevir.db'); print([r[1] for r in c0.execute('pragma table_info(instances)')])
i=IDX['Senhora']
with c0: c0.execute("update instances set title=cast(x'ff80' as text) where id=?",(i,))
cols=[r[1] for r in c0.execute('pragma table_info(effect_outbox)')]
c0.close()
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); print('subiu',sv.alive())
r=c.get('/record/%d'%i); print('pagina do registro ilegivel no OPAC:',r.status_code); r=c.get('/equipe/acervo?q=senhora'); print('equipe:',r.status_code)
# the desk lends the unreadable title (that queues its indexing), then another record is edited
from desk import lend; import sqlite3 as S
x=retitle(c,D,IDX['Til'],'Til mudou antes'); time.sleep(1.5); print('antes de enfileirar: busca "mudou antes"',opac(c,'mudou antes')['total'])
sv.term()
c0=sqlite3.connect(D+'/elzevir.db')
with c0: c0.execute("insert into effect_outbox (%s) select %s from effect_outbox where kind='catalog.reindex_instance' and payload like ? order by id desc limit 1"%(','.join(x for x in cols if x!='id'),','.join(x for x in cols if x!='id')),('{"instance":%d}'%i,)); print('efeito do ilegivel:',c0.execute('select * from effect_outbox order by id desc limit 1').fetchone())
c0.close()
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin')
x=retitle(c,D,IDX['Iracema'],'Iracema mudou depois'); print('edicao de outro registro',x.status_code); time.sleep(4)
print('busca "mudou depois":',opac(c,'mudou depois')['total'],'(esperado 1) |',waiting(c)); s=re.sub(r'\s+',' ',c.soup('/equipe/admin/saude').get_text(' ',strip=True)); k=s.find('mudanças a caminho'); print('   saude:',s[k-30:k+330])
sv.term()
for g in glob.glob(D+'/logs/*.jsonl'):
    L=[json.loads(l) for l in open(g)]; L=[l for l in L if l['level'] in('ERROR','WARN')]; print('log:',Counter((l['level'],l['fields'].get('event')) for l in L)); print('   ',json.dumps(L[-1])[:300] if L else '')
print([l for l in sv.out().splitlines() if 'listening' not in l and l.strip()][-3:])
````

</details>

<details><summary><code>exp_search4.py</code>: B-10, palavras pequenas</summary>

````python
"""Decomposed accents inside records; wrong small words; year with title; suggestions for hyphen/joined words."""
from searchlib import *
D='/home/user/audit/lib/busca'
sv=Server(D)
try:
    c=Client(sv.base); 
    for _ in range(100):
        if opac(c,'iracema')['total']: break
        time.sleep(0.2)
    print('== registros guardados com acento decomposto (nfd1 "Educação ambiental na praça / Gonçalves, Antônia", nfd2 "Memória e sociedade / Bosi, Éclea")')
    for q,k in [('educação ambiental na praça','nfd1'),('educacao ambiental na praca','nfd1'),('praça','nfd1'),('Antônia','nfd1'),('gonçalves antônia','nfd1'),('ambiental','nfd1'),('memória e sociedade','nfd2'),('memoria sociedade','nfd2'),('bosi éclea','nfd2'),('eclea bosi','nfd2'),('bosi','nfd2')]:
        r=opac(c,q); print('  %-32s total=%-3d %s %s'%(q,r['total'],'ACHA' if IDX[k] in r['rows'] else 'NAO ACHA',r['dym'] or ''))
    print('== palavras pequenas erradas ou a mais')
    for q in ['capitaes de areia','historia da brasil','o iracema','a cortico','memorias postumas do bras cubas','a hora de estrela','pedagogia de oprimido','triste fim do policarpo quaresma','livro iracema','iracema 2001','iracema alencar 2001','dom casmurro atica','dom casmurro ática 1995','dom casmurro penguin']:
        r=opac(c,q); print('  %-34s total=%-3d %s %s'%(q,r['total'],names(r['rows'])[:3],r['dym'] or ''))
    print('== sugestao quando nada e achado')
    for q in ['guardachuva','pósmodernismo','afrobrasileira','copo dagua','wifi','wi fi','dom joao vi','seculo 20','dom pedro 2','ultrasom','grande sertao verdas','grandes sertoes veredas','grande sertao: veredas','grande sertão veredas','veredas','cien años','cem ano de solidao','amimais','animal','paes','pão']:
        r=opac(c,q); print('  %-34s total=%-3d %s %s'%(q,r['total'],names(r['rows'])[:3],r['dym'] or ''))
    print('== equipe: mesma busca')
    a=Client(sv.base,'admin')
    for q in ['ações','ação','animais','animal','praça','capitaes de areia','capitaes da areia']:
        r,s=staff(a,q); print('  %-24s %s'%(q,[x.get_text(' ',strip=True) for x in s.select('.row-title')][:4]), (s.select_one('.did-you-mean') or s.new_tag('p')).get_text(' ',strip=True))
    print('== autoridades: a mesma pessoa nas duas formas')
    from h import q as Q; print(Q(D,"select name from sqlite_master where name like 'agent%'"))
finally: print('stop',sv.term())
````

</details>

<details><summary><code>exp_facets3.py</code>: B-12, contagem dos filtros</summary>

````python
"""OPAC filters count families; the list shows editions: what the reader sees when a work has several editions."""
from searchlib import *; import gen_search as G; from setup_lib import make
D='/home/user/audit/lib/fam'
recs=[]
G.N[0]=0
for i in range(6): recs.append(G.book('Dom Casmurro',G.MA,year=1990+i,pub='Editora %d'%i,uniform='Dom Casmurro',subjects=['Romance brasileiro'],lang='por')[1])
for i in range(4): recs.append(G.book('Dom Casmurro in English',G.MA,year=2000+i,pub='Press %d'%i,uniform='Dom Casmurro',subjects=['Romance brasileiro'],lang='eng')[1])
for i in range(3): recs.append(G.book('Outro romance %d'%i,'Silva, Ana %d'%i,year=2010,subjects=['Romance brasileiro'],lang='por')[1])
open('/home/user/audit/data/fam.mrc','wb').write(b''.join(r.bytes() for r in recs))
make(D,files=['/home/user/audit/data/fam.mrc'])
sv=Server(D,cfg=D+'.toml')
try:
    c=Client(sv.base)
    for _ in range(50):
        if opac(c,'casmurro')['total']: break
        time.sleep(0.2)
    for query in ['romance']:
        r=c.get('/search?'+urlencode({'q':query,'avancada':1})); s=BeautifulSoup(r.text,'lxml'); base=opac(c,query)
        fam=s.select_one('.advanced-families'); print('busca %r: a lista diz "%s"; o painel de filtros diz "%s"'%(query,base['head'],fam.get_text(' ',strip=True)))
        for l in s.select('#advanced-panel label'):
            n=l.select_one('.facet-count'); i=l.select_one('input')
            if n:
                x=opac(c,query,f=i['value']); print('   filtro %-46s diz %-3s -> lista diz %s'%(i.get('data-label'),n.get_text(),x['head']))
finally: print('stop',sv.term())
````

</details>

<details><summary><code>exp_ops.py</code>: operações ao acaso com cortes bruscos</summary>

````python
"""Random work (create, edit, delete, lend, return) with kill -9 in the middle; then the index is compared with one made from zero."""
from edit import *; from desk import patrons,lend,give_back
import random; seed=int(sys.argv[1]) if len(sys.argv)>1 else 1; random.seed(seed)
SRC='/home/user/audit/lib/busca'; D='/home/user/audit/lib/ops%d'%seed; clone(SRC,D); B=patrons(D)
def start():
    s=Server(D,cfg=D+'.toml'); return s,Client(s.base,'admin')
sv,c=start(); done={}; new=[]; T=time.time(); kills=0; n=0; alive=[r[0] for r in q(D,'select id from instances')]
def op():
    k=random.choice(['edit']*4+['lend']*3+['back']*2+['create']*2+['delete','hide'])
    if k=='edit': i=random.choice(alive); r=retitle(c,D,i,'Título mexido %d zeta%d'%(i,random.randint(1,999)))
    elif k=='hide': i=random.choice(alive); r=change(c,'instancia',i,version(D,'instances',i),[{'OpacHidden':random.random()<.5}])
    elif k=='lend': i=random.choice(alive); r=lend(c,random.randint(1,30),'AUD%07d'%(i*10),B[0])
    elif k=='back':
        l=q(D,'select barcode from items where id in (select item_id from loans)'); 
        if not l: return k,0
        r=give_back(c,random.choice(l)[0],B[0])
    elif k=='create': r=c.s.post(c.base+'/equipe/acervo/nova',json={'work':[{'Title':'Obra nova %d'%n},{'Classes':[{'class':'Text'},{'class':'Monograph'}]}],'instance':[{'Title':'Obra nova %d omega%d'%(n,n)},{'Classes':[{'class':'Print'}]}],'confirmed':True},headers={'x-elzevir-csrf':c.csrf},timeout=60)
    else:
        i=random.choice(alive); s=c.soup('/equipe/acervo/instancia/%d/exclusao'%i); f=s.select_one('form[data-read]')
        if not f: return k,-1
        r=c.s.post(c.base+f['data-endpoint'],json={'read':json.loads(f['data-read']),'with_items':True,'emptied':random.choice(['Stay','Work']) if s.select('input[name=emptied]') else None},headers={'x-elzevir-csrf':c.csrf},timeout=60)
        if r.status_code==200: alive.remove(i)
    return k,r.status_code
while time.time()-T<22:
    n+=1
    if random.random()<0.03 and kills<5:
        th=threading.Thread(target=lambda:(op_safe())); 
        def op_safe():
            try: op()
            except Exception: pass
        th.start(); time.sleep(random.random()*0.03); sv.kill(); th.join(); kills+=1; sv,c=start(); alive=[r[0] for r in q(D,'select id from instances')]; continue
    try: k,s=op(); done[(k,s)]=done.get((k,s),0)+1
    except Exception as e: done[('erro',str(e)[:60])]=done.get(('erro',str(e)[:60]),0)+1
print('operacoes',n,'kill -9',kills,done)
def battery(c):
    out={}
    for x in ['zeta','omega','obra nova','titulo mexido','machado','brasil','iracema','caderno','literatura brasileira','atica','a','o']: 
        for scope in ('opac','staff'):
            if scope=='opac': r=opac(c,x); pg=[set(r['rows'])]; out[scope,x]=(r['total'],)
            else: _,s=staff(c,x); f=s.select_one('.facet-families'); out[scope,x]=(f.get_text(strip=True) if f else None, tuple(sorted((d['data-facet'],li.get_text(' ',strip=True)) for d in s.select('details.facet-menu[data-facet]') for li in d.select('.facet-options li'))))
    return out
time.sleep(1.5); print('em dia em',idle(c),health(c)[:120]); a=battery(c); print('integridade',q(D,'pragma integrity_check'))
sv.term(); shutil.rmtree(D+'/index'); sv,c=start(); time.sleep(0.5); print('refeito em',idle(c)); time.sleep(0.5); b=battery(c)
dif=[k for k in a if a[k]!=b[k]]; print('comparacoes',len(a),'diferentes',len(dif),dif[:5]); [print('  ',k,str(a[k])[:200],'|',str(b[k])[:200]) for k in dif[:3]]
sv.term(); shutil.rmtree(D,ignore_errors=True)
````

</details>

<details><summary><code>exp_isbn.py</code>: formas do ISBN</summary>

````python
"""ISBN typed in its other form, with hyphens, and records whose ISBN came with punctuation: general box and the ISBN field."""
from consist import *; from setup_lib import make; from marcgen import Rec
D='/home/user/audit/lib/isbn'; make(D)
R=[('A treze puro','9788571642843'),('B dez puro','8571642842'),('C dez com dois-pontos','8535902775 :'),('D treze com brochura','9788520925690 (broch.) :'),('E dez com hifens','85-01-06720-2')]
b=b''
for i,(t,n) in enumerate(R):
    if i==1: n='8572326979'
    b+=Rec().c('001','isbn%d'%i).c('008','240101s2020    bl            000 0 por d').d('020','  ','a',n).d('245','10','a',t).bytes()
open('/home/user/audit/data/isbn.mrc','wb').write(b); r=run('import','--data-dir',D,'--create-codes','/home/user/audit/data/isbn.mrc'); print(r.returncode,(r.stdout+r.stderr)[-200:])
P=port(); open(D+'/elzevir.toml','w').write('[sru]\nenabled = true\nbase_url = "http://127.0.0.1:%d"\ntitle = "Biblioteca Fictícia"\n'%P)
s=Server(D,cfg=D+'.toml',listen=P); c=Client(s.base,'admin'); idle(c)
def hit(**p): t=text(requests.get(s.base+'/search',params=p).text); return [x[0] for x,_ in R if re.search(re.escape(x),t)]
adv=requests.get(s.base+'/advanced-search').text; print('campos da busca avançada:',re.findall(r'<option value="([^"]*isbn[^"]*|identifier[^"]*)"',adv,re.I)[:5],[a for a in re.findall(r'name="([^"]+)"',adv)][:12])
def t13(x): k='978'+x[:9]; return k+str((10-sum(int(d)*(1 if i%2==0 else 3) for i,d in enumerate(k))%10)%10)
def t10(x): k=x[3:12]; v=(11-sum(int(d)*(10-i) for i,d in enumerate(k))%11)%11; return k+('X' if v==10 else str(v))
Q=[('A','9788571642843',t10('9788571642843')),('B','8572326979',t13('8572326979')),('C','8535902775',t13('8535902775')),('D','9788520925690',t10('9788520925690')),('E','8501067202',t13('8501067202'))]
def sru(cql): r=requests.get(s.base+'/sru',params=dict(version='1.2',operation='searchRetrieve',query=cql,maximumRecords='5')).text; m=re.search(r'numberOfRecords>(\d+)<',r); return m.group(1) if m else r[:200]
for w,a,o in Q: print(w,'caixa geral:',{a:w in ''.join(hit(q=a)),o:w in ''.join(hit(q=o))},'| SRU pelo ISBN:',{a:sru('dc.identifier=%s'%a) if False else sru('bath.isbn=%s'%a),o:sru('bath.isbn=%s'%o)})
s.term()
````

</details>

<details><summary><code>exp_index_version.py</code>: índice de outra versão é refeito sozinho</summary>

````python
"""Would a new index version be rebuilt by itself, going and coming back? The index says it was made with another rule for splitting words."""
from consist import *
SRC='/home/user/audit/lib/busca'; D='/home/user/audit/lib/versao_indice'; clone(SRC,D); p=D+'/index/meta.json'; m=json.load(open(p)); t={f['options'].get('indexing',{}).get('tokenizer') for f in m['schema'] if isinstance(f.get('options'),dict) and isinstance(f['options'].get('indexing'),dict)}; print('regras de palavras no índice:',t)
k=sorted(x for x in t if x not in('raw','default'))[0]; s=re.sub(r'("tokenizer":\s*")%s"'%k,r'\g<1>%s_v2"'%k,open(p).read()); open(p,'w').write(s); print('trocada:',k,'->',k+'_v2',s.count(k+'_v2'),'vezes')
sv=Server(D,cfg=D+'.toml'); print('liga?',sv.alive(),'%.1f s'%sv.ready); c=Client(sv.base,'admin'); idle(c); time.sleep(.5); print('busca "casmurro":',opac(c,'casmurro')['total'],'(esperado 6) |',health(c)[:160]); sv.term(); print('índice refeito com a regra deste programa:',k+'_v2' not in open(p).read())
````

</details>

## Parte 2: interoperabilidade

<details><summary><code>exp_fields.py</code>: ida e volta sem edição</summary>

````python
"""Round trip of one record per MARC21 tag: unedited export, export after an edit of another field, staff page, OPAC page, RDF."""
import sys, json, collections, re
sys.path.insert(0,'/home/user/audit/py')
from h import *; import marcgen as M; from setup_lib import make
D='/home/user/audit/lib/campos'; F=json.load(open('/home/user/audit/data/fields.json')); src=open('/home/user/audit/data/fields.mrc','rb').read()
if '--new' in sys.argv: make(D,files=['/home/user/audit/data/fields.mrc'])
def export(name,*extra):
    p='/home/user/audit/tmp/%s.mrc'%name; os.makedirs('/home/user/audit/tmp',exist_ok=True)
    if os.path.exists(p): os.remove(p)
    r=run('export','--data-dir',D,*extra,'--output',p); print('export',name,r.returncode,(r.stdout+r.stderr).strip()[-300:]); return M.split(open(p,'rb').read())
def f001(rec):
    for t,b in M.parse(rec)[1]:
        if t=='001': return b.decode()
a=export('campos0'); orig={f001(r):r for r in M.split(src)}
print('records: source %d, export %d; byte-identical: %d'%(len(orig),len(a),sum(orig.get(f001(r))==r for r in a)))
for r in a:
    if orig.get(f001(r))!=r:
        o=orig.get(f001(r)); print('DIFERE',f001(r)); 
        if o:
            A=M.show(o).split('\n'); B=M.show(r).split('\n'); print('   -',[x for x in A if x not in B][:4]); print('   +',[x for x in B if x not in A][:4])
        break
````

</details>

<details><summary><code>exp_fields2.py</code>: ida e volta editando só o título</summary>

````python
"""One edit of the title in each of the 307 records: does any other field change?"""
from edit import *; import marcgen as M
from exp_fields import export,f001,orig
D2='/home/user/audit/lib/campos2'; clone(D:='/home/user/audit/lib/campos',D2)
sv=Server(D2,cfg=D2+'.toml'); c=Client(sv.base,'admin'); ids=[r[0] for r in q(D2,'select id from instances order by id')]; bad=[]
for i in ids:
    t=q(D2,'select title from instances where id=?',i)[0][0]; r=retitle(c,D2,i,t+' revisto'); 
    if r.status_code!=200: bad.append((i,t,r.status_code,r.text[:160]))
print('editados',len(ids)-len(bad),'recusados',bad[:5]); idle(c); 
ex='/home/user/audit/tmp/campos2.mrc'; os.path.exists(ex) and os.remove(ex)
sv.term(); r=run('export','--data-dir',D2,'--output',ex); print(r.returncode,(r.stdout+r.stderr).strip()[-200:])
n=0; dif=[]
for rec in M.split(open(ex,'rb').read()):
    k=f001(rec); A=[x for x in M.show(orig[k]).split('\n')]; B=[x for x in M.show(rec).split('\n')]
    a=[x for x in A if not x.startswith(('245','005','LDR','=LDR','000'))]; b=[x for x in B if not x.startswith(('245','005','LDR','=LDR','000'))]
    if a!=b: dif.append((k,[x for x in a if x not in b][:3],[x for x in b if x not in a][:3]))
    n+=1
print('registros',n,'com algum outro campo mudado:',len(dif)); [print('  ',d) for d in dif[:20]]
r=[x for x in M.split(open(ex,'rb').read())][5]; print(M.show(orig[f001(r)])[:300]); print('---'); print(M.show(r)[:300])
````

</details>

<details><summary><code>exp_bad.py</code>: I-1 e I-2, arquivos com defeito pela linha de comando</summary>

````python
"""Damaged files: what enters, what is told, the exit code."""
import sys; sys.path.insert(0,'/home/user/audit/py')
from consist import *; import marcgen as M, shutil
from concurrent.futures import ThreadPoolExecutor
def rec(n,t=None,extra=None):
    r=M.Rec(); r.c('001','BAD%04d'%n); r.c('008','260101s2020    bl            000 0 por d'); r.d('100','1 ','a','Autora Ficticia %d'%n); r.d('245','10','a',t or 'Livro danificado %d'%n)
    if extra: r.fields.append(extra)
    return r.bytes()
R=[rec(i) for i in range(1,11)]
def cat(*x): return b''.join(x)
bad=R[4]
cases={
'cortado no meio do ultimo':cat(*R[:9],R[9][:60]),
'lixo entre o 5o e o 6o':cat(*R[:5],b'LIXO LIXO LIXO',*R[5:]),
'quebra de linha apos cada um':b'\n'.join(R)+b'\n',
'tamanho errado no 5o (maior)':cat(*R[:4],b'%05d'%(len(bad)+7)+bad[5:],*R[5:]),
'tamanho errado no 5o (menor)':cat(*R[:4],b'%05d'%(len(bad)-7)+bad[5:],*R[5:]),
'tamanho nao numerico no 5o':cat(*R[:4],b'ABCDE'+bad[5:],*R[5:]),
'diretorio do 5o aponta para fora':cat(*R[:4],bad[:24]+bad[24:36].replace(bad[31:36],b'99999')+bad[36:],*R[5:]),
'5o sem 245':cat(*R[:4],(lambda r:(r.c('001','SEMTIT'),r.d('100','1 ','a','Sem titulo'),r.bytes())[-1])(M.Rec()),*R[5:]),
'5o com 245 vazio':cat(*R[:4],rec(5,' '),*R[5:]),
'5o sem terminador final':cat(*R[:4],bad[:-1],*R[5:]),
'byte zero no titulo do 5o':cat(*R[:4],rec(5,'Livro\x00 danificado 5'),*R[5:]),
'arquivo vazio':b'','arquivo que nao e MARC (texto)':'Isto é só um texto comum\n'.encode()*30,
'5o com nota de 9.990 bytes':cat(*R[:4],rec(5,None,('500',b'  \x1fa'+b'x'*9980)),*R[5:]),
}
def one(kv):
    k,b=kv; n=re.sub(r'\W+','_',k); d='/home/user/audit/lib/bad/'+n; f='/home/user/audit/data/bad_%s.mrc'%n; open(f,'wb').write(b)
    shutil.copytree('/home/user/audit/lib/bad/base',d); r=run('import','--data-dir',d,'--create-codes',f); c=q(d,'select count(*) from instances')[0][0]
    return k,r.returncode,c,re.sub(r'\n\s*',' | ',(r.stdout+r.stderr).strip())
if __name__=='__main__':
    from setup_lib import make
    shutil.rmtree('/home/user/audit/lib/bad',ignore_errors=True); make('/home/user/audit/lib/bad/base')
    with ThreadPoolExecutor(4) as ex:
        for k,rc,c,o in ex.map(one,cases.items()): print('%-36s saida=%s entraram=%2d de 10  %s'%(k,rc,c,o[:330]))
````

</details>

<details><summary><code>exp_stage2.py</code>: I-1 e I-2, os mesmos arquivos pela preparação da tela</summary>

````python
import sys; sys.path.insert(0,'/home/user/audit/py')
from consist import *; from concurrent.futures import ThreadPoolExecutor
D='/home/user/audit/lib/bad/base'
def one(n):
    f='/home/user/audit/data/bad_%s.mrc'%n; r=run('import','stage','--data-dir',D,'--operator','1',f); o=r.stdout+r.stderr; m=re.search(r'\b([0-9a-f]{32})\b',o)
    if not m: return n,'stage recusou: '+o.strip()[:150]
    p=run('import','preview','--data-dir',D,'--operator','1',m.group(1)); return n,'preview saida=%s '%p.returncode+re.sub(r'\s*\n\s*',' | ',(p.stdout+p.stderr).strip())[:330]
N=['cortado_no_meio_do_ultimo','lixo_entre_o_5o_e_o_6o','quebra_de_linha_apos_cada_um','tamanho_errado_no_5o_maior_','5o_sem_245','5o_com_245_vazio','5o_sem_terminador_final','arquivo_vazio','arquivo_que_nao_e_MARC_texto_']
for x in N: print('%-32s %s'%one(x))
````

</details>

<details><summary><code>t12.py</code>: I-1, o que a tela diz</summary>

````python
import sys; sys.path.insert(0,'/home/user/audit/py')
from consist import *
D='/home/user/audit/lib/bad/base'
r=run('import','stage','--data-dir',D,'--operator','1','/home/user/audit/data/bad_tamanho_errado_no_5o_maior_.mrc'); b=re.search(r'\b([0-9a-f]{32})\b',r.stdout+r.stderr).group(1)
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); r=c.get('/equipe/acervo/importar/'+b); s=BeautifulSoup(r.text,'lxml'); f=[f for f in s.select('main form') if 'Revisar' in f.get_text()]
if f:
    f=f[-1]; d={i['name']:i.get('value','') for i in f.select('input[name]')}; r=c.post(f['action'],d); print(r.status_code); s=BeautifulSoup(r.text,'lxml'); m=re.sub(r'\s+',' ',s.select_one('main').get_text(' ',strip=True)); i=m.find('Revisar prévia'); print(m[:300]); print('...',m[i:i+900])
    print('alertas:',[x.get_text(' ',strip=True)[:300] for x in s.select('[role=alert],.alert,.error,.notice,.refusal')])
else: print(r.status_code,text(r.text)[:800])
sv.term()
````

</details>

<details><summary><code>exp_big.py</code>: I-3 e I-7, notas longas e exportação</summary>

````python
"""A record that no longer fits ISO 2709 (more than 99,999 bytes): export, OAI-PMH, SRU, record download."""
from edit import *; import marcgen as M
D='/home/user/audit/lib/grande'; clone('/home/user/audit/lib/rico',D)
s=open(D+'.toml').read(); print([l for l in s.splitlines() if 'oai' in l.lower()][:5])
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin')
notes=[{'kind':'contents','text':('Capítulo %d. '%i)+'texto do sumário '*520} for i in range(12)]
r=change(c,'instancia',5,version(D,'instances',5),[{'Notes':notes}]); print('grava 12 notas de ~8.800 bytes:',r.status_code,r.text[:200]); idle(c)
r=change(c,'instancia',6,version(D,'instances',6),[{'Notes':[{'kind':'contents','text':'x'*9990}]}]); print('grava 1 nota de 9.990 letras:',r.status_code,r.text[:200])
r=change(c,'instancia',7,version(D,'instances',7),[{'Notes':[{'kind':'contents','text':'x'*12000}]}]); print('grava 1 nota de 12.000 letras:',r.status_code,r.text[:200]); idle(c)
for i in (5,6,7,8):
    a=c.get('/equipe/acervo/instancia/%d/marc?format=marc21'%i); b=c.get('/equipe/acervo/instancia/%d/marc?format=marcxml'%i); o=c.get('/oai',params={'verb':'GetRecord','metadataPrefix':'marc21','identifier':'x'}); print(i,'marc21',a.status_code,len(a.content),text(a.text)[:160] if a.status_code!=200 else '','marcxml',b.status_code,len(b.content))
sv.term(); ex='/home/user/audit/tmp/grande.mrc'; open(ex,'wb').write(b'ARQUIVO BOM DE ONTEM'); r=run('export','--data-dir',D,'--output',ex); print('export saida',r.returncode,(r.stdout+r.stderr).strip()[:500]); print('registros no arquivo',len(M.split(open(ex,'rb').read())))
r=run('export','--data-dir',D,'--output',ex); print('de novo sobre o mesmo arquivo: saida',r.returncode,(r.stdout+r.stderr).strip()[:120])
````

</details>

<details><summary><code>exp_oai.py</code>: I-3, coleta OAI-PMH</summary>

````python
from edit import *
D='/home/user/audit/lib/grande'; cfg=D+'.toml'; inner=D+'/elzevir.toml'; s=open(inner).read() if os.path.exists(inner) else ''
if '[oai]' not in s: open(inner,'a').write('\n[oai]\nenabled = true\nrepository_identifier = "aurora.invalid"\nbase_url = "http://127.0.0.1/oai"\nrepository_name = "Biblioteca Aurora"\nadmin_email = ["a@exemplo.invalid"]\nmax_count = 100\n\n[sru]\nenabled = true\nbase_url = "http://127.0.0.1/sru"\ntitle = "Aurora"\n')
sv=Server(D,cfg=cfg); c=Client(sv.base,'admin')
def har(p):
    r=c.get('/oai?verb=ListRecords&metadataPrefix='+p); t=r.text; rs=re.findall(r'<record>.*?</record>',t,re.S); d=[re.search(r'<identifier>(.*?)</identifier>',x).group(1) for x in rs if 'status="deleted"' in x]; e=re.search(r'<error[^>]*>[^<]*',t); print('  %-8s %s registros %d, marcados como APAGADOS: %s %s'%(p,r.status_code,len(rs),d,e and e.group(0)))
print('Identify',c.get('/oai?verb=Identify').status_code); print(re.findall(r'<metadataPrefix>(.*?)<',c.get('/oai?verb=ListMetadataFormats').text))
for p in ('marc21','marcxml','oai_dc','bibframe'): har(p)
r=c.get('/sru?operation=searchRetrieve&version=1.2&query=nascentes&maximumRecords=50'); print('sru',r.status_code,len(re.findall('<zs:record>|<record>|<srw:record>',r.text)),re.findall(r'<[a-z:]*numberOfRecords>(\d+)',r.text), re.findall(r'<[a-z:]*diagnostic.*?</[a-z:]*diagnostic>',r.text,re.S)[:1])
sv.term(); print(open(D+'.out').read()[-500:])
import glob
for f in glob.glob(D+'/logs/*'): print(f,[l for l in open(f).read().splitlines() if 'oai' in l][-4:])
````

</details>

<details><summary><code>exp_visible2.py</code>: I-4, onde cada campo aparece</summary>

````python
"""Realistic values of the common fields: does the public page, the staff sheet, the search or the model have them?"""
from consist import *; import marcgen as M, html
D='/home/user/audit/lib/reais'; import shutil; shutil.rmtree(D,ignore_errors=True)
F=[ # tag, ind, subs, word to look for
('013','  ',['a','PI0200123','b','bl','c','patente'],'PI0200123'),('015','  ',['a','B2020-777','2','bnb'],'B2020-777'),('024','7 ',['a','10.5555/xyz.77','2','doi'],'10.5555/xyz.77'),
('027','  ',['a','RELTEC-88/77'],'RELTEC-88'),('028','02',['a','DGX-4477','b','Gravadora Lua'],'DGX-4477'),('037','  ',['a','ENC-3377','b','Distribuidora Sol'],'ENC-3377'),
('130','0 ',['a','Cantigas de ronda.','l','Português'],'ronda'),('255','  ',['a','Escala 1:25.077'],'1:25.077'),('306','  ',['a','013377'],'013377'),
('340','  ',['a','papelmachucado','b','20 cm'],'papelmachucado'),('344','  ',['a','digitalquadrifonico','2','rda'],'digitalquadrifonico'),('382','01',['a','violaofagote','2','lcmpt'],'violaofagote'),
('386','  ',['a','Mulheresnavegantes','2','lcdgt'],'Mulheresnavegantes'),('500','  ',['a','Notageralzebra.'],'Notageralzebra'),('501','  ',['a','Encadernadocom zebu.'],'zebu'),
('502','  ',['a','Dissertação (Mestrado) - Universidade Fictícia de Tupanciretama, 2020.'],'Tupanciretama'),('502','  ',['b','Mestrado','c','Universidade Fictícia de Xiquexique','d','2020'],'Xiquexique'),
('504','  ',['a','Bibliografiaquati: p. 90.'],'Bibliografiaquati'),('505','0 ',['a','Capitulocaju -- Capitulomanga'],'Capitulocaju'),('506','1 ',['a','Acessorestritolontra.'],'Acessorestritolontra'),
('508','  ',['a','Direção de fotografia: Zulmira Pacova.'],'Pacova'),('510','4 ',['a','Citadoem Bibliotheca Jaburu'],'Jaburu'),('511','1 ',['a','Elenco: Dagoberto Sucuri.'],'Sucuri'),
('518','  ',['a','Gravado em Itaquaquecetuba, 2019.'],'Itaquaquecetuba'),('520','  ',['a','Resumotamandua do livro.'],'Resumotamandua'),('521','  ',['a','Publicocutia.'],'Publicocutia'),
('522','  ',['a','Coberturaguara.'],'Coberturaguara'),('524','  ',['a','Citarcomo sagui.'],'sagui'),('526','0 ',['a','Programajabuti'],'Programajabuti'),('530','  ',['a','Tambememcapivara.'],'Tambememcapivara'),
('533','  ',['a','Fotocopiaanta.','b','Local'],'Fotocopiaanta'),('534','  ',['p','Originalmente: gralha'],'gralha'),('535','1 ',['a','Arquivoarara'],'Arquivoarara'),('538','  ',['a','Requisitosema.'],'Requisitosema'),
('540','  ',['a','Licencabemtevi CC-BY.'],'Licencabemtevi'),('541','  ',['a','Compradoem Livraria Curiango'],'Curiango'),('544','  ',['a','Relacionadotico'],'Relacionadotico'),('545','0 ',['a','Biografiatiziu.'],'Biografiatiziu'),
('546','  ',['a','Idiomapardal.'],'Idiomapardal'),('547','  ',['a','Tituloanteriorxexeu.'],'Tituloanteriorxexeu'),('550','  ',['a','Orgaoeditorsabia.'],'Orgaoeditorsabia'),('555','  ',['a','Indicecolibri.'],'Indicecolibri'),
('561','1 ',['a','Procedenciajacu.'],'Procedenciajacu'),('580','  ',['a','Ligacaomacuco.'],'Ligacaomacuco'),('583','1 ',['a','Acaoquero-quero restaurado'],'Acaoquero'),('585','  ',['a','Exposicaourubu.'],'Exposicaourubu'),
('586','  ',['a','Premio Seriema, 2020'],'Seriema'),('590','  ',['a','Notalocalmutum.'],'Notalocalmutum'),('600','14',['a','Biguatinga, Olavo','x','Biografia'],'Biguatinga'),('610','24',['a','Instituto Caracara'],'Caracara'),
('611','24',['a','Congresso Tuiuiu'],'Tuiuiu'),('630','04',['a','Biblia do Anu'],'Biblia do Anu'),('648','  4',['a','Seculo do Socó'],'Socó'),('650',' 4',['a','Pescadegarca'],'Pescadegarca'),
('651',' 4',['a','Rio Maguari'],'Maguari'),('653','  ',['a','Palavrapicapau'],'Palavrapicapau'),('655',' 4',['a','Generotucano'],'Generotucano'),('690','  ',['a','Assuntolocalgaviao'],'Assuntolocalgaviao'),
('700','1 ',['a','Ararajuba, Nara'],'Ararajuba'),('710','2 ',['a','Fundacao Irere'],'Irere'),('711','2 ',['a','Encontro Batuira'],'Batuira'),('720','  ',['a','Nomesemcontrole Trinca-Ferro'],'Trinca-Ferro'),
('730','0 ',['a','Titulouniforme Coleirinha'],'Coleirinha'),('740','02',['a','Partecardeal'],'Partecardeal'),('752','  ',['a','Brasil','b','Bahia','d','Cidadecurio'],'Cidadecurio'),
('765','0 ',['t','Traducaocorruira'],'Traducaocorruira'),('773','0 ',['t','Hospedeirofogoapagou'],'Hospedeirofogoapagou'),('776','08',['t','Outroformatosanhacu'],'Outroformatosanhacu'),
('780','00',['t','Continuasaira'],'Continuasaira'),('800','1 ',['a','Seriepessoal Juriti','t','Obras'],'Juriti'),('810','2 ',['a','Serieentidade Inhambu','t','Boletins'],'Inhambu'),('830',' 0',['a','Seriejacana'],'Seriejacana'),
('856','40',['u','http://exemplo.invalid/pdfararinha','y','Texto completo'],'pdfararinha'),('246','3 ',['a','Variantesurucua'],'Variantesurucua'),('250','  ',['a','Edicaocodorna.'],'Edicaocodorna'),
('256','  ',['a','Dadoscomputadormaritaca'],'Dadoscomputadormaritaca'),('362','0 ',['a','Vol. 1, n. 1 (jan. Periquito)'],'Periquito'),('310','  ',['a','Mensalcurruira'],'Mensalcurruira'),('037','  ',['a','Zanfona77'],'Zanfona77'),
('043','  ',['a','s-bl---'],'s-bl'),('045','  ',['b','d1977'],'1977'),('052','  ',['a','5077'],'5077'),('074','  ',['a','Itemgov7788'],'Itemgov7788'),('086','  ',['a','Classegov 7799'],'Classegov 7799'),('088','  ',['a','Relatorio-7766'],'Relatorio-7766'),
('380','  ',['a','Formaobraudu'],'Formaobraudu'),('385','  ',['a','Publicoalvojao'],'Publicoalvojao'),('490','0 ',['a','Serietranscritapavo'],'Serietranscritapavo'),('440',' 0',['a','Serieantigamutucu'],'Serieantigamutucu')]
out=open('/home/user/audit/data/reais.mrc','wb'); 
for n,(t,i,s,w) in enumerate(F):
    r=M.Rec(); r.c('001','REAL%03d'%n); r.c('008','260101s2020    bl            000 0 por d'); fs=[(t,(i+'  ')[:2] if len(i)!=3 else ' 4',s),('245','00',['a','Livro de ensaio numero %d'%(5000+n)])]
    for a,b,c in sorted(fs,key=lambda x:x[0]): r.d(a,b,*c)
    out.write(r.bytes())
out.close()
from setup_lib import make; make(D,files=['/home/user/audit/data/reais.mrc'])
ex='/home/user/audit/tmp/reais.ttl'; os.path.exists(ex) and os.remove(ex); run('export','--data-dir',D,'--format','turtle','--iri-base','http://exemplo.invalid','--output',ex)
ttl=open(ex,encoding='utf-8').read()
mex='/home/user/audit/tmp/reais.mrc'; os.path.exists(mex) and os.remove(mex); run('export','--data-dir',D,'--output',mex); mrc=open(mex,'rb').read().decode()
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin'); rows=[]
import searchlib as S
for n,(t,i,s,w) in enumerate(F):
    k=q(D,"select id,work_id from instances where title=?",'Livro de ensaio numero %d'%(5000+n))[0]
    f=html.unescape(c.get('/equipe/acervo/instancia/%d/campos?level=instance'%k[0]).text+c.get('/equipe/acervo/instancia/%d/campos?level=work'%k[0]).text); o=html.unescape(c.get('/record/%d'%k[0]).text)
    st=html.unescape(c.get('/equipe/acervo',params={'q':w}).text); fo=html.unescape(c.get('/search',params={'q':w}).text); tt='ensaio numero %d'%(5000+n)
    rows.append((t,'$'+s[0],w, w in mrc, w in ttl, w in f, w in o, tt in st, tt in fo))
sv.term()
print('%-4s %-26s MARC modelo ficha publica busca-equipe busca-publica'%('tag','valor'))
for r in sorted(rows): print('%-4s %-26s %s'%(r[0],r[2][:26],'   '.join('sim' if x else ' - ' for x in r[3:])))
json.dump(sorted(rows),open('/home/user/audit/out/visible2.json','w'),ensure_ascii=False)
````

</details>

<details><summary><code>pw_edit.js</code>: I-6, edita pela tela de verdade, com um navegador</summary>

````js
// Drives the real edit form: node pw_edit.js BASE JOBS.json  -> one JSON line per job
const { chromium } = require('playwright'); const fs=require('fs');
(async()=>{ const base=process.argv[2], jobs=JSON.parse(fs.readFileSync(process.argv[3])); const b=await chromium.launch(); const ctx=await b.newContext(); const p=await ctx.newPage();
await p.goto(base+'/equipe/login'); await p.fill('input[name=login]','admin'); await p.fill('input[name=password]','Auditoria-ficticia-2026'); await Promise.all([p.waitForNavigation(),p.click('form button[type=submit]')]);
const work=async(page,j)=>{ const out={name:j.name,rec:j.rec}; try{
 await page.goto(base+'/equipe/acervo?q='+j.rec+'A'); await page.waitForSelector('article.card[data-block]',{state:'attached',timeout:8000}); await page.waitForTimeout(150);
 let sent=null; const seen=async r=>{ if(r.method()==='POST'&&/acervo\/(obra|instancia)\/\d+$/.test(r.url())) sent=r.postData(); }; page.on('request',seen);
 await page.evaluate((w)=>{const f=document.querySelector('.family-focus'); f.open=true; const a=[...document.querySelectorAll('article.card')].find(x=>x.dataset.block&&x.dataset.block.startsWith(w)); a.querySelector('[data-action=edit-block]').click();},j.block);
 await page.waitForSelector('form[data-version] .form-field[data-change]',{state:'attached',timeout:8000}); await page.waitForTimeout(150);
 const r=await page.evaluate((src)=>{ const form=document.querySelector('form[data-version]');
  const F=(c,p)=>[...form.querySelectorAll('.form-field[data-change]')].find(x=>x.dataset.change===c&&(!p||x.dataset.property===p));
  const set=(e,v)=>{ if(!e) throw new Error('no input'); if(e.type==='checkbox') e.checked=v; else e.value=v; e.dispatchEvent(new Event('input',{bubbles:true})); e.dispatchEvent(new Event('change',{bubbles:true})); };
  const T=(c,p)=>F(c,p).querySelector('[data-shape] input, [data-shape] textarea, [data-shape] select');
  const R=(c,p)=>[...F(c,p).querySelectorAll('.form-rows > .form-row')]; const C=(row,n)=>row.querySelector(`[data-name="${n}"]`);
  const add=(c,p)=>{ F(c,p).querySelector('[data-action=add-row]').click(); const x=R(c,p); return x[x.length-1]; };
  const del=(row)=>row.querySelector('[data-action=remove-row]').click();
  try{ const v=(new Function('F','T','R','C','add','del','set',src))(F,T,R,C,add,del,set); return {ok:true,v:v===undefined?null:v}; }catch(e){ return {ok:false,e:String(e)}; } },j.op);
 out.op=r; if(r.ok){ const wait=page.waitForResponse(x=>x.request().method()==='POST'&&/acervo\/(obra|instancia)\/\d+$/.test(x.url()),{timeout:5000}).catch(()=>null);
  await page.evaluate(()=>{const f=document.querySelector('form[data-version]'); const s=f.querySelector('button[type=submit]'); s?s.click():f.requestSubmit();});
  const resp=await wait;
  out.status=resp?resp.status():null; if(resp&&resp.status()!==200) out.answer=(await resp.text().catch(()=>'')).slice(0,300);
  out.sent=sent?sent.slice(0,j.full?6000:260):null; }
 page.off('request',seen);
 }catch(e){ out.error=String(e).slice(0,200); } console.log(JSON.stringify(out)); };
const pages=[p]; for(let k=1;k<Number(process.argv[4]||1);k++) pages.push(await ctx.newPage()); let i=0; await Promise.all(pages.map(async pg=>{ while(i<jobs.length){ const j=jobs[i++]; await work(pg,j); } }));
await b.close(); })();
````

</details>

<details><summary><code>exp_edit.py</code>: I-6, 40 edições</summary>

````python
"""One edit through the real form in each rich record; what else changes in the exported MARC?"""
import sys,shutil; sys.path.insert(0,'/home/user/audit/py')
from consist import *; import marcgen as M
SRC='/home/user/audit/lib/rico'; D='/home/user/audit/lib/rico_ed'; clone(SRC,D)
LIM=int(sys.argv[1]) if len(sys.argv)>1 else 99
J=[ # name, block, op
('titulo da edicao: palavra trocada','instancia',"set(T('Title'),T('Title').value.replace('claras','escuras'))"),
('edicao','instancia',"set(T('Edition'),'3. ed.')"),
('lugar de publicacao (1o de 2)','instancia',"set(T('Place'),'Rio de Janeiro ; Lisboa')"),
('editora (1a de 2)','instancia',"set(T('Publisher'),T('Publisher').value.replace('Editora Farol','Editora Lume'))"),
('data de publicacao','instancia',"set(T('Date'),'2021')"),
('extensao','instancia',"set(T('Extent'),'3 v.')"),
('dimensoes','instancia',"set(C(R('Statements','dimensions')[0],'text'),'24 cm')"),
('serie: numero','instancia',"set(T('Series'),T('Series').value.replace('v. 12','v. 13'))"),
('isbn: troca qualificador','instancia',"set(C(R('Identifiers')[1],'qualifier'),'(encadernado)')"),
('isbn: apaga o 2o','instancia',"del(R('Identifiers')[2])"),
('isbn: acrescenta 3o','instancia',"const r=add('Identifiers'); set(C(r,'kind'),'isbn'); set(C(r,'value'),'9786580000012')"),
('nota geral: corrige texto','instancia',"set(C(R('Notes')[0],'text'),'Título original: River of clear water.')"),
('nota geral: acrescenta','instancia',"const r=add('Notes'); set(C(r,'kind'),'general'); set(C(r,'text'),'Nota nova.')"),
('nota de conteudo: corrige texto','instancia',"set(C(R('Notes')[2],'text'),'v. 1. As nascentes / T. Lemos -- v. 2. A foz do rio.')"),
('nota local: corrige','instancia',"set(C(R('Notes')[3],'text'),'Exemplar 2 com dedicatória da autora.')"),
('responsabilidade','instancia',"set(C(R('Statements','responsibilityStatement')[0],'text'),'Teodora Lemos ; tradução de Ivo Reis')"),
('copyright','instancia',"set(C(R('Statements','copyrightDate')[0],'text'),'©2018')"),
('suporte','instancia',"const s=C(R('Statements','carrier')[0],'concept'); set(s,[...s.options].map(o=>o.value).find(v=>v&&v!==s.value)); return s.value"),
('anfitriao: lugar','instancia',"set(C(R('Hosts')[0],'place'),'v. 3, p. 10-99')"),
('ocultar no OPAC (so liga/desliga)','instancia',"set(T('OpacHidden'),!T('OpacHidden').checked)"),
('nota de bibliografia','instancia',"set(C(R('Statements','note')[0],'text'),'Inclui referências (p. 320-331) e índice.')"),
('procedencia','instancia',"set(C(R('Statements','custodialHistory')[0],'text'),'Doação da família Reis em 1999.')"),
('titulo da obra','obra',"set(T('Title'),T('Title').value.replace('claras','escuras'))"),
('ordem do titulo','obra',"const s=T('TitleOrder'); set(s,'0')"),
('classes: acrescenta','obra',"const r=add('Classes'); const s=r.querySelector('select'); set(s,[...s.options].map(o=>o.value).find(v=>/Series|Collection|Audio/.test(v))); return s.value"),
('idioma: acrescenta ingles','obra',"const r=add('Languages'); const s=r.querySelector('select,input'); if(s.tagName==='SELECT'){const o=[...s.options].map(o=>o.value).find(v=>/eng$/.test(v)); set(s,o);} else set(s,'eng'); return s.value"),
('idioma: apaga o 2o','obra',"del(R('Languages')[1])"),
('autor principal: corrige nome','obra',"set(C(R('Contributions')[0],'heading'),'Lemos, Teodora Maria, 1950-')"),
('contribuicao: papel do 2o','obra',"const s=C(R('Contributions')[1],'role'); set(s,s.tagName==='SELECT'?([...s.options].map(o=>o.value).find(v=>/edt$/.test(v))):'edt'); return s.value"),
('contribuicao: acrescenta','obra',"const r=add('Contributions'); set(C(r,'heading'),'Prado, Nilo'); const k=C(r,'kind'); k&&set(k,'person')"),
('contribuicao: apaga a editora','obra',"del(R('Contributions')[3])"),
('assunto: corrige um','obra',"set(C(R('Subjects')[2],'heading'),'Rios do Brasil')"),
('assunto: acrescenta','obra',"const r=add('Subjects'); set(C(r,'heading'),'Pesca artesanal'); const k=C(r,'kind'); k&&set(k,'topic')"),
('assunto: apaga um','obra',"del(R('Subjects')[1])"),
('classificacao: corrige numero','obra',"set(C(R('Classifications')[0],'number'),'869.3')"),
('classificacao: acrescenta','obra',"const r=add('Classifications'); set(C(r,'number'),'82-31'); const s=C(r,'scheme'); set(s,s.tagName==='SELECT'?([...s.options].map(o=>o.value).find(v=>/udc/i.test(v))):'udc'); return s.value"),
('resumo','obra',"set(T('Summary'),'Uma família atravessa o rio em quatro gerações.')"),
('publico','obra',"set(T('Audience'),'15-18')"),
('nota de idioma','obra',"set(C(R('Statements','note')[0],'text'),'Texto em português.')"),
('conteudo','obra',"const s=C(R('Statements','content')[0],'concept'); set(s,[...s.options].map(o=>o.value).find(v=>v&&v!==s.value)); return s.value"),
]
jobs=[dict(name=n,block=b,op=o,rec='RICO%05d'%(i+1)) for i,(n,b,o) in enumerate(J)][:LIM]
json.dump(jobs,open('/home/user/audit/tmp/jobs.json','w'))
sv=Server(D,cfg=D+'.toml'); time.sleep(0.5); t=time.time()
r=subprocess.run(['node','/home/user/audit/py/pw_edit.js',sv.base,'/home/user/audit/tmp/jobs.json','3'],capture_output=True,text=True,timeout=80); sv.term()
A={}
for l in r.stdout.splitlines():
    x=json.loads(l); A[x['name']]=x
print('segundos',round(time.time()-t,1),'respostas',len(A),r.stderr[:300])
json.dump(A,open('/home/user/audit/out/edit_answers.json','w'),ensure_ascii=False,indent=0)
ex='/home/user/audit/tmp/rico_ed.mrc'; os.path.exists(ex) and os.remove(ex)
r=run('export','--data-dir',D,'--output',ex); print(r.returncode,(r.stdout+r.stderr).strip()[-160:])
def by(p): return {re.search(r'^001 (\S+)',M.show(x),re.M).group(1):M.show(x).split('\n') for x in M.split(open(p,'rb').read())}
O=by('/home/user/audit/data/rich.mrc'); N=by(ex)
from collections import Counter
for j in jobs:
    a,n=O[j['rec']],N[j['rec']]; ca,cn=Counter(a),Counter(n); gone=[x for x in a if ca[x]>cn[x] and not x.startswith('LDR')]; new=[x for x in n if cn[x]>ca[x] and not x.startswith('LDR')]; x=A.get(j['name'],{})
    print('\n### %s [%s] status=%s %s %s'%(j['name'],j['rec'],x.get('status'),(x.get('op') or {}).get('v') or (x.get('op') or {}).get('e') or '',x.get('error') or x.get('answer') or ''))
    for g in gone: print('  - '+g)
    for g in new: print('  + '+g)
    oa=[l[:3] for l in a if not l.startswith('LDR')]; on=[l[:3] for l in n if not l.startswith('LDR')]
    if not gone and not new: print('  (nada mudou no MARC)')
````

</details>

<details><summary><code>exp_edit2.py</code>: I-6, mais 14 edições</summary>

````python
"""Second round: languages with a sound 008, private provenance, one role only, authority rename, and saving with no change."""
import sys; sys.path.insert(0,'/home/user/audit/py')
from consist import *; import marcgen as M
SRC='/home/user/audit/lib/rico'; D='/home/user/audit/lib/rico_e2'; clone(SRC,D)
J=[('idioma: acrescenta ingles a uma traducao','obra',"const r=add('Languages'); const s=r.querySelector('select,input'); set(s,[...s.options].map(o=>o.value).find(v=>/eng$/.test(v))); return R('Languages').map(x=>x.querySelector('select,input').value).join(',')"),
('idioma: apaga o 2o (pt-BR)','obra',"const v=R('Languages').map(x=>x.querySelector('select,input').value).join(','); del(R('Languages')[1]); return v"),
('idioma: troca o 1o por espanhol','obra',"const s=R('Languages')[0].querySelector('select,input'); set(s,[...s.options].map(o=>o.value).find(v=>/spa$/.test(v)))"),
('editora: corrige erro de digitacao da 2a','instancia',"set(T('Publisher'),T('Publisher').value.replace('Cais Editora','Cais Editorial'))"),
('subtitulo','instancia',"set(T('Title'),T('Title').value.replace('três partes','quatro partes'))"),
('apaga a nota geral 2','instancia',"del(R('Notes')[1])"),
('apaga a edicao','instancia',"set(T('Edition'),'')"),
('apaga a serie','instancia',"set(T('Series'),'')"),
('apaga o resumo','obra',"set(T('Summary'),'')"),
('genero: apaga','obra',"del(R('Statements','genreForm')[0])"),
('assunto: corrige nome de pessoa','obra',"set(C(R('Subjects')[0],'heading'),'Lemos, Teodora M., 1950-')"),
('assunto: 653 corrige','obra',"const r=R('Subjects').find(x=>C(x,'heading').value==='águas'); set(C(r,'heading'),'águas doces')"),
('extensao e dimensoes juntas','instancia',"set(T('Extent'),'3 v.'); set(C(R('Statements','dimensions')[0],'text'),'25 cm')"),
('detalhes fisicos (il.)','instancia',"const r=R('Statements','note').find(x=>/il\\./.test(C(x,'text').value)); set(C(r,'text'),'il. color.')"),
]
jobs=[dict(name=n,block=b,op=o,rec='RICO%05d'%(i+1)) for i,(n,b,o) in enumerate(J)]; json.dump(jobs,open('/home/user/audit/tmp/jobs4.json','w'))
sv=Server(D,cfg=D+'.toml'); time.sleep(0.5)
r=subprocess.run(['node','pw_edit.js',sv.base,'/home/user/audit/tmp/jobs4.json','3'],capture_output=True,text=True,timeout=50); A={}
for l in r.stdout.splitlines(): x=json.loads(l); A[x['name']]=x
# authority rename through the left column (all 60 records cite it)
c=Client(sv.base,'admin'); ag=q(D,"select id,heading from agents where heading like 'Reis, Ivo%'")[0]; f=c.get('/equipe/acervo/autoridade/%d/campos'%ag[0]); s=BeautifulSoup(f.text,'lxml'); fo=s.select_one('form'); print('autoridade',ag,f.status_code,fo and {k:v for k,v in fo.attrs.items() if k.startswith('data')and len(str(v))<90}); print([ (x.get('data-change'),x.select_one('[data-shape]') and x.select_one('[data-shape]').get('data-shape')) for x in s.select('.form-field[data-change]')])
ver=int(fo['data-version']) if fo and fo.has_attr('data-version') else None
r2=c.post(fo['data-endpoint'],json={'version':ver,'changes':[{'Heading':'Reis, Ivo Alves, 1960-'}]},headers={'x-elzevir-csrf':c.csrf('/equipe/acervo') if callable(getattr(c,'csrf',None)) else ''}) if fo else None
print('renomear',r2 is not None and r2.status_code,r2 is not None and r2.text[:200]); idle(c); sv.term()
ex='/home/user/audit/tmp/e2.mrc'; os.path.exists(ex) and os.remove(ex); print(run('export','--data-dir',D,'--output',ex).stderr[-100:])
g=lambda p:{re.search(r'^001 (\S+)',M.show(x),re.M).group(1):M.show(x).split('\n') for x in M.split(open(p,'rb').read())}
O,N=g('/home/user/audit/data/rich.mrc'),g(ex)
for j in jobs:
    a,n=O[j['rec']],N[j['rec']]; x=A.get(j['name'],{}); print('\n###',j['name'],x.get('status'),(x.get('op') or {}).get('v') or (x.get('op') or {}).get('e') or '',x.get('answer') or x.get('error') or '')
    [print('  -',l) for l in a if l not in n and l[:3]!='LDR']; [print('  +',l) for l in n if l not in a and l[:3]!='LDR']
from collections import Counter
print('\n### autoridade renomeada, registros nao editados'); C1=Counter()
for k in sorted(O):
    if k>'RICO00020':
        for l in O[k]:
            if l not in N[k] and l[:3]!='LDR': C1['- '+l]+=1
        for l in N[k]:
            if l not in O[k] and l[:3]!='LDR': C1['+ '+l]+=1
[print(' ',v,k) for k,v in C1.most_common(8)]
````

</details>

<details><summary><code>exp_items.py</code>: I-6, exemplares e autoridade</summary>

````python
"""Item edits through the grid and an authority rename: what changes in 952 and in the other records."""
from edit import *; import marcgen as M
D='/home/user/audit/lib/rico_e3'; clone('/home/user/audit/lib/rico',D); sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin')
COL=['barcode','inventory_number','call_number','home_branch','holding_branch','location','collection','policy','copy_number','price']
def grid(i):
    s=BeautifulSoup(c.s.get(sv.base+'/equipe/acervo/instancia/%d/exemplares'%i,headers={'Accept':'text/html'}).text,'lxml'); g=s.select_one('elz-item-grid'); rows=[]
    for tr in s.select('tbody tr'):
        o={'id':int(tr['data-id'])}
        for n,td in zip(COL,tr.select('td[role=gridcell]')): o[n]=td['data-value'] if td.has_attr('data-value') else td.get_text()
        rows.append(o)
    return int(g['data-version']),rows
def save(i,v,rows): return c.s.post(sv.base+'/equipe/acervo/instancia/%d/exemplares'%i,json={'version':v,'rows':rows},headers={'x-elzevir-csrf':c.csrf})
J=[('codigo de barras',{'barcode':'NOVO0001'}),('chamada',{'call_number':'869.35 L557r ex.9'}),('biblioteca de origem',{'home_branch':None}),('preco',{'price':'50,00'}),('numero do exemplar',{'copy_number':'9'}),('localizacao vazia',{'location':''}),('tombo',{'inventory_number':'T99999'}),('exemplar novo',None),('codigo apagado',{'barcode':''})]
for n,(name,ch) in enumerate(J,1):
    v,rows=grid(n); r=rows[0]
    if ch is None: r={**r,'id':None,'barcode':'NOVOEX01','inventory_number':'T77777'}
    else:
        r={**r,**ch}
        if name=='biblioteca de origem': r['home_branch']=[x['home_branch'] for x in rows if x['home_branch']!=rows[0]['home_branch']][0]
    a=save(n,v,[r]); print(name,a.status_code,a.text[:160])
ag=q(D,"select id,heading,row_version from agents where heading like 'Reis, Ivo%'")[0]
f=BeautifulSoup(c.get('/equipe/acervo/autoridade/%d/campos'%ag[0]).text,'lxml').select_one('form')
r=c.s.post(sv.base+f['data-endpoint'],json={'version':int(f['data-version']),'works':int(f['data-works']),'changes':[{'Heading':'Reis, Ivo Alves, 1960-'}]},headers={'x-elzevir-csrf':c.csrf}); print('autoridade',r.status_code,r.text[:200])
idle(c); sv.term(); ex='/home/user/audit/tmp/e3.mrc'; os.path.exists(ex) and os.remove(ex); print(run('export','--data-dir',D,'--output',ex).stderr[-100:].strip())
g=lambda p:{re.search(r'^001 (\S+)',M.show(x),re.M).group(1):M.show(x).split('\n') for x in M.split(open(p,'rb').read())}
O,N=g('/home/user/audit/data/rich.mrc'),g(ex)
for n,(name,ch) in enumerate(J,1):
    k='RICO%05d'%n; print('\n###',name); [print('  -',l) for l in O[k] if l not in N[k] and l[:3] not in('LDR','700')]; [print('  +',l) for l in N[k] if l not in O[k] and l[:3] not in ('LDR','700')]
from collections import Counter
C1=Counter()
for k in sorted(O):
    if k>'RICO00020':
        for l in O[k]:
            if l not in N[k] and l[:3]!='LDR': C1['- '+l]+=1
        for l in N[k]:
            if l not in O[k] and l[:3]!='LDR': C1['+ '+l]+=1
print('\n### autoridade renomeada: efeito nos registros que ninguem editou'); [print(' ',v,k) for k,v in C1.most_common(8)]
````

</details>

<details><summary><code>pw_copy.js</code>: duplicar um registro</summary>

````js
const { chromium } = require('playwright');
(async()=>{ const base=process.argv[2]; const b=await chromium.launch(); const p=await (await b.newContext()).newPage();
await p.goto(base+'/equipe/login'); await p.fill('input[name=login]','admin'); await p.fill('input[name=password]','Auditoria-ficticia-2026'); await Promise.all([p.waitForNavigation(),p.click('form button[type=submit]')]);
await p.goto(base+'/equipe/acervo?q=RICO00030A'); await p.waitForTimeout(300);
await p.evaluate(()=>{document.querySelector('.family-focus').open=true; document.querySelector('[data-action=copy-instance]').click();}); await p.waitForTimeout(1200);
console.log(await p.evaluate(()=>{const f=[...document.querySelectorAll('form.record-form')].find(x=>x.dataset.create); if(!f) return 'sem formulario'; const out=[f.dataset.create+' '+f.dataset.endpoint]; for(const x of f.querySelectorAll('.form-field[data-change]')){ const i=[...x.querySelectorAll('input,textarea,select')].map(e=>e.value).filter(Boolean).slice(0,4); if(i.length) out.push(x.dataset.change+(x.dataset.property?':'+x.dataset.property:'')+' = '+i.join(' | ').slice(0,160)); } return out.join('\n');}));
const w=p.waitForResponse(r=>r.request().method()==='POST',{timeout:6000}).catch(()=>null);
await p.evaluate(()=>{const f=[...document.querySelectorAll('form.record-form')].find(x=>x.dataset.create); const s=f.querySelector('button[type=submit]'); s?s.click():f.requestSubmit();}); const r=await w; console.log('salvar',r&&r.status(),r&&r.url().replace(base,''),r&&(await r.text().catch(()=>'')).slice(0,300));
await b.close(); })();
````

</details>

<details><summary><code>exp_copy.py</code>: duplicar um registro</summary>

````python
from edit import *; import marcgen as M
D='/home/user/audit/lib/rico_e4'; clone('/home/user/audit/lib/rico',D); sv=Server(D,cfg=D+'.toml'); time.sleep(.5)
r=subprocess.run(['node','/home/user/audit/py/pw_copy.js',sv.base],capture_output=True,text=True,timeout=40); print(r.stdout[:5000],r.stderr[:300])
c=Client(sv.base,'admin'); idle(c); n=q(D,'select max(id),count(*) from instances')[0]; print(n)
print(c.get('/equipe/acervo/instancia/%d/marc?format=marc21'%n[0]).status_code); x=c.get('/equipe/acervo/instancia/%d/marc?format=marc21'%n[0]).content; print(M.show(x) if n[1]>60 else ''); sv.term()
````

</details>

<details><summary><code>exp_import2.py</code>: I-8, corte durante a confirmação</summary>

````python
"""Staged import (as the web page does): kill -9 while confirming; what is left? Confirm again?"""
from consist import *; from setup_lib import make; import signal
D='/home/user/audit/lib/lote'; F='/home/user/audit/data/bulk6k.mrc'; make(D)
from gen_bulk import bulk
open('/home/user/audit/data/one.mrc','wb').write(bulk(1,start=900000,tag='ONE'))
r=run('import','--data-dir',D,'--create-codes','/home/user/audit/data/one.mrc'); print(r.returncode)
def st(tag): c=db(D); print('  %-30s'%tag,'instancias',c.execute('select count(*) from instances').fetchone()[0],'exemplares',c.execute('select count(*) from items').fetchone()[0],'integridade',c.execute('pragma quick_check').fetchone()[0]); c.close()
t=time.time(); r=run('import','stage','--data-dir',D,'--operator','1',F); print('stage',r.returncode,'%.1fs'%(time.time()-t),(r.stdout+r.stderr)[-400:].strip())
m=re.search(r'"id"\s*:\s*"?([\w-]+)',r.stdout) or re.search(r'\b([0-9a-f-]{8,})\b',r.stdout); bid=m.group(1) if m else '1'; print('lote',bid); json.dump({'bid':bid},open('/home/user/audit/tmp_bid.json','w'))
t=time.time(); r=run('import','preview','--data-dir',D,'--operator','1',bid); print('preview',r.returncode,'%.1fs'%(time.time()-t),(r.stdout+r.stderr)[-600:].strip())
json.dump({'bid':bid},open('/home/user/audit/tmp_bid.json','w'))
rev=re.search(r'"revision"\s*:\s*(\d+)',r.stdout); rev=rev.group(1) if rev else '1'
def confirm(kill_at=None):
    p=subprocess.Popen([BIN,'import','confirm','--data-dir',D,'--operator','1',bid,rev],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True); t=time.time()
    if kill_at:
        while time.time()-t<kill_at and p.poll() is None: time.sleep(0.02)
        if p.poll() is None: p.kill()
    o=p.communicate()[0]; return p.returncode,'%.1fs'%(time.time()-t),o[-500:].strip()
print('confirmar e matar no meio:',confirm(1.2)); st('depois do kill -9')
print('confirmar de novo:',confirm()); st('depois de confirmar de novo'); print('confirmar pela 3a vez:',confirm()); st('final'); print('titulos repetidos:',q(D,'select count(*) from (select title from instances group by title having count(*)>1)'))
````

</details>

<details><summary><code>exp_import3.py</code>: I-8, o que a tela oferece depois</summary>

````python
from consist import *
D='/home/user/audit/lib/lote'; bid=json.load(open('/home/user/audit/tmp_bid.json'))['bid']
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base,'admin')
try:
    r=c.get('/equipe/acervo/importar'); s=BeautifulSoup(r.text,'lxml'); print('lista:',r.status_code,re.sub(r'\s+',' ',(s.select_one('main') or s).get_text(' ',strip=True))[:500])
    for a in s.select('a[href*="/equipe/acervo/importar/"]')[:6]: print('  ',a['href'],a.get_text(' ',strip=True)[:80])
    r=c.get('/equipe/acervo/importar/'+bid); s=BeautifulSoup(r.text,'lxml'); print('lote:',r.status_code,re.sub(r'\s+',' ',(s.select_one('main') or s).get_text(' ',strip=True))[:900])
    for f in s.select('main form'): print('   form',f.get('method'),f.get('action'),[b.get_text(' ',strip=True) for b in f.select('button')])
    print('instancias',q(D,'select count(*) from instances'))
finally: sv.term()
for a in (['preview','--data-dir',D,'--operator','1',bid],['cancel','--data-dir',D,'--operator','1',bid]):
    r=run('import',*a); print(a[0],r.returncode,(r.stdout+r.stderr)[-200:].strip())
````

</details>

<details><summary><code>fakes.py</code>: servidores SRU e Z39.50 de mentira</summary>

````python
"""Local fake services that misbehave on purpose (SRU/HTTP, Z39.50 raw TCP, SMTP, WebDAV/S3-like)."""
import socket, socketserver, threading, time, http.server
D='/home/user/audit/elz/crates/elzevir-sources/tests/data/'
TWO=open(D+'sru-1.2-two-records.xml','rb').read()
class H(http.server.BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def log_message(self,*a): pass
    def do_GET(self):
        s=self.server; s.seen.append((time.time(),self.path)); m=s.mode
        try:
            if m=='ok': self.ok(TWO)
            elif m=='slow': time.sleep(s.arg or 30); self.ok(TWO)
            elif m=='hang': time.sleep(120)
            elif m=='cut':
                self.send_response(200); self.send_header('Content-Type','text/xml'); self.send_header('Content-Length',str(len(TWO))); self.end_headers()
                self.wfile.write(TWO[:len(TWO)//2]); self.wfile.flush(); self.connection.shutdown(socket.SHUT_RDWR); self.close_connection=True
            elif m=='cutnolen':
                self.close_connection=True
                self.wfile.write(b'HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nConnection: close\r\n\r\n'+TWO[:len(TWO)//2]); self.wfile.flush()
            elif m=='drip':
                self.send_response(200); self.send_header('Content-Type','text/xml'); self.send_header('Content-Length',str(len(TWO))); self.end_headers()
                for b in TWO: self.wfile.write(bytes([b])); self.wfile.flush(); time.sleep(0.5)
            elif m=='html': self.ok(b'<html><body>Manuten\xc3\xa7\xc3\xa3o</body></html>','text/html')
            elif m=='garbage': self.ok(bytes(range(256))*50,'application/octet-stream')
            elif m=='empty': self.ok(b'')
            elif m=='huge':
                self.close_connection=True
                self.wfile.write(b'HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nConnection: close\r\n\r\n')
                for _ in range(4000): self.wfile.write(b'a'*65536)
            elif m.isdigit():
                self.send_response(int(m)); self.send_header('Content-Length','0')
                if s.arg: self.send_header('Retry-After',str(s.arg))
                self.end_headers()
        except (BrokenPipeError,ConnectionResetError,OSError): s.dropped.append(time.time())
    def ok(self,b,t='text/xml'):
        self.send_response(200); self.send_header('Content-Type',t); self.send_header('Content-Length',str(len(b))); self.end_headers(); self.wfile.write(b)
class S(socketserver.ThreadingMixIn,http.server.HTTPServer):
    daemon_threads=True; request_queue_size=128
def sru(mode,arg=None,port=0):
    s=S(('127.0.0.1',port),H); s.mode=mode; s.arg=arg; s.seen=[]; s.dropped=[]
    threading.Thread(target=s.serve_forever,daemon=True).start(); return s
Z=[open(D+f,'rb').read() for f in('z3950-init-accepted.ber','z3950-search-found.ber','z3950-present-records.ber')]
def z3950(mode,arg=None):
    l=socket.socket(); l.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); l.bind(('127.0.0.1',0)); l.listen(50)
    st={'conns':0,'closed':0}
    def one(c):
        st['conns']+=1
        try:
            c.settimeout(120)
            for i,a in enumerate(Z):
                d=c.recv(65536)
                if not d: break
                if mode=='hang': time.sleep(120)
                if mode=='hang2' and i==1: time.sleep(120)
                if mode=='cut' and i==2: c.sendall(a[:len(a)//2]); break
                if mode=='garbage': c.sendall(bytes(range(256))*4); break
                if mode=='close' and i==1: break
                if mode=='hugelen': c.sendall(b'\xb5\x84\x7f\xff\xff\xff'+b'a'*1000); time.sleep(60)
                c.sendall(a)
            else:
                c.recv(65536)
        except OSError: pass
        finally: st['closed']+=1; c.close()
    def loop():
        while True:
            try: c,_=l.accept()
            except OSError: return
            threading.Thread(target=one,args=(c,),daemon=True).start()
    threading.Thread(target=loop,daemon=True).start()
    return l.getsockname()[1],st,l
````

</details>

<details><summary><code>exp_src.py</code>: fontes externas com defeito</summary>

````python
"""Ten kinds of bad SRU answers and seven of Z39.50: how long, what is said, what is left behind."""
import sys; sys.path.insert(0,'/home/user/audit/py')
from consist import *; import fakes as F
from concurrent.futures import ThreadPoolExecutor
SRU=[('ok',None),('slow',30),('hang',None),('cut',None),('cutnolen',None),('drip',None),('html',None),('garbage',None),('empty',None),('huge',None),('404',None),('429',7),('500',None),('503',30)]
ZM=['ok','hang','hang2','cut','garbage','close','hugelen']
base='/home/user/audit/lib/fontes'; import shutil; shutil.rmtree(base,ignore_errors=True); os.makedirs(base)
def one(x):
    kind,mode,arg=x; d='%s/%s_%s'%(base,kind,mode); shutil.copytree('/home/user/audit/lib/bad/base',d); inner=d+'/elzevir.toml'
    if kind=='sru':
        s=F.sru(mode,arg); t='[[draft_sources]]\nname="Ficticia"\nkind="sru"\nurl="http://127.0.0.1:%d/sru"\nown_network=true\ntimeout_seconds=5\n[draft_sources.fields]\nisbn="bath.isbn"\n'%s.server_address[1]
    else:
        p,st,l=F.z3950(mode); t='[[draft_sources]]\nname="Ficticia"\nkind="z3950"\nhost="127.0.0.1"\nport=%d\ndatabase="Default"\nown_network=true\ntimeout_seconds=5\n'%p
    open(inner,'a').write(t); t0=time.time(); r=run('draft-search','--data-dir',d,'--isbn','9788572832694',env={'NO_PROXY':'127.0.0.1','no_proxy':'127.0.0.1'}) if 'env' in run.__code__.co_varnames else run('draft-search','--data-dir',d,'--isbn','9788572832694')
    seen=len(s.seen) if kind=='sru' else st['conns']; return kind,mode,round(time.time()-t0,1),r.returncode,seen,re.sub(r'\s*\n\s*',' | ',(r.stdout+r.stderr).strip())
if __name__=='__main__':
    with ThreadPoolExecutor(8) as ex:
        for k,m,t,rc,n,o in ex.map(one,[('sru',a,b) for a,b in (SRU if '--z' not in sys.argv else [])]+[('z3950',m,None) for m in ZM]): print('%-6s %-9s %5.1fs saida=%s pedidos=%d  %s'%(k,m,t,rc,n,o[:260]))
````

</details>

<details><summary><code>pw_src2.js</code>: copiar de uma fonte pela tela</summary>

````js
const { chromium } = require('playwright');
(async()=>{ const base=process.argv[2]; const b=await chromium.launch(); const p=await (await b.newContext()).newPage();
await p.goto(base+'/equipe/login'); await p.fill('input[name=login]','admin'); await p.fill('input[name=password]','Auditoria-ficticia-2026'); await Promise.all([p.waitForNavigation(),p.click('form button[type=submit]')]);
await p.goto(base+'/equipe/acervo'); await p.click('[data-action=new-family]'); await p.waitForSelector('[data-action=draft-open]'); await p.click('[data-action=draft-open]'); await p.fill('input[name=isbn]','9780000000002'); const t0=Date.now(); await p.click('[data-action=draft-search]');
await p.waitForSelector('[data-action=draft-approve]',{timeout:12000}).catch(()=>console.log('sem resultado')); console.log('resposta em',Date.now()-t0,'ms');
console.log(await p.evaluate(()=>(document.querySelector('.draft-lines')||{textContent:''}).textContent.replace(/\s+/g,' ').slice(0,700)));
const n=await p.$$eval('[data-action=draft-approve]',x=>x.length); if(!n){await b.close();return;}
await p.click('[data-action=draft-approve]'); await p.waitForTimeout(900);
console.log('rascunho:',await p.evaluate(()=>{const f=document.querySelector('form.record-form[data-create]'); return [...f.querySelectorAll('.form-field')].map(x=>x.dataset.change+'='+[...x.querySelectorAll('input,textarea,select')].map(e=>e.value).filter(Boolean).slice(0,3).join('|')).filter(x=>!x.endsWith('=')).slice(0,16).join('\n');}));
console.log('aviso do que ficou de fora:',await p.evaluate(()=>(document.querySelector('.draft-note')||{textContent:''}).textContent.replace(/\s+/g,' ').trim()));
const w=p.waitForResponse(r=>r.request().method()==='POST',{timeout:6000}).catch(()=>null);
await p.evaluate(()=>{const f=document.querySelector('form.record-form[data-create]'); const s=f.querySelector('button[type=submit]'); s?s.click():f.requestSubmit();}); const r=await w; console.log('salvar',r&&r.status(),r&&(await r.text().catch(()=>'')).slice(0,300)); await p.waitForTimeout(400);
await b.close(); })();
````

</details>

<details><summary><code>t8.py</code>: B-2, cópia de um servidor em MARC-8</summary>

````python
import sys; sys.path.insert(0,'/home/user/audit/py')
from consist import *; import fakes as F
D='/home/user/audit/lib/fontes/tela' 
if '--marc8' in sys.argv:
    b=F.Z[2]
    for a,x in ((b'\xc3\xa1',b'\xe2a'),(b'\xc3\xa3',b'\xe4a'),(b'\xc3\xa7',b'\xf0c'),(b'\xc3\xa9',b'\xe2e'),(b'\xc3\xad',b'\xe2i'),(b'\xc3\xb3',b'\xe2o'),(b'\xc3\xaa',b'\xe3e')): b=b.replace(a,x)
    F.Z[2]=b
    import shutil; shutil.rmtree(D); shutil.copytree('/home/user/audit/lib/bad/base',D); open(D+'/elzevir.toml','a').write('[[draft_sources]]\nname="Ficticia"\nkind="z3950"\nhost="127.0.0.1"\nport=1\ndatabase="Default"\nown_network=true\ntimeout_seconds=5\n')
p,st,l=F.z3950('ok'); s=open(D+'/elzevir.toml').read(); s=re.sub(r'port=\d+','port=%d'%p,s); open(D+'/elzevir.toml','w').write(s)
c=db(D,False); 
try: c.execute("update source_servers set port=?",(p,)); c.commit()
except Exception as e: print('tabela?',e,[r[0] for r in c.execute("select name from sqlite_master where name like '%server%' or name like '%source%'")])
c.close()
sv=Server(D,cfg=D+'.toml',env={'NO_PROXY':'127.0.0.1'}); r=subprocess.run(['node',sys.argv[1],sv.base],capture_output=True,text=True,timeout=40); print(r.stdout[:4000],r.stderr[:600]); print('conexoes na fonte',st); sv.term()
import unicodedata as U
sv=Server(D,cfg=D+'.toml',env={'NO_PROXY':'127.0.0.1'}); c=Client(sv.base,'admin'); idle(c)
for t,h in ((x[0],x[1]) for x in q(D,"select title,id from instances order by id desc limit 2")): print('gravado:',repr(t[:60]),'NFC' if U.normalize('NFC',t)==t else 'acentos separados')
for t in ('rio das águas claras','rio das aguas claras','9780000000002'):
    r=c.get('/search',params={'q':t}); s=c.get('/equipe/acervo',params={'q':t}); print('busca',t,'| publica acha:', 'guas claras' in U.normalize('NFC',r.text) and 'guas claras : romance' in U.normalize('NFC',text(r.text)) or len(re.findall('/record/\\d+',r.text)),'| equipe:',len(re.findall(r'data-family|family-focus',s.text)))
sv.term()
````

</details>

<details><summary><code>sip.py</code>: fala SIP2</summary>

````python
import socket, time
def cs(s): return '%04X'%((-sum(s))&0xFFFF)
class Sip:
    def __init__(self,port,timeout=10):
        self.s=socket.create_connection(('127.0.0.1',port),timeout=timeout); self.buf=b''; self.n=0
    def raw(self,b): self.s.sendall(b)
    def send(self,msg,seq=True,enc='latin-1',end=b'\r'):
        b=msg.encode(enc)
        if seq: b+=b'AY%dAZ'%self.n; b+=cs(b).encode(); self.n=(self.n+1)%10
        self.s.sendall(b+end)
    def recv(self,timeout=10):
        self.s.settimeout(timeout)
        while b'\r' not in self.buf:
            try: d=self.s.recv(65536)
            except socket.timeout: return 'TIMEOUT'
            except OSError as e: return 'ERRO %s'%e
            if not d: return 'FECHADA' if not self.buf else 'FECHADA apos %r'%self.buf
            self.buf+=d
        l,self.buf=self.buf.split(b'\r',1); self.buf=self.buf.lstrip(b'\n'); return l.decode('latin-1')
    def ask(self,msg,**k):
        t=k.pop('timeout',10); 
        try: self.send(msg,**k)
        except OSError as e: return 'ERRO envio %s'%e
        return self.recv(t)
    def login(self,user,pw,loc=''): return self.ask('9300CN%s|CO%s|CP%s|'%(user,pw,loc))
    def close(self): self.s.close()
def now(): return time.strftime('%Y%m%d    %H%M%S')
````

</details>

<details><summary><code>exp_sip.py</code>: mensagens SIP2 boas e quebradas</summary>

````python
"""SIP2: login, damaged frames, long messages, silent connections, two machines on the same copy, repeated payments."""
import sys; sys.path.insert(0,'/home/user/audit/py')
from desk import *; from sip import Sip,cs,now; import threading, shutil, random
from concurrent.futures import ThreadPoolExecutor
D='/home/user/audit/lib/sip'; clone('/home/user/audit/lib/rico',D); b=patrons(D,30)
names=dict((r[0],r[1]) for r in q(D,'select id,name from branches')) if 'name' in [x[1] for x in q(D,'pragma table_info(branches)')] else {}
print('unidades',names)
r=run('staff','add','--data-dir',D,'--login','totem1','--circulation',env={'ELZEVIR_STAFF_PASSWORD':'totem-ficticio-2026-a'}); print(r.returncode,(r.stdout+r.stderr).strip()[:200])
r=run('staff','add','--data-dir',D,'--login','totem2','--circulation',env={'ELZEVIR_STAFF_PASSWORD':'totem-ficticio-2026-b'}); print(r.returncode,(r.stdout+r.stderr).strip()[:200])
P=port(); un=list(names.values())
open(D+'/elzevir.toml','a').write('[sip2]\nlisten="127.0.0.1:%d"\ntimeout_seconds=20\ncurrency="BRL"\n[[sip2.terminals]]\nlogin="totem1"\nunit="%s"\n[[sip2.terminals]]\nlogin="totem2"\nunit="%s"\n'%(P,un[-1],un[-1]))
c=sqlite3.connect(D+'/elzevir.db'); 
with c:
    try: c.execute("update patrons set pin_hash=null")
    except Exception as e: pass
print([x[1] for x in c.execute('pragma table_info(patrons)')][:60]); c.close()
sv=Server(D,cfg=D+'.toml'); print(open(D+'.out').read()[-500:])
s=Sip(P); print('login certo',s.login('totem1','totem-ficticio-2026-a')); print('estado',s.ask('9900802.00'))
print('leitor',s.ask('6300020261231    101010          AO|AAL00001|AC|AD|')[:200])
print('emprestar',s.ask('11YN%s%sAO|AAL00001|ABRICO00001A|AC|'%(now(),now()))[:220]); print('de novo',s.ask('11YN%s%sAO|AAL00001|ABRICO00001A|AC|'%(now(),now()))[:160]); print('devolver',s.ask('09N%s%sAPxx|AO|ABRICO00001A|AC|'%(now(),now()))[:200])
bad={'vazia':'','so CR':'\r','comando desconhecido':'ZZ123','63 cortada':'63','11 sem campos':'11','11 com data absurda':'11YN99999999    999999'+now()+'AO|AAL00001|ABRICO00002A|AC|','leitor inexistente':'6300020261231    101010          AO|AANAOEXISTE|AC|AD|','exemplar inexistente':'17'+now()+'AO|ABNADA|AC|','barra e acento':'17'+now()+'AO|ABçãõ|AC|','negativo':'37'+now()+'0100BRLBV-5.00|AO|AAL00001|AC|AD|','valor gigante':'37'+now()+'0100BRLBV99999999999999999999|AO|AAL00001|AC|AD|','valor virgula':'37'+now()+'0100BRLBV1,50|AO|AAL00001|AC|AD|'}
for k,m in bad.items(): 
    a=s.ask(m,timeout=3); print('%-22s -> %s'%(k,a[:150])); 
    if a.startswith(('FECH','ERRO')): s=Sip(P); s.login('totem1','totem-ficticio-2026-a')
s.raw(b'2300120261231    101010AO|AAL00001|AC|AD|AY1AZ0000\r'); print('soma errada ->',s.recv(3))
s.raw(bytes(range(1,256)).replace(b'\r',b'')+b'\r'); print('bytes aleatorios ->',s.recv(3)[:100])
t=Sip(P); t.raw(b'6300020261231    101010          AO|AAL00001|AC|AD|\r'); print('sem login ->',t.recv(3))
t=Sip(P); t.login('totem1','totem-ficticio-2026-a'); t.raw(b'63'+b'A'*20000+b'\r'); print('mensagem de 20 mil letras ->',t.recv(3)[:80])
t=Sip(P); print('senha errada ->',t.login('totem1','x')); 
sv.term()
````

</details>

<details><summary><code>exp_sip2.py</code>: máquinas e balcões disputando exemplares</summary>

````python
"""Two machines and the web desk fight for the same copies; repeated payments; 70 silent connections."""
import sys; sys.path.insert(0,'/home/user/audit/py')
from desk import *; from sip import Sip,now; import threading, random
from concurrent.futures import ThreadPoolExecutor
D='/home/user/audit/lib/sip'; sv=Server(D,cfg=D+'.toml'); P=int(re.findall(r'SIP2 on 127\.0\.0\.1:(\d+)',open(D+'.out').read())[-1]); A,B=('totem1','totem-ficticio-2026-a'),('totem2','totem-ficticio-2026-b')
cols=[r[1] for r in q(D,'pragma table_info(account_lines)')]; print('linhas da conta depois de 1,50:',q(D,'select * from account_lines order by id desc limit 2'),cols)
c=Client(sv.base,'admin'); desk=q(D,"select id from branches where name='CEN'")[0][0]
codes=['RICO%05dA'%i for i in range(10,30)]; res=[]; rnd=random.Random(5)
def sip_worker(k):
    s=Sip(P); s.login(*(A if k%2 else B)); r=random.Random(k)
    for _ in range(60):
        bc=r.choice(codes); p='L%05d'%r.randint(1,30)
        if r.random()<.6: a=s.ask('11YN%s%sAO|AA%s|AB%s|AC|'%(now(),now(),p,bc)); res.append(('L',a[:3]))
        else: a=s.ask('09N%s%sAP|AO|AB%s|AC|'%(now(),now(),bc)); res.append(('D',a[:3]))
def web_worker(k):
    cc=Client(sv.base,'admin'); r=random.Random(100+k)
    for _ in range(40):
        bc=r.choice(codes)
        if r.random()<.6: a=lend(cc,r.randint(1,30),bc,desk); res.append(('lw',a.status_code))
        else: a=give_back(cc,bc,desk); res.append(('dw',a.status_code))
t=time.time()
with ThreadPoolExecutor(12) as ex: list(ex.map(lambda f:f[0](f[1]),[(sip_worker,i) for i in range(8)]+[(web_worker,i) for i in range(4)]))
from collections import Counter
print('%d operacoes em %.1fs'%(len(res),time.time()-t),Counter(res).most_common())
lt=[x[0] for x in q(D,"select name from sqlite_master where type='table' and name in ('loans','checkouts','issues')")]; print(lt)
L=lt[0]; lc=[r[1] for r in q(D,'pragma table_info(%s)'%L)]; op='returned_at is null' if 'returned_at' in lc else '1=1'
print('exemplar com mais de um emprestimo aberto:',q(D,'select item_id,count(*) from %s where %s group by item_id having count(*)>1'%(L,op)),'abertos',q(D,'select count(*) from %s where %s'%(L,op)),'integridade',q(D,'pragma integrity_check'))
# repeated payment
s=Sip(P); s.login(*A)
sv.term()
````

</details>

<details><summary><code>exp_api.py</code>: API pública</summary>

````python
"""Every GET of the public contract with good and bad values: status, type, size, nothing internal shown."""
from consist import *; import random
from concurrent.futures import ThreadPoolExecutor
D='/home/user/audit/lib/sip'; sv=Server(D,cfg=D+'.toml'); a=requests.Session(); a.trust_env=False
r=a.get(sv.base+'/api/v1/openapi.json'); print('openapi',r.status_code,r.headers.get('content-type'),len(r.content)); 
if r.status_code!=200:
    for u in ('/api/v1','/api','/api/v1/openapi','/api/openapi.json'): x=a.get(sv.base+u); print(u,x.status_code,x.text[:200])
o=r.json(); G=[(p,m,d) for p,ms in o['paths'].items() for m,d in ms.items() if m in('get','post','put','delete','patch')]; print(len(G),'operacoes:',' '.join('%s %s'%(m.upper(),p) for p,m,_ in G)[:1500])
ids=['1','0','-1','99999999','9223372036854775808','abc','%00','1%20or%201=1','../x','1.5',''] ; vals=['1','0','-5','abc','99999999999','é'*300,"' or 1=1--",'%ff','']
jobs=[]
for p,m,d in G:
    if m!='get': continue
    par=[x for x in d.get('parameters',[])]+[x for x in o['paths'][p].get('parameters',[])]
    qs=[x['name'] for x in par if x.get('in')=='query']; doc=set(d['responses'])
    for i in (ids if '{' in p else ['1']):
        u=re.sub(r'\{[^}]+\}',i,p); jobs.append((p,u,{},doc))
    for n in qs:
        for v in vals: jobs.append((p,re.sub(r'\{[^}]+\}','1',p),{n:v},doc))
def one(j):
    p,u,prm,doc=j
    try: r=a.get(sv.base+u if u.startswith('/api') else sv.base+'/api/v1'+u,params=prm,timeout=20,allow_redirects=False)
    except Exception as e: return (p,'EXC %s'%type(e).__name__,'',False,u,prm,'')
    return p,r.status_code,(r.headers.get('content-type') or '').split(';')[0],str(r.status_code) in doc or 'default' in doc,u,prm,r.text[:120]
from collections import Counter
with ThreadPoolExecutor(8) as ex: R=list(ex.map(one,jobs))
print(len(R),'pedidos',Counter((x[1],x[2]) for x in R).most_common()); und=[x for x in R if not x[3]]; print('fora do contrato:',Counter((x[0],x[1]) for x in und).most_common(12)); [print('  ',x) for x in und[:6]]
b=[x for x in R if x[1]==500 or 'panick' in x[6] or 'sql' in x[6].lower()]; print('erros internos',b[:5])
sv.term()
````

</details>

<details><summary><code>exp_z.py</code>: lixo nos servidores Z39.50 e SRU</summary>

````python
"""The library's own Z39.50 server and SRU against garbage: does it answer afterwards?"""
from consist import *; import random, fakes as F
D='/home/user/audit/lib/sip'; inner=D+'/elzevir.toml'; s=open(inner).read(); P=port()
if '[z3950]' not in s: open(inner,'a').write('\n[z3950]\nlisten="127.0.0.1:%d"\n[sru]\nenabled=true\nbase_url="http://127.0.0.1/sru"\ntitle="Aurora"\n[oai]\nenabled = true\nrepository_identifier = "aurora.invalid"\nbase_url = "http://127.0.0.1/oai"\nrepository_name = "Aurora"\nadmin_email = ["a@exemplo.invalid"]\n'%P)
else: P=int(re.search(r'\[z3950\]\nlisten="127\.0\.0\.1:(\d+)"',s).group(1))
sv=Server(D,cfg=D+'.toml'); r=random.Random(3)
def tcp(b,wait=2):
    c=socket.create_connection(('127.0.0.1',P),timeout=wait); c.sendall(b); c.settimeout(wait)
    try: return c.recv(65536)
    except OSError as e: return repr(e).encode()
    finally: c.close()
# our own client is a valid peer: ask through a second library whose source is this one
import subprocess
E='/home/user/audit/lib/fontes/z_ok'; 
def ask(): 
    D2='/home/user/audit/lib/enc'; i=D2+'/elzevir.toml'; open(i,'w').write('[[draft_sources]]\nname="Aurora"\nkind="z3950"\nhost="127.0.0.1"\nport=%d\ndatabase="%s"\nown_network=true\ntimeout_seconds=5\n'%(P,DB)); c=db(D2,False); c.execute('delete from source_server_entry'); c.execute('delete from source_servers'); c.commit(); c.close()
    x=run('draft-search','--data-dir',D2,'--title','rio'); return (x.stdout+x.stderr).strip()[:160].replace('\n',' | ')
DB='Default'
for DB in ('Default','biblios'): print('antes',DB,ask())
t=time.time(); n=0
for _ in range(150):
    k=r.random(); b=bytes(r.randrange(256) for _ in range(r.randrange(1,400))) if k<.5 else (lambda z:bytes(x if r.random()>.03 else r.randrange(256) for x in z))(bytes.fromhex('b44e83020 5e0'.replace(' ',''))+b'\x84\x02\x04\x18'+bytes(60))
    tcp(b,0.05); n+=1
print(n,'mensagens de lixo em %.1fs'%(time.time()-t)); print('depois',ask())
c=Client(sv.base)
bad=0
for q_ in ['','"','((((','dc.title=','dc.title any "rio" and','a'*9000,'dc.title=rio sortBy','bath.isbn=*','%','dc.title="rio" or '*300,'cql.allRecords=1',"dc.title=' or 1=1--"]:
    x=c.get('/sru',params={'operation':'searchRetrieve','version':'1.2','query':q_,'maximumRecords':'5'}); d=re.findall(r'diagnostic/1/(\d+)',x.text); bad+=x.status_code>=500; print('sru',repr(q_[:24]),x.status_code,'diagnostico',d[:1],'total',re.findall(r'numberOfRecords>(\d+)',x.text)[:1])
sv.term()
````

</details>

<details><summary><code>t10.py</code>: dados sigilosos nas cópias públicas</summary>

````python
import sys; sys.path.insert(0,'/home/user/audit/py')
from consist import *; import marcgen as M, shutil
from setup_lib import make
F=[('541','0 ',['a','DOADORSECRETO Fulano','h','R$ 9.999']),('561','0 ',['a','PROCEDENCIASECRETA']),('583','0 ',['a','ACAOSECRETA','z','x']),('541','  ',['a','COMPRASEMMARCA','h','R$ 77']),('542','0 ',['a','DIREITOSECRETO']),('590','  ',['a','LOCALSECRETA']),('037','  ',['a','ESTOQUE','c','R$ 88,00']),('876','  ',['p','X1','x','NOTASECRETA876']),('952','  ',['a','CEN','b','CEN','p','SEG001','y','LIV','x','NOTASECRETA952','g','66.00','e','FORNECEDORX']),('942','  ',['c','LIV','n','0']),('990','  ',['a','CAMPOLOCAL990']),('995','  ',['a','CAMPOLOCAL995']),('856','40',['u','http://e.invalid/a','x','NOTANAOPUBLICA856','z','publica'])]
r=M.Rec(); r.c('001','SEGREDO'); r.c('008','260101s2020    bl            000 0 por d'); r.d('245','00','a','Livro dos segredos')
for t,i,s in sorted(F,key=lambda x:x[0]): r.d(t,i,*s)
open('/home/user/audit/data/seg.mrc','wb').write(r.bytes()); D='/home/user/audit/lib/seg'; make(D,files=['/home/user/audit/data/seg.mrc'])
open(D+'/elzevir.toml','a').write('[sru]\nenabled=true\nbase_url="http://127.0.0.1/sru"\ntitle="Aurora"\n[oai]\nenabled = true\nrepository_identifier = "aurora.invalid"\nbase_url = "http://127.0.0.1/oai"\nrepository_name = "Aurora"\nadmin_email = ["a@exemplo.invalid"]\n')
sv=Server(D,cfg=D+'.toml'); c=Client(sv.base)
W=['DOADORSECRETO','9.999','PROCEDENCIASECRETA','ACAOSECRETA','COMPRASEMMARCA','DIREITOSECRETO','LOCALSECRETA','88,00','NOTASECRETA876','NOTASECRETA952','66.00','FORNECEDORX','CAMPOLOCAL990','CAMPOLOCAL995','NOTANAOPUBLICA856']
S={'SRU':c.get('/sru',params={'operation':'searchRetrieve','version':'1.2','query':'dc.title=segredos'}).text,'OAI marc':c.get('/oai?verb=GetRecord&metadataPrefix=marc21&identifier=aurora.invalid:1').text,'OAI bibframe':c.get('/oai?verb=GetRecord&metadataPrefix=bibframe&identifier=aurora.invalid:1').text,'API':c.get('/api/v1/instances/1').text,'tela':c.get('/record/1').text,'mods':c.get('/record/1/export?format=mods').text}
for w in W: print('%-20s'%w,' '.join('%s:%s'%(k,'SAI' if w in t else '-') for k,t in S.items()))
sv.term()
````

</details>

<details><summary><code>exp_xml.py</code>: MARCXML, MarcEdit e UNIMARC, bons e com defeito</summary>

````python
"""MARCXML, MarcEdit text and UNIMARC files, good and damaged: what the preview of the screen says, what is stored and what the search finds."""
from consist import *; import marcgen as M, unicodedata as U, shutil
from setup_lib import make
NS='http://www.loc.gov/MARC21/slim'; B='/home/user/audit/lib/xmlbad'; T='Educação ambiental na praça'
def x(n,t=None,ldr=True,t245=True,ind=True,p='',extra=''):
    t=t or '%s %d'%(T,n); d=lambda tag,i,c,v:'<%sdatafield tag="%s"%s><%ssubfield code="%s">%s</%ssubfield></%sdatafield>'%(p,tag,' ind1="%s" ind2="%s"'%tuple(i) if ind else '',p,c,v,p,p)
    return '<%srecord>'%p+('<%sleader>00000nam a2200000 a 4500</%sleader>'%(p,p) if ldr else '')+'<%scontrolfield tag="001">XML%04d</%scontrolfield><%scontrolfield tag="008">260101s2020    bl            000 0 por d</%scontrolfield>'%(p,n,p,p,p)+d('100','1 ','a','Araújo, Antônio %d'%n)+(d('245','10','a',t) if t245 else '')+extra+'</%srecord>'%p
def doc(rs,ns=' xmlns="%s"'%NS,enc='UTF-8',pre='',p=''): return '<?xml version="1.0" encoding="%s"?>\n%s<%scollection%s>\n'%(enc,pre,p,ns)+'\n'.join(rs)+'\n</%scollection>'%p
R=[x(i) for i in range(1,11)]; ok=doc(R)
def mrk(n,ldr=True,t=None): return ('=LDR  00000nam a2200000 a 4500\n' if ldr else '')+'=001  MRK%04d\n=008  260101s2020\\\\\\\\bl\\\\\\\\\\\\\\\\\\\\\\\\000\\0\\por\\d\n=100  1\\$aAraújo, Antônio %d\n=245  10$a%s\n'%(n,n,t or '%s %d'%(T,n))
K=[mrk(i) for i in range(1,11)]
def uni(n,cs='50  ',enc=None):
    r=M.Rec('00000nam0 2200000   4500'); f=enc or (lambda s:s.encode()); r.c('001','UNI%04d'%n)
    r.fields.append(('100',b'  \x1fa'+('20260101d2020    m  y0pory%s    ba'%cs).encode())); r.fields.append(('200',b'1 \x1fa'+f('%s %d'%(T,n)))); r.fields.append(('700',b' 1\x1fa'+f('Araújo')+b'\x1fb'+f('Antônio %d'%n))); return r.bytes()
ISO={'\u0303':b'\xc4','\u0301':b'\xc2','\u0300':b'\xc1','\u0302':b'\xc3','\u0327':b'\xd0'}
def iso5426(s):
    out=b''; d=U.normalize('NFD',s); i=0
    while i<len(d):
        j=i+1; m=b''
        while j<len(d) and U.combining(d[j]): m+=ISO[d[j]]; j+=1
        out+=m+d[i].encode('ascii'); i=j
    return out
C={
 'xml certo':ok.encode(),
 'xml com BOM no começo':b'\xef\xbb\xbf'+ok.encode(),
 'xml com prefixo marc:':doc([x(i,p='marc:') for i in range(1,11)],ns=' xmlns:marc="%s"'%NS,p='marc:').encode(),
 'xml sem o endereço do padrão (namespace)':doc(R,ns='').encode(),
 'xml em Latin-1, declarado':doc(R,enc='ISO-8859-1').encode('latin-1'),
 'xml em Latin-1, dizendo UTF-8':ok.encode('latin-1'),
 'xml com acentos separados':U.normalize('NFD',ok).encode(),
 'xml cortado no último':ok.encode()[:-420],
 'xml com & solto no 5o':doc(R[:4]+[x(5,'Livro & praça 5')]+R[5:]).encode(),
 'xml, 5o sem leader':doc(R[:4]+[x(5,ldr=False)]+R[5:]).encode(),
 'xml, 5o sem indicadores':doc(R[:4]+[x(5,ind=False)]+R[5:]).encode(),
 'xml, 5o sem 245':doc(R[:4]+[x(5,t245=False)]+R[5:]).encode(),
 'xml com nota de 12.000 letras':doc(R[:4]+[x(5,extra='<datafield tag="520" ind1=" " ind2=" "><subfield code="a">%s</subfield></datafield>'%('palavra '*1500))]+R[5:]).encode(),
 'xml que tenta ler arquivo do servidor':doc([x(1,'&x;')],pre='<!DOCTYPE c [<!ENTITY x SYSTEM "file:///etc/hostname">]>\n').encode(),
 'xml bomba de repetição':doc([x(1,'&d;')],pre='<!DOCTYPE c [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;"><!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;"><!ENTITY d "&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;">]>\n').encode(),
 'xml dentro de resposta OAI-PMH':('<?xml version="1.0"?><OAI-PMH xmlns="http://www.openarchives.org/OAI/2.0/"><ListRecords><record><metadata>'+x(1).replace('<record>','<record xmlns="%s">'%NS)+'</metadata></record></ListRecords></OAI-PMH>').encode(),
 'mrk certo':'\n'.join(K).encode(),
 'mrk do Windows (CRLF)':'\n'.join(K).replace('\n','\r\n').encode(),
 'mrk em Latin-1':'\n'.join(K).encode('latin-1'),
 'mrk, 5o sem LDR':'\n'.join(K[:4]+[mrk(5,ldr=False)]+K[5:]).encode(),
 'mrk, 5o com código desconhecido':'\n'.join(K[:4]+[mrk(5,t='Livro {inexistente} 5')]+K[5:]).encode(),
 'unimarc em UTF-8':b''.join(uni(i) for i in range(1,11)),
 'unimarc em ISO 5426':b''.join(uni(i,'0103',iso5426) for i in range(1,11)),
 'unimarc em Latin-1, sem dizer':b''.join(uni(i,'    ',lambda s:s.encode('latin-1')) for i in range(1,11)),
}
def short(o): return re.sub(r'\s+',' ',o).strip()
def one(k):
    n=re.sub(r'\W+','_',U.normalize('NFD',k).encode('ascii','ignore').decode()); D=B+'/'+n; clone(B+'/base',D); f='/home/user/audit/data/xml/'+n; open(f,'wb').write(C[k])
    r=run('import','stage','--data-dir',D,'--operator','1',f); m=re.search(r'\b([0-9a-f]{32})\b',r.stdout+r.stderr)
    if not m: return k,'não aceita o arquivo: '+short(r.stdout+r.stderr)[:260]
    p=run('import','preview','--data-dir',D,'--operator','1',m.group(1)); o=short(p.stdout+p.stderr)
    if p.returncode: return k,'prévia recusa: '+o[:300]
    rev=re.search(r'"revision"\s*:\s*(\d+)',p.stdout); r=run('import','confirm','--data-dir',D,'--operator','1',m.group(1),rev.group(1) if rev else '1')
    t=[a for a,in q(D,'select title from instances order by id')]; a=[h for h,in q(D,'select heading from agents order by id')]
    form='' if not t else ('junto' if U.normalize('NFC',t[0])==t[0] else 'SEPARADO')
    return k,'entraram %d | 1o: %s | autor: %s | acentos %s%s'%(len(t),(t or ['-'])[0][:50],(a or ['-'])[0][:30],form,'' if r.returncode==0 else ' | confirmar: '+short(r.stdout+r.stderr)[:260])
if __name__=='__main__':
    shutil.rmtree(B,ignore_errors=True); make(B+'/base')
    from concurrent.futures import ThreadPoolExecutor
    with ThreadPoolExecutor(3) as ex:
        for k,o in ex.map(one,C): print('%-42s %s'%(k,o))
````

</details>

<details><summary><code>exp_kill_web_import.py</code>: I-8, corte com a importação feita pela tela</summary>

````python
"""I-8 again, now by the screen: the server is killed while a web import is being confirmed. What do the screens offer afterwards?"""
from exp_stop_busy import *
def main():
    D=base(); r=run('import','stage','--data-dir',D,'--operator','1','/home/user/audit/data/bulk3k.mrc'); bid=re.search(r'\b([0-9a-f]{32})\b',r.stdout+r.stderr).group(1)
    s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin'); page=c.soup('/equipe/acervo/importar/'+bid); g=[f for f in page.select('main form') if (f.get('action') or '').endswith('/prever')][0]
    page=BeautifulSoup(c.post(g.get('action'),{i.get('name'):i.get('value','') for i in g.select('input') if i.get('name')},timeout=200).text,'lxml'); f=[f for f in page.select('main form') if (f.get('action') or '').endswith('/confirmar')][0]; d={i.get('name'):i.get('value','') for i in f.select('input,button') if i.get('name')}
    def go():
        try: c.post(f.get('action'),d,follow=False,timeout=200)
        except Exception: pass
    th=threading.Thread(target=go); th.start(); time.sleep(1.3); s.kill(); th.join(); print('derrubado; no banco:',n(D))
    s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin'); time.sleep(1); t=lambda p: re.sub(r'\s+',' ',(p.select_one('main') or p).get_text(' ',strip=True))
    l=c.soup('/equipe/acervo/importar'); print('lista de lotes:',t(l)[:700]); p=c.soup('/equipe/acervo/importar/'+bid); print('página do lote:',t(p)[:600]); print('  formulários:',[(x.get('action').split('/')[-1],[b.get_text(' ',strip=True) for b in x.select('button')]) for x in p.select('main form')])
    r=c.get('/equipe/acervo/importar/'+bid+'/previa'); print('prévia:',r.status_code,t(BeautifulSoup(r.text,'lxml'))[:500]); print('no banco depois de ligar:',n(D)); s.term()
main()
````

</details>

<details><summary><code>exp_kill_web_import2.py</code>: I-8, o que se consegue fazer depois</summary>

````python
"""I-8, second half: after the interrupted web import, does the list of imports tell the truth, can it be undone, and does importing the same file again repeat books?"""
from exp_stop_busy import *
D=B; t=lambda p: re.sub(r'\s+',' ',(p.select_one('main') or p).get_text(' ',strip=True))
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin'); p=c.soup('/equipe/acervo/importacoes'); print('importações:',t(p)[:600]); L=[a['href'] for a in p.select('main a[href*="/equipe/acervo/importacoes/"]')]; print(L)
x=c.soup(L[0]); print('a última:',t(x)[:900]); print('  formulários:',[(y.get('action'),[b.get_text(' ',strip=True) for b in y.select('button')]) for y in x.select('main form')])
s.term(); print('no banco:',n(D),'| títulos repetidos',q(D,'select count(*) from (select title from instances group by title having count(*)>1)')[0][0])
r=run('import','stage','--data-dir',D,'--operator','1','/home/user/audit/data/bulk3k.mrc'); bid=re.search(r'\b([0-9a-f]{32})\b',r.stdout+r.stderr).group(1); r=run('import','preview','--data-dir',D,'--operator','1',bid); print('prévia do mesmo arquivo:',(r.stdout+r.stderr).strip()[:700])
rev=re.search(r'"revision"\s*:\s*(\d+)',r.stdout); r=run('import','confirm','--data-dir',D,'--operator','1',bid,rev.group(1) if rev else '1'); print('confirmar o mesmo arquivo:',r.returncode,(r.stdout+r.stderr).strip()[-300:]); print('no banco:',n(D),'| títulos repetidos',q(D,'select count(*) from (select title from instances group by title having count(*)>1)')[0][0])
````

</details>

## Parte 3: multas, aquisições e relatórios

<details><summary><code>exp_money.py</code>: operações sorteadas nas contas, contra um cálculo próprio</summary>

````python
"""Random entries on patron accounts through the forms, against a model written from docs/specs/circulation/account.md."""
from desk import *
import random, secrets, concurrent.futures as cf
SEED=int(sys.argv[1]); PATRONS=int(sys.argv[2]) if len(sys.argv)>2 else 16; OPS=int(sys.argv[3]) if len(sys.argv)>3 else 60
D='/home/user/audit/lib/din%d'%SEED
LETGO={'WRITEOFF','FORGIVEN','DISCOUNT','CANCELLATION'}
KIND={'pay':'PAYMENT','writeoff':'WRITEOFF','replacement':'REPLACEMENT','compensation':'COMPENSATION'}
def typed(r,v):
    w,c=divmod(v,100); out=[f'{w},{c:02d}',f'{w}.{c:02d}']
    if c==0: out+=[str(w)]
    if c%10==0: out+=[f'{w},{c//10}']
    if w>=1000: out+=[f'{w:,}'.replace(',','.')+f',{c:02d}',f'{w:,}.{c:02d}',f'{w:,}'.replace(',',' ')+f',{c:02d}']
    return r.choice(out)
class Acc:
    def __init__(s): s.L=[]
    def D(s): return [l for l in s.L if l['k']=='D']
    def C(s): return [l for l in s.L if l['k']=='C']
    def owed(s): return sum(l['o'] for l in s.D())
    def new(s,k,t,a,about=None):
        l=dict(k=k,t=t,a=a,o=a,st='',ap={},about=about,link=None); s.L.append(l); return l
    def ix(s,l): return next(i for i,x in enumerate(s.L) if x is l)
    def apply(s,c,ds):
        for d in ds:
            x=min(-c['o'],d['o'])
            if x>0: c['o']+=x; d['o']-=x; i=s.ix(d); c['ap'][i]=c['ap'].get(i,0)+x
    def refundable(s,d):
        i=s.ix(d); given=ref=disc=0
        for c in s.C():
            if c['st']=='VOID': continue
            if c['t'] not in LETGO and not (c['t']=='REFUND' and c['about']==i): given+=c['ap'].get(i,0)
            if c['about']==i and c['t']=='REFUND': ref+=-c['a']
            if c['about']==i and c['t']=='DISCOUNT': disc+=-c['a']
        return max(0,min(given-ref,d['a']-disc-ref))
    def reduced(s,d): return sum(-c['a'] for c in s.C() if c['st']!='VOID' and c['about']==s.ix(d))
    # each operation returns True when it must be accepted
    def charge(s,x):
        if x<=0: return False
        s.new('D','MANUAL',x); return True
    def credit(s,x):
        if x<=0: return False
        s.new('C','CREDIT',-x); return True
    def pay(s,kind,x,sel):
        ds=[s.L[i] for i in sorted(set(sel))]
        if any(d['k']!='D' or d['o']<=0 for d in ds): return False
        pool=ds or [d for d in s.D() if d['o']>0]
        if x<=0 or x>sum(d['o'] for d in pool): return False
        c=s.new('C',KIND[kind],-x); s.apply(c,pool); s.apply(c,s.D()); return True
    def use(s):
        cs=[c for c in s.C() if c['o']<0]
        if not cs or s.owed()<=0: return False
        for c in cs: s.apply(c,s.D())
        return True
    def discount(s,i,x):
        d=s.L[i]
        if d['k']!='D' or d['t'] in('PAYOUT','VOID') or x<=0 or x>min(d['o'],d['a']-s.reduced(d)): return False
        c=s.new('C','DISCOUNT',-x,i); s.apply(c,[d]); return True
    def refund(s,i,x,to):
        d=s.L[i]
        if d['k']!='D' or d['t'] in('PAYOUT','VOID') or x<=0 or x>s.refundable(d): return False
        c=s.new('C','REFUND',-x,i)
        if to=='patron': p=s.new('D','PAYOUT',x); s.apply(c,[p]); c['link']=s.ix(p)
        elif d['o']>=x: s.apply(c,[d])
        return True
    def void(s,i,unpaid):
        c=s.L[i]
        if c['k']!='C' or c['st']=='VOID': return False
        if unpaid:
            p=c['link'] is not None and s.L[c['link']]
            if not p or p['o']!=0 or p['st']=='VOID': return None if p else False
            # what paid the payout again (after nothing) is not modelled: only untouched payouts reach here
            c['st']='VOID'; p['st']='VOID'; c['o']=p['o']=0; c['ap']={}; return True
        for j,x in c['ap'].items(): s.L[j]['o']+=x
        c['ap']={}; c['st']='VOID'; c['o']=0; v=s.new('D','VOID',-c['a']); v['o']=0; return True
def rows(P):
    c=db(D)
    try:
        L=[dict(r) for r in c.execute('select id,debit_type,credit_type,status,amount,outstanding from account_lines where patron_id=? order by id',(P,))]
        O=[dict(r) for r in c.execute('select o.* from account_offsets o where coalesce(o.debit_id,o.credit_id) in (select id from account_lines where patron_id=?)',(P,))]
        return L,O
    finally: c.close()
def check(P,m):
    L,O=rows(P); e=[]
    if len(L)!=len(m.L): return ['linhas %d, esperadas %d'%(len(L),len(m.L))],L
    for l,x in zip(L,m.L):
        a=(l['debit_type'] or l['credit_type'],l['amount'],l['outstanding'],'VOID' if l['status']=='VOID' else ''); b=(x['t'],x['a'],x['o'],x['st'])
        if a!=b: e.append('linha %d: sistema %s modelo %s'%(l['id'],a,b))
        if l['debit_type'] and not 0<=l['outstanding']<=l['amount']: e.append('saldo fora da faixa %s'%l)
        if l['credit_type'] and not l['amount']<=l['outstanding']<=0: e.append('crédito fora da faixa %s'%l)
    if sum(l['amount'] for l in L)!=sum(l['outstanding'] for l in L): e.append('soma dos valores difere da soma dos saldos')
    for l in L:
        if l['debit_type']:
            t=sum(o['amount'] for o in O if o['debit_id']==l['id'])
            if t!=l['outstanding'] and l['status']!='VOID': e.append('movimentos da linha %d somam %d, saldo %d'%(l['id'],t,l['outstanding']))
    return e,L
def money_of(t): return [int(x.replace('.','').replace(',','')) for x in re.findall(r'\d[\d.]*,\d\d',t)]
def notice(r):
    so=BeautifulSoup(r.text,'lxml'); return ' | '.join(re.sub(r'\s+',' ',n.get_text(' ',strip=True)) for n in so.select('.notice,[role=status],[role=alert]'))
def one(P):
    r=random.Random(SEED*1000+P); c=cf_client(); m=Acc(); bad=[]; n=dict(ok=0,refused=0,double=0); base='/equipe/leitores/%d/conta'%P; kinds={}
    ids=lambda: [l['id'] for l in rows(P)[0]]
    for step in range(OPS):
        I=ids(); owe=[i for i,l in enumerate(m.L) if l['k']=='D' and l['o']>0]; deb=[i for i,l in enumerate(m.L) if l['k']=='D']; cre=[i for i,l in enumerate(m.L) if l['k']=='C']
        op=r.choices(['charge','credit','pay','writeoff','replacement','compensation','use','discount','refund','void','unpaid'],[22,6,22,6,3,3,7,8,14,12,5])[0]
        send=secrets.token_hex(32); note='motivo %d'%step; import copy; before=copy.deepcopy(m)
        amt=lambda top: r.choice([1,top,top,top+1,max(1,top//2),max(1,top//3),r.randint(1,max(1,top)),0])
        if op=='charge': x=r.choice([1,50,199,250,1000,1234,99999,123456,r.randint(1,5000)]); url,d=base+'/debito',dict(send=send,desk=1,amount=typed(r,x),reason=note,barcode=''); want=m.charge(x)
        elif op=='credit': x=r.choice([1,250,1000,r.randint(1,3000)]); url,d=base+'/credito',dict(send=send,desk=1,amount=typed(r,x),reason=note,barcode=''); want=m.credit(x)
        elif op in KIND:
            sel=[] if r.random()<.45 or not deb else r.sample(owe if owe and r.random()<.9 else deb,r.randint(1,min(3,len(owe) if owe and r.random()<.9 else 1)))
            sel=[i for i in sel if i in deb]
            top=sum(m.L[i]['o'] for i in (sel or owe)); x=amt(top); url=base; d=[('op',op),('send',send),('desk','1'),('amount',typed(r,x))]+[('line',str(I[i])) for i in sel]; want=m.pay(op,x,sel)
        elif op=='use': url,d=base,dict(op='credits',desk=1); want=m.use(); x=None
        elif op=='discount':
            if not deb: continue
            i=r.choice(owe or deb); x=amt(m.L[i]['o']); url,d=base+'/%d/desconto'%I[i],dict(send=send,desk=1,amount=typed(r,x),reason=note); want=m.discount(i,x)
        elif op=='refund':
            if not deb: continue
            paid=[i for i in deb if m.L[i]['t'] not in('PAYOUT','VOID') and m.refundable(m.L[i])>0]; i=r.choice(paid if paid and r.random()<.93 else deb); x=amt(m.refundable(m.L[i]) if m.L[i]['t'] not in('PAYOUT','VOID') else 100); to=r.choice(['patron','credit'])
            url,d=base+'/%d/reembolso'%I[i],dict(send=send,desk=1,amount=typed(r,x),reason=note,to=to); want=m.refund(i,x,to)
        else:
            if not cre: continue
            un=op=='unpaid'; pool=[i for i in cre if m.L[i]['link'] is not None and m.L[i]['st']!='VOID'] if un else cre
            if not pool: continue
            i=r.choice(pool); want=m.void(i,un); x=None
            if want is None: m.__dict__=before.__dict__; continue
            url,d=base,{('void-unpaid' if un else 'void'):I[i],'desk':1,'note':note}
        double=want and op not in('use','void','unpaid') and r.random()<.12
        if double:
            n['double']+=1
            with cf.ThreadPoolExecutor(2) as ex: rs=[f.result() for f in [ex.submit(c.post,url,d,follow=True) for _ in range(2)]]
            res=rs[0]
        else: res=c.post(url,d,follow=True)
        kinds[op]=kinds.get(op,0)+1; n['ok' if want else 'refused']+=1
        if not want: m.__dict__=before.__dict__
        e,L=check(P,m)
        if res.status_code>=500: e.append('HTTP %d'%res.status_code)
        if want and not double and x is not None and op in('pay','writeoff','replacement','compensation','discount','refund'):
            t=notice(res); got=money_of(t)
            if m.owed() not in got and m.owed()!=0: e.append('aviso não diz o que falta (%d): %s'%(m.owed(),t[:200]))
        if e: bad.append((P,step,op,x,want,res.status_code,e[:4],str(d)[:200],notice(res)[:200])); break
    # what the desk and the patron's page show
    L,_=rows(P); so=c.soup('/equipe/leitores/%d?secao=conta'%P); shown=[]
    for tr in so.select('table.account-lines tbody tr'):
        v=[td.get_text(strip=True) for td in tr.select('td.account-money')]; shown.append(tuple(v))
    fm=lambda v: ('-' if v<0 else '')+f'{abs(v)//100:,}'.replace(',','.')+f',{abs(v)%100:02d}'
    want=[(fm(l['amount']),fm(l['outstanding'])) for l in sorted(L,key=lambda l:-l['id'])]
    norm=lambda s:s.replace('\u2212','-').replace('−','-').replace('.','')
    got=[tuple(norm(x) for x in v) for v in shown]
    if got!=[tuple(x.replace('.','') for x in w) for w in want]: bad.append((P,'tela',len(got),len(want),[(a,b) for a,b in zip(got,want) if a!=b][:5]))
    return P,n,kinds,bad
import threading; _l=threading.local()
def cf_client():
    if not hasattr(_l,'c'): _l.c=Client(S.base,'admin')
    return _l.c
if __name__=='__main__':
    clone('/home/user/audit/lib/dinheiro',D); 
    k=sqlite3.connect(D+'/elzevir.db'); k.execute('PRAGMA foreign_keys=ON')
    with k: k.execute('delete from account_offsets'); k.execute('delete from account_lines')
    k.close()
    S=Server(D,cfg=D+'.toml'); t=time.time()
    try:
        with cf.ThreadPoolExecutor(4) as ex: R=list(ex.map(one,range(1,PATRONS+1)))
    finally: print('desligou',S.term())
    tot={}; kk={}
    for P,n,kinds,bad in R:
        for a,b in n.items(): tot[a]=tot.get(a,0)+b
        for a,b in kinds.items(): kk[a]=kk.get(a,0)+b
        for x in bad: print('DIFERENÇA',x)
    print('semente',SEED,tot,kk,'%.0fs'%(time.time()-t)); shutil.rmtree(D,ignore_errors=True)
````

</details>

<details><summary><code>exp_money2.py</code>: N-5 e N-7, casos montados à mão</summary>

````python
"""Cases the random test pointed at, in the words of the desk."""
from desk import *
import secrets
D='/home/user/audit/lib/din_casos'
clone('/home/user/audit/lib/dinheiro',D)
k=sqlite3.connect(D+'/elzevir.db')
with k: k.execute('delete from account_offsets'); k.execute('delete from account_lines')
k.close()
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin'); N=[0]
def notice(r):
    so=BeautifulSoup(r.text,'lxml'); return ' | '.join(x for x in (re.sub(r'\s+',' ',n.get_text(' ',strip=True)) for n in so.select('.notice,[role=status],[role=alert]')) if x)
def go(P,url,d,what):
    d=dict(d); d.setdefault('desk',1)
    if 'send' not in d: d['send']=secrets.token_hex(32)
    if d.get('op')=='credits' or 'void' in d or 'void-unpaid' in d: d.pop('send')
    r=c.post('/equipe/leitores/%d/conta%s'%(P,url),d); print('  %-52s %s  %s'%(what,r.status_code,notice(r)[:230])); return r
def lines(P):
    for r in q(D,"select id,coalesce(debit_type,credit_type),coalesce(status,''),amount,outstanding from account_lines where patron_id=? order by id",P): print('     ',r)
def L(P,t): return q(D,"select max(id) from account_lines where patron_id=? and coalesce(debit_type,credit_type)=?",P,t)[0][0]
try:
    print('1. pagamento reembolsado como crédito e depois estornado')
    P=1; go(P,'/debito',dict(amount='10',reason='Multa'),'cobrança de 10'); go(P,'',dict(op='pay',amount='10'),'pagamento de 10'); go(P,'/%d/reembolso'%L(P,'MANUAL'),dict(amount='10',reason='digitado errado',to='credit'),'reembolso como crédito'); go(P,'',dict(void=L(P,'PAYMENT'),note='digitado errado'),'estorno do pagamento'); go(P,'',dict(op='credits'),'usar créditos'); lines(P)
    print('2. pagamento reembolsado em dinheiro e depois estornado')
    P=2; go(P,'/debito',dict(amount='10',reason='Multa'),'cobrança de 10'); go(P,'',dict(op='pay',amount='10'),'pagamento de 10'); go(P,'/%d/reembolso'%L(P,'MANUAL'),dict(amount='10',reason='devolvido',to='patron'),'reembolso em dinheiro'); go(P,'',dict(void=L(P,'PAYMENT'),note='erro'),'estorno do pagamento'); go(P,'/%d/desconto'%L(P,'MANUAL'),dict(amount='5',reason='perdão'),'desconto de 5 na cobrança que voltou a dever'); go(P,'',dict(op='writeoff',amount='5'),'perdão de 5'); go(P,'',dict(op='pay',amount='5'),'pagamento de 5'); go(P,'/%d/reembolso'%L(P,'MANUAL'),dict(amount='5',reason='devolvido',to='patron'),'reembolso dos 5 pagos agora'); lines(P)
    print('3. mais de 200 linhas marcadas')
    P=3
    k=sqlite3.connect(D+'/elzevir.db',timeout=20)
    with k:
        for i in range(205):
            x=k.execute("insert into account_lines (patron_id,debit_type,amount,outstanding,branch_id,created_at,updated_at,note) values (3,'MANUAL',100,100,1,'2026-12-01T10:00:00-03:00[America/Sao_Paulo]','2026-12-01T10:00:00-03:00[America/Sao_Paulo]','n')").lastrowid
            k.execute("insert into account_offsets (debit_id,kind,amount,created_at) values (?,'CREATE',100,'2026-12-01T10:00:00-03:00[America/Sao_Paulo]')",(x,))
    k.close()
    ids=[r[0] for r in q(D,'select id from account_lines where patron_id=3')]
    for n in (200,201):
        r=c.post('/equipe/leitores/3/conta',[('op','pay'),('send',secrets.token_hex(32)),('desk','1'),('amount','1')]+[('line',str(i)) for i in ids[:n]]); print('  ',n,'linhas:',r.status_code,(notice(r) or r.text)[:200])
    so=c.soup('/equipe/leitores/3?secao=conta'); print('   linhas na tela:',len(so.select('table.account-lines tbody tr')),'caixas:',len(so.select('table.account-lines input[type=checkbox]')))
    print('4. valores digitados')
    for v in ['10','10,5','10.50','1.234,56','1,234.56','1 234,56','R$ 10','10,555','-5','0','0,00','1e3','١٠','9999999999999','12.345','12,345','']:
        r=go(4,'/debito',dict(amount=v,reason='x'),'valor %r'%v)
    lines(4)
finally: s.term()
````

</details>

<details><summary><code>exp_fines.py</code>: multas dia a dia com o relógio adiantado</summary>

````python
"""Overdue fines day by day, with the clock of the server moved forward, against my own reading of fines.md and account.md."""
from desk import *
import random, secrets, datetime as dt
SEED=int(sys.argv[1]); DAYS=int(sys.argv[2]) if len(sys.argv)>2 else 14
LIB='/home/user/audit/venv/lib/python3.13/site-packages/libfaketime/vendor/libfaketime/src/libfaketime.so.1'
D='/home/user/audit/lib/multa%d'%SEED; r=random.Random(SEED); Z='-03:00[America/Sao_Paulo]'
clone('/home/user/audit/lib/dinheiro',D)
T0=dt.datetime(2027,3,1,10,0)
def f2(x): return '%d.%02d'%divmod(x,100)
k=sqlite3.connect(D+'/elzevir.db'); P={}; loans={}
with k:
    for t in('account_offsets','account_lines','loans','circulation_rules'): k.execute('delete from '+t)
    k.execute("insert into circulation_rules (kind,value) values ('issuelength','14'),('lengthunit','days'),('maxissueqty','500')")
    have=[x[0] for x in k.execute('select id from circulation_policies')]
    for i in range(12):
        n=k.execute("insert into circulation_policies (name) values (?)",('Regra %d'%i,)).lastrowid
        R=dict(unit='hours' if i in(5,11) else 'days',fine=r.choice([50,100,33,199,1]),period=r.choice([1,1,1,2,3,7]),start=r.choice([0,0,1]),grace=r.choice([0,0,1,2,3]),cap=r.choice([None,None,0,300,1000]),price=r.choice([0,0,1])); P[n]=R
        for a,b in [('lengthunit',R['unit']),('fine',f2(R['fine'])),('chargeperiod',R['period']),('chargeperiod_charge_at',R['start']),('firstremind',R['grace']),('cap_fine_to_replacement_price',R['price'])]+([('overduefinescap',f2(R['cap']))] if R['cap'] is not None else []):
            k.execute('insert into circulation_rules (policy_id,kind,value) values (?,?,?)',(n,a,str(b)))
    k.execute("insert into calendar_weekly (branch_id,weekday,title) values (1,0,'Domingo')")
    CL={T0.date()+dt.timedelta(days=d) for d in r.sample(range(-40,DAYS),9)}
    for d in CL: k.execute("insert into calendar_dates (branch_id,day,open,title) values (1,?,0,'Fechado')",(d.isoformat(),))
    items=[x[0] for x in k.execute('select id from items order by id limit 84')]
    for n,i in enumerate(items):
        pol=list(P)[n%12]; price=r.choice([None,450,1500,2990]); k.execute('update items set policy_id=?,home_branch=1,holding_branch=1,replacement_price=? where id=?',(pol,price,i)) if False else k.execute('update items set policy_id=?,home_branch=1,holding_branch=1,replacement_price_cents=? where id=?',(pol,price,i))
        due=T0+dt.timedelta(days=r.randint(-25,DAYS-3)); due=due.replace(hour=23,minute=59) if P[pol]['unit']=='days' else due.replace(hour=r.randint(8,20),minute=r.choice([0,17,30]))
        lid=k.execute("insert into loans (item_id,patron_id,branch_id,issued_at,due,on_site,auto_renew) values (?,?,1,?,?,0,0)",(i,1+n%40,'2027-01-05T10:00:00'+Z,due.isoformat()+Z)).lastrowid
        loans[lid]=dict(item=i,patron=1+n%40,due=due,pol=pol,out=None,amount=0,paid=0)
k.close()
PR="replacement_price_cents"
prices=dict(q(D,'select id,%s from items'%PR)); bar=dict(q(D,'select id,barcode from items'))
closed=lambda d: d.weekday()==6 or d in CL
def fine(L,now):
    R=P[L['pol']]; due=L['due']
    if now<=due: return 0
    days=[due.date()+dt.timedelta(days=i) for i in range((now.date()-due.date()).days+1)]; shut=sum(closed(d) for d in days)
    if R['unit']=='days': u=(now.date()-due.date()).days-shut
    else:
        s=int((now-due).total_seconds()); h=s//3600; u=h if h>0 else (1 if s%60 else 0); u-=24*shut
    if R['period']<=0 or u-R['grace']<=0: return 0
    n=(u+R['period']-1)//R['period'] if R['start'] else u//R['period']; a=n*R['fine']
    if R['cap']: a=min(a,R['cap'])
    if R['price'] and prices[L['item']] is not None: a=min(a,prices[L['item']])
    return a
bad=[]; seen=0; ret=0; pays=0
def look(tag,now):
    global seen
    got={x[0]:x[1:] for x in q(D,"select loan_id,amount,outstanding,status from account_lines where debit_type='OVERDUE'")}
    for l,L in loans.items():
        g=got.get(l); seen+=1; w=(L['amount'],L['amount']-L['paid'],'RETURNED' if L['out'] else 'UNRETURNED') if L['amount'] else None
        if (g if g else None)!=w and not (g and g[0]==0 and not w): bad.append((tag,l,'sistema',g,'modelo',w,P[L['pol']],L['due'].isoformat(),prices[L['item']]))
for day in range(DAYS):
    now=T0+dt.timedelta(days=day,hours=r.choice([0,0,3,7]))
    s=Server(D,cfg=D+'.toml',env={'LD_PRELOAD':LIB,'FAKETIME':'@'+now.strftime('%Y-%m-%d %H:%M:%S'),'TZ':'America/Sao_Paulo','FAKETIME_DONT_FAKE_MONOTONIC':'1'})
    try:
        t=time.time(); shut=closed(now.date())
        for L in loans.values():
            if not L['out'] and not shut:
                a=fine(L,now)
                if a>0: L['amount']=a if a>=L['paid'] or True else L['amount']
        while time.time()-t<6:
            if 'fines' in s.out().split('=== start')[-1] or shut: break
            time.sleep(.1)
        time.sleep(.5); look('dia %d %s'%(day,now),now)
        c=Client(s.base,'admin')
        # some pay a part while it grows
        for l,L in r.sample(list(loans.items()),5):
            owe=L['amount']-L['paid']
            if L['out'] or owe<=1: continue
            ln=q(D,"select id from account_lines where loan_id=? and debit_type='OVERDUE'",l)[0][0]; x=r.randint(1,owe); pays+=1
            q_=c.post('/equipe/leitores/%d/conta'%L['patron'],[('op','pay'),('send',secrets.token_hex(32)),('desk','1'),('amount','%d,%02d'%divmod(x,100)),('line',str(ln))]); L['paid']+=x
        # some are returned
        for l,L in r.sample(list(loans.items()),7):
            if L['out']: continue
            x=give_back(c,bar[L['item']],1); L['out']=now; ret+=1; a=fine(L,now); L['amount']=a if a>=L['paid'] else L['amount']
            if x.status_code>=400: bad.append(('devolução',l,x.status_code,text(x.text)[:200]))
        look('dia %d depois do balcão'%day,now)
        if bad: break
    finally: s.term()
print('semente',SEED,'comparações',seen,'devoluções',ret,'pagamentos',pays,'diferenças',len(bad)); [print(b) for b in bad[:12]]
print(PR,list(P.values())[:3]); shutil.rmtree(D,ignore_errors=True)
````

</details>

<details><summary><code>exp_block.py</code>: bloqueio e desbloqueio</summary>

````python
"""Blocks and unblocks by debt and by suspension, day by day."""
from desk import *
import secrets, datetime as dt
LIB='/home/user/audit/venv/lib/python3.13/site-packages/libfaketime/vendor/libfaketime/src/libfaketime.so.1'
D='/home/user/audit/lib/bloq'; clone('/home/user/audit/lib/dinheiro',D); Z='-03:00[America/Sao_Paulo]'
k=sqlite3.connect(D+'/elzevir.db')
with k:
    for t in('account_offsets','account_lines','loans','circulation_rules'): k.execute('delete from '+t)
    k.execute("insert into circulation_rules (kind,value) values ('issuelength','14'),('lengthunit','days'),('maxissueqty','5'),('fine','1.00'),('chargeperiod','1'),('finedays','2')")
    it=[x[0] for x in k.execute('select id from items order by id limit 40')]; k.execute('update items set home_branch=1,holding_branch=1')
    k.execute("insert into loans (item_id,patron_id,branch_id,issued_at,due,on_site,auto_renew) values (?,5,1,?,?,0,0)",(it[30],'2027-02-01T10:00:00'+Z,'2027-02-26T23:59:00'+Z))
k.close()
B=dict(q(D,'select id,barcode from items')); b=[B[i] for i in it]
def notice(t):
    so=BeautifulSoup(t,'lxml'); return ' | '.join(x for x in (re.sub(r'\s+',' ',n.get_text(' ',strip=True)) for n in so.select('main .notice, main [role=status], main [role=alert], main .refusal, main .checkout-questions, main form[action$=circulacao] .question, main .confirm-loan')) if x)
class Day:
    def __init__(self,when):
        self.s=Server(D,cfg=D+'.toml',env={'LD_PRELOAD':LIB,'FAKETIME':'@'+when,'TZ':'America/Sao_Paulo','FAKETIME_DONT_FAKE_MONOTONIC':'1'}); self.c=Client(self.s.base,'admin'); print('==',when)
    def __enter__(self): return self
    def __exit__(self,*a): self.s.term()
    def lend(self,p,code,**kw):
        n=q(D,'select count(*) from loans where patron_id=?',p)[0][0]; r=lend(self.c,p,code,1,**kw); open('/home/user/audit/out/lend_%d_%s.html'%(p,time.time()),'w').write(r.text) if r.status_code==422 else None; m=q(D,'select count(*) from loans where patron_id=?',p)[0][0]
        print('   empréstimo ao leitor %d: %s (HTTP %s) %s'%(p,'FEITO' if m>n else 'não feito',r.status_code,notice(r.text)[:330] if m==n else '')); return r
    def charge(self,p,v): r=self.c.post('/equipe/leitores/%d/conta/debito'%p,{'send':secrets.token_hex(32),'desk':1,'amount':v,'reason':'x'}); print('   ',notice(r.text)[:120])
    def pay(self,p,v,op='pay'): r=self.c.post('/equipe/leitores/%d/conta'%p,{'op':op,'send':secrets.token_hex(32),'desk':1,'amount':v}); print('   ',notice(r.text)[:120])
with Day('2027-03-01 10:00:00') as d:
    d.lend(1,b[0]); d.charge(1,'5,00'); d.lend(1,b[1]); d.charge(1,'0,01'); d.lend(1,b[1]); d.pay(1,'0,01'); d.lend(1,b[1]); d.pay(1,'5,00'); d.lend(1,b[1])
    d.charge(2,'20'); d.lend(2,b[2]); d.pay(2,'20','writeoff'); d.lend(2,b[2])
    print('  devolução com 3 dias de atraso e suspensão de 2 dias por dia'); r=give_back(d.c,b[30],1); print('   ',notice(r.text)[:400])
    print('   ',q(D,'select patron_id,kind,expires,reason from patron_restrictions') if q(D,"select 1 from sqlite_master where name='patron_restrictions'") else [x[0] for x in q(D,"select name from sqlite_master where type='table' and name like '%restr%'")])
    d.pay(5,'3'); d.lend(5,b[3])
for when in ('2027-03-06 10:00:00','2027-03-07 10:00:00','2027-03-08 10:00:00'):
    with Day(when) as d: d.lend(5,b[3])
````

</details>

<details><summary><code>exp_lost.py</code>: N-1, livro perdido</summary>

````python
"""A book typed by hand with its price, lent and lost: what the patron is charged and what the desk is told."""
from desk import *
D='/home/user/audit/lib/perdido'; clone('/home/user/audit/lib/dinheiro',D)
k=sqlite3.connect(D+'/elzevir.db')
with k:
    for t in('account_offsets','account_lines','loans'): k.execute('delete from '+t)
k.close()
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
def notice(t):
    so=BeautifulSoup(t,'lxml'); return ' | '.join(x for x in (re.sub(r'\s+',' ',n.get_text(' ',strip=True)) for n in so.select('main .notice, main [role=status], main [role=alert]')) if x)
try:
    inst=q(D,'select id from instances order by id limit 1')[0][0]
    g=c.get('/equipe/acervo/instancia/%d/exemplares'%inst,headers={'Accept':'text/html'}); so=BeautifulSoup(g.text,'lxml'); v=int(so.select_one('elz-item-grid')['data-version'])
    print('colunas da grade:',[re.sub(r'\s+',' ',x.get_text(' ',strip=True)) for x in so.select('elz-item-grid th')])
    rows=[]
    for i,(b,p) in enumerate([('MANUAL1','45,00'),('MANUAL2','')]): rows.append(dict(id=None,barcode=b,inventory_number='',call_number='869 X',home_branch='1',holding_branch='1',location='',collection='',policy='1',copy_number='',price=p))
    r=c.s.post(c.url('/equipe/acervo/instancia/%d/exemplares'%inst),json={'version':v,'rows':rows},headers={'x-elzevir-csrf':c.csrf}); print(r.status_code,r.text[:300])
    print(q(D,"select id,barcode,price_cents,replacement_price_cents from items where barcode like 'MANUAL%'"))
    for p,b in ((1,'MANUAL1'),(2,'MANUAL2')):
        print('empréstimo',b,lend(c,p,b,1).status_code)
        r=c.get('/equipe/circulacao/exemplar?codigo='+b); so=BeautifulSoup(r.text,'lxml'); print('  tela do exemplar diz algo de preço?', [x for x in re.findall(r'[^.|]{0,40}[Pp]re[çc]o[^.|]{0,40}',text(r.text))][:3])
        r=c.post('/equipe/circulacao/exemplar',{'codigo':b,'kind':'lost','from':0,'to':1}); print('  perdido:',r.status_code,notice(r.text)); print('  conta do leitor:',q(D,'select debit_type,amount,outstanding from account_lines where patron_id=?',p),'empréstimos abertos:',q(D,'select count(*) from loans where patron_id=?',p))
finally: s.term()
````

</details>

<details><summary><code>exp_lost2.py</code>: N-1, com preço padrão</summary>

````python
"""The way round: a default replacement price in the policy."""
exec(open('/home/user/audit/py/exp_lost.py').read().split("try:")[0])
try:
    r=c.get('/equipe/admin/regras?branch=0&category=0&policy=1'); so=BeautifulSoup(r.text,'lxml')
    for f in so.select('main form[action*=perda]'): print('  form',f.get('action'),[(i.get('name'),i.get('value')) for i in f.select('input,select,textarea')])
    r=c.post('/equipe/admin/regras/perda',{'branch':'0','category':'0','policy':'1','price':'45,00','note':''}); print('preço padrão:',r.status_code,notice(r.text))
    inst=q(D,'select id from instances order by id limit 1')[0][0]
    g=c.get('/equipe/acervo/instancia/%d/exemplares'%inst,headers={'Accept':'text/html'}); v=int(BeautifulSoup(g.text,'lxml').select_one('elz-item-grid')['data-version'])
    r=c.s.post(c.url('/equipe/acervo/instancia/%d/exemplares'%inst),json={'version':v,'rows':[dict(id=None,barcode='MANUAL3',inventory_number='',call_number='869 X',home_branch='1',holding_branch='1',location='',collection='',policy='1',copy_number='',price='30,00')]},headers={'x-elzevir-csrf':c.csrf}); print(r.status_code)
    print('empréstimo',lend(c,3,'MANUAL3',1).status_code); r=c.post('/equipe/circulacao/exemplar',{'codigo':'MANUAL3','kind':'lost','from':0,'to':1}); print('perdido:',r.status_code,notice(r.text)); print('conta:',q(D,'select debit_type,amount,outstanding from account_lines where patron_id=3'))
finally: s.term()
````

</details>

<details><summary><code>acqlib.py</code>: fornecedores, verbas e cestas fictícias</summary>

````python
"""Fictional vendors, budget, funds, baskets and one invoice, and helpers to use the acquisition forms."""
from desk import *
import secrets, concurrent.futures as cf
SQL="""
INSERT INTO vendors (id,name,active,notes) VALUES (1,'Livraria Fictícia',1,''),(2,'Distribuidora Ação',1,'');
INSERT INTO budgets (id,description,first_day,last_day,active,locked) VALUES (1,'Livros 2026','2026-01-01','2027-12-31',1,0);
INSERT INTO funds (id,budget_id,code,code_key,name,allocated,access) VALUES (1,1,'LIV','liv','Livros',1000000000,'anyone'),(2,1,'REF','ref','Referência',50000000,'anyone');
INSERT INTO baskets (id,vendor_id,name,creator_id,created_on,items_made) VALUES (1,1,'Cesta ordering',1,'2026-12-01','ordering'),(2,1,'Cesta receiving',1,'2026-12-01','receiving'),(3,1,'Cesta cataloguing',1,'2026-12-01','cataloguing');
INSERT INTO invoices (id,vendor_id,number,number_key) VALUES (1,1,'NF 9','nf 9');"""
def make(D):
    clone('/home/user/audit/lib/dinheiro',D); k=sqlite3.connect(D+'/elzevir.db'); k.executescript(SQL); k.commit(); k.close()
def notice(t):
    so=BeautifulSoup(t,'lxml'); return ' | '.join(x for x in (re.sub(r'\s+',' ',n.get_text(' ',strip=True)) for n in so.select('main .notice, main [role=status], main [role=alert], main .field-error, main .refusal')) if x)
def form(c,p,sel):
    r=c.get(p); so=BeautifulSoup(r.text,'lxml'); f=so.select_one(sel)
    if not f: return None,None,so
    d=[]
    for i in f.select('input,select,textarea'):
        n=i.get('name')
        if not n: continue
        if i.name=='select': o=i.select_one('option[selected]') or i.select_one('option'); d.append((n,o.get('value','') if o else ''))
        elif i.name=='textarea': d.append((n,i.get_text()))
        elif i.get('type') in('checkbox','radio'):
            if i.has_attr('checked'): d.append((n,i.get('value','on')))
        else: d.append((n,i.get('value','')))
    return f.get('action'),d,so
def put(d,**k):
    d=[(a,b) for a,b in d if a not in k]
    for a,v in k.items():
        for x in (v if isinstance(v,list) else [v]): d.append((a,x))
    return d
def rec(c,line,inv=1,**k):
    a,d,so=form(c,'/equipe/aquisicao/notas-fiscais/%d/receber/%d'%(inv,line),'main form[method=post]')
    return (a,put(d,**k)) if a else (None,None)
````

</details>

<details><summary><code>exp_acq.py</code>: pedido e recebimento</summary>

````python
"""Orders, partial receipts, Items and undo over the forms."""
from acq0 import *
import secrets, concurrent.futures as cf
def notice(t):
    so=BeautifulSoup(t,'lxml'); return ' | '.join(x for x in (re.sub(r'\s+',' ',n.get_text(' ',strip=True)) for n in so.select('main .notice, main [role=status], main [role=alert], main .field-error, main .refusal')) if x)
def form(c,p,sel):
    r=c.get(p); so=BeautifulSoup(r.text,'lxml'); f=so.select_one(sel)
    if not f: return None,None,so
    d=[]
    for i in f.select('input,select,textarea'):
        n=i.get('name')
        if not n: continue
        if i.name=='select': o=i.select_one('option[selected]') or i.select_one('option'); d.append((n,o.get('value','') if o else ''))
        elif i.name=='textarea': d.append((n,i.get_text()))
        elif i.get('type') in('checkbox','radio'):
            if i.has_attr('checked'): d.append((n,i.get('value','on')))
        else: d.append((n,i.get('value','')))
    return f.get('action'),d,so
def put(d,**k):
    d=[(a,b) for a,b in d if a not in k]; 
    for a,v in k.items():
        for x in (v if isinstance(v,list) else [v]): d.append((a,x))
    return d
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
def lines(): 
    for r in q(D,'select id,basket_id,instance_id,quantity,received,status,estimated,unit,replacement,fund_id from order_lines order by id'): print('     linha',r)
def items(i):
    for r in q(D,"select id,barcode,inventory_number,not_for_loan,price_cents,replacement_price_cents,acquired_on,home_branch from items where instance_id=? and id>120",i): print('     exemplar',r)
try:
    R=[r[0] for r in q(D,'select id from instances order by id limit 6')]
    for basket,rec,qty,price,extra in ((1,R[0],5,'40,00',dict(discount='10',item_branch='1',item_policy='1')),(2,R[1],3,'33,33',dict(tax_rate='5')),(3,R[2],2,'10,00',{})):
        a,d,so=form(c,'/equipe/aquisicao/cestas/%d/linhas/nova?registro=%d'%(basket,rec),'main form[method=post]')
        r=c.post(a,put(d,fund='1',quantity=str(qty),list_price=price,**extra)); print('linha nova',basket,r.status_code,r.url[-40:],notice(r.text)[:200])
    lines(); items(R[0])
    for b in (1,2,3):
        a,d,so=form(c,'/equipe/aquisicao/cestas/%d'%b,'main form[action$=fechar]'); r=c.post(a,d); print('fechar cesta',b,r.status_code,notice(r.text)[:200])
    r=c.get('/equipe/aquisicao/notas-fiscais/1/receber'); so=BeautifulSoup(r.text,'lxml'); print('receber:',r.status_code); hr=[a['href'] for a in so.select('main a[href*="/receber/"]')]; print(hr)
    for h in hr[:3]:
        r=c.get(h); print(h,r.status_code); forms(BeautifulSoup(r.text,'lxml'))
finally: s.term()
````

</details>

<details><summary><code>exp_acq2.py</code>: recebimento em partes</summary>

````python
src=open('/home/user/audit/py/exp_acq.py').read().split("s=Server(D")[0].replace("from acq0 import *","import types\nfrom desk import *\nD='/home/user/audit/lib/compra'")
exec(src)
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
def lines():
    for r in q(D,'select l.id,l.quantity,l.received,l.status,l.unit,l.fund_id,r.parent_id,r.received_on,r.invoice_id,l.row_version from order_lines l left join order_line_receipts r on r.line_id=l.id order by l.id'): print('     linha',r)
def items(i):
    for r in q(D,"select i.id,barcode,inventory_number,not_for_loan,price_cents,replacement_price_cents,acquired_on,home_branch,o.line_id from items i left join order_line_items o on o.item_id=i.id where instance_id=? and i.id>120",i): print('     exemplar',r)
def funds(tag):
    r=c.get('/equipe/aquisicao/orcamentos/1'); so=BeautifulSoup(r.text,'lxml'); print('  verba (%s):'%tag,[re.sub(r'\s+',' ',tr.get_text(' ',strip=True))[:200] for tr in so.select('main table tr')][:5])
def rec(line,**k):
    a,d,so=form(c,'/equipe/aquisicao/notas-fiscais/1/receber/%d'%line,'main form[method=post]')
    if not a: print('  sem formulário para a linha',line,text(str(so.select_one('main')))[:200]); return None,None
    return a,put(d,**k)
try:
    funds('antes')
    print('1. receber 2 de 5 (exemplares feitos no pedido), clicando duas vezes ao mesmo tempo')
    a,d=rec(1,exemplares='2',item=['121','122'])
    with cf.ThreadPoolExecutor(2) as ex: rs=[f.result() for f in [ex.submit(c.post,a,d) for _ in range(2)]]
    for r in rs: print('  ',r.status_code,notice(r.text)[:260])
    lines(); items(1); funds('depois de receber 2')
    print('2. receber 2 de 3 criando exemplares; código de barras já usado')
    a,d=rec(2,exemplares='2',item_branch='1',item_policy='1',item_barcode='RICO00001A'); r=c.post(a,d); print('  ',r.status_code,notice(r.text)[:300])
    a,d=rec(2,exemplares='2',item_branch='1',item_policy='1',item_barcode='NOVO0001'); r=c.post(a,d); print('  ',r.status_code,notice(r.text)[:300]); lines(); items(2)
    print('3. receber mais do que falta'); a,d=rec(2,exemplares='5',item_branch='1',item_policy='1'); r=c.post(a,d); print('  ',r.status_code,notice(r.text)[:300])
    print('4. quantidade marcada diferente dos exemplares'); a,d=rec(1,exemplares='2',item=['123']); r=c.post(a,d); print('  ',r.status_code,notice(r.text)[:300])
    print('5. receber sem criar exemplar'); a,d=rec(3,exemplares='1'); r=c.post(a,d); print('  ',r.status_code,notice(r.text)[:300]); lines(); funds('depois')
    r=c.get('/equipe/aquisicao/notas-fiscais/1'); print(text(r.text)[600:2600])
finally: s.term()
````

</details>

<details><summary><code>exp_acq3.py</code>: tombo e código repetidos</summary>

````python
src=open('/home/user/audit/py/exp_acq2.py').read().split("try:\n    funds('antes')")[0]; exec(src)
def undo(line):
    a,d,so=form(c,'/equipe/aquisicao/notas-fiscais/1/receber/%d/desfazer'%line,'main form[method=post]')
    if not a: r=c.get('/equipe/aquisicao/notas-fiscais/1/receber/%d/desfazer'%line); print('  sem formulário (%s): %s'%(r.status_code,text(str(BeautifulSoup(r.text,'lxml').select_one('main') or r.text))[:300])); return
    print('  pergunta:',re.sub(r'\s+',' ',so.select_one('main').get_text(' ',strip=True))[-420:]); r=c.post(a,d); print('  ->',r.status_code,notice(r.text)[:300])
def grid(inst,rows,v=None):
    if v is None:
        g=c.get('/equipe/acervo/instancia/%d/exemplares'%inst,headers={'Accept':'text/html'}); v=int(BeautifulSoup(g.text,'lxml').select_one('elz-item-grid')['data-version'])
    base=dict(id=None,barcode='',inventory_number='',call_number='869 X',home_branch='1',holding_branch='1',location='',collection='',policy='1',copy_number='',price='')
    r=c.s.post(c.url('/equipe/acervo/instancia/%d/exemplares'%inst),json={'version':v,'rows':[{**base,**x} for x in rows]},headers={'x-elzevir-csrf':c.csrf}); return r
try:
    print('1. desfazer o recebimento da linha 5 com um exemplar emprestado'); print('  empréstimo',lend(c,7,'NOVO0001',1).status_code); undo(5); lines(); items(2)
    print('  devolução',give_back(c,'NOVO0001',1).status_code); undo(5); lines(); items(2)
    print('2. desfazer o recebimento da linha 4 (exemplares feitos no pedido)'); undo(4); lines(); items(1); funds('depois de desfazer')
    print('3. tombo e código repetidos na grade')
    for rows in ([dict(barcode='T1',inventory_number='2026/0001')],[dict(barcode='T2',inventory_number='2026/0001')],[dict(barcode='T1')],[dict(barcode='t1')],[dict(barcode=' T1 ')],[dict(barcode='T3',inventory_number='2026/0002'),dict(barcode='T4',inventory_number='2026/0002')],[dict(barcode='T1\u00a0')],[dict(barcode='Ｔ1')],[dict(barcode='T5'),dict(barcode='T5')]):
        r=grid(5,rows); print('  ',rows,'->',r.status_code,r.text[:260])
    print('  tombos repetidos no banco:',q(D,'select inventory_number,count(*) from items where inventory_number is not null group by 1 having count(*)>1'))
finally: s.term()
````

</details>

<details><summary><code>exp_acq4.py</code>: desfazer recebimento</summary>

````python
src=open('/home/user/audit/py/exp_acq3.py').read().split("try:\n    print('1.")[0]; exec(src)
try:
    a,d,so=form(c,'/equipe/aquisicao/notas-fiscais/1/receber/1','main form[method=post]'); print('exemplares oferecidos ao receber de novo:',[b for x,b in d if x=='item'],'quantos:',[b for x,b in d if x=='exemplares'])
    r=c.get('/record/1'); t=text(r.text); i=t.find('Exemplares'); print('OPAC:',t[i:i+700])
    a2=put(d,exemplares='5'); r=c.post(a,a2); print('receber os 5:',r.status_code,notice(r.text)[:300]); lines(); items(1)
finally: s.term()
````

</details>

<details><summary><code>exp_acq5.py</code>: verbas em operações sorteadas</summary>

````python
"""Random orders, partial receipts, undos and cancellations; the fund page against my own sums."""
import random
from fractions import Fraction as F
from acqlib import *
SEED=int(sys.argv[1]); r=random.Random(SEED); D='/home/user/audit/lib/compra5_%d'%SEED; make(D)
k=sqlite3.connect(D+'/elzevir.db'); k.execute('update funds set allocated=900000000000'); k.commit(); k.close(); s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
def fmt(x): 
    n=round(x*100); n=int(n) if (x*100-int(x*100))!=F(1,2) else int(x*100)+1; g=f'{abs(n)//100:,}'.replace(',','.')+',%02d'%(abs(n)%100); return ('-' if n<0 else '')+g
def shown():
    so=BeautifulSoup(c.get('/equipe/aquisicao/orcamentos/1').text,'lxml'); out={}
    for tb in so.select('main table'):
        h=[x.get_text(' ',strip=True) for x in tb.select('thead th')]
        if 'Encomendado' in h and 'Gasto' in h:
            for tr in tb.select('tbody > tr'):
                td=tr.find_all(['th','td'],recursive=False)
                if len(td)==len(h): out[td[0].get_text(' ',strip=True).split()[0]]={a:b.get_text(' ',strip=True) for a,b in zip(h[1:],td[1:])}
    return out
M={}  # line -> dict(fund, qty awaited, est)
recs=[]
def cents(x): return F(int(x*100+F(1,2)),100)
def expect():
    e={'LIV':[F(0),F(0)],'REF':[F(0),F(0)]}
    for l in M.values(): e[l['fund']][0]+=l['left']*l['est']
    for x in recs:
        if not x['undone']: e[x['fund']][1]+=x['n']*x['unit']
    return e
bad=0; ops={}
try:
    for i in range(12):
        qty=r.randint(1,9); price=r.choice([1999,3333,1000,8990,r.randint(100,30000)]); disc=r.choice([0,0,10,15,33]); fund=r.choice([1,1,2])
        a,d,so=form(c,'/equipe/aquisicao/cestas/3/linhas/nova?registro=%d'%(i+1),'main form[method=post]')
        x=c.post(a,put(d,fund=str(fund),quantity=str(qty),list_price='%d,%02d'%divmod(price,100),discount=str(disc) if disc else '')); assert '/linhas/' in x.url and 'salvo' in x.url,(x.url,notice(x.text))
        lid=q(D,'select max(id) from order_lines')[0][0]; est=F(q(D,'select estimated_tax_included from order_lines where id=?',lid)[0][0],10**6); mine=F(price,100)*(100-disc)/100
        if abs(est-mine)>F(1,10**6): print('custo estimado difere',lid,float(est),float(mine)); bad+=1
        M[lid]=dict(fund='LIV' if fund==1 else 'REF',left=qty,est=est)
    a,d,so=form(c,'/equipe/aquisicao/cestas/3','main form[action$=fechar]'); c.post(a,d)
    for step in range(30):
        op=r.choice(['receber','receber','receber','desfazer','cancelar'])
        if op=='receber':
            L=[l for l,m in M.items() if m['left']>0]
            if not L: break
            l=r.choice(L); n=r.randint(1,M[l]['left']); p=r.choice([None,r.randint(100,20000)])
            a,d=rec(c,l,exemplares=str(n),**({'preco':'%d,%02d'%divmod(p,100)} if p else {}))
            if not a: bad+=1; print('sem form',l); break
            x=c.post(a,d)
            if 'recebido' not in notice(x.text): print('recusado',l,n,p,notice(x.text)[:200]); bad+=1; break
            whole=n==M[l]['left'] ; nl=l if whole else q(D,'select max(id) from order_lines')[0][0]; unit=F(q(D,'select unit_tax_included from order_lines where id=?',nl)[0][0],10**6)
            if p and unit!=F(p,100) and cents(M[l]['est'])!=F(p,100): print('preço real',float(unit),p); bad+=1
            M[l]['left']-=n; recs.append(dict(line=nl,parent=l,n=n,unit=unit,fund=M[l]['fund'],undone=False))
        elif op=='desfazer':
            R=[x for x in recs if not x['undone']]
            if not R: continue
            x=r.choice(R); v=q(D,'select row_version from order_lines where id=?',x['line'])
            y=c.post('/equipe/aquisicao/notas-fiscais/1/receber/%d/desfazer'%x['line'],{'versao':v[0][0]}); t=notice(y.text)
            if 'desfeito' in t: x['undone']=True; M[x['parent']]['left']+=x['n']
            elif M[x['parent']]['left']!=0 or x['line']==x['parent']: print('desfazer recusado',x,t[:200]); bad+=1
        else:
            L=[l for l,m in M.items() if m['left']>0]
            if len(L)<4 or r.random()<.6: continue
            l=r.choice(L); a,d,so=form(c,'/equipe/aquisicao/linhas/%d/cancelar'%l,'main form[method=post]')
            if not a: continue
            y=c.post(a,d); st=q(D,'select status from order_lines where id=?',l)[0][0]
            if st=='cancelled': M[l]['left']=0
            else: print('cancelar',l,st,notice(y.text)[:200])
        ops[op]=ops.get(op,0)+1; e=expect(); g=shown()
        for f in e:
            w=(fmt(e[f][0]),fmt(e[f][1])); h=tuple(re.findall(r'-?[\d.]+,\d\d',g[f][k])[-1] if re.findall(r'-?[\d.]+,\d\d',g[f][k]) else '0,00' for k in('Encomendado','Gasto'))
            # the cell lists every line and ends with the total, or has only the total
            if h!=w: 
                tot=[re.findall(r'-?[\d.]+,\d\d',g[f][k]) for k in('Encomendado','Gasto')]
                if not (w[0] in (tot[0] or ['0,00']) and w[1] in (tot[1] or ['0,00'])): print('passo',step,op,f,'tela',tot,'modelo',w); bad+=1
        if bad: break
    print('semente',SEED,ops,'linhas',len(M),'recebimentos',len(recs),'diferenças',bad); print({f:{k:v[-60:] for k,v in x.items()} for f,x in shown().items()})
finally: s.term(); shutil.rmtree(D,ignore_errors=True)
````

</details>

<details><summary><code>exp_csv.py</code>: N-3, planilhas</summary>

````python
"""Every CSV download: bytes, separators, numbers, and the same rows as the screen."""
from acqlib import *
import csv, io, secrets
D='/home/user/audit/lib/csv'; make(D)
TIT='Ação "crítica"; poder, saber\u00ba'
k=sqlite3.connect(D+'/elzevir.db')
with k:
    k.execute("update patrons set surname='Conceição; \"Zé\", Jr.' where id=1"); k.execute("update patrons set first_name='=SOMA(A1:A9)' where id=2")
    it=[x[0] for x in k.execute('select id from items order by id limit 20')]
    k.execute("update items set price_cents=123456,replacement_price_cents=9990,acquired_on='2026-03-05' where id in (%s)"%','.join(map(str,it)))
k.close()
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
def show(name,r):
    b=r.content; t=b.decode('utf-8-sig','replace'); L=t.splitlines(); print('---',name,r.status_code,r.headers.get('content-type'),r.headers.get('content-disposition')); print('   BOM:',b[:3]==b'\xef\xbb\xbf','| fim de linha:', 'CRLF' if b'\r\n' in b else 'LF','| linhas:',len(L)); [print('   ',x[:230]) for x in L[:4]]
    return t
try:
    inst=q(D,'select instance_id from items order by id limit 1')[0][0]
    # money, loans and returns to fill the reports
    B=dict(q(D,'select id,barcode from items'))
    for n,i in enumerate(it[:12]): lend(c,1+n%4,B[i],1)
    for i in it[:6]: give_back(c,B[i],1)
    def acc(p,u,d): return c.post('/equipe/leitores/%d/conta%s'%(p,u),dict(desk=1,send=secrets.token_hex(32),**d))
    acc(1,'/debito',dict(amount='1234,56',reason='Dano, "capa"; rasgada')); acc(1,'',dict(op='pay',amount='1000')); acc(2,'/debito',dict(amount='7,30',reason='=1+1')); acc(2,'',dict(op='writeoff',amount='7,30')); acc(3,'/credito',dict(amount='5',reason='-5')); 
    x=q(D,"select id from account_lines where patron_id=1 and debit_type='MANUAL' and amount=123456")[0][0]; acc(1,'/%d/reembolso'%x,dict(amount='200,50',reason='devolução',to='patron'))
    reps=['circulacao','circulacao-diaria','circulacao-unidades','circulacao-categorias','acervo','recebido','entradas','pedidos-por-fundo','leitores','leitores-unidades']
    for rep in reps:
        u='/equipe/relatorios?relatorio=%s&de=2026-01-01&ate=2027-12-31&desde='%rep
        h=c.get(u); f=c.get(u+'&formato=csv')
        if 'csv' not in f.headers.get('content-type',''): print('---',rep,'sem arquivo',f.status_code); continue
        t=show(rep,f); R=list(csv.reader(io.StringIO(t))); 
        so=BeautifulSoup(h.text,'lxml'); tb=so.select('main table'); scr=[[re.sub(r'\s+',' ',td.get_text(' ',strip=True)) for td in tr.find_all(['td','th'],recursive=False)] for x in tb for tr in x.select('tbody tr, tfoot tr')]
        print('    linhas na tela %d, no arquivo %d'%(len(scr),len(R)-1)); 
        if scr: print('    tela   :',scr[0][:9]); print('    arquivo:',R[1][:9] if len(R)>1 else None)
    print('=== outros')
    show('exemplares da busca',c.get('/equipe/acervo/exemplares?formato=csv'))
    show('pedidos atrasados',c.get('/equipe/aquisicao/pedidos-atrasados/csv'))
    show('etiquetas',c.get('/equipe/etiquetas/impressao/csv'))
finally: s.term()
````

</details>

<details><summary><code>exp_csv2.py</code>: N-3, abertas no LibreOffice</summary>

````python
"""How a spreadsheet set for Brazil reads the files: separator ';', decimal ',', and Windows-1252 when there is no mark."""
from acqlib import *
import csv, io
D='/home/user/audit/lib/csv'
k=sqlite3.connect(D+'/elzevir.db')
with k:
    k.execute("update items set inventory_number='=1+1' where id=3"); k.execute("update items set price_cents=-500 where id=4") if False else None
k.close()
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
try:
    F={}
    for n,u in (('relatorio-recebido.csv','/equipe/relatorios?relatorio=recebido&de=2026-01-01&ate=2027-12-31&formato=csv'),('exemplares.csv','/equipe/acervo/exemplares?formato=csv')):
        F[n]=c.get(u).content; open('/home/user/audit/out/'+n,'wb').write(F[n])
    r=c.get('/equipe/relatorios/estudio'); print('estudio',r.status_code,[a.get('href') for a in BeautifulSoup(r.text,'lxml').select('main a')][:12])
    r=c.get('/equipe/acervo/exemplares?formato=csv'); T=list(csv.reader(io.StringIO(r.text))); print('linhas do arquivo',len(T)-1); print(T[3][:4])
    h=c.get('/equipe/acervo/exemplares'); so=BeautifulSoup(h.text,'lxml'); print('na tela:',re.search(r'(\d[\d.]*) exemplares',text(h.text)).group(0) if re.search(r'(\d[\d.]*) exemplares',text(h.text)) else '?')
finally: s.term()
for n,b in F.items():
    t=b.decode('cp1252','replace') if b[:3]!=b'\xef\xbb\xbf' else b.decode('utf-8-sig'); R=list(csv.reader(io.StringIO(t),delimiter=';')); print(n,'colunas vistas:',sorted({len(x) for x in R}),R[0],R[1] if len(R)>1 else '')
````

</details>

<details><summary><code>exp_report_pay.py</code>: relatório de recebimentos</summary>

````python
from acqlib import *
D='/home/user/audit/lib/csv'
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
try:
    for r in q(D,"select id,patron_id,coalesce(debit_type,credit_type),status,amount,outstanding,created_at,payment_method from account_lines order by id"): print(r)
    x=q(D,"select id from account_lines where patron_id=1 and debit_type='MANUAL' and amount=123456")[0][0]
    r=c.post('/equipe/leitores/1/conta/%d/reembolso'%x,dict(desk=1,send=secrets.token_hex(32),amount='200,50',reason='devolução',to='patron')); print(r.status_code,notice(r.text))
    for r in q(D,"select id,patron_id,coalesce(debit_type,credit_type),status,amount,outstanding,created_at,payment_method from account_lines where patron_id=1 order by id"): print(r)
    r=c.get('/equipe/relatorios?relatorio=recebido&de=2026-01-01&ate=2027-12-31&desde='); print([re.sub(r'\s+',' ',tr.get_text(' ',strip=True)) for tr in BeautifulSoup(r.text,'lxml').select('main table tr')])
    r=c.post('/equipe/leitores/1/conta',{'desk':1,'void':3,'note':'erro'}); print(r.status_code,notice(r.text))
    r=c.get('/equipe/relatorios?relatorio=recebido&de=2026-01-01&ate=2027-12-31&desde='); print([re.sub(r'\s+',' ',tr.get_text(' ',strip=True)) for tr in BeautifulSoup(r.text,'lxml').select('main table tr')])
    for rep in ('leitores',):
        r=c.get('/equipe/relatorios?relatorio=%s&desde=2026-01-01&de=2026-01-01&ate=2027-12-31&formato=csv'%rep); print(r.status_code,r.content[:300])
finally: s.term()
````

</details>

<details><summary><code>exp_big_csv.py</code>: planilha grande com o balcão em uso</summary>

````python
"""Large downloads: time and memory, with 150,000 Items and 20,000 patrons."""
from desk import *
import threading
D='/home/user/audit/lib/muitos'; clone('/home/user/audit/lib/dinheiro',D)
k=sqlite3.connect(D+'/elzevir.db'); t=time.time()
with k:
    k.execute("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<150000) INSERT INTO items (instance_id,barcode,home_branch,holding_branch,policy_id,call_number,price_cents,inventory_number) SELECT 1+i%60, printf('X%07d',i),1,1,1,'869.3 Ç'||i,1000+i,'T'||i FROM n")
    k.execute("WITH RECURSIVE n(i) AS (SELECT 1000 UNION ALL SELECT i+1 FROM n WHERE i<21000) INSERT INTO patrons (id,cardnumber,surname,first_name,branch_id,category_id,enrolled,expires) SELECT i,printf('P%06d',i),'Fictícia '||i,'Ana',1,1,'2020-01-31','2099-12-31' FROM n")
k.close(); shutil.rmtree(D+'/index'); print('dados prontos %.0fs'%(time.time()-t))
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
def mem(x='VmRSS'): return int(re.search(x+r':\s+(\d+)',open('/proc/%d/status'%s.p.pid).read()).group(1))//1024
try:
    print('pronto em %.1fs'%s.ready,'busca em dia em',idle(c,100),'s, memória %d MB'%mem())
    lat=[]; stop=[0]
    def desk():
        c2=Client(s.base,'admin')
        while not stop[0]:
            t=time.time(); r=c2.get('/equipe/leitores/1'); lat.append(time.time()-t); time.sleep(.2)
    th=threading.Thread(target=desk); th.start(); time.sleep(2); base=list(lat); lat.clear()
    for u in ('/equipe/acervo/exemplares?formato=csv','/equipe/relatorios?relatorio=acervo&formato=csv','/equipe/relatorios?relatorio=leitores&desde=2026-01-01&formato=csv'):
        t=time.time(); r=c.get(u,timeout=170); print(u,r.status_code,len(r.content)//1024,'KB %.1fs'%(time.time()-t),'linhas',r.text.count('\n')-1,'memória %d MB, pico %d MB'%(mem(),mem('VmHWM')))
        if r.status_code!=200 or r.text.count('\n')<3: print(text(r.text)[:300])
    stop[0]=1; th.join(); print('balcão: antes %.0f ms; durante os arquivos, mediana %.0f ms, pior %.0f ms'%(1000*sorted(base)[len(base)//2],1000*sorted(lat)[len(lat)//2] if lat else 0,1000*max(lat or [0])))
finally: s.term()
````

</details>

<details><summary><code>exp_pdf.py</code>: recibos</summary>

````python
"""PDF outputs: accents and long texts."""
from acqlib import *
import subprocess
D='/home/user/audit/lib/csv'
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
def pdf(n,r):
    print('---',n,r.status_code,r.headers.get('content-type'),len(r.content))
    if r.content[:4]==b'%PDF':
        p='/home/user/audit/out/%s.pdf'%n; open(p,'wb').write(r.content); t=subprocess.run(['pdftotext','-layout',p,'-'],capture_output=True,text=True).stdout; print(re.sub(r'\n\s*\n+','\n',t)[:900])
    else: print(text(r.text)[:200])
try:
    r=c.get('/equipe/leitores/1?secao=conta'); so=BeautifulSoup(r.text,'lxml'); L=[a['href'] for a in so.select('a[href*=recibo]')]; print(L)
    for h in [x for x in L if '/conta/' in x][:2]: pdf('recibo_'+h.split('/')[-2],c.get(h))
    # an order of a basket group, with accents, quotes and a long title
    k=sqlite3.connect(D+'/elzevir.db')
    with k: k.execute("insert or ignore into basket_groups (id,vendor_id,name) values (1,1,'Pedido nº 1: ação')")
    k.close()
    for b,rec_ in ((2,1),(2,2)):
        a,d,so=form(c,'/equipe/aquisicao/cestas/%d/linhas/nova?registro=%d'%(b,rec_),'main form[method=post]'); r=c.post(a,put(d,fund='1',quantity='2',list_price='12,34',vendor_note='Entregar à tarde; "urgente" ☺ €')); print('linha',r.status_code,notice(r.text)[:120])
    a,d,so=form(c,'/equipe/aquisicao/cestas/2','main form[action$=fechar]'); r=c.post(a,d); print('fechar',r.status_code,notice(r.text)[:160])
    k=sqlite3.connect(D+'/elzevir.db')
    with k: k.execute('insert or ignore into basket_group_baskets (group_id,basket_id) values (1,2)')
    k.close()
    a,d,so=form(c,'/equipe/aquisicao/grupos/1','main form[action$=fechar]'); print(a); r=c.post(a,d) if a else None; print('fechar grupo',r and r.status_code,r and notice(r.text)[:150])
    pdf('pedido',c.get('/equipe/aquisicao/grupos/1/pdf'))
finally: s.term()
````

</details>

<details><summary><code>exp_pdf2.py</code>: N-6, pedido ao fornecedor</summary>

````python
exec(open('/home/user/audit/py/exp_pdf.py').read().split("try:\n")[0])
try:
    a,d,so=form(c,'/equipe/aquisicao/grupos/1','main form[action$=fechar]'); print(a); r=c.post(a,d) if a else None; print('fechar grupo',r and r.status_code,r and notice(r.text)[:150])
    pdf('pedido',c.get('/equipe/aquisicao/grupos/1/pdf'))
finally: s.term()
````

</details>

<details><summary><code>exp_discard.py</code>: baixa e exclusão</summary>

````python
"""Withdrawing and deleting Items that owe, are lent or held; what the account says afterwards."""
from acqlib import *
D='/home/user/audit/lib/baixa'; make(D)
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
def status(b,kind,f,t): r=c.post('/equipe/circulacao/exemplar',{'codigo':b,'kind':kind,'from':f,'to':t}); return r.status_code,notice(r.text)
def delete(b):
    i,inst=q(D,'select id,instance_id from items where barcode=?',b)[0]
    g=c.get('/equipe/acervo/instancia/%d/exemplares'%inst,headers={'Accept':'text/html'}); v=int(BeautifulSoup(g.text,'lxml').select_one('elz-item-grid')['data-version'])
    r=c.s.post(c.url('/equipe/acervo/instancia/%d/exemplares/%d/exclusao'%(inst,i)),json={'version':v},headers={'x-elzevir-csrf':c.csrf}); return r.status_code,r.text[:300]
def account(p):
    so=c.soup('/equipe/leitores/%d?secao=conta'%p); return [re.sub(r'\s+',' ',tr.get_text(' ',strip=True)) for tr in so.select('table.account-lines tbody tr')]
try:
    b,b2,b3='RICO00001A','RICO00002B','RICO00003B'
    print('1. cobrança ligada a um exemplar; depois o exemplar é apagado'); r=c.post('/equipe/leitores/11/conta/debito',dict(desk=1,send=secrets.token_hex(32),amount='12,00',reason='Capa rasgada',barcode=b)); print('  ',notice(r.text)); print('  conta antes:',account(11)); print('  apagar:',delete(b)); print('  conta depois:',account(11)); print('  ',q(D,'select id,item_id,note,outstanding from account_lines where patron_id=11'))
    print('2. exemplar emprestado'); print('  empréstimo',lend(c,12,b2,1).status_code); print('  apagar:',delete(b2)); print('  baixar:',status(b2,'withdrawn',0,1)); print('  empréstimo continua?',q(D,"select patron_id,due from loans l join items i on i.id=l.item_id where barcode=?",b2)); print('  devolver um baixado:',give_back(c,b2,1).status_code); r=c.get('/equipe/circulacao/devolucao'); print('  ',notice(r.text)[:300])
    print('3. emprestar um baixado'); r=lend(c,13,b2,1); print('  ',r.status_code,notice(r.text)[:260])
    print('4. OPAC de um baixado:'); inst=q(D,'select instance_id from items where barcode=?',b2)[0][0]; t=text(requests.get(s.base+'/record/%d'%inst,headers={'Accept-Language':'pt-BR'}).text); i=t.find(b2); print('  ',t[max(0,i-200):i+200] if i>0 else ('código não aparece; '+' '.join(re.findall(r'[^.]{0,60}(?:Baixado|Retirado|Disponível)[^.]{0,60}',t)[:4])))
    print('5. número de tombo reaproveitado depois da baixa?'); k=db(D); print('  integridade:',k.execute('pragma foreign_key_check').fetchall(),k.execute('pragma integrity_check').fetchone()[0]); k.close()
    r=c.get('/equipe/acervo/exemplares?formato=csv'); L=[x for x in r.text.splitlines() if b2 in x]; print('  na lista de exemplares:',L)
finally: s.term()
````

</details>

<details><summary><code>exp_withdrawn.py</code>: devolução de exemplar baixado</summary>

````python
"""A copy on loan is withdrawn; then the patron brings it back."""
from acqlib import *
import desk
D='/home/user/audit/lib/retirado'; make(D)
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
main=lambda r: re.sub(r'\s+',' ',BeautifulSoup(r.text,'lxml').select_one('main').get_text(' ',strip=True))
try:
    b=q(D,"select id,barcode from items where id not in (select item_id from loans) order by id limit 1")[0]; print(b)
    r=desk.lend(c,21,b[1],1); print('empréstimo',getattr(r,'status_code',r), q(D,'select count(*) from loans where item_id=?',b[0]))
    r=c.post('/equipe/circulacao/exemplar',{'codigo':b[1],'kind':'withdrawn','from':'0','to':'1'}); print('retirada',r.status_code,main(r)[:300])
    r=desk.give_back(c,b[1],1); print('devolução',r.status_code); S=BeautifulSoup(r.text,'lxml'); print([x.get_text(' ',strip=True)[:400] for x in S.select('.notice,.result-strip,[role=alert],[role=status],.op-result')][:6])
    print('empréstimo aberto?',q(D,'select count(*) from loans where item_id=?',b[0]))
    r=c.get('/equipe/leitores/21'); print([x.get_text(' ',strip=True)[:300] for x in BeautifulSoup(r.text,'lxml').select('main table tr')][:4])
finally: s.term()
````

</details>

<details><summary><code>exp_audit.py</code>: N-2, trilha das ações com dinheiro</summary>

````python
"""What each sensitive action leaves in the trail."""
from acqlib import *
D='/home/user/audit/lib/trilha'; make(D)
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
print([tuple(x)[1:3] for x in q(D,'pragma table_info(audit_log)')])
last=[q(D,'select coalesce(max(seq),0) from audit_log')[0][0]]
def new(tag):
    R=db(D).execute('select * from audit_log where seq>? order by seq',(last[0],)).fetchall(); print('*',tag,'->',len(R),'linha(s)')
    for r in R: last[0]=r['seq']; d=dict(r); print('    ',{k:(str(v)[:420]) for k,v in d.items() if v is not None and k!='seq'})
def post(u,d,tag,**k): 
    r=c.post(u,d,**k); new(tag+' [%s]'%r.status_code); return r
sd=lambda **k: dict(desk=1,send=secrets.token_hex(32),**k)
try:
    P='/equipe/leitores/21/conta'
    post(P+'/debito',sd(amount='10',reason='Multa'),'cobrança'); L=lambda t:q(D,"select max(id) from account_lines where patron_id=21 and coalesce(debit_type,credit_type)=?",t)[0][0]
    post(P,sd(op='pay',amount='6'),'pagamento'); post(P+'/%d/reembolso'%L('MANUAL'),sd(amount='2',reason='cobrado a mais',to='patron'),'reembolso'); post(P,sd(op='writeoff',amount='1'),'perdão'); post(P,dict(desk=1,void=L('PAYMENT'),note='lançado no leitor errado'),'estorno'); post(P+'/%d/desconto'%L('MANUAL'),sd(amount='1',reason='acordo'),'desconto')
    inst=q(D,'select id from instances order by id desc limit 1')[0][0]; g=c.s.get(c.url('/equipe/acervo/instancia/%d/exclusao'%inst)); 
    try: j=g.json(); r=c.s.post(c.url('/equipe/acervo/instancia/%d/exclusao'%inst),json={'read':j.get('read'),'with_items':True,'emptied':'Work'},headers={'x-elzevir-csrf':c.csrf}); new('exclusão de registro [%s] %s'%(r.status_code,r.text[:80]))
    except Exception as e: print('exclusão',g.status_code,g.text[:200],e)
    r=c.get('/equipe/admin/contas'); print('contas',r.status_code,[a['href'] for a in BeautifulSoup(r.text,'lxml').select('main a')][:8])
finally: s.term()
````

</details>

<details><summary><code>exp_audit2.py</code>: peças da trilha</summary>

````python
"""Deletion of a record and an item, permission change, rule change, refused sign-in, export: what stays in the trail."""
from acqlib import *
import subprocess
D='/home/user/audit/lib/trilha2'; make(D)
E=os.environ.copy(); E['ELZEVIR_STAFF_PASSWORD']='senha-Ficticia-123'
BIN='/home/user/audit/elz/target/debug/elzevir'
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
last=[q(D,'select coalesce(max(seq),0) from audit_log')[0][0]]
def new(tag):
    R=db(D).execute('select * from audit_log where seq>? order by seq',(last[0],)).fetchall(); print('*',tag,'->',len(R),'linha(s)')
    for r in R:
        last[0]=r['seq']; d=dict(r); ents=q(D,'select entity_kind,entity_id from audit_entities where audit_seq=?',r['seq']); print('    ',{k:(str(v)[:430]) for k,v in d.items() if v is not None and k!='seq'},'entidades',ents)
def forms(u):
    r=c.get(u); S=BeautifulSoup(r.text,'lxml'); out=[]
    for f in S.select('main form'):
        out.append((f.get('action'),f.get('method'),{i.get('name'):(i.get('value') or (i.select_one('option[selected]') or {}).get('value')) for i in f.select('input,select,textarea') if i.get('name')}))
    return r,out
try:
    r,F=forms('/equipe/admin/perfis'); print('perfis',r.status_code,len(F)); 
    for a in F[:14]: print('   ',a[0],a[1],{k:(v or '')[:24] for k,v in a[2].items() if k!='csrf'})
    r,F=forms('/equipe/admin/perfis/contas/1'); print('conta',r.status_code,len(F))
    for a in F[:14]: print('   ',a[0],a[1],{k:(v or '')[:24] for k,v in a[2].items() if k!='csrf'})
finally: s.term()
````

</details>

<details><summary><code>exp_audit3.py</code>: N-2, permissões, senha e regra</summary>

````python
"""Create a second account, change what it may do, block it; delete an item and a record; change a rule; wrong password; exports."""
src=open('/home/user/audit/py/exp_audit2.py').read().split("try:\n    r,F=forms")[0].replace("trilha2","trilha3")
src=src.replace("s=Server(D,cfg","r0=subprocess.run([BIN,'staff','add','--data-dir',D,'--login','balcao','--circulation'],env=E,capture_output=True,text=True); print('staff add',r0.returncode,(r0.stdout+r0.stderr)[:200])\ns=Server(D,cfg")
exec(src)
def buttons(u):
    S=BeautifulSoup(c.get(u).text,'lxml'); return S.select('main form')
try:
    P='/equipe/admin/perfis'
    f=buttons(P)[0]; print('criar perfil: botões',[(b.get('name'),b.get('value')) for b in f.select('button')])
    r=c.post(P,{'action':f.select_one('button').get('value') or 'create','name':'Balcão com perdão','permission':['operate_desk','receive_payments','write_off','refund','see_patrons']}); new('perfil criado %s'%r.status_code)
    fs=buttons(P); print([(f.get('action'),[(i.get('name'),i.get('value')) for i in f.select('input,select,button') if i.get('name') not in('csrf','permission')]) for f in fs][:8])
    for f in fs:
        if f.select_one('select[name=profile]') and f.select_one('input[name=staff]') and f.select_one('input[name=staff]')['value']=='2': 
            opts=[(o.get('value'),o.text.strip()) for o in f.select('select[name=profile] option')]; print(opts)
            r=c.post(P,{'action':f.select_one('button').get('value'),'staff':'2','profile':opts[-1][0]}); new('perfil dado à conta 2 %s'%r.status_code)
    pid=q(D,"select id,name from staff_profiles order by id desc limit 1")[0]; print(pid)
    r=c.post(P,{'action':'save','profile':str(pid[0]),'name':pid[1],'permission':['operate_desk','receive_payments','write_off','refund','see_patrons','delete_records']}); new('perfil alterado %s'%r.status_code)
    r=c.post(P,{'action':'password','staff':'2','password':'outra-Ficticia-456'}); new('senha trocada %s'%r.status_code)
    r=c.post(P,{'action':'disable','staff':'2'}); new('conta desligada %s'%r.status_code)
    w=requests.Session(); g=w.get(s.base+'/equipe/login'); tok=BeautifulSoup(g.text,'lxml').select_one('input[name=csrf]'); r=w.post(s.base+'/equipe/login',data={'csrf':tok['value'] if tok else '','login':'admin','password':'errada'}); new('senha errada no login %s'%r.status_code)
    r=c.post('/equipe/admin/regras/perda',{'policy':'1','price':'45,00','note':'x'}); new('regra (preço padrão) %s'%r.status_code)
    r=c.get('/equipe/leitores?formato=csv'); new('lista de leitores csv %s %s'%(r.status_code,r.headers.get('content-type')))
    r=c.get('/equipe/relatorios?relatorio=leitores&desde=2020-01-01&formato=csv'); new('relatório de leitores csv %s %s'%(r.status_code,r.headers.get('content-type')))
    r=c.get('/equipe/admin/perfis/contas/2/historico'); print('HISTÓRICO DA CONTA:',text(r.text)[:900])
    r=c.get('/equipe/admin/perfis/%d/historico'%pid[0]); print('HISTÓRICO DO PERFIL:',text(r.text)[:900])
    r=c.get('/equipe/admin/regras/historico'); print('HISTÓRICO DAS REGRAS:',text(r.text)[:500])
finally: s.term()
````

</details>

<details><summary><code>exp_audit4.py</code>: N-2, exclusões e telas de Histórico</summary>

````python
"""History pages as the staff see them, deletions, and what a direct edit of the trail leaves behind."""
from acqlib import *
import subprocess, sqlite3, shutil
BIN='/home/user/audit/elz/target/debug/elzevir'
D='/home/user/audit/lib/trilha3'
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
last=[q(D,'select coalesce(max(seq),0) from audit_log')[0][0]]
main=lambda r: re.sub(r'\s+',' ',BeautifulSoup(r.text,'lxml').select_one('main').get_text(' ',strip=True))
def new(tag):
    R=db(D).execute('select * from audit_log where seq>? order by seq',(last[0],)).fetchall(); print('*',tag,'->',len(R),'linha(s)')
    for r in R:
        last[0]=r['seq']; d=dict(r); ents=q(D,'select entity_kind,entity_id from audit_entities where audit_seq=?',r['seq']); print('    ',{k:(str(v)[:600]) for k,v in d.items() if v is not None and k!='seq'},'entidades',ents)
try:
    print('CONTA  :',main(c.get('/equipe/admin/perfis/contas/2/historico'))[:900])
    print('PERFIL :',main(c.get('/equipe/admin/perfis/1/historico'))[:900])
    print('REGRAS :',main(c.get('/equipe/admin/regras/historico'))[:600])
    print('LEITOR :',main(c.get('/equipe/leitores/21/historico'))[:900])
    # deleting an Item and then its record
    it=q(D,"select i.id,i.instance_id,i.barcode from items i where i.id not in (select item_id from loans) order by i.id desc limit 1")[0]; print('exemplar',it)
    g=c.s.get(c.url('/equipe/acervo/instancia/%d/exemplares'%it[1]),headers={'accept':'text/html'}); v=BeautifulSoup(g.text,'lxml').select_one('elz-item-grid')['data-version']
    r=c.s.post(c.url('/equipe/acervo/instancia/%d/exemplares/%d/exclusao'%(it[1],it[0])),json={'version':int(v)},headers={'x-elzevir-csrf':c.csrf}); new('exemplar apagado %s %s'%(r.status_code,r.text[:120]))
    r=c.post('/equipe/acervo/registros/exclusao',{'instances':str(it[1])}); S=BeautifulSoup(r.text,'lxml'); f=S.select_one('main form[action*=confirmar]'); print('prévia',r.status_code,main(r)[:400])
    if f:
        d={i.get('name'):i.get('value') for i in f.select('input') if i.get('type') not in('radio','checkbox') and i.get('name')!='csrf'}; rad=[(i.get('name'),i.get('value')) for i in f.select('input[type=radio],input[type=checkbox]')]; print(rad)
        for n,vv in rad: d[n]=vv
        r=c.post('/equipe/acervo/registros/exclusao/confirmar',d); print(main(r)[:300]); new('registro apagado %s'%r.status_code)
    print('HIST. DO REGISTRO APAGADO:',c.get('/equipe/acervo/instancia/%d/historico'%it[1]).status_code, text(c.get('/equipe/acervo/instancia/%d/historico'%it[1]).text)[:300])
    print('HIST. DO EXEMPLAR APAGADO:',main(c.get('/equipe/circulacao/exemplar/%d/historico'%it[0]))[:500])
finally: s.term()
print('--- edição direta do banco com o sistema desligado')
con=sqlite3.connect(D+'/elzevir.db') if os.path.exists(D+'/elzevir.db') else None
print([f for f in os.listdir(D)])
````

</details>

## Parte 4: cópia de segurança, nuvem, e-mail e IA

<details><summary><code>fakes2.py</code>: servidor de e-mail e pasta remota fictícios</summary>

````python
"""Fake SMTP and WebDAV servers for the audit (localhost only)."""
import socket, threading, time, http.server, os, hashlib
class Smtp:
    """mode: dict; keys: hang, close, banner421, auth (code), temp (set of addresses -> 450), perm (set -> 550), data (code), slow (seconds per reply)"""
    def __init__(self, **mode):
        self.mode=mode; self.messages=[]; self.sessions=0; self.commands=[]
        self.s=socket.socket(); self.s.setsockopt(socket.SOL_SOCKET,socket.SO_REUSEADDR,1); self.s.bind(('127.0.0.1',0)); self.s.listen(50); self.port=self.s.getsockname()[1]
        threading.Thread(target=self.loop,daemon=True).start()
    def loop(self):
        while True:
            try: c,_=self.s.accept()
            except OSError: return
            self.sessions+=1; threading.Thread(target=self.talk,args=(c,),daemon=True).start()
    def talk(self,c):
        m=self.mode; f=c.makefile('rb')
        def say(t):
            if m.get('slow'): time.sleep(m['slow'])
            try: c.sendall(t.encode()+b'\r\n')
            except OSError: pass
        try:
            if m.get('hang'): time.sleep(3600)
            if m.get('close'): c.close(); return
            if m.get('banner421'): say('421 4.3.2 try later'); c.close(); return
            say('220 fake ESMTP'); frm=None; to=[]
            while True:
                line=f.readline()
                if not line: return
                l=line.decode('latin-1').strip(); u=l.upper(); self.commands.append(l)
                if u.startswith('EHLO'):
                    if m.get('hang_ehlo'): time.sleep(3600)
                    say('250-fake\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN' if m.get('auth') or m.get('wantauth') else '250-fake\r\n250 8BITMIME')
                elif u.startswith('AUTH'): say(m['auth'] if m.get('auth') else '235 ok')
                elif u.startswith('MAIL'): frm=l; to=[]; say('250 ok')
                elif u.startswith('RCPT'):
                    a=l[l.index('<')+1:l.index('>')].lower()
                    if a in m.get('temp',()): say('450 4.2.2 mailbox full, try again later')
                    elif a in m.get('perm',()): say('550 5.1.1 no such user')
                    else: to.append(a); say('250 ok')
                elif u=='DATA':
                    if not to: say('503 no recipients'); continue
                    say('354 go'); d=b''
                    while True:
                        x=f.readline()
                        if x in(b'.\r\n',b''): break
                        d+=x
                    if m.get('drop_after_data'): self.messages.append((frm,to,d,'dropped')); c.close(); return
                    if m.get('data'): say(m['data']); continue
                    self.messages.append((frm,to,d)); say('250 2.0.0 queued')
                elif u=='QUIT': say('221 bye'); c.close(); return
                elif u in('RSET','NOOP'): say('250 ok')
                else: say('500 what')
        except (OSError,ValueError): pass
    def stop(self): self.s.close()
class Dav:
    """A small WebDAV: PUT/GET/HEAD/MKCOL/PROPFIND/DELETE/MOVE over a dict. mode: status (all), put_status, cut_put (close after n bytes), hang"""
    def __init__(self, **mode):
        self.mode=mode; self.files={}; self.dirs={'/'}; self.log=[]
        outer=self
        class H(http.server.BaseHTTPRequestHandler):
            protocol_version='HTTP/1.1'
            def log_message(self,*a): pass
            def end(self,code,body=b'',**h):
                self.send_response(code)
                for k,v in h.items(): self.send_header(k.replace('_','-'),v)
                self.send_header('Content-Length',str(len(body))); self.end_headers()
                if self.command!='HEAD': self.wfile.write(body)
            def handle_one(self,verb):
                m=outer.mode; outer.log.append((verb,self.path,dict(self.headers)))
                if m.get('hang'): time.sleep(3600)
                n=self.headers.get('Content-Length'); chunked='chunked' in (self.headers.get('Transfer-Encoding') or '')
                body=b''
                if verb=='PUT' and m.get('cut_put') is not None:
                    self.rfile.read(m['cut_put']); outer.files[self.path]=('PARTIAL',b''); self.connection.close(); self.close_connection=True; return
                if chunked:
                    while True:
                        s=int(self.rfile.readline().split(b';')[0],16); d=self.rfile.read(s); self.rfile.readline()
                        if s==0: break
                        body+=d
                elif n: body=self.rfile.read(int(n))
                if m.get('status'): return self.end(m['status'])
                p=self.path
                if verb=='OPTIONS': return self.end(200,DAV='1,2',Allow='GET,PUT,PROPFIND,MKCOL,DELETE,MOVE')
                if verb=='PUT':
                    if m.get('put_status'): return self.end(m['put_status'])
                    if self.headers.get('If-None-Match')=='*' and p in outer.files: return self.end(412)
                    outer.files[p]=body; return self.end(201,ETag='"%s"'%hashlib.md5(body).hexdigest())
                if verb in('GET','HEAD'):
                    if p in outer.files:
                        b=outer.files[p]; r=self.headers.get('Range')
                        if r and verb=='GET':
                            a,z=r.split('=')[1].split('-'); a=int(a); z=int(z) if z else len(b)-1
                            return self.end(206,b[a:z+1],Content_Range='bytes %d-%d/%d'%(a,min(z,len(b)-1),len(b)))
                        if verb=='HEAD':
                            self.send_response(200); self.send_header('Content-Length',str(len(b))); self.end_headers(); return
                        return self.end(200,b)
                    return self.end(404)
                if verb=='MKCOL': outer.dirs.add(p); return self.end(201)
                if verb=='DELETE': return self.end(204 if outer.files.pop(p,None) is not None else 404)
                if verb=='MOVE':
                    from urllib.parse import urlparse
                    d=urlparse(self.headers['Destination']).path
                    if p not in outer.files: return self.end(404)
                    if self.headers.get('Overwrite')=='F' and d in outer.files: return self.end(412)
                    outer.files[d]=outer.files.pop(p); return self.end(201)
                if verb=='PROPFIND':
                    def item(q,isdir,size=0): return ('<d:response><d:href>%s</d:href><d:propstat><d:prop><d:getlastmodified>Thu, 31 Dec 2026 00:00:00 GMT</d:getlastmodified><d:getcontentlength>%d</d:getcontentlength><d:resourcetype>%s</d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>'%(q,size,'<d:collection/>' if isdir else ''))
                    if p in outer.files: items=[item(p,False,len(outer.files[p]))]
                    elif p.rstrip('/') in {x.rstrip('/') for x in outer.dirs}: items=[item(p,True)]+[item(q,False,len(b)) for q,b in outer.files.items() if q.startswith(p) and self.headers.get('Depth')!='0']
                    else: return self.end(404)
                    return self.end(207,('<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">'+''.join(items)+'</d:multistatus>').encode(),Content_Type='application/xml')
                self.end(405)
            def __getattr__(self,name):
                if name.startswith('do_'): return lambda: self.handle_one(name[3:])
                raise AttributeError(name)
        self.h=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); self.h.daemon_threads=True; self.port=self.h.server_address[1]
        threading.Thread(target=self.h.serve_forever,daemon=True).start()
    def stop(self): self.h.shutdown()
````

</details>

<details><summary><code>exp_mail.py</code>: E-2, E-3 e quedas do e-mail</summary>

````python
"""Overdue notices by e-mail against a mail server that misbehaves in several ways."""
from acqlib import *
import desk, fakes2, glob
B='/home/user/audit/lib/correio'
main=lambda r: re.sub(r'\s+',' ',BeautifulSoup(r.text,'lxml').select_one('main').get_text(' ',strip=True))
def cfg(D,port,extra=''):
    open(D+'/elzevir.toml','w').write('[library]\ntime_zone = "America/Sao_Paulo"\n[notices.email]\nfrom = "biblioteca@example.org"\nhost = "127.0.0.1"\nport = %d\nsecurity = "none"\n%s'%(port,extra))
def base():
    make(B); s=Server(B,cfg=B+'.toml'); c=Client(s.base,'admin')
    try:
        its=q(B,'select barcode from items where barcode is not null and id not in (select item_id from loans) limit 40'); i=0
        for (b,) in its:
            r=desk.lend(c,i+21,b,1)
            if r.status_code==303: i+=1
            else: print('recusado',b,[re.sub(r'\s+',' ',x.get_text(' ',strip=True))[:200] for x in BeautifulSoup(r.text,'lxml').select('main .notice,main [role=alert]')][:2])
            if i==12: break
    finally: s.term()
    k=sqlite3.connect(B+'/elzevir.db')
    with k:
        for i in range(1,13): k.execute('update patrons set email=? where id=?',('leitor%02d@example.org'%i,i+20))
        k.execute("update loans set due=replace(due,substr(due,1,10),'2026-12-28')"); k.execute("insert into overdue_notice_rules(category_id,level,delay,email,print) values (1,1,3,1,0)"); k.execute("delete from daily_runs"); k.execute("delete from task_runs")
    k.close()
    s=Server(B,cfg=B+'.toml',env={'FAKE':'1'}) if False else Server(B,cfg=B+'.toml'); time.sleep(1.5); s.term()
    print('avisos na fila:',q(B,'select status,count(*) from notices group by status'), q(B,'select due from loans limit 1'))
def logs(D): return [json.loads(l) for f in sorted(glob.glob(D+'/logs/*.jsonl')) for l in open(f)]
def st(D): return dict(q(D,'select status,count(*) from notices group by status'))
def run(tag,extra='',env=None,wait=8,view=False,times=1,**mode):
    D='/home/user/audit/lib/correio_'+re.sub(r'\W','',tag)[:12]; clone(B,D); srv=fakes2.Smtp(**mode); cfg(D,srv.port,extra); print('==',tag)
    for n in range(times):
        n0=len([l for l in logs(D) if 'notices.send' in str(l['fields'].get('event')) or l['fields'].get('event')=='notices.sent'])
        s=Server(D,cfg=D+'.toml',**({'env':env} if env else {})); t=time.time(); ev=[]
        while time.time()-t<wait and not ev: time.sleep(.2); ev=[l['fields'] for l in logs(D) if str(l['fields'].get('event')).startswith('notices.sen')][n0:]
        print('   ligada',n+1,': %.1f s'%(time.time()-t),'fila',st(D),'mensagens aceitas',len(srv.messages),'para',[m[1][0][:8] for m in srv.messages][:14],'| log:',[{k:v for k,v in e.items() if k not in('institution','instance')} for e in ev])
        if view and n==times-1:
            c=Client(s.base,'admin'); h=main(c.get('/equipe/admin/saude')); i=h.find('Avisos aos leitores'); print('   saúde:',h[i:i+520])
            r=c.get('/equipe/circulacao/central-de-avisos') ; h=main(r); print('   central',r.status_code,h[:260],'...',h[h.find('Situação Ações')+0:][:300]); 
        t=time.time(); s.term(); print('   parar: %.1f s'%(time.time()-t))
    srv.stop(); return D
CASES={
 'bom':lambda: run('servidor bom'),
 '450':lambda: run('caixa do primeiro leitor recusa por enquanto (450)',temp={'leitor01@example.org'},times=3,view=True),
 '550':lambda: run('um endereço não existe (550 5.1.1)',perm={'leitor01@example.org'}),
 '535':lambda: run('senha recusada (535)',extra='user = "biblioteca"\npassword_env = "SENHA_CORREIO"\n',env=dict(os.environ,SENHA_CORREIO='x'),auth='535 5.7.8 authentication failed',view=True),
 '421':lambda: run('servidor ocupado (421)',banner421=True),
 '554':lambda: run('mensagem tomada por propaganda (554 5.7.1)',data='554 5.7.1 looks like spam'),
 'queda':lambda: run('conexão cai depois de receber a mensagem',drop_after_data=True,times=2),
 'fechado':lambda: run('servidor fecha a conexão',close=True),
}
if __name__=='__main__':
    if sys.argv[1]=='base': base()
    else: CASES[sys.argv[1]]()
````

</details>

<details><summary><code>exp_tasks.py</code>: tarefas automáticas e dias já feitos</summary>

````python
"""What the page of automatic tasks offers."""
from acqlib import *
D='/home/user/audit/lib/tarefas'; make(D)
s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
try:
    r=c.get('/equipe/admin/tarefas'); S=BeautifulSoup(r.text,'lxml'); print(r.status_code)
    for t in S.select('main table tbody tr, main li.task, main article')[:40]: print(' -',re.sub(r'\s+',' ',t.get_text(' ',strip=True))[:260],[ (i.get('name'),i.get('value')) for i in t.select('input,button') if i.get('name') and i.get('name')!='csrf'])
finally: s.term()
print(open(D+'/elzevir.toml').read()[:800])
````

</details>

<details><summary><code>exp_backup.py</code>: cópias com gravação, repetidas, com retenção e cortadas</summary>

````python
"""Backups: consistent while the desk works, cut in the middle, twice at once, retention, full disk."""
from acqlib import *
import threading, statistics, random, glob
SRC='/home/user/audit/lib/kill1'
def prep(tag): D='/home/user/audit/lib/bk_'+tag; clone(SRC,D); return D
def jobs(D):
    r=run('operations','--data-dir',D,'list')
    try: return json.loads(r.stdout)['jobs']
    except Exception: return []
class R:
    def __init__(self,code,out): self.returncode=code; self.stdout=out; self.stderr=''
def bk(D,*a,wait=60):
    """Asks for a backup and, when the server queues it, waits for its end."""
    t=time.time(); r=run('backup','now','--data-dir',D,*a,timeout=wait)
    try: j=json.loads(r.stdout)
    except Exception: return r,time.time()-t
    if j.get('state')=='completed': return r,time.time()-t
    while time.time()-t<wait:
        x=[k for k in jobs(D) if k['id']==j['id']]
        if x and x[0]['state'] not in('queued','running'): return R(0 if x[0]['state']=='completed' else 1,json.dumps(x[0])),time.time()-t
        time.sleep(.2)
    return R(9,'esperei %d s'%wait),time.time()-t
def arts(D): return sorted(glob.glob(D+'/backups/*'),key=os.path.getmtime)
def size(p): return sum(os.path.getsize(os.path.join(a,f)) for a,_,fs in os.walk(p) for f in fs) if os.path.isdir(p) else os.path.getsize(p)
def odd(D):
    known={'elzevir.db','elzevir.db-wal','elzevir.db-shm','elzevir.lock','index','logs','repository','operations-history.json','backups','backup-artifacts.json','operations.toml'}
    return [(f,'%.1f MB'%(size(D+'/'+f)/1e6)) for f in sorted(os.listdir(D)) if f not in known]
def verify(p): r=run('backup','verify','--input',p); return r.returncode,(r.stdout+r.stderr).strip()[:160]
def full(D):
    r=q(D,'pragma integrity_check')[0][0]; n,a,b=q(D,'select count(*),min(seq),max(seq) from audit_log')[0]
    return 'integridade %s, trilha %d linhas sem buraco=%s, contas %s'%(r,n,n==b-a+1,q(D,'select count(*),coalesce(sum(amount),0)-coalesce(sum(outstanding),0) from account_lines')[0])
def case_escrevendo():
    D=prep('escrevendo'); b=desk_patrons(D); s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin'); stop=[]; T=[]; done=[0]
    def w():
        while not stop:
            t=time.time(); r=c.post('/equipe/leitores/%d/conta/debito'%random.randint(1,20),dict(desk=1,send=secrets.token_hex(32),amount='1',reason='x'),follow=False); T.append(time.time()-t); done[0]+=r.status_code==303
    c.get('/equipe'); base=[]
    th=threading.Thread(target=w); th.start(); time.sleep(4); base=T[:]; T.clear(); marks=[]
    for i in range(3):
        n0=q(D,'select count(*) from account_lines')[0][0]; r,dt=bk(D); n1=q(D,'select count(*) from account_lines')[0][0]; marks.append((n0,n1)); print('cópia',i+1,r.returncode,'%.1f s'%dt,(r.stdout+r.stderr).strip()[:200])
    stop.append(1); th.join(); print('gravar uma cobrança sem cópia: mediana %.0f ms, pior %.0f | durante a cópia: mediana %.0f ms, pior %.0f ms (%d)'%(statistics.median(base)*1e3,max(base)*1e3,statistics.median(T)*1e3,max(T)*1e3,len(T))); s.term()
    for p,(n0,n1) in zip(arts(D),marks):
        R='/home/user/audit/lib/bk_rest'; shutil.rmtree(R,ignore_errors=True); os.makedirs(R); v=verify(p); r=run('backup','restore','--input',p,'--data-dir',R,'--confirm-restore'); 
        if r.returncode: print('restaurar em pasta nova:',r.returncode,(r.stdout+r.stderr)[:300]); continue
        n=q(R,'select count(*) from account_lines')[0][0]; print(os.path.basename(p)[:20],'verifica',v[0],'| restaurada:',full(R),'| cobranças %d, entre %d e %d: %s'%(n,n0,n1,n0<=n<=n1))
def desk_patrons(D):
    import desk; desk.patrons(D,20); return D
def case_corte(online=True):
    tag='corte' if online else 'corte_off'; D=prep(tag); r,dt=bk(D); good=arts(D); print('cópia boa %.1f s'%dt,verify(good[0])); random.seed(3)
    for i in range(8):
        d=random.uniform(.05,dt*.95)
        if online:
            s=Server(D,cfg=D+'.toml'); p=subprocess.Popen([BIN,'backup','now','--data-dir',D],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True); time.sleep(d); s.kill()
            try: out=p.communicate(timeout=20)[0]
            except subprocess.TimeoutExpired: p.kill(); out='(cliente preso)'
        else:
            p=subprocess.Popen([BIN,'backup','now','--data-dir',D],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True); time.sleep(d); p.kill(); out=p.communicate()[0]
        A=arts(D); print('corte aos %.2f s: %s | sobras %s | pasta de cópias %s'%(d,out.strip()[:90].replace('\n',' '),odd(D),[(os.path.basename(a)[-28:],'%.1f'%(size(a)/1e6),verify(a)[0]) for a in A if a not in good]))
        good+= [a for a in A if a not in good and verify(a)[0]==0]
    s=Server(D,cfg=D+'.toml'); time.sleep(1.5); print('depois de ligar de novo: sobras',odd(D)); r,dt=bk(D); print('nova cópia',r.returncode,(r.stdout+r.stderr).strip()[:120]); s.term(); print('sobras no fim',odd(D),'primeira cópia ainda boa',verify(good[0])[0], full(D))
def case_duas():
    D=prep('duas'); s=Server(D,cfg=D+'.toml'); out={}
    th=[threading.Thread(target=lambda i=i: out.__setitem__(i,bk(D))) for i in range(3)]; [t.start() for t in th]; [t.join() for t in th]
    for i in out: print('pedido',i,out[i][0].returncode,'%.1f s'%out[i][1],(out[i][0].stdout+out[i][0].stderr).strip()[:220])
    print('arquivos',[(os.path.basename(a),verify(a)[0]) for a in arts(D)]); s.term()
def case_guarda():
    D=prep('guarda'); s=Server(D,cfg=D+'.toml'); r=run('operations','--data-dir',D,'policy','--keep','2'); print('guardar 2:',r.returncode,(r.stdout+r.stderr).strip()[:200])
    names=[]
    for i in range(4):
        r,dt=bk(D); time.sleep(1.1); A=[os.path.basename(a)[8:16] for a in arts(D)]; print('cópia',i+1,r.returncode,'na pasta:',A)
        if i==1:
            a=arts(D)[-1]; b=bytearray(open(a,'rb').read()); b[len(b)//2]^=255; open(a,'wb').write(b); print('   estraguei a mais nova:',os.path.basename(a)[8:16],verify(a))
    print('no fim',[(os.path.basename(a)[8:16],verify(a)[0]) for a in arts(D)]); s.term()
def case_cheio():
    M='/home/user/audit/tmp/bk_cheio'; os.makedirs(M,exist_ok=True); subprocess.run(['mount','-t','tmpfs','-o','size=110m','tmpfs',M],check=True); D=M+'/b'
    try:
        clone(SRC,D); s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin'); r,dt=bk(D); print('com espaço:',r.returncode,(r.stdout+r.stderr).strip()[:160],'livre %.0f MB'%(shutil.disk_usage(M).free/1e6))
        f=open(M+'/lixo','wb'); 
        while shutil.disk_usage(M).free>6e6: f.write(b'\0'*1000000); f.flush()
        f.close(); r,dt=bk(D); print('sem espaço (%.0f MB livres):'%(shutil.disk_usage(M).free/1e6),r.returncode,(r.stdout+r.stderr).strip()[:300]); print('sobras',odd(D),'cópias',[(os.path.basename(a)[8:16],verify(a)[0]) for a in arts(D)])
        r=c.get('/equipe/admin/saude'); S=re.sub(r'\s+',' ',BeautifulSoup(r.text,'lxml').select_one('main').get_text(' ',strip=True)); i=S.find('Cópia de segurança'); print('saúde:',S[i:i+420]); j=S.find('isco'); print('disco:',S[j-20:j+320]); s.term(); print(full(D))
    finally: time.sleep(.3); subprocess.run(['umount',M])
if __name__=='__main__':
    a=sys.argv[1]; {'escrevendo':case_escrevendo,'corte':case_corte,'corte_off':lambda: case_corte(False),'duas':case_duas,'guarda':case_guarda,'cheio':case_cheio}[a]()
````

</details>

<details><summary><code>exp_backup_live.py</code>: E-4, banco grande com gravação contínua</summary>

````python
"""Does the backup finish while the desk works? A database of about 300 MB and one patron record opened every N seconds."""
from exp_backup import *
G='/home/user/audit/lib/bk_300'
def grow():
    clone(SRC,G); desk_patrons(G); k=sqlite3.connect(G+'/elzevir.db'); k.execute('pragma journal_mode=wal'); m=k.execute('select max(seq) from audit_log').fetchone()[0]
    with k: k.execute("with recursive n(i) as (select 1 union all select i+1 from n where i<1700000) insert into audit_log(seq,kind,command,actor,at) select %d+i,'patrons.view','{\"Patrons\":{\"View\":'||(1+i%%20)||'},\"x\":\"'||printf('%%070d',i)||'\"}',1,'2026-12-01T10:00:00Z' from n"%m)
    k.execute('pragma wal_checkpoint(truncate)'); k.close(); print('banco: %.0f MB'%(os.path.getsize(G+'/elzevir.db')/1e6))
def go(every,limit):
    D=G+'_%s'%str(every).replace('.','_'); shutil.rmtree(D,ignore_errors=True); subprocess.run(['cp','-a','--reflink=auto',G,D],check=True)
    t=open(G.replace('bk_300','kill1')+'.toml').read().replace(SRC,D); open(D+'.toml','w').write(re.sub(r'listen = .*','listen = "127.0.0.1:%d"'%port(),t))
    s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin'); stop=[]; n=[0]; T=[]
    def w():
        while not stop: x=time.time(); r=c.get('/equipe/leitores/%d'%random.randint(1,20)); T.append(time.time()-x); n[0]+=1; time.sleep(max(0,every-(time.time()-x)))
    if every: th=threading.Thread(target=w); th.start(); time.sleep(1)
    r,dt=bk(D,wait=limit); print('uma ficha aberta a cada %s s: '%(every or '—'),'terminou em %.1f s'%dt if r.returncode==0 else 'NÃO terminou em %d s: %s'%(limit,r.stdout[:200]),'| fichas abertas',n[0], '| balcão mediana %.0f ms, pior %.0f ms'%(statistics.median(T)*1e3,max(T)*1e3) if T else '')
    stop.append(1)
    if every: th.join()
    x=s.term(60); print('   parar: %s'%x); shutil.rmtree(D,ignore_errors=True)
if __name__=='__main__':
    if sys.argv[1]=='grow': grow()
    else: go(float(sys.argv[1]),int(sys.argv[2]))
````

</details>

<details><summary><code>exp_restore.py</code>: restauração em computador novo, estragada e cortada</summary>

````python
"""Restoring: on a new computer, from damaged files, and cut in the middle."""
from exp_backup import *
from setup_lib import make as novo
def cp(tag,src=SRC): D='/home/user/audit/lib/rs_'+tag; clone(src,D); return D
def rest(p,D,*a): r=run('backup','restore','--input',p,'--data-dir',D,'--config',D+'.toml','--confirm-restore',*a,timeout=100); return r
def tell(r): return r.returncode,(r.stdout+r.stderr).strip()[:420]
def seen(D):
    s=Server(D,cfg=D+'.toml'); 
    if not s.alive(): return 'NÃO liga: '+s.out().strip().splitlines()[-1][:300]
    try: c=Client(s.base,'admin'); n=len(BeautifulSoup(c.get('/search?q=livro').text,'lxml').select('main li, main article')); return 'liga em %.1f s, entra, busca devolve %d'%(s.ready,n)
    except Exception as e: return 'liga, mas %s'%str(e)[:200]
    finally: s.term()
def case_novo():
    O=cp('origem'); open(O+'/elzevir.toml','w').write('[library]\ntime_zone = "America/Sao_Paulo"\n[notices.email]\nfrom = "biblioteca@example.org"\nhost = "127.0.0.1"\nport = 2525\nsecurity = "none"\nuser = "biblioteca"\npassword_env = "SENHA_CORREIO"\n')
    r=run('backup','now','--data-dir',O,'--config',O+'.toml') if False else run('backup','now','--config',O+'.toml'); print('cópia',tell(r)); p=arts(O)[-1]
    E='/home/user/audit/lib/rs_vazia'; shutil.rmtree(E,ignore_errors=True); os.makedirs(E)
    print('pasta vazia, sem --config:',tell(run('backup','restore','--input',p,'--data-dir',E,'--confirm-restore'))); print('pasta que não existe:',tell(run('backup','restore','--input',p,'--data-dir',E+'x','--confirm-restore')))
    N='/home/user/audit/lib/rs_nova'; novo(N,'Biblioteca Nova'); print('config antes:',open(N+'.toml').read().replace('\n',' | ')[:300])
    print('sem confirmar:',tell(run('backup','restore','--input',p,'--data-dir',N,'--config',N+'.toml'))); r=rest(p,N); print('restaurar:',tell(r)); print('config depois:',open(N+'.toml').read().replace('\n',' | ')[:300]); print('elzevir.toml:',os.path.exists(N+'/elzevir.toml')); print('dados:',full(N)); print('sem a senha do e-mail no ambiente:',seen(N)); os.environ['SENHA_CORREIO']='x'; print('com a senha:',seen(N))
def case_estragada():
    O=cp('estr'); r=run('backup','now','--config',O+'.toml'); p=arts(O)[-1]; raw=open(p,'rb').read(); N=cp('alvo'); before=open(N+'/elzevir.db','rb').read(); X='/home/user/audit/tmp/estr.elzevir.zst'; random.seed(5)
    tests=[('cortada pela metade',raw[:len(raw)//2]),('sem os últimos 100 bytes',raw[:-100]),('vazia',b''),('outro arquivo',b'PK\x03\x04'+os.urandom(5000)),('com lixo no fim',raw+b'lixo')]
    for i in range(6): b=bytearray(raw); k=random.randrange(len(b)); b[k]^=1<<random.randrange(8); tests.append(('1 bit trocado na posição %d%%'%(100*k//len(b)),bytes(b)))
    for n,b in tests: open(X,'wb').write(b); r=rest(X,N); print('%-34s'%n,tell(r)[0],tell(r)[1][:150],'| dados intactos',open(N+'/elzevir.db','rb').read()==before)
    s=Server(N,cfg=N+'.toml'); r=rest(p,N); print('com o servidor ligado:',tell(r)); s.term()
def case_cortada(seed):
    O=cp('ct%d'%seed); r=run('backup','now','--config',O+'.toml'); p=arts(O)[-1]; P='/home/user/audit/lib/rs_corte%d'%seed; shutil.rmtree(P,ignore_errors=True); os.makedirs(P); random.seed(seed); t0=None
    for i in range(5):
        for x in glob.glob(P+'/*')+glob.glob(P+'/.elz*')+glob.glob(P+'/.tmp*'): shutil.rmtree(x) if os.path.isdir(x) else os.remove(x)
        N=P+'/bib'; clone(SRC,N); k=sqlite3.connect(N+'/elzevir.db'); k.execute("update branches set name='ANTES' where id=1"); k.commit(); k.close()
        a=[BIN,'backup','restore','--input',p,'--data-dir',N,'--config',N+'.toml','--confirm-restore']
        if t0 is None: t=time.time(); subprocess.run(a,capture_output=True); t0=time.time()-t; print('restauração inteira: %.1f s'%t0); continue
        d=random.uniform(t0*.3,t0*.99); q0=subprocess.Popen(a,stdout=subprocess.PIPE,stderr=subprocess.STDOUT); time.sleep(d); q0.kill(); q0.communicate()
        name=lambda: q(N,'select name from branches where id=1')[0][0]
        try: st='banco presente, unidade '+name()
        except Exception as e: st='banco: '+str(e)[:60]
        v=seen(N); r=run('backup','recover-restore','--data-dir',N,'--config',N+'.toml','--confirm-restore'); w=seen(N)
        try: nm=name(); fl=full(N)
        except Exception as e: nm='?'; fl=str(e)
        print('corte aos %.2f s (%.0f%%): %s | ligar: %s | recuperar: %s | depois: %s, unidade %s, %s'%(d,100*d/t0,st,v,tell(r)[1][:110],w,nm,fl))
if __name__=='__main__':
    a=sys.argv[1]; {'novo':case_novo,'estragada':case_estragada}[a]() if a in('novo','estragada') else case_cortada(int(a))
````

</details>

<details><summary><code>exp_restore2.py</code>: E-1, com e sem a senha</summary>

````python
"""New computer: the backup of a library with e-mail, restored with and without the password at hand."""
from exp_restore import *
O=cp('origem2','/home/user/audit/lib/dinheiro'); open(O+'/elzevir.toml','w').write('[library]\ntime_zone = "America/Sao_Paulo"\n[notices.email]\nfrom = "biblioteca@example.org"\nhost = "127.0.0.1"\nport = 2525\nsecurity = "none"\nuser = "biblioteca"\npassword_env = "SENHA_CORREIO"\n')
os.environ.pop('SENHA_CORREIO',None)
def pub(D):
    s=Server(D,cfg=D+'.toml')
    if not s.alive(): return 'NÃO liga: '+s.out().strip().splitlines()[-1][:300]
    try: c=Client(s.base,'admin'); r=c.get('/search?q=rio'); return 'liga em %.1f s; equipe entra; busca "rio": %s; '%(s.ready,re.search(r'(\d+) (?:resultado|título|obra)',text(r.text)) and re.search(r'(\d+) (?:resultado|título|obra)[a-z]*',text(r.text)).group(0))+health(D,s) if False else 'liga em %.1f s; equipe entra; busca "rio": %s'%(s.ready,(re.search(r'\d+ (?:resultado|título|obra)\w*',text(r.text)) or [''])[0])
    finally: s.term()
print('desligada, sem a senha, fazer cópia:',tell(run('backup','now','--config',O+'.toml'))); os.environ['SENHA_CORREIO']='x'; r=run('backup','now','--config',O+'.toml'); print('com a senha:',tell(r)); p=arts(O)[-1]
N='/home/user/audit/lib/rs_nova2'; novo(N,'Biblioteca Nova'); os.environ.pop('SENHA_CORREIO'); print('restaurar sem a senha:',tell(rest(p,N))); os.environ['SENHA_CORREIO']='qualquer'; r=rest(p,N); print('restaurar com a variável:',tell(r)); print('config depois:',open(N+'.toml').read().replace('\n',' | ')[:320])
os.environ.pop('SENHA_CORREIO'); print('ligar sem a senha:',pub(N)); os.environ['SENHA_CORREIO']='qualquer'; print('ligar com a variável:',pub(N)); print(full(N))
print('a origem ainda está inteira:',full(O))
````

</details>

<details><summary><code>exp_rehearse.py</code>: E-1, ensaio do servidor contra outro computador</summary>

````python
"""The server rehearses the restore with the secret at hand and says it is fine; a new computer, without it, refuses the same copy."""
from exp_restore import *
O='/home/user/audit/lib/rs_origem2'; os.environ['SENHA_CORREIO']='x'; s=Server(O,cfg=O+'.toml'); c=Client(s.base,'admin'); r=c.post('/equipe/admin/tarefas',{'tarefa':'21'}); t=time.time()
def H(): x=re.sub(r'\s+',' ',c.soup('/equipe/admin/saude').select_one('main').get_text(' ',strip=True)); i=x.find('Ensaio de restauração'); return x[i:i+230]
while time.time()-t<40 and 'Ainda não rodou' in H(): time.sleep(1)
print('depois de %.0f s:'%(time.time()-t),H()); s.term()
os.environ.pop('SENHA_CORREIO'); N='/home/user/audit/lib/rs_nova3'; novo(N,'Computador novo'); print('a mesma cópia em outro computador:',tell(rest(arts(O)[-1],N)))
````

</details>

<details><summary><code>exp_restload.py</code>: as cópias feitas durante a gravação</summary>

````python
"""The copies made while the desk was writing: are they whole?"""
from exp_restore import *
def one(k,p):
    N='/home/user/audit/lib/rl_%d'%k; novo(N,'Alvo %d'%k); r=rest(p,N); c=db(N)
    print(os.path.basename(p)[:20],tell(r)[0],'| integridade',c.execute('pragma integrity_check').fetchone()[0],'| chaves quebradas',len(c.execute('pragma foreign_key_check').fetchall()),'| trilha',c.execute('select count(*),max(seq) from audit_log').fetchone()[:],'| empréstimos',c.execute('select count(*) from loans').fetchone()[0],'|',seen(N))
if __name__=='__main__':
    for k,p in enumerate(sorted(glob.glob('/home/user/audit/lib/bk_escrevendo/backups/*.zst'))): one(k,p)
````

</details>

<details><summary><code>exp_cloud.py</code>: E-6, pasta remota com erros e internet lenta</summary>

````python
"""A WebDAV folder over TLS (localhost) that misbehaves; run as an ordinary account, like the service."""
from exp_backup import *
import fakes2, ssl, pty, select
CA='/home/user/audit/tls/ca.pem'; W=['setpriv','--reuid','bib','--regid','bib','--clear-groups','env','HOME=/home/bib','SSL_CERT_FILE='+CA]
class DavTls(fakes2.Dav):
    """bps: bytes per second taken from an upload; cut_get: closes a download after n bytes; full: 507 after n bytes stored"""
    def __init__(self,**m):
        super().__init__(**m); c=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); c.load_cert_chain('/home/user/audit/tls/srv.pem','/home/user/audit/tls/srv.key'); self.h.socket=c.wrap_socket(self.h.socket,server_side=True); H=self.h.RequestHandlerClass; outer=self; old=H.handle_one
        def handle_one(s,verb):
            m=outer.mode
            if verb=='PUT' and m.get('bps'):
                n=int(s.headers.get('Content-Length') or 0); got=0; t=time.time(); outer.log.append((verb,s.path,{}))
                try:
                    while got<n:
                        d=s.rfile.read(min(16384,n-got)); 
                        if not d: outer.cuts=getattr(outer,'cuts',0)+1; return
                        got+=len(d); outer.buf=getattr(outer,'buf',b'')+d; time.sleep(max(0,got/m['bps']-(time.time()-t)))
                except OSError: outer.cuts=getattr(outer,'cuts',0)+1; return
                outer.files[s.path]=outer.buf; outer.buf=b''; return s.end(201)
            if verb=='PUT' and m.get('quota') is not None and sum(len(v) for v in outer.files.values() if isinstance(v,bytes))+int(s.headers.get('Content-Length') or 0)>m['quota']: s.rfile.read(int(s.headers.get('Content-Length') or 0)); return s.end(507)
            if verb=='GET' and m.get('cut_get') and s.path in outer.files:
                b=outer.files[s.path]; s.send_response(200); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b[:m['cut_get']]); s.close_connection=True; s.connection.close(); return
            if verb=='PUT' and m.get('store_partial') is not None:
                outer.files[s.path]=s.rfile.read(m['store_partial']); s.close_connection=True; s.connection.close(); return
            return old(s,verb)
        H.handle_one=handle_one
def cmd(*a,**k): t=time.time(); r=subprocess.run([*W,BIN,*a],capture_output=True,text=True,**k); return r.returncode,(r.stdout+r.stderr).strip().replace('\n',' / ')[:260],'%.1f s'%(time.time()-t)
def configure(D,url,pw='senha-ficticia',*x):
    pid,fd=pty.fork()
    if pid==0: os.execvp(W[0],[*W,BIN,'storage','--data-dir',D,'configure','--endpoint',url,'--username','biblioteca',*x])
    out=b''; sent=False; t=time.time()
    while time.time()-t<30:
        r,_,_=select.select([fd],[],[],.5)
        if r:
            try: d=os.read(fd,4096)
            except OSError: break
            if not d: break
            out+=d
            if b'password' in out and not sent: os.write(fd,(pw+'\n').encode()); sent=True
    return os.waitstatus_to_exitcode(os.waitpid(pid,0)[1]),out.decode(errors='replace').replace('\r\n',' / ')[-200:]
def lib(tag):
    D='/home/bib/lib/cl_'+tag; subprocess.run(['rm','-rf',D]); clone(SRC,D); subprocess.run(['chown','-R','bib:bib',D,D+'.toml'],check=True); return D
def f(tag,mb): p='/home/bib/lib/arq_%s_%s'%(tag,mb); open(p,'wb').write(os.urandom(int(mb*1e6))); subprocess.run(['chown','bib:bib',p]); return p
def names(d): return [(k.split('/')[-1][:10]+'…'+k.split('/')[-1][64:],len(v)) for k,v in d.files.items()]
def put(D,p): return cmd('storage','--data-dir',D,'put',p)
def case_erros():
    D=lib('erros'); d=DavTls(); u='https://127.0.0.1:%d/copias'%d.port; d.dirs.add('/copias'); d.dirs.add('/copias/'); print('configurar:',configure(D,u)); p=f('e',2)
    print('enviar:',put(D,p),names(d)); n=len(d.log); print('enviar de novo:',put(D,p),'gravações novas',sum(1 for x in d.log[n:] if x[0]=='PUT'))
    dig=[k for k in d.files][0].split('/')[-1]; print('baixar:',cmd('storage','--data-dir',D,'get',dig,'/home/bib/lib/volta1'))
    for tag,m in (('senha errada (401)',dict(status=401)),('sem permissão (403)',dict(status=403)),('erro do servidor (500)',dict(status=500)),('muitos pedidos (429)',dict(status=429)),('conta cheia (507)',dict(quota=1))):
        d.mode.clear(); d.mode.update(m); print('%-24s'%tag,put(D,f('e',1.1)))
    d.mode.clear(); d.mode['store_partial']=300000; p=f('e',1.2); print('conexão cortada, servidor guarda o pedaço:',put(D,p),names(d)[-1:]); d.mode.clear(); print('tentar de novo o mesmo arquivo:',put(D,p))
    d.mode['cut_get']=500000; print('baixar com corte:',cmd('storage','--data-dir',D,'get',dig,'/home/bib/lib/volta2'),'sobrou arquivo?',[x for x in os.listdir('/home/bib/lib') if 'volta2' in x or 'partial' in x]); d.mode.clear()
    k=[k for k in d.files if k.endswith(dig)][0]; b=bytearray(d.files[k]); b[1000]^=1; d.files[k]=bytes(b); print('baixar arquivo mudado lá fora:',cmd('storage','--data-dir',D,'get',dig,'/home/bib/lib/volta3'),os.path.exists('/home/bib/lib/volta3')); d.stop(); d.h.server_close(); print('servidor desligado:',put(D,f('e',1.3)))
    blob=open(D+'/object-storage.json').read(); print('guardado:',blob[:200],[ (x,oct(os.stat(D+'/'+x).st_mode)[-3:]) for x in os.listdir(D) if 'webdav' in x or 'storage' in x])
def case_lenta(kbps,mb,times):
    D=lib('lenta%d'%kbps); d=DavTls(); d.dirs.update({'/copias','/copias/'}); print('configurar:',configure(D,'https://127.0.0.1:%d/copias'%d.port)); d.mode['bps']=kbps*1000; p=f('l%d'%kbps,mb)
    for i in range(times): print('internet de %.1f Mbit/s, arquivo de %.0f MB, tentativa %d:'%(kbps*8/1000,mb,i+1),put(D,p),'no servidor:',names(d),'cortes',getattr(d,'cuts',0))
def case_pendurada():
    D=lib('pend'); d=DavTls(); d.dirs.update({'/copias','/copias/'}); print('configurar:',configure(D,'https://127.0.0.1:%d/copias'%d.port)); d.mode['hang']=True; print('servidor que não responde:',put(D,f('p',1)))
if __name__=='__main__':
    a=sys.argv[1]
    if a=='erros': case_erros()
    elif a=='pendurada': case_pendurada()
    else: case_lenta(int(a),float(sys.argv[2]),int(sys.argv[3]))
````

</details>

<details><summary><code>exp_cloud2.py</code>: cópia diária programada</summary>

````python
"""The daily copy that leaves the computer: runs once, survives a restart, and what the staff read when it fails."""
from exp_cloud import *
import datetime
def health_text(s):
    c=Client(s.base,'admin'); S=re.sub(r'\s+',' ',BeautifulSoup(c.get('/equipe/admin/saude').text,'lxml').select_one('main').get_text(' ',strip=True)); i=S.find('Cópia de segurança'); return S[i:i+900]
def daily(tag,**mode):
    D=lib('dia_'+tag); d=DavTls(); d.dirs.update({'/copias','/copias/'}); print('configurar:',configure(D,'https://127.0.0.1:%d/copias'%d.port,'senha-ficticia','--copy-daily-backups'))
    s=Server(D,cfg=D+'.toml',wrap=W); now=datetime.datetime.now(datetime.timezone.utc)+datetime.timedelta(seconds=62 if datetime.datetime.now().second>52 else 60); d.mode.update(mode)
    print('programar:',cmd('operations','--data-dir',D,'policy','--keep','7','--hour',str(now.hour),'--minute',str(now.minute),'--time-zone','UTC')[1][-160:]); t=time.time()
    def js(): 
        r=cmd('operations','--data-dir',D,'list'); 
        try: return [(j['task']['type'],j['state'],j.get('storage_failure'),j.get('at','')[11:19]) for j in json.loads(subprocess.run([*W,BIN,'operations','--data-dir',D,'list'],capture_output=True,text=True).stdout)['jobs']]
        except Exception: return [r]
    while time.time()-t<85:
        J=js()
        if len(J)>=2 and all(j[1] not in('queued','running') for j in J): break
        time.sleep(1)
    print('tarefas:',J,'na pasta remota:',names(d)); print('SAÚDE:',health_text(s)); s.term(); s=Server(D,cfg=D+'.toml',wrap=W); time.sleep(4); print('ligada de novo no mesmo dia:',js(),'na pasta remota:',len(d.files)); s.term()
    print('no log:',[ {k:v for k,v in l['fields'].items() if k not in('institution','instance')} for l in (json.loads(x) for f in glob.glob(D+'/logs/*.jsonl') for x in open(f)) if re.search('backup|storage|copy|job|operation',str(l['fields'].get('event')))][-6:])
if __name__=='__main__': daily(sys.argv[1],**({'status':401} if sys.argv[1]=='401' else {'quota':1} if sys.argv[1]=='cheia' else {}))
````

</details>

<details><summary><code>exp_nobackup.py</code>: E-10, biblioteca nova</summary>

````python
"""A new library: does anyone tell the staff that there is no backup?"""
from h import *; from setup_lib import make
D='/home/user/audit/lib/nova_sem_copia'; shutil.rmtree(D,ignore_errors=True); make(D,'Biblioteca Nova'); s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
for p in ('/equipe','/equipe/admin','/equipe/admin/saude','/equipe/admin/tarefas'):
    t=re.sub(r'\s+',' ',c.soup(p).select_one('main').get_text(' ',strip=True)); print(p,'->',[x.strip()[:230] for x in re.findall(r'[^.]*[Cc]ópias? de segurança[^.]*\.',t)][:4] or 'nada sobre cópia')
s.term()
````

</details>

<details><summary><code>exp_secretcopy.py</code>: chaves fora da cópia e o texto de um e-mail</summary>

````python
"""Do the AI key and the cloud password go inside a backup? And what does an e-mail notice carry?"""
import sys; sys.path.append("/home/user/audit/venv/lib/python3.13/site-packages")
import h as _h
from h import *; import glob, fakes2, exp_mail as em; from fakeai import KEY
import zstandard, io
def inside(p):
    d=zstandard.ZstdDecompressor(max_window_size=2**27).stream_reader(open(p,'rb')).read(); return d
D='/home/user/audit/lib/ia_sai'; r=run('backup','now','--config',D+'.toml'); print(r.returncode,(r.stdout+r.stderr)[:160]); p=sorted(glob.glob(D+'/backups/*.zst'),key=os.path.getmtime)[-1]; b=inside(p)
print('tamanho aberto',len(b),'| chave da IA dentro:',KEY.encode() in b,'| nome ai-key:',b'ai-key' in b,'| nome do leitor legível:',b'Sobrenomeraro' in b)
C='/home/bib/lib/cl_dia_boa'; q0=sorted(glob.glob(C+'/backups/*.zst'))[-1]; b=inside(q0); print('nuvem: senha dentro da cópia:',b'senha-ficticia' in b,'| webdav-credentials:',b'webdav-credentials' in b)
import exp_mail as em, email, email.policy
D='/home/user/audit/lib/correio_amostra'; em.clone(em.B,D); srv=fakes2.Smtp(); em.cfg(D,srv.port); s=Server(D,cfg=D+'.toml'); t=time.time()
while time.time()-t<8 and not srv.messages: time.sleep(.2)
s.term(); m=srv.messages[0]; raw=m[2] if len(m)>2 else m[-1]; e=email.message_from_bytes(raw if isinstance(raw,bytes) else raw.encode(),policy=email.policy.default)
print('E-MAIL:',{k:v for k,v in e.items()}); print(e.get_body().get_content()[:700]); srv.stop()
````

</details>

<details><summary><code>fakeai.py</code>: provedor de IA fictício</summary>

````python
"""A fictional AI provider on this machine (Chat Completions). It records everything it receives and can fail in several ways."""
import json, ssl, threading, time, http.server
KEY='sk-ficticia-0123456789-NAO-E-REAL-ABCD'
class Ia:
    def __init__(self, **mode):
        self.mode=dict(mode); self.seen=[]; self.calls=[]; self.dropped=0; me=self
        class H(http.server.BaseHTTPRequestHandler):
            protocol_version='HTTP/1.1'
            def log_message(self,*a): pass
            def out(self,code,body,kind='application/json',extra=()):
                b=body if isinstance(body,bytes) else json.dumps(body).encode()
                self.send_response(code); self.send_header('Content-Type',kind); self.send_header('Content-Length',str(len(b)))
                for k,v in extra: self.send_header(k,v)
                self.send_header('Connection','close'); self.end_headers(); self.wfile.write(b); self.close_connection=True
            def handle_any(self,body):
                me.seen.append({'t':time.time(),'path':self.path,'headers':dict(self.headers),'body':body.decode('utf-8','replace')}); m=me.mode
                if m.get('hang'): 
                    t=time.time()
                    self.connection.settimeout(1)
                    while time.time()-t<m['hang']:
                        try:
                            if self.connection.recv(1)==b'': me.dropped+=1; break
                        except (TimeoutError,ssl.SSLError,OSError) as e:
                            if 'timed out' not in str(e): me.dropped+=1; break
                    self.close_connection=True; return
                if m.get('status'): return self.out(m['status'],{'error':{'message':'texto do provedor que nao deve ir para a tela nem para o log','type':'x'}},extra=(('Retry-After','20'),) if m['status']==429 else ())
                if m.get('garbage'): return self.out(200,b'<html>pagina de manutencao</html>','text/html')
                if self.path.endswith('/models'): return self.out(200,{'object':'list','data':[{'id':'modelo-ficticio'},{'id':'modelo-ficticio-mini'}]})
                b=json.loads(body); last=b['messages'][-1]; txt=last.get('content'); joined=json.dumps(b['messages'],ensure_ascii=False)
                use={'prompt_tokens':900,'completion_tokens':40}
                def say(t): return {'choices':[{'index':0,'finish_reason':'stop','message':{'role':'assistant','content':t}}],'usage':use}
                def call(name,args): return {'choices':[{'index':0,'finish_reason':'tool_calls','message':{'role':'assistant','content':None,'tool_calls':[{'id':'c%d'%len(me.seen),'type':'function','function':{'name':name,'arguments':json.dumps(args)}}]}}],'usage':use}
                tools=[t['function']['name'] for t in b.get('tools',[])]
                if 'connection_check' in tools: r=call('connection_check',{'word':'atlas'})
                elif isinstance(txt,list) and 'stripes' in joined: r=say('yellow, blue, red')
                elif isinstance(txt,list): r=say(open('/home/user/audit/elz/crates/elzevir-ai/tests/title-page.json').read())
                elif txt=='Reply with the single word: ready': r=say('ready')
                elif tools:
                    me.tools=b['tools']
                    if last['role']=='tool': r=say(m.get('final','Achei no acervo [r1].'))
                    elif me.calls: r=call(*me.calls.pop(0))
                    else: r=say('Resposta curta e ficticia.')
                else: r=say('{}')
                if m.get('drop'):
                    s='data: '+json.dumps({'choices':[{'index':0,'delta':{'role':'assistant','content':'Começo da resposta que cai '},'finish_reason':None}]},ensure_ascii=False)+'\n\n'
                    self.send_response(200); self.send_header('Content-Type','text/event-stream'); self.send_header('Transfer-Encoding','chunked'); self.end_headers(); e=s.encode(); self.wfile.write(b'%x\r\n'%len(e)+e+b'\r\n'); self.wfile.flush(); time.sleep(.5); self.close_connection=True; self.connection.close(); return
                self.out(200,r)
            def do_GET(self): self.handle_any(b'')
            def do_POST(self): self.handle_any(self.rfile.read(int(self.headers.get('Content-Length',0))))
        self.srv=http.server.ThreadingHTTPServer(('127.0.0.1',0),H); self.srv.daemon_threads=True
        self.srv.handle_error=lambda *a: None
        c=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); c.load_cert_chain('/home/user/audit/tls/ia.pem','/home/user/audit/tls/ia.key'); self.srv.socket=c.wrap_socket(self.srv.socket,server_side=True,do_handshake_on_connect=False)
        self.port=self.srv.server_address[1]; threading.Thread(target=self.srv.serve_forever,daemon=True).start()
    def env(self): return {'LD_PRELOAD':'/home/user/audit/shim/ia.so','IA_PORTA':str(self.port),'SSL_CERT_FILE':'/home/user/audit/tls/ca.pem'}
````

</details>

<details><summary><code>exp_ai.py</code>: peças do teste da IA</summary>

````python
"""The AI functions with a fictional provider: what leaves the library, and what the desk sees when the provider fails."""
import atexit
from h import *; from fakeai import *; from consist import clone
import io, threading, statistics, stat, glob
L='/home/user/audit/lib/'
class Desk(Client):
    def ai(self): s=self.soup('/equipe/admin/ia'); return s, int(s.find('input',{'name':'revision'})['value'])
    def head(self): return {'x-elzevir-csrf':self.csrf}
    def panel(self):
        r=self.get('/equipe/ia/assistente',headers=self.head()); m=re.search(r'name="destino" value="([^"]*)"',r.text); self.dest=m.group(1) if m else None; return r
    def ask(self,q,wait=130,**k):
        self.panel(); t=time.time(); r=self.s.post(self.base+'/equipe/ia/assistente',data={'pergunta':q,'destino':self.dest,**k},headers=self.head(),timeout=60)
        if r.status_code!=202: return r.status_code,text(r.text),time.time()-t
        return self.wait(t,wait)
    def wait(self,t,wait):
        while time.time()-t<wait:
            r=self.s.get(self.base+'/equipe/ia/assistente/resposta',params={'visto':0},headers=self.head(),timeout=60)
            if r.status_code!=202: return r.status_code,text(r.text),time.time()-t
            time.sleep(.2)
        return None,'(ainda esperando)',time.time()-t
def setup(D,ia,patrons=True):
    global _s
    s=Server(D,cfg=D+'.toml',env=ia.env(),wait=60); atexit.register(lambda: s.alive() and s.kill()); c=Desk(s.base,'admin'); _,rev=c.ai()
    r=c.post('/equipe/admin/ia/provedor',{'revision':rev,'preset':'other','name':'Provedor fictício','address':'https://ia.ficticia.example/v1/chat/completions','protocol':'chat-completions','key':KEY,'whose':'library'})
    _,rev=c.ai(); r=c.post('/equipe/admin/ia/modelos',{'revision':rev,'conversation':'modelo-ficticio','photos':'modelo-ficticio','suggestions':'modelo-ficticio','action':'test'})
    m=BeautifulSoup(r.text,'lxml').select_one('main'); 
    _,rev=c.ai(); r2=c.post('/equipe/admin/ia/funcoes',{'revision':rev,'conversation':'on','photos':'on','suggestions':'on'}); 
    if patrons: _,rev=c.ai(); c.post('/equipe/admin/ia/leitores',{'revision':rev,'offered':'on'})
    return s,c,re.sub(r'\s+',' ',m.get_text(' ',strip=True))
def photo(gps=True):
    from PIL import Image, ImageDraw
    im=Image.new('RGB',(900,1200),(240,238,230)); d=ImageDraw.Draw(im); [d.text((90,100+60*i),t,fill=(0,0,0)) for i,t in enumerate(['THE LIBRARY OF TIDES','ASTER VALE','ISBN 0-306-40615-2'])]
    ex=Image.Exif(); ex[0x010e]='SEGREDO-EXIF-DESCRICAO'; ex[0x013b]='SEGREDO-EXIF-AUTOR'; ex[0x0110]='SEGREDO-EXIF-CELULAR'
    if gps: g=ex.get_ifd(0x8825); g[1]='S'; g[2]=(23.0,33.0,1.0); g[3]='W'; g[4]=(46.0,38.0,2.0); ex[0x8825]=g
    b=io.BytesIO(); im.save(b,'JPEG',exif=ex,comment=b'SEGREDO-COMENTARIO',quality=85); return b.getvalue()
def upload(c,p):
    t=time.time(); r=c.s.post(c.base+'/equipe/acervo/captura/fotos',files={'photo':('capa.jpg',p,'image/jpeg')},headers=c.head(),timeout=130); return r.status_code,(r.text if 'json' in r.headers.get('content-type','') else text(r.text))[:300],round(time.time()-t,2)
def personal(D):
    out=set()
    c=db(D)
    for t in ('patrons','staff_accounts'):
        for r in c.execute('select * from '+t):
            for k in r.keys():
                v=r[k]
                if isinstance(v,str) and len(v)>=5 and k not in('created_at','updated_at','locale','state','status') and not re.match(r'^\d{4}-\d\d-\d\d',v): out.add((t+'.'+k,v))
    return out
````

</details>

<details><summary><code>exp_ai_out.py</code>: o que sai para a IA</summary>

````python
from exp_ai import *
D=L+'ia_sai'; clone(L+'dinheiro',D)
c=db(D,ro=False); c.execute("update patrons set cpf='52998224725',email='ana.ficticia@exemplo.example',phone='+5511955550101',mobile_number='+5511955550102',address='Rua Imaginária 77, Bairro Inventado',staff_note='OBSERVACAO-SIGILOSA-DO-LEITOR',surname='Sobrenomeraro',first_name='Prenomeraro' where id=1"); c.commit(); c.close()
ia=Ia(); s,c,teste=setup(D,ia); i=teste.find('modelo-ficticio'); print('TESTE:',teste[max(0,i-300):i+900]); print('pedidos do teste:',[(x['path'],x['body'][:0] or len(x['body'])) for x in ia.seen]); n=len(ia.seen)
print('papel:',c.panel().status_code,c.dest)
tt=[a.get_text(' ',strip=True) for a in c.soup('/search?q=livro').select('a[href^=\"/record/\"]')][:2] or [a.get_text(' ',strip=True) for a in c.soup('/search?q=a').select('a[href^=\"/record/\"]')][:2]; print('título usado:',tt); w=(tt or ['livro'])[0]
ia.calls=[('search_catalog',{'conditions':[{'field':'any','text':w}]})]; print('ACERVO:',c.ask('Temos '+w+'?'))
print('ferramentas:',[t['function']['name'] for t in getattr(ia,'tools',[])])
print('   volta da busca:',[json.loads(x['body'])['messages'][-1]['content'][:600] for x in ia.seen[n:] if json.loads(x['body'])['messages'][-1]['role']=='tool'])
ia.calls=[('patron_situation',{'patron':'p1'})]; k=len(ia.seen); print('LEITOR:',c.ask('Este leitor deve alguma coisa?',leitor=1)); print('   voltou:',[json.loads(x['body'])['messages'][-1]['content'][:900] for x in ia.seen[k:]])
k=len(ia.seen); p=photo(); print('foto enviada:',len(p),'bytes, GPS:',b'SEGREDO' in p); print('FOTO:',upload(c,p))
import base64
for x in ia.seen[k:]:
    m=re.search(r'data:image/jpeg;base64,([^"]+)',x['body']); j=base64.b64decode(m.group(1)) if m else b''; print('   imagem que saiu:',len(j),'bytes; SEGREDO:',b'SEGREDO' in j,'Exif:',b'Exif' in j, 'GPS bytes:', b'GPS' in j); print('   texto junto:',re.sub(r'data:image[^"]+','…',x['body'])[:400])
s.term()
allout=' '.join(x['body'] for x in ia.seen)+' '.join(json.dumps(x['headers']) for x in ia.seen)
P=personal(D); print('valores pessoais conferidos:',len(P),'que saíram:',sorted({(k,v) for k,v in P if v in allout})[:20])
name=q(D,"select name from branches")[:3]; print('nome da biblioteca/unidade saiu?',[(n[0],n[0] in allout) for n in name]); print('cabeçalhos:',{k:(v if k.lower()!='authorization' else 'Bearer …') for k,v in ia.seen[-1]['headers'].items()})
raw=b''.join(open(f,'rb').read() for f in glob.glob(D+'/logs/*')); print('chave no log:',KEY.encode() in raw,'texto da pergunta no log:',w.encode() in raw); dbraw=b''.join(open(f,'rb').read() for f in glob.glob(D+'/elzevir.db*')); print('chave no banco:',KEY.encode() in dbraw,'; pergunta no banco:',('Temos '+w).encode() in dbraw)
for f in glob.glob(D+'/ai-key*'): print(os.path.basename(f),oct(stat.S_IMODE(os.stat(f).st_mode)))
print('trilha:',q(D,"select kind,substr(command,1,200) from audit_log where kind like 'ai%' or kind like '%capture%' or kind like '%assist%' order by seq desc limit 12"))
print('eventos do log de IA:',sorted({(json.loads(l)['level'],json.loads(l)['fields'].get('event')) for f in glob.glob(D+'/logs/*') for l in open(f) if re.search('ai\\.|assist|capture',l)}))
````

</details>

<details><summary><code>exp_ai_fail.py</code>: IA recusando, caindo e muda</summary>

````python
from exp_ai import *
D=L+'ia_falha'; clone(L+'dinheiro',D); ia=Ia(); s,c,teste=setup(D,ia)
desk=Client(s.base,'admin'); stop=[]; T=[]
def pace():
    while not stop:
        t=time.time(); desk.get('/equipe/leitores/21'); desk.get('/search?q=rio'); T.append((time.time(),(time.time()-t)*1000)); time.sleep(.15)
def med(a,b): x=[v for t,v in T if a<=t<=b]; return 'balcão+OPAC: mediana %.0f ms, pior %.0f ms (%d idas)'%(statistics.median(x),max(x),len(x)) if x else '-'
threading.Thread(target=pace,daemon=True).start(); time.sleep(3); print('sem IA em uso ->',med(0,1e12))
def last(t): return t.split('Você perguntou:')[-1].strip()
for name,m in [('401 chave recusada',{'status':401}),('402 sem crédito',{'status':402}),('403',{'status':403}),('404 modelo não existe',{'status':404}),('429 muitas perguntas',{'status':429}),('500',{'status':500}),('503',{'status':503}),('página HTML no lugar',{'garbage':1}),('cai no meio',{'drop':1})]:
    ia.mode.clear(); ia.mode.update(m); k=len(ia.seen); a=time.time(); r=c.ask('Pergunta curta %s?'%name[:3]); print(name,'->',r[0],'%.1f s'%r[2],'| pedidos ao provedor:',len(ia.seen)-k,'|',last(r[1])[:330]); 
ia.mode.clear(); k=len(ia.seen); r=c.ask('E agora, funciona?'); print('de volta ao normal ->',r[0],'%.1f s'%r[2],last(r[1])[:120])
ia.mode.update({'hang':200}); a=time.time(); r=c.ask('Pergunta que nunca volta?',wait=15); print('mudo, 15 s ->',last(r[1])[:200],'|',med(a,time.time())); d=ia.dropped; t=time.time(); x=c.s.post(c.base+'/equipe/ia/assistente/parar',headers=c.head()); r=c.wait(t,10); time.sleep(1.5); print('Parar ->',x.status_code,'%.1f s'%r[2],last(r[1])[:220],'| conexão com o provedor fechada:',ia.dropped-d)
k=len(ia.seen); p=photo()
for name,m in [('foto 401',{'status':401}),('foto 429',{'status':429}),('foto 500',{'status':500}),('foto página HTML',{'garbage':1})]:
    ia.mode.clear(); ia.mode.update(m); print(name,'->',upload(c,p))
ia.mode.clear(); ia.srv.shutdown(); ia.srv.server_close(); r=c.ask('Provedor fora do ar?'); print('fora do ar ->',r[0],'%.1f s'%r[2],last(r[1])[:330]); print('foto fora do ar ->',upload(c,p)); a=c.soup('/equipe/admin/ia'); m=re.sub(r'\s+',' ',a.select_one('main').get_text(' ',strip=True)); print('CENTRAL:',m[:420]); print('uso de hoje:',re.sub(r'\s+',' ',c.soup('/equipe/admin/ia/uso').select_one('main').get_text(' ',strip=True))[:700])
h=text(c.get('/equipe/admin/saude').text); print('saúde fala de IA?',re.findall(r'[^.]*\b(?:IA|inteligência artificial|assistente)\b[^.]*\.',h)[:3])
stop.append(1); s.term(); raw=b''.join(open(f,'rb').read() for f in glob.glob(D+'/logs/*')); print('no log: chave',KEY.encode() in raw,'texto do provedor',b'texto do provedor' in raw,'eventos',sorted({(json.loads(l)['level'],json.loads(l)['fields'].get('event')) for f in glob.glob(D+'/logs/*') for l in open(f) if json.loads(l)['level']!='INFO'}))
print('trilha:',[json.loads(x[0]).get('outcome') for x in q(D,"select command from audit_log where kind in ('assistant.turn_finished','catalog.capture_finished') order by seq")])
````

</details>

<details><summary><code>exp_ai_hang.py</code>: IA muda até desistir</summary>

````python
"""A provider that never answers: when does the question give up, and what happens to a stop of the server meanwhile."""
from exp_ai import *
D=L+'ia_muda'+sys.argv[1]; clone(L+'dinheiro',D); ia=Ia(); s,c,teste=setup(D,ia); ia.mode['hang']=300
if sys.argv[1]=='espera': t=time.time(); r=c.ask('Pergunta que nunca volta?',wait=150); print('desistiu em %.0f s'%(r[2]),r[0],r[1][:300]); print('sessão ainda responde:',c.get('/equipe').status_code); print('parar o servidor: %.1f s'%s.term())
else:
    c.panel(); c.s.post(c.base+'/equipe/ia/assistente',data={'pergunta':'Nunca volta?','destino':c.dest},headers=c.head()); time.sleep(2); print('parar o servidor com pergunta e foto em andamento: '); threading.Thread(target=lambda: upload(c,photo()),daemon=True).start(); time.sleep(2); print('%s s'%s.term(wait=100))
````

</details>

<details><summary><code>exp_s3.py</code>: serviço de nuvem do tipo S3, de mentira</summary>

````python
"""A fake S3 service over TLS on this computer: good, refusing, full, slow, dead; and the backup of the library sent to it."""
import exp_cloud as X; from exp_cloud import *; from urllib.parse import urlparse,parse_qs
def err(code,msg): return ('<?xml version="1.0"?><Error><Code>%s</Code><Message>%s</Message></Error>'%(code,msg)).encode()
class S3(X.DavTls):
    """mode: refuse=(status,code), nobucket, hang, bps, cut_get, partial"""
    def __init__(self,**m):
        super().__init__(**m); H=self.h.RequestHandlerClass; o=self; old=H.handle_one
        def handle_one(s,verb):
            m=o.mode; u=urlparse(s.path); k=u.path; qs=parse_qs(u.query,keep_blank_values=True)
            if verb=='PUT' and m.get('bps'): return old(s,verb)
            o.log.append((verb,s.path,{h:s.headers.get(h) for h in('If-None-Match','Authorization','x-amz-content-sha256')})); body=s.rfile.read(int(s.headers.get('Content-Length') or 0)) if verb=='PUT' and not m.get('partial') else b''
            if m.get('hang'): time.sleep(3600)
            if m.get('refuse'): return s.end(m['refuse'][0],err(m['refuse'][1],'x'),Content_Type='application/xml')
            if m.get('nobucket'): return s.end(404,err('NoSuchBucket','x'),Content_Type='application/xml')
            if 'list-type' in qs:
                p=qs.get('prefix',[''])[0]; ks=[f[len('/copias-bib/'):] for f in o.files if f[len('/copias-bib/'):].startswith(p)]
                return s.end(200,('<?xml version="1.0"?><ListBucketResult><Name>copias-bib</Name><Prefix>%s</Prefix><KeyCount>%d</KeyCount><IsTruncated>false</IsTruncated>'%(p,len(ks))+''.join('<Contents><Key>%s</Key><LastModified>2026-12-31T00:00:00.000Z</LastModified><ETag>"x"</ETag><Size>%d</Size></Contents>'%(f,len(o.files['/copias-bib/'+f])) for f in ks)+'</ListBucketResult>').encode(),Content_Type='application/xml')
            if verb=='PUT':
                if m.get('partial'): o.files[k]=s.rfile.read(m['partial']); s.close_connection=True; s.connection.close(); return
                if m.get('put_refuse'): return s.end(m['put_refuse'][0],err(m['put_refuse'][1],'x'),Content_Type='application/xml')
                if s.headers.get('If-None-Match')=='*' and k in o.files: return s.end(412,err('PreconditionFailed','x'))
                o.files[k]=body; return s.end(200,ETag='"x"')
            if verb in('GET','HEAD'):
                if k not in o.files: return s.end(404,b'' if verb=='HEAD' else err('NoSuchKey','x'))
                b=o.files[k]; r=s.headers.get('Range'); 
                if verb=='HEAD': s.send_response(200); s.send_header('Content-Length',str(len(b))); s.send_header('ETag','"x"'); s.end_headers(); return
                if m.get('cut_get'): s.send_response(200); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b[:m['cut_get']]); s.close_connection=True; s.connection.close(); return
                if r: a,z=r.split('=')[1].split('-'); a=int(a); z=int(z) if z else len(b)-1; return s.end(206,b[a:z+1],Content_Range='bytes %d-%d/%d'%(a,min(z,len(b)-1),len(b)))
                return s.end(200,b)
            return s.end(405)
        H.handle_one=handle_one
def conf(D,d,bucket='copias-bib',pw='segredo-ficticio-s3'):
    pid,fd=pty.fork()
    if pid==0: os.execvp(W[0],[*W,BIN,'storage','--data-dir',D,'configure','--endpoint','https://127.0.0.1:%d'%d.port,'--username','CHAVEFICTICIA','--bucket',bucket])
    out=b''; sent=False; t=time.time()
    while time.time()-t<30:
        r,_,_=select.select([fd],[],[],.5)
        if r:
            try: x=os.read(fd,4096)
            except OSError: break
            if not x: break
            out+=x
            if out.rstrip().endswith(b':') and not sent: os.write(fd,(pw+'\n').encode()); sent=True
    else: os.kill(pid,9)
    return os.waitstatus_to_exitcode(os.waitpid(pid,0)[1]),out.decode(errors='replace').replace('\r\n',' / ')[-240:]
def puts(d,n=0): return sum(1 for x in d.log[n:] if x[0]=='PUT')
if __name__=='__main__':
    D=lib('s3'); d=S3(); print('configurar:',conf(D,d)); p=f('s',2); print('enviar 2 MB:',put(D,p),names(d)); n=len(d.log); print('  forma dos pedidos:',sorted({(x[0],x[1].split('?')[0][:14],x[2]['If-None-Match']) for x in d.log})[:6]); print('enviar de novo:',put(D,p),'gravações novas',puts(d,n))
    p20=f('s',20); print('enviar 20 MB:',put(D,p20),'gravações',puts(d,n))
    dig=[k for k in d.files][0].split('/')[-1]; print('baixar:',cmd('storage','--data-dir',D,'get',dig,'/home/bib/lib/s3volta1'))
    for tag,m in (('chave que não existe (403 InvalidAccessKeyId)',dict(refuse=(403,'InvalidAccessKeyId'))),('chave errada (403 SignatureDoesNotMatch)',dict(refuse=(403,'SignatureDoesNotMatch'))),('relógio errado (403 RequestTimeTooSkewed)',dict(refuse=(403,'RequestTimeTooSkewed'))),('balde sumiu (404 NoSuchBucket)',dict(nobucket=True)),('devagar demais (503 SlowDown)',dict(refuse=(503,'SlowDown'))),('erro interno (500)',dict(refuse=(500,'InternalError'))),('espaço no fim (507)',dict(put_refuse=(507,'InsufficientStorage'))),('teto de gasto (403 QuotaExceeded)',dict(put_refuse=(403,'QuotaExceeded'))),('grava sem permissão (403 AccessDenied)',dict(put_refuse=(403,'AccessDenied')))):
        d.mode.clear(); d.mode.update(m); print('%-46s'%tag,put(D,f('s',1.1)))
    d.mode.clear(); d.mode['partial']=300000; p=f('s',1.2); print('cai no meio e o serviço guarda o pedaço:',put(D,p),names(d)[-1:]); d.mode.clear(); print('  de novo:',put(D,p))
    d.mode['cut_get']=500000; print('baixar com corte:',cmd('storage','--data-dir',D,'get',dig,'/home/bib/lib/s3volta2'),'sobrou?',[x for x in os.listdir('/home/bib/lib') if 's3volta2' in x]); d.mode.clear()
    k=[k for k in d.files if k.endswith(dig)][0]; b=bytearray(d.files[k]); b[1000]^=1; d.files[k]=bytes(b); print('baixar arquivo mudado lá fora:',cmd('storage','--data-dir',D,'get',dig,'/home/bib/lib/s3volta3'),os.path.exists('/home/bib/lib/s3volta3'))
    print('segredo guardado:',[(x,oct(os.stat(D+'/'+x).st_mode)[-3:]) for x in os.listdir(D) if 'storage' in x or 'cred' in x],'| segredo nos pedidos?',any('segredo-ficticio-s3' in str(x) for x in d.log))
    d.stop() if hasattr(d,'stop') else None; d.h.server_close(); print('serviço desligado:',put(D,f('s',1.3)))
    D2=lib('s3b'); e=S3(); e.mode['nobucket']=True; print('configurar com balde que não existe:',conf(D2,e)); e.mode.clear(); e.mode['refuse']=(403,'InvalidAccessKeyId'); print('configurar com chave errada:',conf(D2,e))
````

</details>

<details><summary><code>exp_nobackup2.py</code>: E-10, o que a tela inicial e a Administração dizem</summary>

````python
"""E-10 again: everything the home page and the Administration page say, on a new library and after a backup that failed."""
from h import *; from setup_lib import make
D='/home/user/audit/lib/nova_sem_copia2'; shutil.rmtree(D,ignore_errors=True); make(D,'Biblioteca Nova'); s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin')
def show(tag):
    for p in ('/equipe','/equipe/admin','/equipe/admin/saude'):
        t=re.sub(r'\s+',' ',c.soup(p).select_one('main').get_text(' ',strip=True)); print(tag,p,'(%d letras)'%len(t),'->',[t[max(0,m.start()-120):m.end()+160] for m in re.finditer(r'[Cc]ópias?\b|[Bb]ackup|[Pp]end[eê]nc|precisa[m]? de aten',t)][:5] or 'nada')
show('nova:'); os.makedirs(D+'/backups',exist_ok=True); shutil.rmtree(D+'/backups'); open(D+'/backups','w').write('x'); r=run('backup','now','--config',D+'.toml'); print('cópia que falha:',r.returncode,(r.stdout+r.stderr).strip()[:160]); show('depois da falha:'); s.term()
````

</details>

## Parte 5: operação e recuperação

<details><summary><code>exp_dbdamage.py</code>: banco sumido, vazio, cortado e estragado</summary>

````python
"""What the server does when the database file is missing, cut, damaged, read only or already in use."""
from h import *; from consist import clone
import glob, random
SRC='/home/user/audit/lib/kill1'
def out(s): return s.out().split('=== start')[-1].strip().splitlines()[1:]
def tryit(tag,harm,wait=25):
    D='/home/user/audit/lib/dano_'+tag; clone(SRC,D); note=harm(D); s=Server(D,cfg=D+'.toml',wait=wait)
    if not s.alive(): print('##',tag,note or '','| NÃO liga em %.1f s, código %s:'%(s.ready,s.p.returncode),out(s)[-2:]); return D
    try:
        c=Client(s.base,'admin'); pages={}
        for p in ('/','/search?q=livro','/equipe/leitores','/equipe/admin/saude','/equipe/relatorios'):
            try: r=c.get(p); pages[p]=r.status_code
            except Exception as e: pages[p]=type(e).__name__
        h=re.sub(r'\s+',' ',c.soup('/equipe/admin/saude').select_one('main').get_text(' ',strip=True)); r=run('diagnose','--config',D+'.toml'); j=r.stdout.strip()[:700]
        print('##',tag,note or '','| liga em %.1f s'%s.ready,pages,'| registros',q(D,'select count(*) from bibframe_instances')[0] if False else '','\n   SAÚDE:',h[:330],'\n   diagnose:',j)
    except Exception as e: print('##',tag,'liga, mas:',str(e)[:300])
    finally: s.term()
    return D
def pages(D): return os.path.getsize(D+'/elzevir.db')//4096
def zero(n,where):
    def f(D):
        P=pages(D); random.seed(n); k=[max(2,int(P*where)+i) for i in range(n)]
        with open(D+'/elzevir.db','r+b') as x:
            for i in k: x.seek((i-1)*4096); x.write(b'\0'*4096)
        return '%d páginas zeradas em %d%% do arquivo'%(n,where*100)
    return f
CASES={
 'sumiu':lambda D: os.remove(D+'/elzevir.db'),
 'vazio':lambda D: open(D+'/elzevir.db','wb').close(),
 'metade':lambda D: os.truncate(D+'/elzevir.db',os.path.getsize(D+'/elzevir.db')//2),
 'meio':zero(3,.5),'comeco':zero(1,.0),'fim':zero(3,.9),
 'cabecalho':lambda D: open(D+'/elzevir.db','r+b').write(b'\0'*100) and None,
 'outra_coisa':lambda D: open(D+'/elzevir.db','wb').write(b'isto nao e um banco'*500) and None,
 'pasta_sumiu':lambda D: shutil.rmtree(D),
 'semindice':lambda D: shutil.rmtree(D+'/index'),
}
if __name__=='__main__':
    for k in sys.argv[1:]: tryit(k,CASES[k])
````

</details>

<details><summary><code>exp_restore_damaged.py</code>: O-1, restaurar por cima do banco estragado</summary>

````python
"""The database is damaged and there is a good backup. Does the restore work over it? Which way out works?"""
from exp_restore import *; from exp_dbdamage import CASES
import sys
SRC2='/home/user/audit/lib/dinheiro'
def prep2(tag): D='/home/user/audit/lib/rd_'+tag; clone(SRC2,D); r=run('backup','now','--config',D+'.toml'); return D,sorted(arts(D),key=os.path.getmtime)[-1]
def ok(D):
    try: return full(D)
    except Exception as e: return 'banco ainda ruim: '+str(e)[:60]
for k in sys.argv[1:]:
    D,p=prep2(k); base=ok(D); CASES[k](D); r=rest(p,D); print('##',k,'| restaurar por cima:',tell(r)[0],tell(r)[1][:200],'|',ok(D) if os.path.exists(D+'/elzevir.db') else 'sem banco')
    if r.returncode:
        for f in glob.glob(D+'/elzevir.db*'): os.rename(f,D+'-guardado-'+os.path.basename(f))
        r=rest(p,D); print('   tirando o arquivo estragado da pasta e restaurando:',tell(r)[0],tell(r)[1][:200],'|',ok(D) if os.path.exists(D+'/elzevir.db') else 'sem banco')
        if r.returncode:
            s=Server(D,cfg=D+'.toml'); v=s.alive(); s.term() if v else None; r=rest(p,D); print('   ligar vazio, desligar e restaurar:',tell(r)[0],tell(r)[1][:200],'|',ok(D))
    print('   depois:',seen(D),'| antes era',base)
````

</details>

<details><summary><code>exp_empty_rotate2.py</code>: O-2, cópias vazias expulsando as boas</summary>

````python
"""The database file disappears and the server starts with an empty library. Do the next copies push the good ones out?
The policy (keep 3) is set while the server is on, as the screen does."""
from exp_restore import *
D='/home/user/audit/lib/sumiu_rotacao2'; clone('/home/user/audit/lib/dinheiro',D)
import sys; sys.path.append('/home/user/audit/venv/lib/python3.13/site-packages'); import zstandard
def recs(p): b=zstandard.ZstdDecompressor(max_window_size=2**27).stream_reader(open(p,'rb')).read(); return 'cheia' if b.count(b'As nascentes')>5 else 'VAZIA'
def state(): return [(os.path.basename(p)[8:14],recs(p)) for p in sorted(arts(D),key=os.path.getmtime)]
s=Server(D,cfg=D+'.toml'); r=run('operations','--data-dir',D,'policy','--keep','3'); print('limite de 3 cópias:',r.returncode,(r.stdout+r.stderr).strip()[:200])
for i in range(3): bk(D)
print('três cópias boas:',state()); s.term(); os.remove(D+'/elzevir.db'); [os.remove(f) for f in glob.glob(D+'/elzevir.db-*')]
s=Server(D,cfg=D+'.toml'); print('sem o arquivo do banco: liga?',s.alive())
for i in range(3):
    r,dt=bk(D); print('cópia',i+1,'depois do sumiço (código %s):'%r.returncode,state())
s.term()
````

</details>

<details><summary><code>exp_update.py</code>: atualizações falsas: boa, que não liga e que estraga</summary>

````python
"""Bad updates of a personal installation, with a made-up package: fails to start, damages the data and fails, hangs, good one; and a cut in the middle."""
from exp_restore import *
import tarfile, hashlib, signal
U=os.environ.get('ELZ_UPD','/home/user/audit/upd'); TAG='v0.1.0-alpha.6'; NAME='elzevir-%s-x86_64-unknown-linux-musl.tar.gz'%TAG
ENV=dict(os.environ,LANG='pt_BR.UTF-8')
BAD={'nao_liga':'#!/bin/sh\n[ "$1" = --version ] && { echo "elzevir 0.1.0-alpha.6"; exit 0; }\nexit 1\n',
 'estraga_e_falha':'#!/bin/sh\n[ "$1" = --version ] && { echo "elzevir 0.1.0-alpha.6"; exit 0; }\nprintf lixo > "$ELZ_DATA/elzevir.db"\nexit 1\n',
 'trava':'#!/bin/sh\n[ "$1" = --version ] && { echo "elzevir 0.1.0-alpha.6"; exit 0; }\nexec sleep 300\n'}
def package(tag,script=None):
    """The package file and its list of hashes, as a release has."""
    d='%s/pkg_%s'%(U,tag); shutil.rmtree(d,ignore_errors=True); os.makedirs(d); p=d+'/'+NAME
    with tarfile.open(p,'w:gz',compresslevel=1,format=tarfile.USTAR_FORMAT) as t:
        f=d+'/elzevir' if script else U+'/elz6'
        if script: open(f,'w').write(script); os.chmod(f,0o755)
        i=t.gettarinfo(f,'elzevir'); i.mtime=int(i.mtime); t.addfile(i,open(f,'rb'))
    open(d+'/SHA256SUMS','w').write('%s  %s\n'%(hashlib.sha256(open(p,'rb').read()).hexdigest(),NAME)); return p,d+'/SHA256SUMS'
def install(tag):
    """Own program folder and own library, as a person who installed with the quick installer."""
    A='%s/app_%s'%(U,tag); D='/home/user/audit/lib/upd_%s'%tag; shutil.rmtree(A,ignore_errors=True); os.makedirs(A); shutil.copy(U+'/elz5',A+'/elzevir'); os.chmod(A+'/elzevir',0o755)
    clone('/home/user/audit/lib/dinheiro',D); open(D+'/server.toml','w').write('data_dir = "."\nlisten = "127.0.0.1:%d"\ninsecure_cookies = true\n'%freeport()); return A+'/elzevir',D
def freeport():
    import socket; s=socket.socket(); s.bind(('127.0.0.1',0)); p=s.getsockname()[1]; s.close(); return p
def sh(*a,timeout=200,env=None): r=subprocess.run(a,capture_output=True,text=True,timeout=timeout,env=env or ENV); return r.returncode,(r.stdout+r.stderr).strip()
def port(D): return re.search(r':(\d+)"',open(D+'/server.toml').read()).group(1)
def seen_now(exe,D):
    """What answers now: version, health and rows."""
    v=sh(exe,'--version')[1] if os.path.exists(exe) else 'PROGRAMA SUMIU'
    try: r=requests.get('http://127.0.0.1:%s/'%port(D),timeout=5); h='portal %d'%r.status_code
    except Exception as e: h='portal não responde'
    try: h+=', '+json.dumps({k:v for k,v in json.loads(sh(exe,'status','--data-dir',D)[1]).items() if k in('state','health')})[:200]
    except Exception as e: pass
    try: n=q(D,'select (select count(*) from audit_log),(select count(*) from items),(select count(*) from patrons)')[0]; ok=q(D,'pragma quick_check')[0][0]
    except Exception as e: n,ok='-',str(e)[:60]
    return dict(programa=v,saude=h,linhas=n,banco=ok)
def stop(exe,D): return sh(exe,'stop','--data-dir',D)
def left(exe,D): return sorted(os.listdir(os.path.dirname(exe))),[f for f in os.listdir(D+'/backups')] if os.path.isdir(D+'/backups') else []
def install(tag):
    """Own program folder and own library, as a person who installed with the quick installer."""
    A='%s/app_%s'%(U,tag); D='/home/user/audit/lib/upd_%s'%tag; shutil.rmtree(A,ignore_errors=True); os.makedirs(A); shutil.copy(U+'/elz5',A+'/elzevir'); os.chmod(A+'/elzevir',0o755)
    clone('/home/user/audit/lib/dinheiro',D)
    open(D+'/server.toml','w').write('[institution]\nname = "Biblioteca Fictícia Aurora"\n\n[server]\ndata_dir = "."\nlisten = "127.0.0.1:%d"\ninsecure_cookies = true\n\n[staff]\nmode = "same_address"\n'%freeport()); return A+'/elzevir',D
def port(D): return re.search(r'127\.0\.0\.1:(\d+)',open(D+'/server.toml').read()).group(1)
def case(tag,script=None,start=True):
    exe,D=install(tag); p,sums=package(tag,script); os.environ['ELZ_DATA']=ENV['ELZ_DATA']=D
    if start: print('liga em segundo plano:',sh(exe,'background','--config',D+'/server.toml'))
    a=seen_now(exe,D); print('antes: ',a); t=time.time()
    r=sh(exe,'update','--data-dir',D,'--version',TAG,'--package',p,'--checksums',sums); print('atualizar (%.1f s): código %s, texto: %s'%(time.time()-t,*r)); b=seen_now(exe,D); print('depois:',b); print('pasta do programa e cópias:',left(exe,D))
    return exe,D
if __name__=='__main__':
    for t in sys.argv[1:]:
        print('=====',t); exe,D=case(t,BAD.get(t)); print('para:',stop(exe,D))
````

</details>

<details><summary><code>exp_update_cut.py</code>: atualização cortada em cada fase</summary>

````python
"""The power goes off in the middle of an update: the updating process and the server are killed at each phase; then the ways back."""
from exp_update import *
def journal(A): return [f for f in glob.glob(A+'/.elzevir-update-*')]
def phase(A):
    for f in journal(A):
        try: return json.load(open(f)).get('phase')
        except Exception: return None
def cut(tag,stop_at,script=None,delay=0,after='recover'):
    exe,D=install('corte_'+tag); A=os.path.dirname(exe); p,sums=package(tag,script); os.environ['ELZ_DATA']=ENV['ELZ_DATA']=D
    sh(exe,'background','--config',D+'/server.toml'); a=seen_now(exe,D)
    u=subprocess.Popen([exe,'update','--data-dir',D,'--version',TAG,'--package',p,'--checksums',sums],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=ENV); t=time.time(); ph=None
    while u.poll() is None and time.time()-t<60:
        ph=phase(A)
        if ph==stop_at: break
        time.sleep(.002)
    time.sleep(delay); ph=phase(A); u.kill(); out=u.communicate()[0].strip()
    for pid in subprocess.run(['pgrep','-f',re.escape(D)],capture_output=True,text=True).stdout.split(): os.kill(int(pid),9)
    time.sleep(.3); print('--- corte na fase',ph,'| pasta do programa',sorted(os.listdir(A)))
    b=seen_now(exe,D); print('  logo depois do corte:',b)
    r=sh(exe,'background','--config',D+'/server.toml'); print('  ligar como sempre:',r,seen_now(exe,D)); 
    r=sh(exe,'update','--data-dir',D,'--version',TAG,'--package',p,'--checksums',sums); print('  tentar atualizar de novo:',r)
    r=sh(exe,'recover-update','--executable',exe,'--dry-run'); print('  recuperar, só mostrar:',r[0],r[1][:300])
    r=sh(exe,'recover-update','--executable',exe,'--confirm-recovery','--wait'); print('  recuperar:',r[0],r[1][-300:])
    print('  no fim:',seen_now(exe,D),left(exe,D)); print('  para:',stop(exe,D)); return exe,D
if __name__=='__main__':
    for a in sys.argv[1:]: t,_,k=a.partition(':'); cut(t,k,BAD.get(t))
````

</details>

<details><summary><code>exp_update_late.py</code>: O-3, recuperar dias depois</summary>

````python
"""Update cut by a power failure after the new program is in place. The library goes on working for days with the new version.
Later somebody runs the recovery the program asks for, with the server off. What happens to the work done since?"""
from exp_update_cut import *
import exp_update_cut as X
def late(tag,server_on):
    exe,D=install('tarde_'+tag); A=os.path.dirname(exe); p,sums=package('boa'); 
    sh(exe,'background','--config',D+'/server.toml')
    u=subprocess.Popen([exe,'update','--data-dir',D,'--version',TAG,'--package',p,'--checksums',sums],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=ENV); t=time.time()
    while u.poll() is None and time.time()-t<60 and phase(A)!='starting': time.sleep(.002)
    u.kill(); u.communicate()
    for pid in subprocess.run(['pgrep','-f',re.escape(D)],capture_output=True,text=True).stdout.split(): os.kill(int(pid),9)
    time.sleep(.3); print('---',tag,'| programa depois do corte:',sh(exe,'--version')[1]); print('  liga como sempre:',sh(exe,'background','--config',D+'/server.toml'),seen_now(exe,D)['saude'])
    base='http://127.0.0.1:%s'%port(D); c=Client(base,'admin'); r=c.get('/equipe/admin/saude'); print('  a tela de saúde fala da atualização interrompida?',bool(re.search('atualiza',text(r.text),re.I)))
    n=0
    for i in range(1,6):
        x=c.post('/equipe/leitores/%d/conta/debito'%i,dict(desk=1,send=secrets.token_hex(32),amount='7',reason='trabalho feito depois'),follow=False); n+=x.status_code==303
    a=q(D,'select (select count(*) from audit_log),(select count(*) from account_lines)')[0]; print('  trabalho feito depois do corte: %d cobranças; trilha e lançamentos:'%n,a)
    if not server_on: print('  desliga:',stop(exe,D))
    r=sh(exe,'recover-update','--executable',exe,'--dry-run'); print('  recuperar, só mostrar:',r)
    r=sh(exe,'recover-update','--executable',exe,'--confirm-recovery','--wait'); print('  recuperar com o servidor',('ligado' if server_on else 'desligado')+':',r); time.sleep(.5)
    b=q(D,'select (select count(*) from audit_log),(select count(*) from account_lines)')[0]; print('  depois:',seen_now(exe,D),'| trilha e lançamentos:',b,'| SUMIRAM %d lançamentos'%(a[1]-b[1]) if b[1]<a[1] else '| nada se perdeu')
    print('  pastas ao lado da biblioteca:',[f for f in os.listdir(os.path.dirname(D)) if os.path.basename(D) in f],'| cópias:',os.listdir(D+'/backups')); stop(exe,D); return exe,D
if __name__=='__main__': late('ligado',True); late('desligado',False)
````

</details>

<details><summary><code>exp_update_late2.py</code>: O-3 com o servidor ligado</summary>

````python
"""The same late recovery, with the server ON, when the cut came while the update was already going back (old program in place, journal says "recovering")."""
from exp_update_cut import *
def go():
    exe,D=install('volta'); A=os.path.dirname(exe); os.environ['ELZ_DATA']=ENV['ELZ_DATA']=D; p,sums=package('nao_liga',BAD['nao_liga']); sh(exe,'background','--config',D+'/server.toml')
    u=subprocess.Popen([exe,'update','--data-dir',D,'--version',TAG,'--package',p,'--checksums',sums],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=ENV); t=time.time(); old=os.path.getsize(U+'/elz5')
    while u.poll() is None and time.time()-t<60:
        try:
            if phase(A)=='recovering' and os.path.getsize(exe)==old: break
        except OSError: pass
        time.sleep(.001)
    u.kill(); u.communicate()
    for pid in subprocess.run(['pgrep','-f',re.escape(D)],capture_output=True,text=True).stdout.split(): os.kill(int(pid),9)
    time.sleep(.3); print('corte na fase',phase(A),'| programa',sh(exe,'--version')[1]); r=sh(exe,'background','--config',D+'/server.toml'); print('liga como sempre:',r,seen_now(exe,D)['saude'])
    if r[0]: r=sh(exe,'backup','recover-restore','--data-dir',D,'--confirm-recovery'); print('  pede recuperação da restauração:',r); return
    c=Client('http://127.0.0.1:%s'%port(D),'admin')
    for i in range(1,6): c.post('/equipe/leitores/%d/conta/debito'%i,dict(desk=1,send=secrets.token_hex(32),amount='7',reason='trabalho feito depois'),follow=False)
    a=q(D,'select count(*) from account_lines')[0][0]; r=sh(exe,'recover-update','--executable',exe,'--confirm-recovery','--wait'); b=q(D,'select count(*) from account_lines')[0][0]; print('recuperar com o servidor LIGADO:',r[0],r[1][-90:],'| lançamentos antes',a,'depois',b,'| SUMIRAM' if b<a else '| nada se perdeu'); stop(exe,D)
if __name__=='__main__': go()
````

</details>

<details><summary><code>exp_update_prev.py</code>: voltar pelo programa anterior</summary>

````python
"""The cut left a new program that cannot open. The previous one, kept beside it, gives the same command: does it bring the library back?"""
from exp_update_cut import *
for tag in('nao_liga','estraga_e_falha'):
    exe,D=install('ant_'+tag); A=os.path.dirname(exe); os.environ['ELZ_DATA']=ENV['ELZ_DATA']=D; p,sums=package(tag,BAD[tag]); sh(exe,'background','--config',D+'/server.toml'); a=q(D,'select count(*) from items')[0][0]
    u=subprocess.Popen([exe,'update','--data-dir',D,'--version',TAG,'--package',p,'--checksums',sums],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=ENV); t=time.time()
    while u.poll() is None and time.time()-t<60 and not(phase(A)=='starting' and os.path.getsize(exe)<1000): time.sleep(.001)
    u.kill(); u.communicate(); time.sleep(.3)
    for pid in subprocess.run(['pgrep','-f',re.escape(D)],capture_output=True,text=True).stdout.split(): os.kill(int(pid),9)
    prev=[f for f in glob.glob(A+'/elzevir-previous-*')]; print(tag,'| fase',phase(A),'| liga?',sh(exe,'background','--config',D+'/server.toml')[0]==0,'| programa anterior ao lado:',bool(prev))
    r=sh(prev[0],'recover-update','--executable',exe,'--confirm-recovery','--wait'); s=seen_now(exe,D); print('  recuperar pelo anterior:',r[0],r[1][-120:],'|',s,'| exemplares antes',a); stop(exe,D)
````

</details>

<details><summary><code>exp_update_hup.py</code>: fechar a janela no meio</summary>

````python
"""Closing the terminal window (SIGHUP) in the middle of `elzevir update`: is the update left pending?"""
from exp_update_cut import *
for i,stop_at in enumerate(('backed_up','swapping','starting')):
    exe,D=install('janela%d'%i); A=os.path.dirname(exe); p,sums=package('boa'); sh(exe,'background','--config',D+'/server.toml')
    u=subprocess.Popen([exe,'update','--data-dir',D,'--version',TAG,'--package',p,'--checksums',sums],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True,env=ENV,start_new_session=True); t=time.time()
    while u.poll() is None and time.time()-t<60 and phase(A)!=stop_at: time.sleep(.002)
    ph=phase(A); os.killpg(u.pid,signal.SIGHUP); u.communicate(); time.sleep(8); s=seen_now(exe,D)
    print('janela fechada na fase',ph,'| 8 s depois:',s['programa'],s['saude'],'| atualização pendente:',bool(journal(A))); print('  liga:',sh(exe,'background','--config',D+'/server.toml')[0],'| health:',seen_now(exe,D)['saude'])
    stop(exe,D); r=sh(exe,'recover-update','--executable',exe,'--confirm-recovery','--wait'); print('  recuperar desligado:',r[0],seen_now(exe,D)['programa'],seen_now(exe,D)['saude']); stop(exe,D)
````

</details>

<details><summary><code>exp_clock2.py</code>: O-4, data no futuro e no passado</summary>

````python
"""Wrong date at start (flat battery, or a hand that slipped), in a library that charges fines and erases long-expired patrons."""
from exp_clock import F, base; from h import *; import desk, glob
def state(D):
    n,t=q(D,"select count(*),coalesce(sum(amount),0) from account_lines where debit_type like '%OVERDUE%'")[0]
    return {'multas':(n,round(t,2)),'leitores com nome':q(D,"select count(*) from patrons where surname<>''")[0][0],'empréstimos':q(D,'select count(*) from loans')[0][0],'avisos na fila':q(D,'select count(*) from notices')[0][0]}
def at(D,when,lend=None,hold=5):
    s=Server(D,cfg=D+'.toml',env=dict(F,FAKETIME='@'+when)); time.sleep(hold); said=[]
    c=Client(s.base,'admin')
    if lend: r=desk.lend(c,30,lend,1); said.append('emprestou %s: %s'%(r.status_code,q(D,'select due from loans order by id desc limit 1')[0][0][:16]))
    h=re.sub(r'\s+',' ',c.soup('/equipe/admin/saude').select_one('main').get_text(' ',strip=True)); said+=re.findall(r'[^.]*(?:relógio|data errada|data do computador)[^.]*\.',h) or ['a Saúde não fala da data']; said.append(re.findall(r'\d+ partes? precisa[^.]*|Tudo[^.]*',h)[:1])
    s.term(); return said
if __name__=='__main__':
    tag,when=sys.argv[1:3]; D=base('b_'+tag); k=sqlite3.connect(D+'/elzevir.db')
    with k:
        k.execute("delete from account_offsets"); k.execute("delete from account_lines"); k.execute("insert or replace into circulation_rules (kind,value) values ('fine','1.00'),('chargeperiod','1'),('lengthunit','days')")
        k.execute("update patrons set expires='2027-12-31'")
    k.close(); open(D+'/elzevir.toml','w').write('[library]\ntime_zone = "America/Sao_Paulo"\n[privacy]\nanonymize_expired_days = 1095\n')
    at(D,'2026-12-31 10:00:00'); print('dia certo:',state(D)); free=q(D,'select barcode from items where id not in (select item_id from loans) and barcode is not null limit 1')[0][0]
    print('data errada',when,'->',at(D,when+' 10:00:00',lend=free if tag=='passado' else None),state(D)); print('data certa de novo ->',at(D,'2026-12-31 11:00:00'),state(D)); print('dia seguinte ->',at(D,'2027-01-01 10:00:00'),state(D))
````

</details>

<details><summary><code>exp_zone.py</code>: O-5, servidor em UTC</summary>

````python
"""A rented server has its clock in UTC. A library is created there and nobody chooses the time zone. What happens in the evening in Brazil?"""
from exp_restore import *
import desk
LF='/home/user/audit/venv/lib/python3.13/site-packages/libfaketime/vendor/libfaketime/src/libfaketime.so.1'
def at(D,utc): return Server(D,cfg=D+'.toml',env=dict(LD_PRELOAD=LF,FAKETIME='@'+utc,FAKETIME_DONT_FAKE_MONOTONIC='1',TZ='UTC'))
def go(zone):
    D='/home/user/audit/lib/fuso_'+('sem' if not zone else 'com'); clone('/home/user/audit/lib/dinheiro',D); k=sqlite3.connect(D+'/elzevir.db')
    with k: k.execute("delete from account_offsets"); k.execute("delete from account_lines"); k.execute("insert or replace into circulation_rules (kind,value) values ('fine','1.00'),('chargeperiod','1'),('lengthunit','days'),('issuelength','14')"); k.execute("update patrons set expires='2030-12-31'")
    k.close()
    if zone: open(D+'/elzevir.toml','w').write('[library]\ntime_zone = "%s"\n'%zone)
    free=[r[0] for r in q(D,'select barcode from items where id not in (select item_id from loans) and barcode is not null limit 2')]; print('=== fuso escolhido:',zone or 'nenhum (servidor em UTC)')
    s=at(D,'2027-03-01 18:00:00'); c=Client(s.base,'admin'); r=desk.lend(c,30,free[0],1); d=q(D,'select due from loans order by id desc limit 1')[0][0]; p=text(c.get('/equipe/leitores/30/circulacao').text); print(' empresta 1/3 às 15h de Brasília: vence',d,'| na tela:',re.findall(r'\d\d/\d\d/\d{4}[^A-Za-z]{0,8}',p)[:3])
    for page in ('/equipe','/equipe/admin','/equipe/admin/saude'): t=text(c.get(page).text); print('  ',page,'fala do fuso?',re.findall(r'[^.]{0,60}(?:fuso|horário de)[^.]{0,80}',t)[:2])
    s.term(); s=at(D,'2027-03-16 00:30:00'); c=Client(s.base,'admin'); time.sleep(4); r=desk.give_back(c,free[0],1); t=text(r.text) if r.status_code==200 else ''; print(' devolve em 15/3 às 21h30 de Brasília (dia do vencimento): código',r.status_code,'| atraso e multa:',q(D,'select account_type,debit_type,amount,outstanding from account_lines') if 'account_type' in [x[1] for x in q(D,'pragma table_info(account_lines)')] else q(D,'select debit_type,amount from account_lines')); print('   tela:',re.findall(r'[^.]{0,80}(?:atras|multa)[^.]{0,80}',t,re.I)[:2])
    r=desk.lend(c,31,free[1],1); print(' empresta em 15/3 às 21h30: vence',q(D,'select due from loans order by id desc limit 1')[0][0]); s.term()
if __name__=='__main__': go(None); go('America/Sao_Paulo')
````

</details>

<details><summary><code>exp_sudo2.py</code>: O-7</summary>

````python
"""One backup made with sudo while the service is stopped: does the service still make its own copies?"""
from exp_sudo import *
D=lib('sudo_c2'); r=run('backup','now','--config',D+'.toml'); print('cópia com sudo:',r.returncode); p=glob.glob(D+'/backups')[0]; print('pasta backups: dono',os.lstat(p).st_uid,oct(stat.S_IMODE(os.lstat(p).st_mode)))
s=Server(D,cfg=D+'.toml',wrap=W); c=Client(s.base,'admin'); c.post('/equipe/admin/tarefas',{'tarefa':'16'}); time.sleep(4); h=re.sub(r'\s+',' ',c.soup('/equipe/admin/saude').select_one('main').get_text(' ',strip=True)); i=h.find('Cópia de segurança A'); print('cópia pedida na tela, com o serviço:',h[i:i+420]); s.term()
j=json.load(open(D+'/operations-history.json'))['jobs'][-1]; print(j['state'],j.get('storage_failure'))
````

</details>

<details><summary><code>exp_stop_busy.py</code>: desligar gravando, importando e indexando</summary>

````python
"""Stop the server in the right way (SIGTERM, what systemd and the panel do) while work is under way: is anything left half done?"""
from consist import *; from setup_lib import make; import threading, secrets
B='/home/user/audit/lib/para_ocupado'
def base():
    D=B; make(D); from gen_bulk import bulk; open('/home/user/audit/data/one2.mrc','wb').write(bulk(1,start=900000,tag='ONE')); open('/home/user/audit/data/bulk3k.mrc','wb').write(bulk(3000,tag='P'))
    r=run('import','--data-dir',D,'--create-codes','/home/user/audit/data/one2.mrc'); return D
def n(D): return q(D,'select (select count(*) from instances),(select count(*) from items)')[0]
def imports():
    D=base(); r=run('import','stage','--data-dir',D,'--operator','1','/home/user/audit/data/bulk3k.mrc'); bid=re.search(r'\b([0-9a-f]{32})\b',r.stdout+r.stderr).group(1); r=run('import','preview','--data-dir',D,'--operator','1',bid); print('lote pronto',r.returncode,'| antes',n(D))
    for k,wait in enumerate((1.0,None)):
        s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin'); page=c.soup('/equipe/acervo/importar/'+bid); g=[f for f in page.select('main form') if (f.get('action') or '').endswith('/prever')]
        if g: r0=c.post(g[0].get('action'),{i.get('name'):i.get('value','') for i in g[0].select('input') if i.get('name')},timeout=200); page=BeautifulSoup(r0.text,'lxml')
        f=[f for f in page.select('main form') if (f.get('action') or '').endswith('/confirmar')]
        if not f: print('  tela do lote:',re.sub(r'\s+',' ',page.select_one('main').get_text(' ',strip=True))[:500]); s.term(); break
        f=f[-1]; d={i.get('name'):i.get('value','') for i in f.select('input,button') if i.get('name')}; [d.update({x.get('name'):x.select_one('option[selected],option').get('value')}) for x in f.select('select')]; res={}
        def go():
            t=time.time()
            try: r=c.post(f.get('action'),d,follow=False,timeout=200); res.update(code=r.status_code,to=r.headers.get('location'),t=round(time.time()-t,1),txt=text(r.text)[:200])
            except Exception as e: res.update(erro=type(e).__name__,t=round(time.time()-t,1))
        th=threading.Thread(target=go); th.start()
        if wait: time.sleep(wait); mid=n(D); t=s.term(120); th.join(); print('  parar 1 s depois de confirmar: no momento',mid,'| parou em',t and round(t,1),'s | resposta',res,'| no banco',n(D))
        else: th.join(); print('  confirmar de novo, sem parar:',res,'| no banco',n(D)); print('  índice em dia em',idle(c,90),'s'); print('  saúde:',health(c)[:260]); print('  títulos repetidos',q(D,'select count(*) from (select title from instances group by title having count(*)>1)')); print('  parar:',s.term())
def posts():
    """Charges written without a pause by 4 browsers; the answers given must match what is in the database."""
    D='/home/user/audit/lib/para_gravando'; clone('/home/user/audit/lib/dinheiro',D); s=Server(D,cfg=D+'.toml'); C=[Client(s.base,'admin') for _ in range(4)]; ok=[]; other=[]; stop=[]
    def w(c,k):
        i=0
        while not stop:
            i+=1; tag='P%d-%d'%(k,i)
            try:
                r=c.post('/equipe/leitores/%d/conta/debito'%(21+k),dict(desk=1,send=secrets.token_hex(32),amount='1',reason=tag),follow=False); (ok if r.status_code in(200,302,303) else other).append((tag,r.status_code))
            except Exception as e: other.append((tag,type(e).__name__)); break
    th=[threading.Thread(target=w,args=(c,k)) for k,c in enumerate(C)]; [t.start() for t in th]; time.sleep(3); t=s.term(60); stop.append(1); [x.join() for x in th]
    rows=q(D,"select count(*) from account_lines where note like 'P%-%' or description like 'P%-%'") if False else None
    cols=[r[1] for r in q(D,'pragma table_info(account_lines)')]; txt=[c for c in cols if c in('description','note','reason')]; got=set(x[0] for x in q(D,"select %s from account_lines where %s like 'P_-%%'"%(txt[0],txt[0]))); say=set(a for a,_ in ok)
    print('gravando sem parar: parou em %.2f s | respondidas como feitas %d, no banco %d | respondidas e não gravadas: %d | gravadas e sem resposta: %d | últimas respostas diferentes: %s | integridade %s'%(t,len(say),len(got),len(say-got),len(got-say),other[-4:],q(D,'pragma quick_check')[0][0]))
def index_stop():
    """Index of 3,000 new records under way; stopped five times in a row; then left alone."""
    D='/home/user/audit/lib/para_indice'; clone('/home/user/audit/lib/kill1',D); shutil.rmtree(D+'/index',ignore_errors=True); T=[]; print('registros no banco:',n(D))
    for i in range(5): s=Server(D,cfg=D+'.toml'); time.sleep(.3+.2*i); T.append(round(s.term(60),1))
    s=Server(D,cfg=D+'.toml'); c=Client(s.base,'admin'); print('parar durante a indexação (s):',T,'| índice em dia em',idle(c,110),'s'); print('  saúde:',health(c)[:300]); s.term()
if __name__=='__main__': [globals()[a]() for a in sys.argv[1:]]
````

</details>

<details><summary><code>exp_systemd.py</code>: serviço com systemd de verdade, e O-9</summary>

````python
"""The real systemd 255, in namespaces of its own: install, start, crash, stop, a library that cannot start."""
from h import *
P=subprocess.run(['pgrep','-f','systemd --system --unit=basic.target'],capture_output=True,text=True).stdout.split()[-1]
E='/opt/elzevir teste/elzevir'; CFG='/etc/elz ção/library.toml'; D='/var/lib/elz ção/library'; URL='http://127.0.0.1:7390'
def sd(*a,timeout=90): r=subprocess.run(['nsenter','-t',P,'-p','-m','-u','-i',*a],capture_output=True,text=True,timeout=timeout); return r.returncode,(r.stdout+r.stderr).strip()
def show(*f): return dict(l.split('=',1) for l in sd('systemctl','show','elzevir.service','-p',','.join(f or ('ActiveState','SubState','MainPID','NRestarts','Result','ExecMainStatus')))[1].splitlines())
def web(limit=30):
    t=time.time()
    while time.time()-t<limit:
        try: return 'portal %d em %.1f s'%(requests.get(URL+'/',timeout=5).status_code,time.time()-t)
        except requests.RequestException: time.sleep(.2)
    return 'portal não responde em %d s'%limit
def log(n=4): return [re.sub(r'^.*?elzevir\[\d+\]: ','',l) for l in sd('journalctl','-u','elzevir.service','--no-pager','-n',str(n),'-o','short')[1].splitlines()]
def basic():
    subprocess.run(['chown','-R','bib:bib',D]); subprocess.run(['chown','root:bib','/etc/elz ção',CFG]); os.chmod('/etc/elz ção',0o750); os.chmod(CFG,0o640); os.chmod('/var/lib/elz ção',0o755)
    print('instalar:',sd(E,'service','install','--config',CFG,'--account','bib')); print('liga com o computador?',sd('systemctl','is-enabled','elzevir.service'))
    t=time.time(); print('iniciar:',sd(E,'service','start'),'%.1f s'%(time.time()-t),web(),show()); print('situação:',sd(E,'service','status'))
    pid=show()['MainPID']; sd('kill','-9',pid); t=time.time(); time.sleep(.5); print('derrubado à força:',show()); 
    while show()['ActiveState']!='active' or show()['MainPID'] in('0',pid): time.sleep(.3)
    print('voltou sozinho em %.1f s'%(time.time()-t),web(),show()['NRestarts'],'reinício')
    t=time.time(); print('parar:',sd(E,'service','stop'),'%.1f s'%(time.time()-t),show()); time.sleep(7); print('7 s depois continua parado?',show()['ActiveState'])
    print('permissões:',subprocess.run(['stat','-c','%A %U %n',D,D+'/elzevir.db',CFG],capture_output=True,text=True).stdout.split('\n')[:3])
def broken():
    """A library that cannot start: password variable of the e-mail missing."""
    shutil.rmtree('/etc/systemd/system/elzevir.service.d',ignore_errors=True); sd('systemctl','daemon-reload')
    open(D+'/elzevir.toml','w').write('[notices.email]\nfrom = "biblioteca@ficticia.example"\nhost = "smtp.ficticia.example"\nuser = "biblioteca"\npassword_env = "ELZEVIR_SMTP_PASSWORD"\n'); subprocess.run(['chown','bib:bib',D+'/elzevir.toml'])
    t=time.time(); print('iniciar sem a variável da senha:',sd(E,'service','start'),'%.1f s'%(time.time()-t)); time.sleep(3); print('3 s depois:',show(),web(1)); print('situação pelo Elzevir:',sd(E,'service','status')); time.sleep(22); print('25 s depois:',show()); print('journal:',log(6))
    os.makedirs('/etc/systemd/system/elzevir.service.d',exist_ok=True); open('/etc/systemd/system/elzevir.service.d/senha.conf','w').write('[Service]\nEnvironment=ELZEVIR_SMTP_PASSWORD=senha-ficticia\n'); print('com um arquivo de senha à parte:',sd('systemctl','daemon-reload'),sd(E,'service','restart'),web(),show()['ActiveState']); print('o Elzevir ainda reconhece o serviço?',sd(E,'service','status'),sd(E,'service','stop'))
if __name__=='__main__': [globals()[a]() for a in sys.argv[1:]]
````

</details>

<details><summary><code>exp_systemd_update.py</code>: atualizar o serviço</summary>

````python
"""Update of a library that runs as a service (real systemd): a version that does not start, a good one, and a recovery asked for with the service off."""
from exp_systemd import *; from exp_update import package,TAG,BAD
import glob
def rows(): return q(D,'select (select count(*) from audit_log),(select count(*) from patron_categories)')[0]
def version(): return sd(E,'--version')[1]
def upd(tag,script=None):
    p,s=package(tag,script); t=time.time(); r=sd(E,'update','--config',CFG,'--version',TAG,'--package',p,'--checksums',s,'--confirm-update','--wait',timeout=110); return r,'%.1f s'%(time.time()-t)
def ready(): open(D+'/elzevir.toml','w').write('[library]\ntime_zone = "America/Sao_Paulo"\n'); subprocess.run(['chown','bib:bib',D+'/elzevir.toml']); shutil.rmtree('/etc/systemd/system/elzevir.service.d',ignore_errors=True); sd('systemctl','daemon-reload'); print('liga:',sd(E,'service','start'),web(),version(),rows())
if __name__=='__main__':
    ready(); print('versão que não liga:',upd('nao_liga',BAD['nao_liga'])); print('  depois:',version(),web(),show()['ActiveState'],rows()); print('  último registro:',log(3))
    print('versão boa:',upd('boa')); print('  depois:',version(),web(),show()['ActiveState'],rows()); print('  ao lado do programa:',os.listdir(os.path.dirname(E)))
````

</details>

<details><summary><code>exp_systemd_late.py</code>: O-3 no serviço</summary>

````python
"""Service (real systemd): the update is cut after the new program is in place, the library works on, and the recovery is asked for with the service off."""
from exp_systemd_update import *
def go():
    subprocess.run(['cp','/home/user/audit/upd/elz5','/opt/elzevir teste/.novo']); sd(E,'service','stop'); os.replace('/opt/elzevir teste/.novo',E); print('volta à versão velha para o teste:',version(),sd(E,'service','start'),web())
    p,s=package('boa'); u=subprocess.Popen(['nsenter','-t',P,'-p','-m','-u','-i',E,'update','--config',CFG,'--version',TAG,'--package',p,'--checksums',s,'--confirm-update','--wait'],stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True)
    J=lambda:[json.load(open(f)).get('phase') for f in glob.glob('/opt/elzevir teste/.elzevir-update-*.json')]
    t=time.time()
    while time.time()-t<60:
        try:
            if J()==['starting']: break
        except Exception: pass
        time.sleep(.002)
    for x in subprocess.run(['pgrep','-f','host-job --ticket'],capture_output=True,text=True).stdout.split(): os.kill(int(x),9)
    u.wait(20); time.sleep(6); print('cortada na fase',J(),'|',version(),web(),show()['ActiveState'])
    c=Client(URL,'admin'); r=c.get('/equipe/admin/saude'); print('a Saúde fala da atualização pela metade?',bool(re.search('atualiza',text(r.text),re.I))); a=rows(); print('trilha antes de recuperar:',a)
    print('para o serviço:',sd(E,'service','stop')); r=sd(E,'recover-update','--executable',E,'--confirm-recovery','--wait',timeout=100); print('recuperar com o serviço parado:',r); print('depois:',version(),web(),'trilha',rows(),'| diferença',rows()[0]-a[0])
if __name__=='__main__': go()
````

</details>

<details><summary><code>exp_places.py</code>: pastas com acento, espaço e só de leitura</summary>

````python
"""Folders with spaces and accents, permissions, two servers on one library, a busy port, a read-only folder."""
from h import *; from setup_lib import make
import stat, glob
W=['setpriv','--reuid','bib','--regid','bib','--clear-groups','env','HOME=/home/bib','SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt']
def cmd(*a,inp=None,**k): p=subprocess.run([*W,BIN,*map(str,a)],input=inp,capture_output=True,text=True,timeout=60,**k); return p.returncode,(p.stdout+p.stderr).strip()
R="/home/bib/Biblioteca São José d'Oeste (nº 1)"; shutil.rmtree(R,ignore_errors=True); os.makedirs(R); shutil.chown(R,'bib','bib')
D=R+'/dados é ç'; C=R+'/configuração.toml'
print('criar:',cmd('init','--name','Biblioteca São José','--data-dir',D,'--config',C,'--login','admin','--listen','127.0.0.1:%d'%port(),'--insecure-cookies','--password-stdin',inp=PW+'\n')[1][:120])
s=Server(D,cfg=C,wrap=W); print('liga:',s.alive()); c=Client(s.base,'admin'); print('entra: sim')
print('cópia:',cmd('backup','now','--config',C)[1][:200]); time.sleep(1.5); print('estado:',cmd('status','--config',C)[1][:200])
for p in [R,C,D,*sorted(glob.glob(D+'/*'))]: print('  %s %s %s'%(oct(stat.S_IMODE(os.lstat(p).st_mode)),os.path.relpath(p,'/home/bib')[-50:],'(ligação)' if os.path.islink(p) else ''))
p=subprocess.run([*W,BIN,'serve','--config',C,'--listen','127.0.0.1:%d'%port()],capture_output=True,text=True,timeout=30); print('segundo servidor na mesma biblioteca:',p.returncode,(p.stdout+p.stderr).strip().splitlines()[-1][:300])
D2=R+'/outra'; C2=R+'/outra.toml'; cmd('init','--name','Outra','--data-dir',D2,'--config',C2,'--login','admin','--listen','127.0.0.1:%d'%s.port,'--insecure-cookies','--password-stdin',inp=PW+'\n'); p=subprocess.run([*W,BIN,'serve','--config',C2],capture_output=True,text=True,timeout=30); print('porta ocupada:',p.returncode,(p.stdout+p.stderr).strip().splitlines()[-1][:300])
print('parar: %.1f s'%s.term())
z=sorted(glob.glob(D+'/backups/*.zst'))[-1]; print('restaurar no mesmo lugar:',cmd('backup','restore','--input',z,'--data-dir',D,'--config',C,'--confirm-restore')[1][:140])
os.chmod(D,0o500); p=subprocess.run([*W,BIN,'serve','--config',C],capture_output=True,text=True,timeout=30); print('pasta só de leitura:',p.returncode,(p.stdout+p.stderr).strip().splitlines()[-1][:300]); os.chmod(D,0o700)
os.chmod(D+'/elzevir.db',0o400); s=Server(D,cfg=C,wrap=W,wait=15); print('banco só de leitura: liga?',s.alive(),s.out().strip().splitlines()[-1][:200]); s.alive() and s.term(); os.chmod(D+'/elzevir.db',0o600)
shutil.chown(D+'/elzevir.db','root','root'); s=Server(D,cfg=C,wrap=W,wait=15); print('banco de outro dono: liga?',s.alive(),s.out().strip().splitlines()[-1][:200]); s.alive() and s.term(); shutil.chown(D+'/elzevir.db','bib','bib')
s=Server(D,cfg=C,wrap=W); print('no fim liga:',s.alive()); s.term()
````

</details>

<details><summary><code>exp_soak.py</code>: uso contínuo e memória</summary>

````python
"""Does memory grow without end? Four browsers work for a few minutes; the memory of the server is read every 15 seconds."""
from consist import *; import desk, threading, random
SRC='/home/user/audit/lib/busca'; D='/home/user/audit/lib/longo'; clone(SRC,D); MIN=float(sys.argv[1]) if len(sys.argv)>1 else 3
s=Server(D,cfg=D+'.toml'); B=desk.patrons(D); stop=time.time()+MIN*60; done=[0]*4; bad=[]
def rss(): return int(re.search(r'VmRSS:\s+(\d+)',open('/proc/%d/status'%s.p.pid).read()).group(1))//1024
def fds(): return len(os.listdir('/proc/%d/fd'%s.p.pid))
W=['senhora','vidas secas','amor','historia','brasil','machado','ação','guerra','xpto']; ids=[r[0] for r in q(D,'select id from instances')]; codes=[r[0] for r in q(D,'select barcode from items where barcode is not null limit 200')]
def work(k):
    rnd=random.Random(k); c=Client(s.base,'admin')
    while time.time()<stop:
        try:
            w=rnd.randrange(8); i=rnd.choice(ids)
            if w<3: r=c.get('/search?q=%s&page=%d'%(rnd.choice(W),rnd.randrange(1,4)))
            elif w==3: r=c.get('/equipe/acervo?q='+rnd.choice(W))
            elif w==4: r=c.get('/equipe/acervo/instancia/%d'%i)
            elif w==5: b=codes[k*50+rnd.randrange(50)]; r=desk.lend(c,rnd.randrange(1,40),b,1); r=desk.give_back(c,b,1)
            elif w==6: r=c.get('/oai?verb=ListRecords&metadataPrefix=marcxml')
            else: r=c.get('/equipe/leitores?q=a')
            done[k]+=1
            if r is not None and getattr(r,'status_code',200)>=500: bad.append((w,r.status_code))
        except Exception as e: bad.append(str(e)[:80])
T=[threading.Thread(target=work,args=(k,)) for k in range(4)]; print('começo: %d MB, %d arquivos abertos'%(rss(),fds())); [t.start() for t in T]; t0=time.time()
while time.time()<stop: time.sleep(15); print('%4d s: %d MB, %d arquivos abertos, %d pedidos'%(time.time()-t0,rss(),fds(),sum(done)),flush=True)
[t.join() for t in T]; time.sleep(5); print('parado 5 s: %d MB, %d arquivos abertos'%(rss(),fds())); print('erros',len(bad),bad[:3]); print('parar: %.1f s'%s.term())
````

</details>

<details><summary><code>exp_codex8.py</code>: I-11, I-12, I-13 e importação sem autor, na main 2f92e826</summary>

````python
"""Codex points 1, 2, 3, 6, 7 on the program of ELZ_BIN; fictional records."""
from setup_lib import *; import marcgen as M, re, sqlite3, shutil
def q(D,s):
    c=sqlite3.connect(D+'/elzevir.db'); r=c.execute(s).fetchall(); c.close(); return r
W='/home/user/audit/data/codex_'
def rec(n,title,with003=False,enc='utf-8',flag='a'):
    r=M.Rec('00000nam %s2200000 a 4500'%flag); r.c('001',n)
    if with003: r.c('003','BR-Xx')
    r.c('008','260101s2020    bl            000 0 por d'); r.fields.append(('245',b'10\x1fa'+title.encode(enc))); return r.bytes()
def lib(n,files=()):
    D='/home/user/audit/lib/cx_'+n; make(D,files=files); return D
def w(n,b): open(W+n,'wb').write(b); return W+n
print('\n== 1 latin-1 terminado em acento'); D=lib('1')
for t in ['Café','Café novo','Maré, José','Sofá']:
    p=run('import','--data-dir',D,w('1.mrc',rec('C'+str(len(t)),t,enc='latin-1',flag=' '))); print(repr(t),p.returncode,p.stderr.strip()[:200])
print(q(D,'select title from instances')); o=run('export','--data-dir',D,'--output',W+'1o.mrc'); print('exportado:',re.findall(rb'10\x1fa([^\x1e]*)',open(W+'1o.mrc','rb').read()))
r=run('import','stage','--data-dir',D,'--operator','1',W+'1.mrc'); b=re.search(r'\b([0-9a-f]{32})\b',r.stdout+r.stderr).group(1); r=run('import','preview','--data-dir',D,'--operator','1',b); print('previa',r.returncode,(r.stdout+r.stderr)[-500:])
for k in (False,True):
    print('\n== 2 numero de controle, com 003 =',k); D=lib('2'); f=w('2.mrc',b''.join(rec('N%d'%i,'Livro repetido %d'%i,k) for i in range(5)))
    for i in range(2):
        p=run('import','--data-dir',D,'--match','control-number',f); print(p.returncode,(p.stdout+p.stderr).strip()[-260:])
    print('titulos',q(D,'select count(*) from instances'))
print('\n== 3 recusadas e codigo de saida'); D=lib('3'); bad=M.Rec().c('001','X1').c('008','260101s2020    bl            000 0 por d').bytes()
p=run('import','--data-dir',D,w('3.mrc',rec('B1','Livro bom')+bad)); print('codigo',p.returncode,(p.stdout+p.stderr).strip()[-420:])
print('\n== 6 confirmar de novo'); D=lib('6'); r=run('import','stage','--data-dir',D,'--operator','1',w('6.mrc',rec('L1','Livro do lote'))); o=r.stdout+r.stderr; b=re.search(r'\b([0-9a-f]{32})\b',o).group(1)
r=run('import','preview','--data-dir',D,'--operator','1',b); o=r.stdout+r.stderr; print('previa',r.returncode,o.strip()[-200:])
for i in range(2):
    for rev in ('1',):
        r=run('import','confirm','--data-dir',D,'--operator','1',b,rev); print('confirma',i+1,r.returncode,(r.stdout+r.stderr).strip()[-300:])
print('titulos',q(D,'select count(*) from instances'))
print('\n== 7 autor no historico'); 
for n in '36': print(q('/home/user/audit/lib/cx_'+n,"select kind,json_extract(command,'$.actor'),count(*) from audit_log where kind like 'catalog.%' group by 1,2"))
````

</details>
