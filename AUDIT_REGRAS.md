# AUDIT_REGRAS.md
## Elzevir — auditoria de regras, configurações e biblioteconomia

**Fase:** 1 — somente leitura.  
**Repositório:** [PauloFBaldiFH/Elzevir](https://github.com/PauloFBaldiFH/Elzevir)  
**Base examinada:** `main`, commit `e942f4e7fac81e152fbe7b4bed792c425f9d5631` (28/12/2026).  
**Ramo deste relatório:** `audit/regras-2026-12-28`.  
**Regra de encerramento:** este documento e sua aprovação **não autorizam correções**. Nenhum PR foi aberto. A Fase 2 depende de aprovação explícita, item por item.

---

## 1. Resumo em linguagem simples — os 10 pontos prioritários

A auditoria encontrou uma base de regras bem estruturada e muitos testes especializados. Não encontrei, na inspeção feita, um defeito confirmado que demonstre cobrança errada, perda de cadastro ou vazamento de dados. Isso não equivale a provar que não existam defeitos: a instalação não foi executada aqui, e não recebi acesso ao Koha de teste.

1. **Z39.50 não usa TLS.** O cliente permite login e senha, mas a ligação é TCP sem criptografia. Em rede pública ou não confiável, as credenciais podem ser observadas. **Recomendo não usar autenticação Z39.50 fora de VPN/rede privada até haver proteção de transporte.** Risco possível, gravidade alta se usado externamente. (F-01)
2. **A retenção de dados pessoais pode ficar indefinida.** Sem configuração, o histórico consentido pode permanecer sem prazo; a anonimização automática de leitores vencidos e a remoção dos dados de doadores não são executadas. Isso é escolha explícita do projeto, não defeito automático, mas exige decisão da instituição. **Recomendo definir prazos antes de colocar dados reais no sistema.** (F-02)
3. **Ainda falta a prova de um caso completo de balcão atravessando semanas e unidades.** Há testes muito bons de multas, calendários, suspensões, reservas e regras de filiais isoladamente. Não encontrei prova executada aqui de um único cenário integrando todos esses efeitos, inclusive avisos e vencimentos em sequência. **Recomendo criar essa prova com o Koha de teste.** (F-03)
4. **A CI recente acusou divergência numa tela de cadastro de acervo.** No CI do PR #2187, a pergunta 3 da rota `/equipe/acervo/nova` teve resultado diferente do relatório de conformidade. O teste Rust passou; o problema foi no teste de navegador. A CI completa do `main` ainda estava pendente no momento da consulta. **Recomendo confirmar se a falha persiste no `main`; a reforma visual fica para o chat 2.** (F-04)
5. **O desvio DEV-0052 ainda não foi aprovado por você.** Ele restringe o empréstimo interbibliotecas ao leitor que solicitou o material e impede reservas de terceiros. O próprio arquivo diz que a decisão é provisória e aguarda Paulo. **Recomendo decidir com base nos contratos e acordos da rede antes de tratar isso como regra definitiva.** (F-05)
6. **Um registro importado cria um Work e uma Instance; não há agrupamento automático de edições.** A estrutura aceita várias Instances para a mesma Work, mas o fluxo v1 não junta automaticamente registros que parecem ser a mesma obra. Isso evita fusões erradas, mas pode deixar obras repetidas. **Recomendo manter a decisão de não fundir automaticamente e validar o fluxo assistido com bibliotecário.** (F-06)
7. **UNIMARC tem perdas de conversão conhecidas quando passa pela projeção MARC21.** O código preserva o original e lista os campos que não têm equivalente; não é uma conversão universalmente sem perdas. A documentação fala em 28 registros com perdas, enquanto o teste compara 29 casos diferentes, sendo um deles uma diferença de ordenação de assuntos. **Recomendo esclarecer essa contagem e validar os casos com bibliotecário.** (F-07)
8. **A importação universal confirma páginas de até 1.024 linhas em transações separadas.** Isso permite retomar um lote, mas significa que uma falha numa página posterior não desfaz automaticamente páginas já confirmadas. É o comportamento documentado, não perda silenciosa. **Recomendo que o procedimento de operação e recuperação seja testado e fique explícito para a equipe.** (F-08)
9. **A migração do Koha tem salvaguardas fortes no desenho.** O relatório separa itens aplicados, guardados sem efeito e não trazidos; a verificação compara registros por identificadores Koha e exige zero diferenças sem explicação. Porém, não executei essa troca contra o seu Koha porque as credenciais de teste não foram fornecidas. **Recomendo fazer a validação prática antes de qualquer virada.** (F-09)
10. **Algumas decisões biblioteconômicas precisam de validação profissional.** A estrutura BIBFRAME está formalizada e testada, mas classificações, formas de autoridade, número de chamada e tratamento de periódicos precisam refletir a política real da biblioteca. **Recomendo revisão pontual por bibliotecário antes da produção, sem reabrir as decisões arquiteturais já aprovadas.** (F-10)

### O que está sólido

- O projeto fixa BIBFRAME 2.0 como modelo de catálogo, mantém MARC na fronteira de entrada/saída e preserva o registro de origem.
- A circulação distingue bloqueio, confirmação que a equipe pode autorizar e aviso que não bloqueia.
- Há testes de referência do Koha para prazos, multas em dias fechados, suspensão, filas de reservas, caixa e SIP2.
- As configurações são tipadas, têm origem e permissão, e as alterações de políticas têm controle de versão.
- Não identifiquei configuração do registro tipado marcada como “armazenada sem efeito”: os 307 itens do registro estão classificados como decisões. Isso não substitui a prova de execução de cada consumidor.

---

## 2. Achados por área e gravidade

Classificação usada: **defeito confirmado** = comportamento errado demonstrado; **risco possível** = condição perigosa ou prova insuficiente; **melhoria** = reforço ou clareza sem erro demonstrado; **dúvida para mim** = decisão que depende de você. Gravidade alta significa que pode afetar segurança, privacidade, operação financeira ou troca de sistema; não significa que o dano já ocorreu.

### F-01 — Credenciais Z39.50 em TCP sem TLS

- **Classificação:** risco possível.
- **Gravidade:** alta quando o servidor remoto exige login e a conexão cruza rede não confiável; baixa quando restrita a rede privada/VPN.
- **Onde:** `docs/specs/catalog/z3950-client.md`, itens 16, 23 e 24; cliente em `crates/elzevir-sources` (protocolo) e conexão TCP fornecida pelo binário.
- **Comportamento verificado no código/documento:** a configuração admite `group`, `login` e `needs_password`; a senha é digitada na tela e não fica no TOML. A especificação afirma que a conexão é TCP simples e não usa TLS.
- **Como reproduzir:** cadastrar um servidor Z39.50 com autenticação, habilitar captura de tráfego numa rede de laboratório e observar a troca de Init. Não fazer isso com credenciais reais nem numa rede pública.
- **Efeito na biblioteca:** quem controla o caminho de rede pode, em tese, ler credenciais ou conteúdo de tráfego.
- **Recomendação/correção proposta:** manter o recurso limitado a VPN/rede privada e, antes de permitir autenticação em redes externas, acrescentar transporte protegido ou uma restrição explícita que impeça esse uso.
- **Testes necessários:** servidor falso com e sem transporte protegido; recusa de login em configuração não segura; teste de que senha não aparece em logs, URLs ou arquivos.
- **Dependência/rollback:** decisão de arquitetura e ambiente de teste. Mudança de transporte/configuração, sem migração de banco; reverter o PR e restaurar a restrição anterior.

### F-02 — Prazos de retenção de dados pessoais não configurados

- **Classificação:** risco possível.
- **Gravidade:** alta para governança de privacidade se a instituição não definir os prazos.
- **Onde:** `crates/elzevir/src/config/mod.rs`, estrutura `Privacy`; `docs/specs/circulation/lgpd.md`, seção “Retention periods”; `crates/elzevir-app/src/file_keys.rs`.
- **Comportamento observado:** `reading_history_days` ausente não limita o histórico consentido; `anonymize_expired_days` ausente não anonimiza automaticamente leitores vencidos; `donor_days` ausente não remove automaticamente os dados pessoais dos doadores. A execução automática é diária, embora o serviço verifique periodicamente.
- **Como reproduzir:** numa cópia com dados fictícios, criar histórico consentido, leitor vencido e doador; deixar cada prazo ausente; executar o ciclo de retenção e observar o que permanece. Não usar dados reais.
- **Efeito na biblioteca:** dados pessoais podem permanecer por tempo indeterminado, conforme as escolhas e consentimentos previstos.
- **Recomendação/correção proposta:** não mudar o padrão do produto sem sua aprovação; tornar a ausência dos prazos muito visível no relatório de configuração e orientar a instituição a definir prazos formais.
- **Testes necessários:** limites de data no fuso da biblioteca, execução repetida no mesmo dia, leitor com empréstimo/reserva/dívida, consentimento e anonimização do histórico.
- **Dependência/rollback:** sua decisão sobre política de retenção e avaliação de privacidade. Configuração pode ser revertida para o valor anterior; não há razão para alterar o esquema do banco.

### F-03 — Falta de cenário integrado de circulação com efeito do tempo e várias unidades

- **Classificação:** melhoria.
- **Gravidade:** alta como lacuna de validação antes de produção em rede.
- **Onde:** funções `effective_rule` e `resolve` em `crates/elzevir-domain/src/circulation_rules.rs`; `check_checkout` e `loan_rule` em `crates/elzevir-domain/src/checkout.rs`; `calc_fine` em `crates/elzevir-domain/src/fine.rs`; `late_suspension` em `crates/elzevir-domain/src/suspension.rs`; fila em `crates/elzevir-store` (hold queue).
- **Comportamento observado:** as regras de empréstimo resolvem a maior especificidade entre unidade, categoria e política; multas e suspensões têm calendários; reservas têm fila, prazo de retirada, suspensão e movimentação entre unidades. Existem testes e arquivos oracle por assunto.
- **O que não foi provado:** um fluxo único em que o atraso gere multa por várias semanas, aplique suspensão, vença a reserva de um leitor, passe ao próximo, atravesse calendários de unidades diferentes e gere os avisos certos na ordem certa.
- **Como reproduzir:** fixture com pelo menos duas unidades, dois leitores, itens de políticas diferentes, feriado local, multa, suspensão, reserva e aviso; avançar o relógio por vários ciclos e comparar cada estado com o Koha de teste.
- **Efeito na biblioteca:** um resultado errado poderia bloquear um leitor, cobrar valor incorreto ou atrasar uma reserva sem alerta claro.
- **Recomendação/correção proposta:** acrescentar um cenário end-to-end de referência; não alterar a regra até o cenário demonstrar diferença real.
- **Testes necessários:** execução determinística com relógio controlado, múltiplas unidades, sequência de avisos, cancelamento/expiração de reserva e retomada após reinício.
- **Dependência/rollback:** credenciais do Koha de teste e dataset fictício. É uma mudança de testes; reverter o commit remove apenas o cenário.

### F-04 — Divergência no teste de conformidade da tela de novo acervo

- **Classificação:** risco possível; não é defeito de circulação.
- **Gravidade:** média.
- **Onde:** `data/elzevir/screen-conformance.tsv`, linha 97 (`/equipe/acervo/nova`); `e2e/screen-conformance.mjs`, pergunta 3.
- **Comportamento reproduzido no CI:** no CI completo do PR #2187, SHA `26c22ec`, o navegador informou: “o relatório diz sim, a tela diz não” para a terceira pergunta dessa rota. Os testes Rust, camadas, formatação, lint e extração do Koha passaram nesse run.
- **Estado no momento da auditoria:** o PR foi integrado em `main`; a integração do PR no commit atual passou, mas o CI completo de `main` estava pendente. O arquivo de conformidade ainda declara “yes” para a rota.
- **Como reproduzir:** executar o job de navegador do workflow CI no commit atual e observar a pergunta 3 de `/equipe/acervo/nova`.
- **Efeito:** o relatório de conformidade pode afirmar uma interação que a tela não entrega.
- **Recomendação/correção proposta:** confirmar se o erro persiste no `main`; corrigir somente a divergência de comportamento/relatório, sem redesenhar a tela neste chat.
- **Testes necessários:** repetir o job completo e o teste Playwright dessa rota.
- **Dependência/rollback:** resultado do CI atual. Correção de tela fica para o chat 2; reverter o ajuste de conformidade é simples se causar regressão.

### F-05 — DEV-0052 ainda depende de sua aprovação

- **Classificação:** dúvida para mim.
- **Gravidade:** média/alta para redes que recebem empréstimos de parceiros.
- **Onde:** `docs/known-deviations.md`, DEV-0052, linhas 701–713; `docs/specs/circulation/interlibrary-loan.md`.
- **Comportamento descrito:** o Elzevir empresta o livro de outra biblioteca somente ao leitor que o solicitou, não abre reserva para terceiros e pede devolução à instituição proprietária. O Koha permite que outros leitores o peçam e que uma fila de reservas o retenha.
- **Como reproduzir:** cenário fictício de empréstimo interbibliotecas com leitor solicitante, segundo leitor e devolução. Não requer dados reais.
- **Efeito:** define quem pode usar um item pertencente a uma instituição parceira e se ele pode permanecer além do prazo acordado.
- **Recomendação:** aprovar a restrição se ela refletir o contrato entre instituições; caso contrário, não a trate como regra consolidada e decida um comportamento configurável por acordo.
- **Testes necessários:** emprestar ao solicitante, tentar emprestar a outro, tentar reservar, devolver e encaminhar ao proprietário.
- **Dependência/rollback:** sua aprovação explícita; nenhum código ou documento deve ser alterado até essa decisão.

### F-06 — Um registro MARC cria Work + Instance, sem agrupar automaticamente outras edições

- **Classificação:** melhoria / precisa de avaliação de um bibliotecário.
- **Gravidade:** média.
- **Onde:** `docs/specs/catalog/bibliographic-model.md`, item 3; `docs/specs/catalog/complete-bibframe.md`; importador em `crates/elzevir-app/src/marc_mapping`.
- **Comportamento observado:** cada registro importado cria uma Work e uma Instance. O esquema permite várias Instances para uma Work, mas o importador não faz agrupamento automático de registros que parecem representar a mesma obra.
- **Como reproduzir:** importar dois registros de edições diferentes de uma mesma obra e observar se ficam em Works distintas até uma ação de relacionamento.
- **Efeito:** evita unir obras erradas automaticamente, mas pode gerar duplicação de Works e exigir trabalho de autoridade/ligação.
- **Recomendação:** manter a proteção contra fusão automática; avaliar um fluxo assistido de identificação/agrupamento com bibliotecário e critérios definidos (título uniforme, autoria, idioma, relações e identificadores).
- **Testes necessários:** obras com edições, traduções, adaptações, títulos variantes, autores homônimos e registros incompletos; verificar que nenhuma união automática incorreta aconteça.
- **Dependência/rollback:** avaliação biblioteconômica; qualquer melhoria deve preservar identificadores e histórico. Preferir não alterar esquema; se necessário, plano de reversão separado.

### F-07 — Perdas conhecidas na projeção UNIMARC e divergência de contagem entre documentação e teste

- **Classificação:** melhoria; os campos sem correspondência são uma limitação declarada, não defeito confirmado.
- **Gravidade:** média para bibliotecas que trocam dados UNIMARC com frequência.
- **Onde:** `docs/specs/catalog/unimarc.md`, item 14 e seção de testes; `crates/elzevir-app/src/unimarc/mod.rs`; `crates/elzevir-app/src/unimarc/tests.rs`, constante `LOSSES`.
- **Comportamento observado:** UNIMARC entra por uma projeção MARC21. O registro original é preservado quando não é editado; campos que a projeção não lê são mantidos no caso documentado; campos sem destino semântico no outro formato não podem ser reproduzidos como equivalentes.
- **Pontos explícitos de perda:** termos de relação sem código, alguns títulos variantes, forma da obra, modo de emissão, parte de notas de idioma, alguns dados de relações entre registros, frequência anterior e certos valores de público-alvo.
- **Diferença documental:** a documentação diz que 28 dos 200 registros de teste perdem dados; a constante de comparação do teste tem 29 posições. A primeira diferença descreve ordem de assuntos (um assunto local 690 convertido para 606 ficando em outra ordem), não necessariamente perda de conteúdo. O relatório deve separar “28 registros com perda de campo” de “1 diferença de ordenação”, se essa leitura for confirmada.
- **Como reproduzir:** rodar o teste de projeção com os 200 registros e comparar as posições da constante `LOSSES` com o texto da especificação.
- **Efeito:** troca entre bibliotecas que usam formatos distintos pode exigir revisão de dados que não têm equivalente.
- **Recomendação:** documentar claramente cada perda e orientar o usuário antes da exportação em lote; pedir validação de bibliotecário para os campos e relações.
- **Testes necessários:** ida e volta em ISO 2709/XML, edição com campo local não mapeado, relação 7XX, títulos variantes, autoridades, e teste específico da ordenação de assuntos.
- **Dependência/rollback:** validação biblioteconômica e ajuste documental; sem migração de banco. Reverter apenas documentação/teste é simples.

### F-08 — Importação universal é confirmada em páginas, não como lote global atômico

- **Classificação:** melhoria de operação; comportamento está documentado.
- **Gravidade:** média/alta durante a migração inicial de uma biblioteca grande.
- **Onde:** `docs/specs/catalog/import-recipe.md`, seções “Reviewing everything at once”, “Confirming everything at once” e “When something fails”; testes `crates/elzevir-app/tests/import_recipe_*`.
- **Comportamento observado:** a revisão global pode ser vista antes da confirmação, mas cada confirmação escreve uma página de até 1.024 linhas em uma transação. O cursor e o carimbo permitem retomar o lote. Páginas já confirmadas permanecem gravadas se uma página posterior falhar.
- **Como reproduzir:** lote fictício com mais de 1.024 linhas; confirmar a primeira página; provocar um erro apenas na segunda; verificar cursor, registros já gravados e retomada.
- **Efeito:** a importação pode ficar parcialmente concluída entre páginas, embora cada página individual seja transacional.
- **Recomendação:** fazer backup antes do lote, registrar o cursor e ensinar a equipe a retomar ou interromper; deixar claro o que já foi confirmado.
- **Testes necessários:** falha na segunda página, reinício do processo, alteração da fonte após a prévia, repetição do carimbo, linhas recusadas e retomada.
- **Dependência/rollback:** dataset fictício e cópia de banco. Não propor alteração de banco nesta fase; desfazer execução de teste descartando a cópia.

### F-09 — Comparação prática com o Koha de teste não executada nesta sessão

- **Classificação:** dúvida para mim / limite de verificação.
- **Gravidade:** alta para autorizar uma troca definitiva, não é defeito de código.
- **Onde:** documentação de migração em `docs/specs/migration/koha-preferences.md`, `koha-verification.md`, `koha-cutover.md`; execução `elzevir import-koha-prefs`, `koha-verify` e `koha-switch-report`.
- **Comportamento confirmado no código:** o relatório divide preferências e regras em “aplicado”, “guardado sem efeito” e “não trazido”. Valores secretos aparecem sem conteúdo. A verificação relê dump e banco e compara, por identificadores Koha, unidades, leitores, registros, exemplares, empréstimos, reservas, regras, calendário, aquisições e periódicos. O critério escrito é zero diferenças sem explicação e nenhum dado pessoal no relatório.
- **O que não foi feito:** não executei a importação nem a verificação contra sua instância Koha porque não recebi os dados de acesso ao Koha de teste. Não houve acesso à produção.
- **Como reproduzir:** com as credenciais do Koha de teste, executar o dump/preview/verificação apenas no ambiente de teste, com envio de e-mails e mensagens externas desabilitado.
- **Efeito:** sem essa etapa não há prova de que o estado real da instalação de teste será migrado integralmente.
- **Recomendação:** usar primeiro um dump fictício/sanitizado e depois o Koha de teste; exigir relatório sem diferenças inexplicadas antes de planejar a virada.
- **Testes necessários:** relatório de preferências, regras deixadas de fora, leitores/itens/records, empréstimos, reservas, calendário, aquisições e periódicos; inspecionar saídas de mensagens para garantir ausência de dados pessoais.
- **Dependência/rollback:** acesso ao Koha de teste e dump. Fazer tudo numa cópia própria do Elzevir e desfazer dados temporários no Koha de teste; nunca tocar na produção.

### F-10 — Vocabulário e decisões de catalogação precisam de validação biblioteconômica local

- **Classificação:** melhoria / precisa de avaliação de um bibliotecário.
- **Gravidade:** média.
- **Onde:** `docs/ARCHITECTURE_VISION.md`; `docs/UI_BIBFRAME_INTERACTION_SPEC.md`; `docs/specs/catalog/complete-bibframe.md`; `docs/specs/catalog/authorities.md`; `docs/specs/catalog/call-number.md`; `docs/specs/acquisitions`; `docs/specs/serials`.
- **Comportamento observado:** o modelo separa Work, Instance, Item, Agent, Subject e Hub; chamadas, autoridades e relações têm regras próprias. Isso é coerente com a decisão BIBFRAME aprovada, mas a adequação de certas opções locais depende da política de catalogação.
- **Como reproduzir:** selecionar amostra de monografias, traduções, periódicos, mapas, materiais mistos e autoridades; pedir a bibliotecário que catalogue, revise e exporte os mesmos casos.
- **Efeito:** um campo semanticamente errado pode ficar bem formatado e mesmo assim representar a entidade bibliográfica errada.
- **Recomendação:** revisão pontual por bibliotecário: ponto de acesso, entidade/relacionamento, público-alvo, forma/gênero, classificação, Cutter e número de chamada, periodicidade e ordem de fascículos. Não reabrir o modelo arquitetural BIBFRAME aprovado.
- **Testes necessários:** casos de catálogo real anonimizados, importação/exportação MARC21/UNIMARC e pesquisa OPAC.
- **Dependência/rollback:** avaliação profissional e amostras sem dados pessoais. Correção posterior em regra/mapeamento pequeno; reverter o PR se alterar resultados além do esperado.

---

## 3. Mapa das configurações

### 3.1 Registro tipado de escolhas

O registro em `data/elzevir/policy-choices.json` gera `crates/elzevir-data/src/generated/policy_choices.rs`. A inspeção encontrou:

| Domínio | Quantidade |
|---|---:|
| Circulação | 181 |
| OPAC | 62 |
| Equipe | 25 |
| Catálogo | 10 |
| Técnico (aquisições, periódicos, catalogação e impressão) | 29 |
| **Total** | **307** |

São 5 grupos de escolhas. Os 307 itens estão marcados como `decides`; não há escolha do registro tipado marcada como “guardar sem efeito”. Sensibilidade registrada: 25 de dinheiro, 31 de bloqueio de leitor e 251 comuns.

#### Como as 14 perguntas de configuração são respondidas

1. **Identificador/finalidade:** chave estável `domínio.grupo.campo`; o registro também possui pergunta, texto de ajuda e termos de busca.
2. **Padrão:** `koha_default` no JSON gerador; a tabela de alto impacto abaixo o mostra. Valores vazios, limites e “sem limite” são tipos distintos quando a escolha é monetária.
3. **Onde é definida:** `data/elzevir/policy-choices.json`; código gerado em `crates/elzevir-data/src/generated/policy_choices.rs`.
4. **Onde é lida:** `crates/elzevir-app/src/circulation_settings.rs` resolve os valores para políticas tipadas; `crates/elzevir-store/src/circulation_settings.rs` lê/grava os valores institucionais; as colunas de consumidores da tabela identificam os canais que os usam.
5. **Módulos consumidores:** desk, OPAC, API, SIP2, execução periódica e catálogo, conforme a escolha.
6. **Precedência:** valor salvo pela instituição > valor em `elzevir.toml` > padrão Koha registrado no projeto.
7. **Quando falta ou é inválida:** ausente usa a próxima fonte; chave desconhecida/tipo inválido é rejeitado. O arquivo de configuração usa `deny_unknown_fields`; não deve ignorar erro como se fosse um valor padrão.
8. **Alternativa:** próxima fonte válida na hierarquia. A opção sem valor salvo nem entrada em TOML usa o padrão tipado.
9. **Efeito nas telas:** administração mostra pergunta, valor efetivo, origem e permissão. A tela que executa a operação recebe o valor resolvido; não deveria resolver de novo de forma independente.
10. **Salvamento/entrada em vigor:** escrita pela fila do escritor SQLite, em transação, com `row_version`; conflito de versão é recusado. A alteração salva passa a valer na próxima operação. Mudança no TOML é lida na reinicialização.
11. **Testes existentes:** testes de valores tipados, valor inicial de todas as escolhas, resolução da origem, concorrência/versão e suites por regra em `crates/elzevir-store/tests/checkout_policy_choices`.
12. **Comparação Koha:** há fixtures e oracles por assunto; não existe prova de execução ao vivo contra a sua instância nesta sessão. Nem cada uma das 202 escolhas de alto impacto foi individualmente confrontada ao vivo.
13. **Pontos cegos:** os testes demonstram correspondência tipada e cobrem muitas regras, mas o mapa de consumidores não prova sozinho todos os percursos ponta a ponta. Casos combinados em rede são o principal ponto a reforçar.
14. **Confirmação do proprietário:** a tabela abaixo destaca escolhas de dinheiro, bloqueio, prazo, reserva, filial e outros controles. **Não recomendo alterar padrões ou precedências sem sua aprovação.**

#### Escolhas de alto impacto (dinheiro, prazos, renovação, bloqueios, limites, unidades e privacidade)

A coluna “padrão” mostra o valor Koha usado como referência para instalação nova; “—” significa que o padrão é ausente/ilimitado conforme o tipo. “Exceções” são escopos permitidos na regra, não exceções livres na tela.

| Identificador | Tipo / opções | Padrão Koha | Origem Koha | Exceção / permissão | Consumidores / classificação |
|---|---|---|---|---|---|
| `circulation.due_date.return_before_expiry` | boolean | false | ReturnBeforeExpiry | sem exceção por escopo; circulation_policy | desk, opac, api, sip2, periodic_run; nome/função |
| `circulation.loans.loan_count_fields` | option_set; opções: location/itype/ccode/homebranch/holdingbranch | location/itype/ccode | StatisticsFields | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.loans.renewal_base` | options; opções: date_due/now | date_due | ManualRenewalPeriodBase | sem exceção por escopo; circulation_policy | desk, opac, api, sip2; nome/função |
| `circulation.loans.automatic_renewal_base` | options; opções: date_due/now | date_due | AutomaticRenewalPeriodBase | sem exceção por escopo; circulation_policy | periodic_run; nome/função |
| `circulation.loans.automatic_renewal_notices` | options; opções: preferences/never | preferences | AutoRenewalNotices | sem exceção por escopo; circulation_policy | periodic_run; nome/função |
| `circulation.loans.patrons_control_automatic_renewal` | boolean | false | AllowPatronToControlAutorenewal | sem exceção por escopo; circulation_policy | opac; nome/função |
| `circulation.loans.staff_set_automatic_renewal` | boolean | true | AllowSetAutomaticRenewal | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.loans.renew_when_fine_is_paid` | boolean | false | RenewAccruingItemWhenPaid | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.loans.on_site_checkouts` | boolean | false | OnSiteCheckouts | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.loans.on_site_counts_in_limit` | boolean | true | ConsiderOnSiteCheckoutsAsNormalCheckouts | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.loans.switch_on_site` | boolean | false | SwitchOnSiteCheckouts | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.loans.on_site_when_blocked` | boolean | false | OnSiteCheckoutsForce | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.loans.keep_on_site` | boolean | false | OnSiteCheckoutAutoCheck | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.loans.record_local_use` | boolean | false | RecordLocalUseOnReturn | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.loans.tell_debt_at_checkin` | boolean | false | FineNotifyAtCheckin | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.loans.confirm_parts` | boolean | false | CircConfirmItemParts | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.loans.barcode_filter` | options; opções: OFF/whitespace/cuecat/T-prefix/EAN13 | OFF | itemBarcodeInputFilter | sem exceção por escopo; circulation_policy | desk, opac, api, sip2; nome/função |
| `circulation.debt.checkout_debt_limit` | money_limit | 5 | noissuescharge | branch, patron_category; money_policy | desk, sip2; patron_block |
| `circulation.debt.renewal_debt_limit` | money_limit | 100 | FineNoRenewals | sem exceção por escopo; money_policy | desk, opac, api, sip2, periodic_run; patron_block |
| `circulation.debt.hold_debt_limit` | money_limit | 5 | maxoutstanding | sem exceção por escopo; money_policy | opac, api; patron_block |
| `circulation.debt.overdue_fine_cap` | money_limit | não definido | MaxFine | sem exceção por escopo; money_policy | desk, sip2, periodic_run; money |
| `circulation.debt.require_payment_method` | boolean | false | RequirePaymentType | sem exceção por escopo; money_policy | desk; money |
| `circulation.debt.receipt_numbering` | options; opções: line/incremental/annual/branchyyyymmincr | line | AutoCreditNumber | sem exceção por escopo; money_policy | desk, sip2; money |
| `circulation.debt.numbered_credits` | option_set; opções: PAYMENT/COMPENSATION/REPLACEMENT/WRITEOFF/FORGIVEN/DISCOUNT/REFUND/CANCELLATION/CREDIT/LOST_FOUND/PROCESSING_FOUND/OVERPAYMENT/PURCHASE | PAYMENT | decisão Elzevir/sem origem Koha | sem exceção por escopo; money_policy | desk, sip2; money |
| `circulation.debt.open_receipt_after_payment` | boolean | false | FinePaymentAutoPopup | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.debt.confirm_rental_fee` | boolean | false | RentalFeesCheckoutConfirmation | sem exceção por escopo; money_policy | desk, sip2; money |
| `circulation.debt.list_asks_debt_once` | boolean | false | IssuingInProcess | sem exceção por escopo; money_policy | desk; money |
| `circulation.debt.charge_lost_items` | boolean | true | WhenLostChargeReplacementFee | sem exceção por escopo; money_policy | desk, periodic_run; money |
| `circulation.debt.forgive_lost_item_fine` | boolean | false | WhenLostForgiveFine | sem exceção por escopo; money_policy | desk, periodic_run; money |
| `circulation.debt.lost_refund_days` | whole_number | não definido | NoRefundOnLostReturnedItemsAge | sem exceção por escopo; money_policy | desk, sip2; money |
| `circulation.debt.paid_lost_refund_days` | whole_number | não definido | NoRefundOnLostFinesPaidAge | sem exceção por escopo; money_policy | desk, sip2; money |
| `circulation.debt.auto_use_credits` | boolean | false | AccountAutoReconcile | sem exceção por escopo; money_policy | desk, sip2; money |
| `circulation.desk_blocks.allow_fine_override` | boolean | false | AllowFineOverride | sem exceção por escopo; money_policy | desk, sip2; patron_block |
| `circulation.desk_blocks.all_fines_need_override` | boolean | true | AllFinesNeedOverride | sem exceção por escopo; money_policy | desk, sip2; patron_block |
| `circulation.desk_blocks.allow_too_many_override` | boolean | true | AllowTooManyOverride | sem exceção por escopo; money_policy | desk, sip2; patron_block |
| `circulation.desk_blocks.allow_not_for_loan_override` | boolean | false | AllowNotForLoanOverride | sem exceção por escopo; money_policy | desk, sip2; patron_block |
| `circulation.desk_blocks.allow_hold_policy_override` | boolean | false | AllowHoldPolicyOverride | sem exceção por escopo; money_policy | desk; patron_block |
| `circulation.desk_blocks.allow_renewal_limit_override` | boolean | false | AllowRenewalLimitOverride | sem exceção por escopo; money_policy | desk; patron_block |
| `circulation.desk_blocks.allow_renewal_debt_override` | boolean | false | AllowFineOverrideRenewing | sem exceção por escopo; money_policy | desk; patron_block |
| `circulation.desk_blocks.allow_renewal_on_hold_override` | boolean | false | AllowRenewalOnHoldOverride | sem exceção por escopo; money_policy | desk; patron_block |
| `circulation.desk_blocks.renewal_exception_passes_rest` | boolean | false | decisão Elzevir/sem origem Koha | sem exceção por escopo; money_policy | desk; patron_block |
| `circulation.desk_blocks.lost_item_checkout` | options; opções: confirm/alert/nothing | alert | IssueLostItem | sem exceção por escopo; money_policy | desk, sip2; patron_block |
| `circulation.desk_blocks.auto_return_checked_out` | boolean | false | AutoReturnCheckedOutItems | sem exceção por escopo; money_policy | desk; patron_block |
| `circulation.desk_blocks.allow_several_copies` | boolean | true | AllowMultipleIssuesOnABiblio | sem exceção por escopo; money_policy | desk, sip2; patron_block |
| `circulation.desk_blocks.overdues_block_checkout` | options; opções: noblock/confirmation/block | noblock | OverduesBlockCirc | sem exceção por escopo; money_policy | desk, sip2; patron_block |
| `circulation.desk_blocks.younger_than_audience` | options; opções: noblock/confirmation/block | noblock | AgeRestrictionMarker, AgeRestrictionOverride | sem exceção por escopo; money_policy | desk, opac, api, sip2; patron_block |
| `circulation.desk_blocks.ask_previous_loan` | options; opções: hardno/hardyes | hardno | CheckPrevCheckout | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.desk_blocks.previous_loan_days` | whole_number | 0 | CheckPrevCheckoutDelay | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.desk_blocks.restriction_blocks_renewing` | boolean | false | RestrictionBlockRenewing | sem exceção por escopo; money_policy | desk, opac, api, sip2, periodic_run; patron_block |
| `circulation.desk_blocks.block_withdrawn_returns` | boolean | true | BlockReturnOfWithdrawnItems | sem exceção por escopo; money_policy | desk, sip2; patron_block |
| `circulation.desk_blocks.block_lost_returns` | boolean | false | BlockReturnOfLostItems | sem exceção por escopo; money_policy | desk, sip2; patron_block |
| `circulation.desk_blocks.overdues_block_renewing` | options; opções: allow/block/blockitem | allow | OverduesBlockRenewing | sem exceção por escopo; money_policy | desk, opac, api, sip2, periodic_run; patron_block |
| `circulation.desk_blocks.restrict_failed_notices` | boolean | false | RestrictPatronsWithFailedNotices | sem exceção por escopo; money_policy | desk, opac, api, sip2, periodic_run; patron_block |
| `circulation.closed_days.fines_calendar` | options; opções: noFinesWhenClosed/ignoreCalendar | noFinesWhenClosed | finesCalendar | branch; money_policy | desk, sip2, periodic_run; money |
| `circulation.closed_days.fines_include_grace_period` | boolean | true | FinesIncludeGracePeriod | sem exceção por escopo; money_policy | desk, sip2, periodic_run; money |
| `circulation.closed_days.charge_fines_on_closed_days` | boolean | false | ChargeFinesOnClosedDays | branch; money_policy | desk, sip2, periodic_run; money |
| `circulation.closed_days.rental_skips_closed_days` | boolean | true | decisão Elzevir/sem origem Koha | sem exceção por escopo; money_policy | desk, opac, api, sip2, periodic_run; money |
| `circulation.closed_days.suspensions_calendar` | options; opções: noSuspensionsWhenClosed/ignoreCalendar | noSuspensionsWhenClosed | SuspensionsCalendar | branch; money_policy | desk, sip2; patron_block |
| `circulation.closed_days.cumulative_restriction_periods` | boolean | false | CumulativeRestrictionPeriods | sem exceção por escopo; money_policy | desk, sip2; patron_block |
| `circulation.closed_days.overdue_notice_calendar` | boolean | false | OverdueNoticeCalendar | sem exceção por escopo; money_policy | periodic_run; patron_block |
| `circulation.high_holds.decrease_loan_high_holds` | boolean | false | decreaseLoanHighHolds | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.high_holds.decrease_loan_high_holds_control` | options; opções: static/dynamic | static | decreaseLoanHighHoldsControl | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.high_holds.decrease_loan_high_holds_value` | whole_number | não definido | decreaseLoanHighHoldsValue | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.high_holds.decrease_loan_high_holds_duration` | whole_number | não definido | decreaseLoanHighHoldsDuration | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.high_holds.decrease_loan_high_holds_ignore_statuses` | option_set; opções: damaged/itemlost/withdrawn/notforloan | não definido | decreaseLoanHighHoldsIgnoreStatuses | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.holds.patron_changes_pickup` | option_set; opções: pending/intransit/suspended | não definido | OPACAllowUserToChangeBranch | sem exceção por escopo; circulation_policy | opac, api; nome/função |
| `circulation.loans.patron_loan_notes` | boolean | false | AllowCheckoutNotes | sem exceção por escopo; circulation_policy | opac, api; nome/função |
| `circulation.return_claims.claim_returned_charge_fee` | options; opções: ask/charge/no_charge | ask | ClaimReturnedChargeFee | sem exceção por escopo; money_policy | desk; money |
| `circulation.return_claims.claim_returned_lost_value` | whole_number | não definido | ClaimReturnedLostValue | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.return_claims.claim_returned_term_days` | whole_number | não definido | decisão Elzevir/sem origem Koha | sem exceção por escopo; money_policy | desk; money |
| `circulation.return_claims.claim_returned_warning_threshold` | whole_number | não definido | ClaimReturnedWarningThreshold | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.return_claims.clean_up_return_claims_days` | whole_number | não definido | CleanUpDatabaseReturnClaims | sem exceção por escopo; privacy_policy | desk; nome/função |
| `circulation.lost_items.update_item_lost_status_when_paid` | whole_number | 0 | UpdateItemLostStatusWhenPaid | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.lost_items.update_item_lost_status_when_writeoff` | whole_number | 0 | UpdateItemLostStatusWhenWriteoff | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.pull_by` | options; opções: every_branch/one_branch | every_branch | decisão Elzevir/sem origem Koha | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.transfers.late_after_days` | whole_number | 3 | TransfersMaxDaysWarning | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.pull_shuffled` | boolean | false | RandomizeHoldsQueueWeight | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.pull_skips_closed` | boolean | false | HoldsQueueSkipClosed | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.send_when_cancelled` | boolean | false | TransferWhenCancelAllWaitingHolds | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.can_mark_holds_to_pull_as_lost` | options; opções: do_not_allow/allow/allow_and_notify | do_not_allow | CanMarkHoldsToPullAsLost | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.update_item_when_lost_from_hold_list` | whole_number | não definido | UpdateItemWhenLostFromHoldList | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.hold_notices.hold_reminder_days` | whole_number | não definido | decisão Elzevir/sem origem Koha | sem exceção por escopo; circulation_policy | periodic_run; nome/função |
| `circulation.holds.any_edition` | boolean | false | decisão Elzevir/sem origem Koha | sem exceção por escopo; circulation_policy | desk, opac, api; nome/função |
| `circulation.holds.any_edition_fee_each` | boolean | false | decisão Elzevir/sem origem Koha | sem exceção por escopo; money_policy | desk, opac, api; money |
| `circulation.holds.patrons_suspend_holds` | boolean | true | SuspendHoldsOpac | sem exceção por escopo; circulation_policy | opac, api; nome/função |
| `circulation.holds.expire_waiting_holds` | boolean | false | ExpireReservesMaxPickUpDelay | sem exceção por escopo; circulation_policy | periodic_run; nome/função |
| `circulation.holds.total_holds_limit` | whole_number | 50 | maxreserves | sem exceção por escopo; circulation_policy | desk, opac, api; nome/função |
| `circulation.holds.hold_for_suggester` | boolean | false | PlaceHoldsOnOrdersFromSuggestions | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.default_pickup` | options; opções: loggedinlibrary/homebranch/holdingbranch | loggedinlibrary | DefaultHoldPickupLocation | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.default_end` | boolean | false | DefaultHoldExpirationdate | sem exceção por escopo; circulation_policy | desk, opac, api; nome/função |
| `circulation.holds.default_end_after` | whole_number | 0 | DefaultHoldExpirationdatePeriod | sem exceção por escopo; circulation_policy | desk, opac, api; nome/função |
| `circulation.holds.default_end_unit` | options; opções: days/weeks/months/years | days | DefaultHoldExpirationdateUnitOfTime | sem exceção por escopo; circulation_policy | desk, opac, api; nome/função |
| `circulation.holds.later_day` | boolean | false | AllowHoldDateInFuture | sem exceção por escopo; circulation_policy | desk, opac, api; nome/função |
| `circulation.holds.patrons_choose_later_day` | boolean | false | OPACAllowHoldDateInFuture | sem exceção por escopo; circulation_policy | opac, api; nome/função |
| `circulation.holds.required_days` | options; opções: OFF/start/end/both | OFF | OPACMandatoryHoldDates | sem exceção por escopo; circulation_policy | opac, api; nome/função |
| `circulation.holds.count_days_ahead` | whole_number | 0 | ConfirmFutureHolds | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.holds.later_day_blocks_renewal` | boolean | false | FutureHoldsBlockRenewals | sem exceção por escopo; circulation_policy | desk, opac, api, sip2; nome/função |
| `circulation.holds.fill_holds_at_checkin` | boolean | false | HoldsAutoFill | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.tell_waiting_holds_at_checkin` | boolean | false | WaitingNotifyAtCheckin | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.holds_on_damaged_items` | boolean | true | AllowHoldsOnDamagedItems | sem exceção por escopo; circulation_policy | desk, opac, api, sip2; nome/função |
| `circulation.holds.holds_on_own_loans` | boolean | true | AllowHoldsOnPatronsPossessions | sem exceção por escopo; circulation_policy | desk, opac, api; nome/função |
| `circulation.holds.pickup_where_on_shelf` | boolean | true | OPACHoldsIfAvailableAtPickup | sem exceção por escopo; circulation_policy | opac, api; nome/função |
| `circulation.holds.patron_notes` | boolean | false | OpacHoldNotes | sem exceção por escopo; circulation_policy | opac, api; nome/função |
| `circulation.holds.hold_fee_mode` | options; opções: not_always/any_time_is_placed/any_time_is_collected | not_always | HoldFeeMode | sem exceção por escopo; money_policy | desk, opac, api, sip2; money |
| `circulation.holds.title_hold_fee` | options; opções: highest/lowest/most_common | highest | TitleHoldFeeStrategy | sem exceção por escopo; money_policy | desk, opac, api; money |
| `circulation.holds.patrons_choose_pickup` | boolean | true | OPACAllowUserToChooseBranch | sem exceção por escopo; circulation_policy | opac, api; nome/função |
| `circulation.holds.holds_per_item` | whole_number | 3 | HoldRatioDefault | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.several_items` | boolean | false | DisplayMultiItemHolds | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `circulation.holds.several_titles` | boolean | true | DisplayMultiPlaceHold | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `circulation.holds.print_slip_when_set_aside` | boolean | false | HoldsAutoFillPrintSlip | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.holds.pass_expired_hold_on` | boolean | false | ExpireReservesAutoFill | sem exceção por escopo; circulation_policy | periodic_run; nome/função |
| `circulation.terminals.terminal_tells_messages` | boolean | true | SIP2AddOpacMessagesToScreenMessage | sem exceção por escopo; circulation_policy | sip2; nome/função |
| `circulation.holds.terminal_holds_wait` | boolean | false | HoldsNeedProcessingSIP | sem exceção por escopo; circulation_policy | sip2; nome/função |
| `circulation.enrolment.expired_patron_may_not` | option_set; opções: hold/renew/ill_request | não definido | BlockExpiredPatronOpacActions | sem exceção por escopo; money_policy | opac, api, periodic_run; patron_block |
| `circulation.enrolment.membership_expiry_days_notice` | whole_number | não definido | MembershipExpiryDaysNotice | sem exceção por escopo; circulation_policy | periodic_run; nome/função |
| `circulation.enrolment.notify_borrower_departure` | whole_number | 30 | NotifyBorrowerDeparture | sem exceção por escopo; circulation_policy | desk, opac, sip2; nome/função |
| `circulation.enrolment.cardnumber_shortest` | whole_number | não definido | CardnumberLength | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `circulation.enrolment.cardnumber_longest` | whole_number | não definido | CardnumberLength | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `circulation.enrolment.patron_required_fields` | option_set; opções: first_name/cpf/external_id/date_of_birth/email/second_email/phone/address/staff_note | surname/cardnumber | BorrowerMandatoryField | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `circulation.enrolment.patron_hidden_fields` | option_set; opções: first_name/preferred_name/cpf/external_id/date_of_birth/email/second_email/phone/address/staff_note | não definido | BorrowerUnwantedField | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `circulation.enrolment.change_staff_password` | boolean | false | ForcePasswordResetWhenSetByStaff | sem exceção por escopo; circulation_policy | opac, api; nome/função |
| `circulation.enrolment.patron_folded_fields` | option_set; opções: first_name/preferred_name/cpf/external_id/date_of_birth/email/second_email/phone/address/staff_note | não definido | CollapseFieldsPatronAddForm, PatronQuickAddFields | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.enrolment.dependent_prefill_fields` | option_set; opções: surname/email/phone/address | phone,email,streetnumber,address,city,state,zipcode,country | PrefillGuaranteeField | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.enrolment.update_expiry_date_on_category_change` | options; opções: yes/softyes/softno/no | softyes | UpdateExpiryDateOnCategoryChange | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.enrolment.update_messaging_prefs_on_category_change` | options; opções: yes/softyes/softno/no | softyes | UpdateMessagingPrefsOnCategoryChange | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.enrolment.patron_age_restriction` | whole_number | não definido | PatronAgeRestriction | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `circulation.enrolment.patron_self_registration_age_restriction` | whole_number | não definido | PatronSelfRegistrationAgeRestriction | sem exceção por escopo; circulation_policy | opac; nome/função |
| `circulation.enrolment.show_patron_first_name` | boolean | false | ShowPatronFirstnameIfDifferentThanPreferredname | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.enrolment.notice_email` | options; opções: first_then_second/second_then_first/first/second/both | first_then_second | EmailFieldPrimary, EmailFieldPrecedence, EmailFieldSelection | sem exceção por escopo; circulation_policy | desk, opac, periodic_run; nome/função |
| `circulation.enrolment.copy_to_guarantors` | boolean | false | RedirectGuaranteeEmail | sem exceção por escopo; privacy_policy | desk, opac, periodic_run; nome/função |
| `circulation.enrolment.fee_on_category_change` | boolean | true | FeeOnChangePatronCategory | sem exceção por escopo; money_policy | desk, periodic_run; money |
| `circulation.enrolment.category_change_by_age` | boolean | false | decisão Elzevir/sem origem Koha | sem exceção por escopo; circulation_policy | periodic_run; nome/função |
| `circulation.renewal_notices.renewal_notice` | boolean | false | RenewalSendNotice | sem exceção por escopo; circulation_policy | desk, opac, api, sip2, periodic_run; nome/função |
| `circulation.hold_notices.hold_placed_patron_email` | boolean | false | EmailPatronWhenHoldIsPlaced | sem exceção por escopo; circulation_policy | desk, opac, api; nome/função |
| `circulation.hold_notices.hold_placed_library_email` | boolean | false | emailLibrarianWhenHoldIsPlaced | sem exceção por escopo; circulation_policy | desk, opac, api; nome/função |
| `circulation.printed_notices.print_notices_max_lines` | whole_number | 0 | PrintNoticesMaxLines | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.printed_notices.email_overdues_no_email` | boolean | true | EmailOverduesNoEmail | sem exceção por escopo; circulation_policy | periodic_run; nome/função |
| `circulation.account_messages.welcome_email` | boolean | false | AutoEmailNewUser | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `circulation.cash.difference_closed_alone` | money_limit | não definido | decisão Elzevir/sem origem Koha | sem exceção por escopo; money_policy | desk; money |
| `circulation.cash.require_cash_session` | boolean | false | RequireCashRegister | sem exceção por escopo; money_policy | desk; money |
| `circulation.account_messages.password_change_email` | boolean | true | NotifyPasswordChange | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `circulation.account_messages.payment_receipt_email` | boolean | false | AutomaticEmailReceipts | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.privacy.policy_consent` | options; opções: not_asked/Permissive/Enforced | not_asked | PrivacyPolicyConsent | sem exceção por escopo; privacy_policy | opac, api; nome/função |
| `circulation.privacy.unsubscribe_reflection_days` | whole_number | não definido | UnsubscribeReflectionDelay | sem exceção por escopo; privacy_policy | opac, periodic_run; nome/função |
| `circulation.privacy.last_borrowers` | whole_number | 0 | StoreLastBorrower | sem exceção por escopo; privacy_policy | desk, opac, periodic_run; nome/função |
| `circulation.privacy.last_borrowers_days` | whole_number | 0 | AnonymizeLastBorrower, AnonymizeLastBorrowerDays | sem exceção por escopo; privacy_policy | opac, periodic_run; nome/função |
| `circulation.privacy.patron_activity` | option_set; opções: creation/login/connection/check_out/renewal/check_in/hold/api_verify | não definido | TrackLastPatronActivityTriggers | sem exceção por escopo; privacy_policy | desk, opac, api, sip2, periodic_run; nome/função |
| `circulation.privacy.kept_patron_reports` | options; opções: days_7/days_15/days_30/days_60/days_90/days_180/days_365 | days_30 | decisão Elzevir/sem origem Koha | sem exceção por escopo; privacy_policy | desk, periodic_run; nome/função |
| `circulation.privacy.kept_reports` | options; opções: no_limit/days_30/days_90/days_365/years_2/years_5 | no_limit | decisão Elzevir/sem origem Koha | sem exceção por escopo; privacy_policy | desk, periodic_run; nome/função |
| `catalog.portal.page_problems` | options; opções: nobody/patrons/anyone | nobody | OPACReportProblem | sem exceção por escopo; catalog_policy | opac; nome/função |
| `circulation.enrolment.enrolment_renewal_base` | options; opções: now/dateexpiry/combination | now | BorrowerRenewalPeriodBase | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.closed_days.pickup_skips_closed_days` | boolean | false | ExcludeHolidaysFromMaxPickUpDelay | sem exceção por escopo; circulation_policy | desk; nome/função |
| `circulation.closed_days.expire_holds_on_closed_days` | boolean | true | ExpireReservesOnHolidays | sem exceção por escopo; circulation_policy | periodic_run; nome/função |
| `circulation.debt.credits_lower_renewal_debt` | boolean | true | FineNoRenewalsIncludeCredits | sem exceção por escopo; money_policy | desk, opac, api, sip2, periodic_run; patron_block |
| `circulation.debt.debt_blocks_automatic_renewal` | boolean | false | FineNoRenewalsBlockAutoRenew | sem exceção por escopo; money_policy | periodic_run; patron_block |
| `circulation.desk_blocks.overdue_restriction_end` | options; opções: no/when_no_overdue/when_no_overdue_causing_debarment | no | AutoRemoveOverduesRestrictions | sem exceção por escopo; money_policy | desk, sip2, periodic_run; patron_block |
| `circulation.holds.renew_when_copies_fill_holds` | boolean | false | AllowRenewalIfOtherItemsAvailable | sem exceção por escopo; circulation_policy | desk, opac, api, sip2, periodic_run; nome/função |
| `circulation.desk_blocks.allow_held_item_checkout` | boolean | true | AllowHoldCheckoutOverride | sem exceção por escopo; money_policy | desk; patron_block |
| `opac.account.password_change` | boolean | true | OpacPasswordChange | sem exceção por escopo; circulation_policy | opac; nome/função |
| `opac.account.password_reset` | boolean | false | OpacResetPassword | sem exceção por escopo; circulation_policy | opac; nome/função |
| `opac.account.renewals` | boolean | true | OpacRenewalAllowed | sem exceção por escopo; circulation_policy | opac; nome/função |
| `opac.account.hold_requests` | boolean | true | OPACHoldRequests | sem exceção por escopo; circulation_policy | opac; nome/função |
| `opac.interlibrary.over_limit_waits` | boolean | true | decisão Elzevir/sem origem Koha | sem exceção por escopo; circulation_policy | opac; nome/função |
| `opac.interlibrary.loan_terms` | text; formato paragraph | não definido | decisão Elzevir/sem origem Koha | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `opac.interlibrary.loan_terms_answers` | text; formato lines | não definido | decisão Elzevir/sem origem Koha | sem exceção por escopo; circulation_policy | desk, opac; nome/função |
| `opac.suggestions.suggestion_branch` | options; opções: optional/required/hidden | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | sem exceção por escopo; circulation_policy | opac; nome/função |
| `opac.portal.branch_facets` | options; opções: holding/home/both | holding | DisplayLibraryFacets | sem exceção por escopo; system | desk, opac; nome/função |
| `opac.portal.own_branch_first` | boolean | false | SearchMyLibraryFirst | sem exceção por escopo; system | opac; nome/função |
| `opac.portal.branch_pages` | boolean | true | OPACShowLibraries | sem exceção por escopo; system | opac; nome/função |
| `opac.portal.news_of_any_branch` | boolean | false | OpacNewsLibrarySelect | sem exceção por escopo; system | opac; nome/função |
| `staff.accounts.wrong_passwords_before_wait` | whole_number | não definido | FailedLoginAttempts | sem exceção por escopo; system | desk, opac, api; nome/função |
| `circulation.courses.course_end_notice_days` | whole_number | 14 | decisão Elzevir/sem origem Koha | sem exceção por escopo; circulation_policy | desk; nome/função |
| `staff.accounts.ask_branch` | boolean | false | ForceLibrarySelection | sem exceção por escopo; system | desk; nome/função |
| `staff.accounts.branch_by_network` | boolean | true | StaffLoginLibraryBasedOnIP | sem exceção por escopo; system | desk; nome/função |
| `staff.accounts.branch_only_from_network` | boolean | false | StaffLoginRestrictLibraryByIP | sem exceção por escopo; system | desk; nome/função |
| `staff.accounts.loan_rules_at_session_branch` | boolean | false | DefaultToLoggedInLibraryCircRules | sem exceção por escopo; system | desk; nome/função |
| `staff.accounts.overdue_notices_at_session_branch` | boolean | false | DefaultToLoggedInLibraryOverdueTriggers | sem exceção por escopo; system | desk; nome/função |
| `staff.accounts.notice_texts_at_session_branch` | boolean | false | DefaultToLoggedInLibraryNoticesSlips | sem exceção por escopo; system | desk; nome/função |
| `staff.accounts.requests_of_own_branches` | boolean | false | IndependentBranchesPatronModifications | sem exceção por escopo; system | desk; nome/função |
| `staff.accounts.transfers_need_every_branch` | boolean | false | IndependentBranchesTransfers | sem exceção por escopo; system | desk; nome/função |
| `staff.accounts.branches_kept_apart` | boolean | false | IndependentBranches | sem exceção por escopo; system | desk; nome/função |
| `staff.accounts.limited_item_fields` | option_set; opções: home_branch/holding_branch/policy/location/collection/call_number/copy_number/inventory_number/price/replacement_price/acquired_on/lost/damaged/withdrawn/not_for_loan/restricted/public_note/staff_note | não definido | SubfieldsToAllowForRestrictedBatchmod, SubfieldsToAllowForRestrictedEditing | sem exceção por escopo; system | desk; nome/função |
| `staff.interface.own_branch_items` | boolean | false | FilterSearchResultsByLoggedInBranch | sem exceção por escopo; system | desk; nome/função |
| `circulation.branches.loan_rules_of` | options; opções: ItemHomeLibrary/PatronLibrary/PickupLibrary | ItemHomeLibrary | CircControl | sem exceção por escopo; circulation_policy | desk, opac, api, sip2, periodic_run; nome/função |
| `circulation.branches.item_branch` | options; opções: holdingbranch/homebranch | holdingbranch | HomeOrHoldingBranch | sem exceção por escopo; circulation_policy | desk, opac, api, sip2, periodic_run; nome/função |
| `circulation.branches.hold_rules_of` | options; opções: PatronLibrary/ItemHomeLibrary | PatronLibrary | ReservesControlBranch | sem exceção por escopo; circulation_policy | desk, opac, api, sip2, periodic_run; nome/função |
| `circulation.branches.return_at` | options; opções: anywhere/homebranch/holdingbranch/homeorholdingbranch | anywhere | AllowReturnToBranch | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.branches.hold_other_branches` | boolean | true | canreservefromotherbranches | sem exceção por escopo; circulation_policy | desk, opac, api; nome/função |
| `circulation.branches.return_rules_of` | options; opções: ItemHomeLibrary/ItemHoldingLibrary/CheckInLibrary | ItemHomeLibrary | CircControlReturnsBranch | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.branches.send_back_at_once` | boolean | true | AutomaticItemReturn | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.branches.loss_rules_of` | options; opções: ItemHomeLibrary/PatronLibrary/PickupLibrary | ItemHomeLibrary | LostChargesControl | sem exceção por escopo; circulation_policy | desk, periodic_run; nome/função |
| `circulation.branches.refund_rules_of` | options; opções: CheckinLibrary/ItemHomeBranch/ItemHoldingBranch | CheckinLibrary | RefundLostOnReturnControl | sem exceção por escopo; circulation_policy | desk, sip2; nome/função |
| `circulation.branches.opac_renewals_for` | options; opções: checkoutbranch/itemhomebranch/patronhomebranch/opacrenew | checkoutbranch | OpacRenewalBranch | sem exceção por escopo; circulation_policy | opac; nome/função |
| `circulation.branches.api_renewals_for` | options; opções: apiuserbranch/checkoutbranch/itemhomebranch/patronhomebranch/apirenew | apiuserbranch | RESTAPIRenewalBranch | sem exceção por escopo; circulation_policy | api; nome/função |
| `staff.privacy.hide_patron_contacts` | boolean | false | HidePersonalPatronDetailOnCirculation | sem exceção por escopo; privacy_policy | desk; nome/função |
| `staff.privacy.staff_see_history` | boolean | true | intranetreadinghistory | sem exceção por escopo; privacy_policy | desk; nome/função |
| `circulation.branches.overdue_notice_of` | options; opções: cron/item-homebranch/patron-homebranch | cron | OverdueNoticeFrom | sem exceção por escopo; money_policy | periodic_run; patron_block |
| `technical.acquisitions.fund_values_include_tax` | boolean | true | CalculateFundValuesIncludingTax | sem exceção por escopo; money_policy | catalog; money |
| `technical.acquisitions.price_rounding` | options; opções: exact/nearest_cent | exact | OrderPriceRounding | sem exceção por escopo; money_policy | catalog; money |
| `technical.serials.previous_issue_loanable` | boolean | false | makePreviousSerialAvailable | sem exceção por escopo; catalog_policy | catalog; nome/função |
| `technical.serials.renewal_adds_suggestion` | boolean | false | RenewSerialAddsSuggestion | sem exceção por escopo; catalog_policy | catalog; nome/função |
| `technical.serials.routing_adds_holds` | boolean | false | RoutingListAddReserves | sem exceção por escopo; catalog_policy | catalog; nome/função |

#### Demais escolhas do registro — uma linha por escolha

São configurações que não foram classificadas acima como de impacto direto em dinheiro, prazo, bloqueio, limite, unidade, segurança ou privacidade. O efeito resumido aparece na própria chave, no grupo e nos consumidores.

| Identificador | Tipo | Padrão Koha | Origem | Consumidores |
|---|---|---|---|---|
| `circulation.terminals.terminal_lends_held_items` | options | none | AllowItemsOnHoldCheckoutSIP | sip2 |
| `circulation.terminals.terminal_lends_lent_items` | boolean | false | AllowItemsOnLoanCheckoutSIP | sip2 |
| `circulation.terminals.terminal_asks_to_cancel` | options | no | HoldCancellationRequestSIP | sip2 |
| `circulation.terminals.terminal_tells_location` | boolean | false | UseLocationAsAQInSIP | sip2 |
| `opac.catalog.opac_search_order` | options | relevance | OPACdefaultSortField, OPACdefaultSortOrder | opac, api |
| `staff.catalog.organization_code` | text | OSt | MARCOrgCode | catalog |
| `staff.catalog.part_order` | options | title | ComponentSortField, ComponentSortOrder | catalog, opac |
| `staff.catalog.staff_search_order` | options | relevance | defaultSortField, defaultSortOrder | catalog |
| `circulation.service.service_idle` | options | minutes_15 | própria | desk |
| `catalog.bin.bin_days` | whole_number | 0 | própria | catalog |
| `catalog.bin.bin_auto_purge` | boolean | false | própria | catalog, periodic_run |
| `catalog.portal.harvest_items` | boolean | false | OAI-PMH:ConfFile | harvest |
| `catalog.portal.opac_on_order` | boolean | false | OPACAcquisitionDetails | opac |
| `catalog.portal.missed_search_days` | whole_number | 180 | própria | opac, periodic_run |
| `catalog.portal.record_reports` | options | nobody | OpacCatalogConcerns | opac |
| `catalog.portal.popular_titles` | boolean | false | OpacTopissue | opac |
| `catalog.portal.next_shelf` | option_set | shown,branch,location,collection | OPACShelfBrowser, ShelfBrowserUsesHomeBranch, ShelfBrowserUsesLocation, ShelfBrowserUsesCcode | opac |
| `catalog.portal.own_searches` | boolean | true | EnableOpacSearchHistory | opac |
| `circulation.desk_search.item_barcode_fallback_search` | boolean | false | itemBarcodeFallbackSearch | desk |
| `circulation.desk_blocks.block_withdrawing_when` | option_set | não definido | PreventWithdrawingItemsStatus | desk |
| `opac.account.patron_details` | boolean | true | OPACPatronDetails | desk, opac |
| `opac.account.approve_details` | boolean | false | AutoApprovePatronProfileSettings | desk, opac |
| `opac.account.list_sharing` | boolean | false | OpacAllowSharingPrivateLists | opac |
| `opac.account.self_registration` | boolean | false | PatronSelfRegistration | opac |
| `opac.account.self_registration_verify` | boolean | false | PatronSelfRegistrationVerifyByEmail | opac |
| `opac.account.self_registration_waiting_days` | whole_number | 0 | PatronSelfRegistrationExpireTemporaryAccountsDelay | opac |
| `opac.account.self_registration_unique_email` | boolean | false | PatronSelfRegistrationEmailMustBeUnique | opac |
| `opac.account.registration_mail` | options | none | EmailPatronRegistrations | periodic_run |
| `opac.account.registration_mail_address` | text | não definido | EmailAddressForPatronRegistrations | periodic_run |
| `opac.account.virtual_card` | boolean | false | OPACVirtualCard | opac |
| `opac.account.virtual_card_code` | options | code39 | OPACVirtualCardBarcode | opac |
| `opac.account.savings` | option_set | não definido | OPACShowSavings | opac |
| `opac.portal.library_networks` | text | não definido | RestrictedPageLocalIPs | opac |
| `opac.portal.hidden_records_networks` | text | não definido | OpacSuppressionByIPRange | opac |
| `opac.portal.author_information` | option_set | não definido | OPACAuthorIdentifiersAndInformation | opac |
| `opac.portal.hidden_notes` | option_set | não definido | NotesToHide | opac, api |
| `opac.account.sign_in_with` | options | cardnumber | OPACLoginLabelTextContent | opac, api |
| `opac.suggestions.others_suggestions` | boolean | false | OPACViewOthersSuggestions | opac |
| `opac.suggestions.visitor_suggestions` | boolean | false | AnonSuggestions | opac |
| `opac.interlibrary.approved_at_once` | boolean | false | ILLModuleUnmediated | opac |
| `opac.interlibrary.request_mails` | option_set | não definido | ILLSendStaffNotices | opac |
| `opac.interlibrary.request_mail_address` | text | não definido | ILLDefaultStaffEmail | opac |
| `opac.interlibrary.copy_terms` | text | não definido | própria | desk, opac |
| `opac.interlibrary.copy_terms_answers` | text | não definido | própria | desk, opac |
| `opac.interlibrary.status_names` | text | não definido | própria | desk, opac |
| `opac.suggestions.purchase_suggestions` | boolean | true | suggestion | opac |
| `opac.suggestions.suggestion_author` | options | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | opac |
| `opac.suggestions.suggestion_publisher` | options | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | opac |
| `opac.suggestions.suggestion_place` | options | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | opac |
| `opac.suggestions.suggestion_series` | options | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | opac |
| `opac.suggestions.suggestion_isbn` | options | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | opac |
| `opac.suggestions.suggestion_year` | options | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | opac |
| `opac.suggestions.suggestion_quantity` | options | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | opac |
| `opac.suggestions.suggestion_format` | options | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | opac |
| `opac.suggestions.suggestion_reason` | options | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | opac |
| `opac.suggestions.suggestion_note` | options | optional | OPACSuggestionMandatoryFields, OPACSuggestionUnwantedFields | opac |
| `opac.suggestions.max_open_suggestions` | whole_number | não definido | MaxOpenSuggestions | opac |
| `opac.suggestions.max_total_suggestions` | whole_number | não definido | MaxTotalSuggestions | opac |
| `opac.suggestions.suggestion_period_days` | whole_number | não definido | NumberOfSuggestionDays | opac |
| `opac.suggestions.new_suggestion_mail` | options | none | EmailPurchaseSuggestions | periodic_run |
| `opac.suggestions.suggestion_mail_address` | text | não definido | EmailAddressForSuggestions | periodic_run |
| `opac.portal.maintenance` | boolean | false | OpacMaintenance | opac |
| `opac.portal.public_catalog` | boolean | true | OpacPublic | opac |
| `opac.portal.patron_accounts` | boolean | true | opacuserlogin | opac |
| `opac.portal.copies_show` | options | holding | OpacLocationBranchToDisplay | opac |
| `opac.portal.results_show` | options | homebranch | OPACResultsLibrary | opac |
| `opac.portal.place_looks_at` | options | homebranch | SearchLimitLibrary | desk, opac |
| `opac.reading_lists.public_reading_lists` | boolean | true | própria | opac |
| `opac.reading_lists.reading_list_instructors` | boolean | true | própria | opac |
| `staff.accounts.protect_system_accounts` | boolean | true | ProtectSuperlibrarianPrivileges | desk |
| `staff.accounts.record_sign_ins` | boolean | false | AuthSuccessLog | desk |
| `circulation.offline.offline_oldest_days` | whole_number | 30 | própria | desk |
| `circulation.offline.offline_payments` | boolean | true | própria | desk |
| `circulation.discharges.discharge_on_date_at_once` | boolean | false | própria | desk, opac |
| `circulation.discharges.use_discharge` | boolean | false | useDischarge | desk, opac |
| `staff.accounts.session_minutes` | whole_number | 1d | timeout | desk |
| `staff.interface.desk_sounds` | boolean | false | AudioAlerts | desk |
| `staff.interface.first_weekday` | options | 0 | CalendarFirstDayOfWeek | desk |
| `staff.interface.browse_results` | boolean | false | BrowseResultSelection | catalog |
| `staff.interface.last_patrons` | whole_number | 0 | showLastPatron, showLastPatronCount | desk |
| `staff.interface.patron_suggestions` | boolean | true | PatronAutoComplete | desk |
| `technical.acquisitions.create_items` | options | ordering | AcqCreateItem | catalog |
| `technical.acquisitions.orders_from` | text | não definido | AcquisitionsDefaultEmailAddress | catalog |
| `technical.acquisitions.orders_reply_to` | text | não definido | AcquisitionsDefaultReplyTo | catalog |
| `technical.serials.carry_notes` | boolean | true | PreserveSerialNotes | catalog |
| `technical.serials.routing_lists` | boolean | true | RoutingSerials | catalog |
| `technical.serials.copy_leaves_empty` | option_set | não definido | SubscriptionDuplicateDroppedInput | catalog |
| `technical.serials.staff_issue_count` | whole_number | 3 | StaffSerialIssueDisplayCount | catalog |
| `technical.serials.opac_issue_count` | whole_number | 3 | OPACSerialIssueDisplayCount | catalog |
| `technical.serials.claims_from` | text | não definido | SerialsDefaultEmailAddress | catalog |
| `technical.serials.claims_reply_to` | text | não definido | SerialsDefaultReplyTo | catalog |
| `technical.cataloging.consider_heading_use` | boolean | false | ConsiderHeadingUse | catalog |
| `technical.cataloging.show_heading_use` | boolean | false | ShowHeadingUse | catalog |
| `technical.cataloging.authority_hierarchy` | boolean | false | AuthDisplayHierarchy | catalog |
| `technical.cataloging.related_terms_in_search` | boolean | false | IncludeSeeAlsoFromInSearches | catalog |
| `technical.cataloging.content_warning_field` | text | não definido | ContentWarningField | catalog |
| `technical.cataloging.existing_headings_only` | boolean | false | RequireChoosingExistingAuthority | catalog |
| `technical.cataloging.field_help_address` | text | não definido | MarcFieldDocURL | catalog |
| `technical.cataloging.import_protected` | option_set | não definido | própria | catalog |
| `technical.cataloging.import_fills` | option_set | não definido | própria | catalog |
| `technical.cataloging.import_joins` | option_set | não definido | própria | catalog |
| `technical.cataloging.import_keeps_missing` | option_set | não definido | própria | catalog |
| `technical.cataloging.unique_inventory_number` | boolean | false | UniqueItemFields | catalog |
| `technical.printing.order_columns` | options | with_taxes | OrderPdfFormat | catalog |
| `technical.printing.order_text` | text | não definido | 1PageOrderPDFText | catalog |

### 3.2 Configurações em `elzevir.toml` (fora do registro de escolhas)

O mapa `FILE_KEYS` em `crates/elzevir-app/src/file_keys.rs` contém **130 caminhos** de configuração do arquivo e associa cada um à explicação/origem correspondente. A tabela abaixo lista cada caminho; os caminhos sob `notices` podem causar mensagens externas quando o serviço é configurado e ativado. Nenhum envio foi executado nesta auditoria.

| Caminho | Efeito |
|---|---|
| `library.time_zone` | fuso horário da instituição; usado no cálculo e exibição de datas |
| `catalog.auto_barcode` | geração de códigos/barcodes de exemplares |
| `call_number.author_table` | tabela de Cutter/autor para sugestão de chamada |
| `search.complete_words` | como a busca interpreta termos e números cancelados |
| `search.cancelled_numbers` | como a busca interpreta termos e números cancelados |
| `circulation.renewal_base` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.automatic_renewal_base` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.automatic_renewal_notices` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.patrons_control_automatic_renewal` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.on_site_checkouts` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.record_local_use` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.enrolment_renewal_base` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.holds.expire_waiting` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.holds.patrons_suspend` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.long_overdue.days` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.long_overdue.lost_status` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.long_overdue.charge` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.long_overdue.max_days` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.long_overdue.mark_returned` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `circulation.long_overdue.skip_lost_statuses` | prazos, renovações, empréstimos no local, reservas, suspensão e atraso prolongado |
| `privacy.reading_history_days` | retenção de histórico, anonimização de leitores/doadores e política de privacidade |
| `privacy.anonymize_expired_days` | retenção de histórico, anonimização de leitores/doadores e política de privacidade |
| `privacy.donor_days` | retenção de histórico, anonimização de leitores/doadores e política de privacidade |
| `privacy.policy_url` | retenção de histórico, anonimização de leitores/doadores e política de privacidade |
| `serials.carry_notes` | recebimento, encaminhamento, notas e alertas de periódicos |
| `serials.previous_issue_loanable` | recebimento, encaminhamento, notas e alertas de periódicos |
| `serials.renewal_adds_suggestion` | recebimento, encaminhamento, notas e alertas de periódicos |
| `serials.routing_lists` | recebimento, encaminhamento, notas e alertas de periódicos |
| `serials.routing_adds_holds` | recebimento, encaminhamento, notas e alertas de periódicos |
| `serials.claims_from` | recebimento, encaminhamento, notas e alertas de periódicos |
| `serials.claims_reply_to` | recebimento, encaminhamento, notas e alertas de periódicos |
| `serials.staff_issue_count` | recebimento, encaminhamento, notas e alertas de periódicos |
| `acquisitions.fund_values_include_tax` | tributos, arredondamento, criação/status de exemplares e campos MARC de pedido |
| `acquisitions.price_rounding` | tributos, arredondamento, criação/status de exemplares e campos MARC de pedido |
| `acquisitions.create_items` | tributos, arredondamento, criação/status de exemplares e campos MARC de pedido |
| `acquisitions.orders_from` | tributos, arredondamento, criação/status de exemplares e campos MARC de pedido |
| `acquisitions.orders_reply_to` | tributos, arredondamento, criação/status de exemplares e campos MARC de pedido |
| `acquisitions.received_item_status` | tributos, arredondamento, criação/status de exemplares e campos MARC de pedido |
| `acquisitions.undone_receipt_item_status` | tributos, arredondamento, criação/status de exemplares e campos MARC de pedido |
| `acquisitions.marc_order` | tributos, arredondamento, criação/status de exemplares e campos MARC de pedido |
| `notices.country` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.area` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.email_reply_to` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.email_return_path` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.overdue_report_to` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.notice_copy_to` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.passed_on_report_to` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.mistakes_to` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.problems_to` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.email.from` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.email.host` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.email.port` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.email.security` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.email.user` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.email.password_env` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.telegram.token_env` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.telegram.api` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.whatsapp.url` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.whatsapp.gateway` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.whatsapp.instance` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.whatsapp.token_env` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.sms.url` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.sms.token_env` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `notices.sms.max_chars` | endereços e canais de aviso; quando ativados podem enviar mensagens externas |
| `printing.spine_labels` | modelos e textos de documentos impressos |
| `printing.patron_cards` | modelos e textos de documentos impressos |
| `printing.receipts` | modelos e textos de documentos impressos |
| `printing.discharges` | modelos e textos de documentos impressos |
| `printing.catalog_card` | modelos e textos de documentos impressos |
| `printing.gift_agreement` | modelos e textos de documentos impressos |
| `printing.gift_thanks` | modelos e textos de documentos impressos |
| `printing.cataloguer` | modelos e textos de documentos impressos |
| `printing.cataloguer_registration` | modelos e textos de documentos impressos |
| `opac.address` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.password_reset` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.self_registration` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.self_registration_verify` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.self_registration_waiting_days` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.patron_details` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.password_change` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.approve_details` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.list_sharing` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.serial_issue_count` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.self_registration_category` | endereço público, conta, recuperação de senha e autoinscrição |
| `opac.self_registration_branches` | endereço público, conta, recuperação de senha e autoinscrição |
| `suggestions.enabled` | sugestões de aquisição e sua retenção |
| `suggestions.required` | sugestões de aquisição e sua retenção |
| `suggestions.hidden` | sugestões de aquisição e sua retenção |
| `suggestions.max_open` | sugestões de aquisição e sua retenção |
| `suggestions.max_total` | sugestões de aquisição e sua retenção |
| `suggestions.period_days` | sugestões de aquisição e sua retenção |
| `suggestions.excluded_categories` | sugestões de aquisição e sua retenção |
| `suggestions.keep_days` | sugestões de aquisição e sua retenção |
| `import.batch_retention_days` | retenção de lotes/fontes de importação |
| `import.source_set_retention_days` | retenção de lotes/fontes de importação |
| `covers.sources` | fontes externas de capas |
| `covers.contact` | fontes externas de capas |
| `sip2.listen` | escuta, TLS/certificado, terminais, prazo e moeda da integração SIP2 |
| `sip2.certificate` | escuta, TLS/certificado, terminais, prazo e moeda da integração SIP2 |
| `sip2.key` | escuta, TLS/certificado, terminais, prazo e moeda da integração SIP2 |
| `sip2.timeout_seconds` | escuta, TLS/certificado, terminais, prazo e moeda da integração SIP2 |
| `sip2.currency` | escuta, TLS/certificado, terminais, prazo e moeda da integração SIP2 |
| `sip2.terminals` | escuta, TLS/certificado, terminais, prazo e moeda da integração SIP2 |
| `z3950.listen` | servidor Z39.50 para o catálogo público |
| `z3950.database` | servidor Z39.50 para o catálogo público |
| `z3950.timeout_seconds` | servidor Z39.50 para o catálogo público |
| `z3950.max_records` | servidor Z39.50 para o catálogo público |
| `sru.enabled` | servidor SRU do catálogo público |
| `sru.base_url` | servidor SRU do catálogo público |
| `sru.title` | servidor SRU do catálogo público |
| `sru.default_records` | servidor SRU do catálogo público |
| `sru.max_records` | servidor SRU do catálogo público |
| `oai.enabled` | repositório OAI-PMH |
| `oai.repository_identifier` | repositório OAI-PMH |
| `oai.base_url` | repositório OAI-PMH |
| `oai.repository_name` | repositório OAI-PMH |
| `oai.admin_email` | repositório OAI-PMH |
| `oai.max_count` | repositório OAI-PMH |
| `draft_sources` | configuração operacional; consultar o módulo indicado |
| `ai.enabled` | provedor, endpoint, credencial e limites do assistente |
| `ai.provider` | provedor, endpoint, credencial e limites do assistente |
| `ai.protocol` | provedor, endpoint, credencial e limites do assistente |
| `ai.endpoint` | provedor, endpoint, credencial e limites do assistente |
| `ai.credential` | provedor, endpoint, credencial e limites do assistente |
| `ai.vision_model` | provedor, endpoint, credencial e limites do assistente |
| `ai.text_model` | provedor, endpoint, credencial e limites do assistente |
| `ai.timeout_seconds` | provedor, endpoint, credencial e limites do assistente |
| `ai_profiles` | configuração operacional; consultar o módulo indicado |
| `ai_daily_limit` | configuração operacional; consultar o módulo indicado |
| `koha_legacy` | configuração operacional; consultar o módulo indicado |

**Configuração do servidor** (outro arquivo TOML, distinto do arquivo de políticas da instituição):

| Identificador | Padrão/precedência | Efeito e validação |
|---|---|---|
| `server.data_dir` | obrigatório; CLI pode sobrescrever | Pasta dos dados. |
| `server.listen` | `127.0.0.1:7390`; CLI > arquivo > padrão | Endereço de escuta. |
| `server.insecure_cookies` | `false` | Permite cookies inseguros apenas se explicitamente ativado. Recomendo manter falso em HTTPS/produção. |
| `server.iri_base` | ausente | Base das IRIs públicas. |
| `server.public_address` | ausente | Endereço público utilizado por serviços que precisam construir URLs. |
| `server.lang` | idioma de primeira execução | Idioma inicial da interface. |
| `server.blocking_threads` | padrão interno | Limite de trabalho bloqueante. |

O parser do servidor limita o arquivo a 64 KiB; o parser da configuração institucional limita a 1 MiB. Ambos rejeitam campos desconhecidos. No servidor, opções de linha de comando prevalecem sobre arquivo e valores internos. Configuração inválida deve falhar antes de criar banco/dados, conforme os testes de `server_config.rs`.

### 3.3 Configurações particularmente sensíveis

- **Dinheiro e cobranças:** limites de dívida para empréstimo/reserva/renovação; teto de multa; cobrança de item perdido; crédito automático; reembolso; taxa de reserva; taxa de aluguel; arredondamento e tributos de aquisição; caixa e numeração de recibos.
- **Bloqueios e exceções:** dívida, atrasos, leitor suspenso/vencido, exemplar retirado/restrito/perdido, limite de empréstimos, renovação com reserva, idade do público-alvo e permissões de exceção no balcão.
- **Prazos e calendário:** duração do empréstimo, data fixa, dias fechados, calendário da multa e suspensão, prazo de retirada da reserva, aviso de vencimento, renovação manual/automática e ciclo de periódicos.
- **Unidades:** unidade que fornece regra de empréstimo, devolução, reserva, perda/reembolso, filial proprietária/atual, unidade do balcão, retirada, remessa e separação de filiais.
- **Segurança/privacidade:** cookie, usuário/senha de e-mail e mensagens, credencial de IA, login de Z39.50, SIP2 e certificados; retenção/anonymização e histórico de leitores.

**Achado sobre configuração sem efeito:** não encontrei escolha do registro tipado com `effect` diferente de `decides`, e as 130 chaves de arquivo estão no mapa usado pela página de configuração. Isso reduz o risco de opção “decorativa”, mas não é prova dinâmica de que cada controle altere todos os fluxos prometidos. A CI deve continuar verificando a correspondência entre chave, leitor, consumidor e tela.

---

## 4. Modelo biblioteconômico e fluxos

### 4.1 BIBFRAME

O modelo está alinhado à decisão aprovada no repositório e não deve ser redesenhado nesta auditoria:

- **Work (Obra):** conteúdo intelectual, autores/contribuições, assuntos, idioma, classificação e público-alvo.
- **Instance (Instância):** edição/publicação que materializa uma Work; ISBN/ISSN, editora, local/data de publicação, descrição física, série e notas.
- **Item (Exemplar):** unidade concreta de acervo; código de barras, filial, localização, coleção, chamada e situação de circulação.
- **Agent (Agente):** pessoa, família, organização ou evento, normalizado e relacionado às Works.
- **Subject (Assunto):** entidade de assunto e subdivisões, ligada às Works.
- **Hub:** agrupamento de Works relacionadas, como expressões/traduções/adaptações relacionadas.

A ontologia BIBFRAME 3.0.1 está fixada; os testes contam 224 classes e 231 propriedades. `crates/elzevir-store/tests/bibframe_coverage.rs` verifica propriedades tipadas e propriedades genéricas, relações aninhadas, IRIs, edição concorrente e valores. Isso é uma boa base para o modelo, mas não substitui avaliação catalográfica de amostras.

### 4.2 Catalogação, autoridades, chamada e etiquetas

- A arquitetura separa MARC de domínio: MARC21 é entrada/saída; as tags não são o modelo interno.
- Agentes e assuntos têm registros próprios; correspondências incompatíveis ou ambíguas são recusadas.
- Mesclagem de autoridades transfere vínculos, mantém versões e histórico e possui caminho de desfazer em `crates/elzevir-store/src/authority_merge.rs`.
- Atributos de chamada e tabela de Cutter podem depender de tabela local; a política de classificação e Cutter exige avaliação profissional.
- Etiquetas e números de chamada devem ser verificados com amostras físicas (ordenação, pontuação, Cutter, localização, exemplar e filial).

**Recomendação biblioteconômica:** revisar uma amostra real anonimizada com diferentes tipos de material e formas de autoridade; confirmar se os valores e relações que aparecem no registro correspondem à semântica que o catalogador espera. Marcar os critérios de classificação e chamada como “precisa de avaliação de bibliotecário”.

### 4.3 MARC21 e UNIMARC

- O round trip MARC21 usa amostra do oracle Koha e testa 200 registros, incluindo bytes ISO 2709, exportação sem alteração, edição de campo e preservação dos demais exemplares e subcampos.
- UNIMARC usa projeção MARC21; o registro original é mantido quando não há edição. Ao editar, campos sem projeção legível são preservados nas condições descritas, mas campos sem equivalente semântico não podem ser convertidos como se fossem equivalentes.
- A perda declarada é conhecida e listada; não chamar isso de defeito de execução. Exigir revisão antes de exportação em massa para outra família MARC.

### 4.4 Z39.50/SRU, OPAC e descoberta

- Z39.50 e SRU estão no fluxo de fontes para catalogação por cópia; erros de conexão/timeout e registros ilegíveis têm resultados separados.
- O risco de TLS do cliente Z39.50 está em F-01.
- A busca pública e a conta do leitor têm suas próprias escolhas e permissões; validar se a unidade mostrada e a regra aplicada correspondem à política da rede.
- Não avaliei cada servidor externo, nem fiz tráfego real durante esta auditoria.

### 4.5 Aquisições e periódicos

- O código e a documentação cobrem pedidos, orçamentos/fundos, recebimento, faturas, fornecedores e sugestão de compra.
- A configuração separa arredondamento e inclusão de impostos; os status de exemplares na recepção e no cancelamento são configurações distintas.
- Periódicos têm frequência, padrão de numeração, previsões, fascículos, routing lists e alertas. A cópia de assinatura tem uma escolha própria do que deve ficar vazio.
- **Precisa de avaliação de bibliotecário:** recebimento de fascículos, sequência, fascículo irregular, histórico, roteiros de circulação e correspondência com a coleção.

---

## 5. Comparação com o Koha

### 5.1 O que bate ou tem prova de paridade registrada

A comparação foi feita por significado e resultado documentado, não pela cópia de nomes de configurações:

- regras efetivas por unidade/categoria/política e prioridade por especificidade;
- prazo de empréstimo, data fixa e interpretação dos dias fechados;
- multas, limite de multa, custo de reposição e calendário;
- suspensão por atraso e calendário de suspensão;
- reservas, fila, prioridade, prazo de retirada, item reservado e transferências;
- devolução, renovação, exceções no balcão e caixas;
- SIP2 e regras usadas pelos terminais;
- exportação MARC21 e round trip de 200 registros;
- migração de regras, calendário, leitores, itens, circulação, aquisições e periódicos.

Há artefatos de oracle em `scenarios/circulacao`, `tools/koha-parity`, `crates/elzevir-domain/tests/data`, `crates/elzevir-store/tests/data` e `crates/elzevir/tests/data`. Isso comprova que existem comparações gravadas; não prova que a instância Koha do usuário foi testada nesta sessão.

### 5.2 Diferenças propositais já registradas

Não reabrir as decisões de `docs/known-deviations.md` apenas por diferirem do Koha. Exemplos visíveis nas especificações:

- BIBFRAME é o modelo nativo; MARC fica na fronteira de troca.
- A idade indicada no público-alvo da Work é interpretada em texto usual, em vez de depender exclusivamente de marcador configurado como no Koha.
- Histórico e pergunta sobre empréstimo anterior respeitam o consentimento do leitor.
- Algumas ações de empréstimo no local e reservas no check-in evitam efeitos silenciosos ou dupla leitura de código de barras.
- Na exclusão de feriados, Elzevir preserva exceções da filial onde o Koha pode transformá-las em dias fechados.
- O projeto mantém trilha e razões para exceções, mesmo quando a operação final pode seguir adiante.

**DEV-0052 é a exceção:** está marcado como provisório e aguardando sua confirmação, portanto não foi tratado como decisão aprovada.

### 5.3 Diferenças que parecem erro

Não encontrei uma diferença de regra comprovada como defeito no material estático consultado. Os riscos F-01 a F-10 estão descritos separadamente e não devem ser apresentados como defeitos já provados.

---

## 6. Testes e resultados disponíveis

### CI consultada

- PR integration no commit atual `e942f4e7`: sucesso.
- PR integration do PR #2187: sucesso.
- CI completo do PR #2187, SHA `26c22ec`: falhou no teste de navegador/conformidade da rota `/equipe/acervo/nova`, pergunta 3.
- No mesmo CI do PR, os testes Rust, verificação de camadas, lint/formatação, deny e extração Koha passaram.
- CI completo do push em `main`, SHA `e942f4e7`: estava pendente no momento da consulta.

Referências:
- [CI completo do PR #2187](https://github.com/PauloFBaldiFH/Elzevir/actions/runs/52250723989)
- [Integração do PR #2187](https://github.com/PauloFBaldiFH/Elzevir/actions/runs/52250724254)
- [CI completo de main (pendente no momento da auditoria)](https://github.com/PauloFBaldiFH/Elzevir/actions/runs/52239379221)
- [Integração do commit atual](https://github.com/PauloFBaldiFH/Elzevir/actions/runs/52253861329)

**Testes não executados por mim:** não rodei cargo/testes locais porque este ambiente não tem Rust/Cargo disponível e não conseguiu clonar o repositório; portanto não atribuo status de “passou” a nenhum teste local. Não inicializei uma cópia própria do Elzevir nesta sessão. Não recebi acesso ao Koha de teste e não acessei a instalação de produção.

---

## 7. O que não foi verificado e por quê

1. **Execução de uma cópia própria do Elzevir:** ambiente desta sessão sem Rust/Cargo e sem acesso de rede para clonar dependências/repositório.
2. **Comparação ao vivo no Koha de teste:** credenciais não foram fornecidas. A produção não foi acessada.
3. **Mensagens externas:** não enviei e-mail, SMS, WhatsApp nem Telegram. Não ativei nenhum canal.
4. **Carga de dados fictícios em banco:** não criei nem alterei banco.
5. **Todos os 307 consumidores em tela:** o código e os testes foram inspecionados, mas não foi possível executar cada rota ou combinação.
6. **Combinação temporal completa em rede:** faltou rodar o cenário end-to-end de F-03.
7. **Validação profissional de catalogação:** sem bibliotecário revisor, não é correto afirmar que toda classificação, ponto de acesso ou chamada é biblioteconomicamente adequada.
8. **Infraestrutura real de rede externa:** não fiz captura de tráfego; o risco Z39.50 resulta do contrato documentado de TCP sem TLS e da possibilidade de credenciais.

---

## 8. Problemas de tela para o chat 2 (lista curta, sem redesenho)

1. `/equipe/acervo/nova`: CI de navegador do PR #2187 encontrou divergência na pergunta 3; linha 97 de `data/elzevir/screen-conformance.tsv` ainda marca todas as respostas como “yes”. Confirmar contra CI de `main`.
2. Nas telas de configuração, verificar se a origem do valor, o momento de entrada em vigor e a distinção entre “não configurado”, “sem limite” e zero ficam inequívocos; não estou propondo mudar o visual neste chat.
3. Na tela de migração/importação, confirmar com equipe não técnica que “aplicado”, “guardado sem efeito”, “não trazido”, “página confirmada” e “retomar” são compreendidos sem apoio técnico.

---

## 9. Plano proposto de PRs — ainda não autorizados

Nenhum PR será aberto sem você aprovar o escopo e a descrição concreta de cada um. A lista abaixo é plano, não execução.

### Obrigatórios antes de uso externo/produção

**P-01 — Transporte seguro para autenticação Z39.50**
- Escopo: proteger a sessão ou impedir credenciais em rede não confiável; manter a recomendação de VPN enquanto não houver solução.
- Dependências: decisão de arquitetura e definição de quais servidores precisam de login.
- Testes: servidor local com autenticação; transporte protegido; recusa de configuração insegura; segredo ausente de logs.
- Riscos: compatibilidade com servidores Z39.50 antigos.
- Desfazer: reverter o PR; não alterar banco.

**P-02 — Definir e documentar a política institucional de retenção**
- Escopo: após sua decisão, tornar os períodos de retenção claros e fáceis de conferir; não alterar valores padrão sem autorização.
- Dependências: sua aprovação e revisão de privacidade.
- Testes: histórico consentido, anonimização de expirados, doadores, pendências que impedem anonimização e execução diária idempotente.
- Riscos: retenção longa demais ou eliminação antes do prazo desejado.
- Desfazer: reverter a interface/documentação e restaurar o TOML anterior; períodos já aplicados podem ter removido vínculos pessoais e não são recuperáveis por simples revert.

### Importantes

**P-03 — Cenário integrado de circulação por semanas e filiais**
- Escopo: apenas fixture/oracle e testes end-to-end; não mudar regras até provar divergência.
- Dependências: Koha de teste e dataset fictício.
- Testes: multas, suspensão, reserva, expiração, aviso, calendários e remessas em duas ou mais filiais.
- Riscos: cenário complexo e diferenças de fuso/calendário.
- Desfazer: remover os testes/fixtures; nenhum dado de produção.

**P-04 — Teste de recuperação da importação universal entre páginas**
- Escopo: provar retomada depois de falha após uma página já confirmada e melhorar a explicação operacional se necessário.
- Dependências: cópia de banco com dados fictícios.
- Testes: mais de 1.024 linhas, falha na página seguinte, retomada, repetição de carimbo e divergência de fonte.
- Riscos: interpretar página confirmada como lote totalmente atômico.
- Desfazer: reverter testes/documentação; descartar a cópia local.

**P-05 — Precisar a documentação UNIMARC**
- Escopo: separar perda de campo de diferença de ordenação e descrever o alcance real dos 200 casos.
- Dependências: revisão da constante `LOSSES` e, idealmente, bibliotecário.
- Testes: teste atual dos 200 registros e comparação das posições documentadas.
- Riscos: documentar como perda algo que é apenas ordenação, ou o inverso.
- Desfazer: reverter o commit documental/teste; sem banco.

**P-06 — Validar o agrupamento Work/Instance e as autoridades com bibliotecário**
- Escopo: testes de aceitação e amostras catalográficas; não alterar a decisão de não agrupar automaticamente sem nova aprovação.
- Dependências: revisão profissional e dataset anonimizado.
- Testes: edições, traduções, adaptações, homônimos, autoridades e exportação.
- Riscos: fusão indevida ou excesso de Works repetidas.
- Desfazer: retirar o teste ou reverter qualquer regra nova; se houver mudança de dados, exigir plano de reversão próprio.

**P-07 — Confirmar CI de conformidade da tela de novo acervo**
- Escopo: repetir CI no `main`; se a divergência continuar, corrigir apenas a afirmação/teste de conformidade. Redesenho permanece no chat 2.
- Dependências: resultado de CI atual.
- Testes: Playwright da rota e CI completo.
- Riscos: mascarar diferença de interação alterando somente o relatório.
- Desfazer: revert do ajuste de conformidade.

### Opcionais

**P-08 — Revisão terminológica de circulação, autoridade e chamada**
- Escopo: glossário PT-BR de termos ambíguos, com confirmação biblioteconômica; sem redesenho.
- Dependências: bibliotecário e vocabulário institucional.
- Testes: textos de avisos, buscas e exportação.
- Riscos: padronizar termos que variam por biblioteca.
- Desfazer: reverter textos/glossário; sem banco.

---

## 10. Perguntas para você — cada uma com recomendação

1. **DEV-0052:** empréstimo de material de parceiro deve ser exclusivo do leitor solicitante, sem fila de terceiros?  
   **Recomendação:** aprovar se for obrigação do acordo interbibliotecas; caso contrário, decidir regra por tipo de acordo/rede. Não alterar antes de sua resposta.

2. **Retenção de dados:** quais prazos a instituição deve usar para histórico consentido, leitores vencidos e dados de doadores?  
   **Recomendação:** não deixar os três campos ausentes em produção; escolher prazos expressos e revisar a política de privacidade. Não alterarei padrões do produto por conta própria.

3. **Z39.50 com login:** esses servidores serão acessados apenas por VPN/rede privada ou também pela internet pública?  
   **Recomendação:** até existir proteção de transporte, usar credenciais somente em rede privada/VPN.

4. **Agrupamento de obras:** você prefere que edições semelhantes permaneçam separadas até uma decisão assistida, em vez de o importador uni-las automaticamente?  
   **Recomendação:** manter a proteção contra fusão automática e avaliar agrupamento assistido, para evitar misturar obras de autores ou edições diferentes.

5. **Validação do balcão:** quando puder, você fornecerá acesso à instância Koha de teste e a confirmação de que ela está isolada e sem dados reais?  
   **Recomendação:** usar exclusivamente essa instância, desativar saídas de mensagens e nunca testar contra produção.

---

## 11. Encerramento e limite de autorização

- A auditoria desta fase é documental/estática e baseada no código, testes, fixtures, especificações e resultados de CI consultados.
- Nenhuma alteração em código, configuração, dependência, migração, modelo ou banco foi realizada.
- Nenhum e-mail ou mensagem externa foi enviada.
- O relatório foi criado em ramo separado, sem PR e sem merge.
- **Aprovar este relatório não aprova nenhum PR.** Para a Fase 2, você deve aprovar cada escopo individualmente; antes de cada PR, apresentarei exatamente o que mudará e aguardarei seu “aprovo”.
- Mudança de banco ou regra padrão exige autorização separada e plano de retorno.

