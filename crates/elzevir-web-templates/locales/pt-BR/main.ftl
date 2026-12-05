app-name = Elzevir
nav-catalog = Catálogo
nav-staff = Equipe
bar-scopes = Buscar em
bar-query = Termo de busca
bar-search = Buscar
bar-scope-patrons = Usuários
bar-scope-catalog = Catálogo
bar-scope-authorities = Autoridades
bar-scope-repositories = Repositórios
bar-scope-checkin = Devolução
bar-scope-renewal = Renovação
bar-hint-patrons = Nome, CPF ou número de cartão…
bar-hint-catalog = Título, autor, ISBN ou assunto…
bar-hint-authorities = Pessoa, entidade ou assunto controlado…
bar-hint-repositories = Instituição, servidor Z39.50 ou SRU…
bar-hint-checkin = Bipe ou digite o código de barras do exemplar…
bar-hint-renewal = Bipe ou digite o código de barras para renovar…
bar-soon = em breve
bar-advanced = Pesquisa avançada
bar-new = Novo
bar-new-record = Novo registro
bar-new-patron = Novo usuário
bar-new-authority = Nova autoridade
bar-new-repository = Novo repositório
bar-new-subscription = Nova assinatura
bar-theme = Alternar modo claro ou escuro
bar-product = Área da equipe
bar-menu = Abrir menu principal
bar-close = Fechar
bar-navigation = Navegação
bar-tools = Telas disponíveis
bar-ai = IA
bar-lists = Listas
bar-chat = Chat
bar-calendar = Calendário
bar-notifications = Notificações
bar-user-menu = Abrir menu do operador
opac-product = Catálogo Online · OPAC
module-circulation = Circulação
module-patrons = Usuários
module-cataloguing = Catalogação
module-authorities = Autoridades
module-repositories = Repositórios
module-serials = Seriados e Aquisições
module-reports = Relatórios
module-tools = Ferramentas
module-administration = Administração
tool-import = Importar registros
tool-holds-to-pull = Reservas a separar
tool-printed-notices = Avisos impressos
tool-registries = Unidades e políticas
tool-rules = Regras de circulação
tool-notices = Avisos
tool-calendar = Calendário da biblioteca
home-mural = Mural de recados
home-new-note = + Nova nota
home-modules = Módulos principais
home-show-all = Mostrar todos
home-customize = Personalizar
home-welcome-kind = Institucional
home-welcome-text = Bem-vindo ao Elzevir! Use a barra superior para consultar o acervo, pesquisar leitores, realizar devoluções ou renovações. Personalize sua tela conforme a rotina da biblioteca.
home-welcome-author = Equipe Elzevir
home-welcome-when = Apresentação
staff-home-catalog = Acervo
import-title = Importar registros para o acervo
import-file = Arquivo de origem
import-limit = ISO 2709, MARCXML ou MarcEdit (.mrk), até 512 MiB e 100.000 registros.
import-upload = Preparar lote
import-progress = Progresso do envio
import-drafts = Seus lotes preparados
import-drafts-back = Voltar aos seus lotes
import-revision = Revisão
import-recipe = Receita de edição
import-recipe-help = Use os números dos registros no arquivo de origem. Omita record para aplicar uma edição ao lote inteiro. A receita também aceita exclusões, opções de casamento e aceite explícito de exemplares sem código de barras.
import-recipe-example = Exemplo de receita para editar um título
import-save = Salvar escolhas
import-preview = Revisar prévia
import-details = Detalhes
import-work = Obra
import-instance = Instância
import-items = Exemplares
import-record = Registro
import-source = MARC original
import-edited = MARC editado
import-candidate = Possível casamento com a instância
import-record-pages = Páginas de registros
import-diagnostic-pages = Páginas de diagnósticos
import-next = Próxima página
import-previous = Página anterior
import-diagnostics = Problemas para revisar
import-confirm = Confirmar importação
import-cancel = Cancelar lote
import-cancel-copy = Cancelar remove o arquivo original e as edições salvas.
import-confirm-cancel = Remover este lote
import-acknowledge = Conferi o catálogo após a confirmação interrompida.
import-result = Resultado da importação
import-removed = O arquivo original e as edições salvas foram removidos.
import-download = Baixar relatório (JSON)
import-more-refusals = O relatório para baixar contém as demais posições de recusa.
import-preparing = Em preparação
import-review = Aguardando revisão
import-ready = Pronto para confirmar
import-interrupted = Confirmação interrompida
import-closed = Limpeza pendente
import-iso = ISO 2709
import-xml = MARCXML
import-mrk = MarcEdit
import-unknown = Formato pendente
import-evidence-iso = O arquivo tem um líder ISO 2709.
import-evidence-xml = A raiz do XML usa o namespace MARC21.
import-evidence-mrk = O arquivo começa com uma linha de líder do MarcEdit.
import-evidence-empty = A origem não contém registros.
import-evidence-unknown = Não foi possível determinar o formato.
import-summary = { $read } registros na origem · { $excluded } excluídos · { $changed } editados · { $items } exemplares a enviar · { $matches } possíveis casamentos · { $replacements } possíveis substituições
import-diagnostic-record = Registro { $record }, byte { $byte }
import-diagnostic-item = Registro { $record }, byte { $byte }, exemplar { $item }
import-stale = Esta revisão não pode ser usada. Abra o lote para revisar o estado atual.
import-invalid = A origem ou as escolhas precisam de revisão.
import-refused-incompatible = Essas escolhas não valem para este tipo de arquivo. Confira o formato, o arquivo ou a aba escolhidos.
import-refused-member = Escolha o arquivo a importar e, para pasta de trabalho, a aba antes da prévia.
import-refused-mapping = O mapeamento de colunas só vale para planilha. Escolha uma planilha ou remova o mapeamento na receita avançada.
import-refused-edits = Regras de edição MARC não valem para planilha. Remova-as na receita avançada.
import-refused-size = A receita é grande demais para salvar.
import-refused-format = Escolha um formato da lista.
import-refused-columns = Escolha o destino de cada coluna em Colunas da planilha e gere a prévia de novo.
import-refused-cell = Uma linha da planilha foi recusada. Corrija e gere a prévia de novo.
import-cell-place = Linha { $row }, coluna { $column }:
import-cell-out-of-order = as linhas não estão na ordem do arquivo.
import-cell-no-header = a aba tem dados, mas não tem cabeçalho de colunas.
import-cell-column-count = esta linha tem um número de colunas diferente do cabeçalho.
import-cell-model-marker = as colunas de controle do modelo devem ficar vazias nas linhas de dados.
import-cell-repeated = há mais de um valor para { $field }.
import-cell-json = o valor não é um JSON válido ({ $detail }).
import-cell-expression = a expressão de outra Obra precisa de exatamente um Hub existente.
import-cell-hub = a descrição de um Hub precisa de um Hub existente.
import-cell-description = a descrição foi recusada ({ $detail }).
import-cell-title = um título precisa de um título principal e nada mais.
import-cell-identifier = um identificador precisa de um tipo (ISBN, ISSN ou DOI) e um valor.
import-cell-missing-barcode = o exemplar está sem código de barras. Preencha ou permita exemplares sem código.
import-cell-name-required = o nome da { $field } é obrigatório.
import-cell-unknown-name = não há { $field } chamada "{ $name }".
import-cell-ambiguous-name = há mais de uma { $field } chamada "{ $name }".
import-cell-isbn-grouping = agrupar por ISBN exige exatamente um ISBN válido em cada linha.
import-cell-group-conflict = esta linha descreve o livro de outro jeito que a linha { $row } do mesmo grupo.
import-cell-record-limit = a planilha tem mais registros do que uma importação aceita.
import-cell-repeated-barcode = Linha { $row }: o código de barras "{ $barcode }" já aparece na linha { $first }.
import-registry-home-branch = unidade de origem
import-registry-holding-branch = unidade de guarda
import-registry-policy = política de circulação
import-registry-location = localização
import-registry-collection = coleção
import-upload-invalid = Envie um arquivo de origem após o token do formulário.
import-forbidden = O token do formulário é inválido. Abra a página de importação novamente.
import-permission = É necessária a permissão de catalogação.
import-missing = Este lote ou relatório está indisponível.
import-unavailable = Serviço de importação indisponível. Tente novamente.
import-incomplete = A confirmação ou a limpeza foi interrompida. Confira o catálogo antes de cancelar o lote.
import-read = Registros na origem
import-prepared = Preparados
import-excluded = Excluídos
import-stored = Gravados
import-matched = Casados
import-replaced = Substituídos
import-skipped = Ignorados
import-failed = Registros recusados
import-items-stored = Exemplares acrescentados
import-items-replaced = Exemplares substituídos
import-items-refused = Exemplares recusados
import-format = Formato da origem
import-format-auto = Detectar pelo arquivo
import-recent-results = Seus resultados recentes
import-problem-record = O registro de origem não pôde ser preparado.
import-problem-description = A descrição bibliográfica não passou pela validação.
import-problem-branch = Unidade desconhecida.
import-problem-item-type = Tipo de exemplar desconhecido.
import-problem-registry = O exemplar foi recusado na verificação dos cadastros.
import-problem-missing-barcode = Código de barras ausente.
import-problem-repeated-barcode = Este código de barras aparece mais de uma vez no lote.
import-problem-used-barcode = Este código de barras já está no catálogo.
import-problem-match = Possível casamento com o registro { $record } deste lote.
import-replace-items-note = A ação de casamento selecionada pode substituir exemplares do catálogo com o mesmo código de barras.
import-table = Importar CSV ou TSV
import-table-limit = CSV ou TSV em UTF-8 ou Latin-1, até 512 MiB.
import-evidence-table = A planilha foi lida com o separador selecionado.
import-model-csv = Baixar modelo BIBFRAME em CSV
import-model-tsv = Baixar modelo BIBFRAME em TSV
import-table-recipe = Salve um mapeamento TOML versionado ou use o cabeçalho do modelo gerado. Salve uma nova revisão para mudar separador, codificação, agrupamento ou casamento.
import-sql-link = Importar dump de catálogo do Koha
import-sql = SQL parcial do Koha
import-sql-limit = Dump parcial UTF-8 do Koha com registros e exemplares, até 512 MiB.
import-evidence-sql = O dump contém declarações de tabelas de catálogo do Koha.
import-archive-link = Importar planilha ou arquivo compactado
import-archive = XLSX, ODS, ZIP ou gzip
import-archive-limit = XLSX, ODS, ZIP ou gzip, até 512 MiB. Escolha o arquivo e, se for planilha, a aba na receita.
import-archive-choice = Arquivo ou aba a importar
import-archive-choose = Escolha um arquivo ou aba
import-archive-use = Usar este arquivo
import-columns = Colunas da planilha
import-columns-help = Escolha o destino de cada coluna: uma propriedade da Obra, da Instância ou do Item, um campo do cadastro do exemplar (Item.catalog) ou ignore. Digite para filtrar a lista.
import-columns-header = Coluna
import-columns-target = Destino
import-columns-trim = Remover espaços
import-columns-group-label = Juntar linhas num registro por
import-columns-group-none = Não juntar: uma linha por registro
import-columns-group-title = Título
import-columns-save = Salvar colunas
import-columns-invalid = Escolha um destino da lista para cada coluna.
import-columns-group-invalid = Escolha um agrupamento da lista.
import-sheet-missing = Não foi possível ler a planilha. Recarregue a página e tente de novo.
import-sheet-choice = Escolha um arquivo da lista e, para pasta de trabalho, uma aba.
import-evidence-workbook = A aba selecionada foi lida pelos valores salvos nas células.
import-rules = Regras de edição
import-rules-none = Nenhuma regra de edição ainda. Os registros entram como estão no arquivo.
import-rule-scope = Vale para
import-rule-batch = Todos os registros
import-rule-tag-label = Campo MARC
import-rule-op-label = Alteração
import-rule-detail = Detalhes
import-rule-remove = Remover regra
import-rule-new = Nova regra
import-rule-record-label = Número do registro
import-rule-record-help = Deixe vazio para aplicar a regra a todos os registros do lote.
import-rule-code-label = Subcampo
import-rule-value-label = Valor
import-rule-from-label = Trocar o texto
import-rule-to-label = Por
import-rule-indicators-label = Indicadores
import-rule-subfields-label = Subcampos
import-rule-subfields-help = Para um campo novo ou substituído, escreva cada subcampo como $ mais o código e o texto, como em $aDoação$bPrédio central. Use # para indicador em branco. Escreva {"{"}dollar{"}"} para um cifrão dentro de um valor.
import-rule-add = Adicionar regra
import-op-add-field = Acrescentar campo
import-op-replace-field = Substituir campo
import-op-remove-field = Remover campo
import-op-add-subfield = Acrescentar subcampo
import-op-replace-subfield = Substituir subcampo
import-op-remove-subfield = Remover subcampo
import-op-replace-text = Trocar texto no campo
import-rule-missing = Não foi possível ler a alteração. Recarregue a página e tente de novo.
import-rule-record = Informe um número de registro a partir de 1.
import-rule-tag = Informe um campo MARC com três dígitos, de 001 a 999.
import-rule-op = Escolha uma alteração da lista.
import-rule-control = Campos de controle (001 a 009) não têm subcampos nem indicadores. Use uma alteração de campo.
import-rule-code = Informe um código de subcampo: uma letra ou um dígito.
import-rule-value = O valor é longo demais ou tem caracteres de controle.
import-rule-indicators = Os indicadores são dois caracteres: letra, dígito ou # para branco.
import-rule-subfields = Escreva os subcampos como $a seguido do texto, por exemplo $aTítulo$bSubtítulo.
import-rule-from = Informe o texto a trocar.
import-rule-matching = Escolha uma opção em cada lista.
import-include = Incluir de novo
import-exclude = Excluir da importação
import-matching = Casamento com o acervo
import-matching-rule = Procurar registros existentes por
import-matching-none = Não procurar
import-matching-koha = Biblionumber do Koha
import-matching-found = Quando encontrar
import-matching-keep = Manter o registro do acervo
import-matching-replace = Substituir o registro do acervo
import-matching-create = Criar um registro novo
import-matching-not-found = Quando não encontrar
import-matching-skip = Pular o registro
import-matching-items = Exemplares do arquivo
import-items-always = Sempre acrescentar
import-items-matches = Acrescentar só nos registros encontrados
import-items-new = Acrescentar só nos registros novos
import-items-replace = Substituir os exemplares dos registros encontrados
import-items-ignore = Não importar exemplares
import-biblivre = Exemplares do Biblivre (949)
import-biblivre-tombo = Ao aplicar este perfil, cada 949$a identifica um tombo da instalação de origem. O exemplar ficará sem código de barras. Os demais subcampos permanecem no registro original.
import-biblivre-date = Interpretação de 949$y
import-biblivre-source = Preservar apenas no original
import-biblivre-acquired = Data de aquisição (AAAA-MM-DD)
import-biblivre-home = Biblioteca proprietária
import-biblivre-holding = Biblioteca detentora
import-biblivre-policy = Política de circulação
import-biblivre-apply = Aplicar perfil e revisar os exemplares
import-biblivre-remove = Remover perfil Biblivre
import-biblivre-required = Informe a instalação, o uso da data, as duas bibliotecas e a política de circulação.
import-matching-save = Salvar casamento
import-advanced = Avançado: editar a receita em JSON

opac-home-title = Catálogo da biblioteca
opac-home-search-label = Buscar no catálogo
opac-home-search-placeholder = Título, autor, assunto ou ISBN…
opac-home-search-button = Buscar
opac-scope = Acervo
opac-recent = Últimos livros catalogados
opac-recent-none = Ainda não há títulos catalogados.
opac-recent-previous = Títulos anteriores
opac-recent-next = Próximos títulos
opac-welcome-kind = Boas-vindas
opac-welcome-text = Seja bem-vindo ao Catálogo Online! Pesquise livros, autores e assuntos e acompanhe os últimos títulos catalogados.
opac-welcome-author = Biblioteca
opac-account = Conta do leitor
opac-login-title = Entrar no catálogo
opac-login-hint = Acesse seus empréstimos, reservas e renovações.
opac-login-card = Número do cartão
opac-login-password = Digite sua senha
opac-login-submit = Entrar
opac-login-soon = O acesso do leitor chega em breve.
nav-to-staff = Área da equipe
nav-to-opac = Catálogo Online
staff-login-title = Entrar na área da equipe
staff-login-user = Usuário
staff-login-password = Senha
staff-login-submit = Entrar
staff-login-invalid = Usuário ou senha inválidos.
staff-login-not-staff = Esta conta precisa de acesso à área da equipe.
staff-login-unavailable = A área da equipe está temporariamente indisponível.
staff-home-title = Área da equipe
staff-home-signed-in-as = Sessão de
staff-home-administration = Administração
staff-home-logout = Sair
opac-results-title = Resultados da busca
opac-results-none = Nenhum resultado para “{ $query }”.
opac-results-pages = Páginas de resultados
opac-results-previous = Anterior
opac-results-next = Próxima

## Leitores (docs/specs/circulacao/leitores.md)
patrons-title = Leitores
patrons-search-label = Carteirinha, CPF ou nome
patrons-search = Buscar
patrons-search-hint = Carteirinha ou CPF acham o leitor exato; com duas letras ou mais, a busca procura dentro dos nomes.
patrons-found = { $count ->
    [one] 1 leitor encontrado
   *[other] { $count } leitores encontrados
}
patrons-none = Nenhum leitor encontrado.
patrons-back = Voltar aos leitores
patron-cardnumber = Carteirinha
patron-name = Nome
patron-category = Categoria
patron-branch = Unidade
patron-expires = Inscrito até
patron-enrolled = Inscrito em
patron-expired = vencido
patron-expired-alert = A inscrição deste leitor venceu.
patron-cpf = CPF
patron-cpf-show = Mostrar CPF
patron-date-of-birth = Nascimento
patron-email = E-mail
patron-phone = Telefone
patron-mobile-number = Celular
patron-mobile-number-hint = Para mensagens no celular. Sem o DDD, recebe o da biblioteca.
patron-address = Endereço
patron-staff-note = Observação interna
patron-reading-history = Histórico de leitura
patron-history-kept = Guardado, com consentimento do leitor
patron-history-not-kept = Não guardado
patron-status-overdue = { $count ->
    [one] 1 em atraso
   *[other] { $count } em atraso
}
patron-status-owes = Deve { $amount }
patron-status-expired = Inscrição vencida
patron-status-clear = Em dia
patron-group-contact = Contato
patron-group-usage = Uso da biblioteca
patron-group-identity = Identificação
patron-group-empty = Nada registrado.
patron-list-loans = { $count ->
    [0] Nenhum empréstimo
    [one] 1 empréstimo
   *[other] { $count } empréstimos
}
patron-list-holds = { $count ->
    [0] Nenhuma reserva
    [one] 1 reserva
   *[other] { $count } reservas
}
patron-list-waiting = { $count ->
    [one] 1 aguardando retirada
   *[other] { $count } aguardando retirada
}
patron-list-loans-label = Empréstimos
patron-list-holds-label = Reservas
patron-list-next-due = Próximo vencimento
patron-list-owed = Débito
patron-list-open = Abrir ficha
loan-due-late = Atrasado · { $date }
loan-due-soon = Vence logo · { $date }
loan-due-ok = Dev. { $date }
checkout-placeholder = Bipe ou digite o código de barras para emprestar…
zoom-label = Zoom
zoom-show-full = Mostrar completo (Alt+Z)
zoom-show-compact = Mostrar compacto (Alt+Z)
zoom-mode-full = Modo completo
zoom-mode-compact = Modo compacto
patron-categories-title = Categorias de leitor
patron-categories-intro = Cada categoria diz por quanto tempo o leitor fica inscrito: um número de meses ou até uma data fixa. Preencha um dos dois.
patron-category-months = Meses
patron-category-until = ou até
patron-category-patrons = { $count ->
    [one] 1 leitor
   *[other] { $count } leitores
}
patron-fields-title = Campos adicionais do leitor
patron-fields-intro = Campos que a biblioteca acrescenta ao cadastro do leitor. Um campo de lista escolhe entre as opções dele; escreva as opções novas uma por linha. Uma opção que algum leitor tem pode ser renomeada, mas não removida.
patron-field-kind = Tipo
patron-field-kind-text = Texto
patron-field-kind-date = Data
patron-field-kind-list = Lista
patron-field-category = Vale para
patron-field-every-category = Todas as categorias
patron-field-repeatable = Repetível
patron-field-unique = Único
patron-field-required = Obrigatório
patron-field-opac-shown = Aparece no OPAC
patron-field-searchable = Pesquisável
patron-field-options = Opções
patron-field-option = Opção
patron-field-new-options = Opções novas, uma por linha
patron-field-error-name = Dê ao campo um nome de até 256 caracteres.
patron-field-error-name-taken = Outro campo já tem este nome.
patron-field-error-options = Uma lista precisa de 1 a 200 opções, cada uma com um rótulo diferente de até 256 caracteres.
patron-field-error-kind-in-use = Há leitores com valores neste campo, por isso o tipo fica.
patron-field-error-repeats = Um leitor tem mais de um valor neste campo, por isso ele continua repetível.
patron-field-error-shared = Dois leitores têm o mesmo valor neste campo, por isso ele não pode ser único.
patron-field-error-option-in-use = Um leitor tem uma opção que você removeu, por isso ela fica.
patron-field-error-in-use = Há leitores com valores neste campo, por isso ele fica.
patron-field-error-unknown = Esse campo ou opção não existe mais.
patron-group-extra = Campos adicionais
patron-extra-only-for = só para
patron-extra-error-missing = Um campo obrigatório (marcado abaixo) está sem valor.
patron-extra-error-invalid = Um campo (marcado abaixo) tem um valor inválido: uma data que não é data, um texto com mais de 255 caracteres ou uma opção que não existe mais.
patron-extra-error-repeated = Um campo (marcado abaixo) aceita um valor só, ou no máximo 20.
patron-extra-error-taken = Outro leitor já tem este valor num campo único (marcado abaixo).
patron-error-cardnumber = Informe uma carteirinha de até 32 caracteres.
patron-error-surname = Informe um sobrenome de até 256 caracteres.
patron-error-first-name = O nome aceita até 256 caracteres.
patron-error-date-of-birth = O nascimento não pode ser depois da inscrição.
patron-error-email = Informe um e-mail como nome@exemplo.org, com até 254 caracteres.
patron-error-phone = O telefone aceita até 50 caracteres.
patron-error-mobile-number = O celular não é válido: digite com o DDD, como (44) 99876-5432.
patron-error-address = O endereço aceita até 512 caracteres.
patron-error-expires = A validade não pode ser antes da inscrição.
patron-error-staff-note = A observação interna aceita até 1.000 caracteres.
patron-error-category = Dê à categoria um nome de até 256 caracteres e de 1 a 999 meses ou uma data fixa.
patron-error-category-taken = Outra categoria já tem esse nome.
patron-error-category-in-use = Leitores, regras ou campos usam esta categoria, por isso ela fica. Mude-os antes.
patron-error-cardnumber-taken = Outro leitor já tem essa carteirinha.
patron-error-cpf-taken = Outro leitor já tem esse CPF.
patron-error-unknown-category = Essa categoria não existe mais.
patron-error-unknown-branch = Essa unidade não existe mais.
patron-error-unknown = Esse leitor não existe mais.
patron-error-stale = Alguém mudou este leitor enquanto você editava. Abra de novo.
patron-error-has-loans = O leitor ainda tem exemplares emprestados. Faça a devolução antes.
patron-error-has-holds = O leitor ainda tem reservas. Cancele-as antes.
patron-export-title = Dados do leitor
patron-export-hint = Baixa, num arquivo JSON, tudo o que se guarda deste leitor: o cadastro, os empréstimos, as reservas, a conta, os avisos e quando a ficha foi aberta. O download fica registrado.
patron-export = Baixar dados
patron-anonymize-title = Anonimizar
patron-anonymize-hint = Apaga de vez o nome, a carteirinha, o CPF, os contatos, a nota e o acesso ao OPAC, aqui e no registro de auditoria. Os empréstimos devolvidos, as reservas encerradas e a conta ficam, sem o leitor. Não dá para desfazer.
patron-anonymize-confirm = Entendo que não dá para desfazer
patron-anonymize = Anonimizar leitor
patron-anonymize-unconfirmed = Marque a caixa para confirmar.
patron-anonymized = O leitor foi anonimizado.
registries-saved = Alteração salva.
registries-name = Nome
registries-new = Nome novo
registries-add = Acrescentar
registries-save = Salvar
registries-delete = Apagar
patron-new = Novo leitor
patron-edit = Editar leitor
patron-surname = Sobrenome
patron-first-name = Nome
patron-expires-hint = Num leitor novo, deixe a validade vazia para que venha da categoria.
patron-history-consent = O leitor concordou em guardar o histórico de leitura
patron-error-cpf = Este CPF não é válido: são 11 dígitos, e os dois últimos conferem os outros.
patron-error-no-category = Crie antes uma categoria de leitor.

## Regras de circulação (docs/specs/circulacao/regras.md)
rules-title = Regras de circulação
rules-intro = Uma regra vale para uma unidade, uma categoria de leitor e uma política de circulação, cada uma escolhida ou deixada como "qualquer". Vale a regra mais específica: primeiro a que tem unidade, depois a que tem categoria, depois a que tem política.
rules-any = qualquer
rules-branch = Unidade
rules-category = Categoria de leitor
rules-policy = Política de circulação
rules-open = Abrir
rules-overview = Escopos com regras
rules-overview-empty = Ainda não há regras. Escolha um escopo e preencha as regras dele.
rules-count = { $count ->
    [one] 1 regra
   *[other] { $count } regras
}
rules-scope = Regras deste escopo
rules-rule = Regra
rules-here = Definida aqui
rules-effective = Vale aqui
rules-blank = vazio
rules-blank-hint = Guarda um valor vazio de propósito, que esconde uma regra menos específica.
rules-origin-here = este escopo
rules-origin-none = sem regra
rules-origin-from = de { $branch } · { $category } · { $policy }
rules-not-scoped-branch = Não se define por unidade.
rules-not-scoped-category = Não se define por categoria de leitor.
rules-not-scoped-policy = Não se define por política de circulação.
rules-save = Gravar as regras
rules-saved = Gravado.
rules-group-loans = Empréstimo
rules-group-renewals = Renovação
rules-group-fines = Multas e suspensão
rules-group-holds = Reservas
rules-group-returns = Devolução
rules-group-recalls = Chamadas de volta
rules-group-bookings = Agendamentos
rules-group-articles = Pedidos de artigo
rules-error-unknown-rule = Não há regra chamada { $rule }.
rules-error-out-of-scope = { $rule }: esta regra não é definida neste escopo.
rules-error-not-decimal = { $rule }: escreva um valor com algarismos e ponto, como 1.50.
rules-error-too-long = { $rule }: um valor tem no máximo 32 caracteres.
rules-error-repeated = Cada regra aparece uma vez só.
rules-error-unknown-branch = Essa unidade não existe mais.
rules-error-unknown-category = Essa categoria de leitor não existe mais.
rules-error-unknown-policy = Essa política de circulação não existe mais.
notices-error-levels = Cada nível de aviso aparece uma vez só, depois de pelo menos um dia e depois do nível anterior.
notices-title = Avisos
notices-intro = Os avisos de atraso saem uma vez por dia, no dia em que o empréstimo tem exatamente os dias de atraso do nível. Uma unidade sem regra própria usa as regras de qualquer unidade.
notices-overdue = Avisos de atraso
notices-overdue-empty = Nenhuma regra de aviso de atraso: nenhum leitor recebe aviso de atraso.
notices-levels = Níveis
notices-level = Nível
notices-level-days = Nível { $level }: { $days ->
    [one] { $days } dia
   *[other] { $days } dias
}
notices-days = Dias de atraso
notices-days-hint = Deixe os dias em branco para não ter o nível. Sem nenhum nível, a regra é apagada.
notices-email = E-mail
notices-print = Impresso
notices-restrict = Suspende o leitor
notices-rule = Regra desta unidade e categoria
notices-no-categories = Crie antes uma categoria de leitor.
notices-error-days = Os dias de atraso são um número inteiro maior que zero.
notices-due-hint = O que um leitor novo de cada categoria recebe de início. O leitor, ou a equipe na ficha do leitor, pode mudar depois; uma mudança aqui não alcança os leitores já cadastrados.
notices-texts = Textos dos avisos
notices-texts-hint = Cada aviso começa com o texto padrão, na língua do servidor. Mude aqui para usar o texto da biblioteca; os marcadores entre chaves são preenchidos quando o aviso sai, e {"{items}"} vira uma linha por exemplar.
notices-text-overdue1 = Primeiro aviso de atraso
notices-text-overdue2 = Segundo aviso de atraso
notices-text-overdue3 = Terceiro aviso de atraso
notices-text-advance = Aviso antes do vencimento
notices-text-due = Aviso no dia do vencimento
notices-text-renewal = Aviso de renovação automática
notices-text-hold = Aviso de reserva disponível
notices-text-checkout = Aviso de empréstimo
notices-text-checkin = Aviso de devolução
notices-text-own = texto da biblioteca
notices-text-built-in = texto padrão
notices-text-subject = Assunto
notices-text-body = Texto
notices-text-placeholders = Marcadores: { $list }
notices-text-default = Voltar ao texto padrão
notices-short-text = Texto para o celular, uma linha
notices-test = Mensagem de teste no celular
notices-test-hint = Envia uma mensagem pelos canais da biblioteca, na ordem deles. Nada fica registrado.
notices-test-send = Enviar teste
notices-test-text = Mensagem de teste do sistema da biblioteca.
notices-test-sent-whatsapp = O WhatsApp aceitou a mensagem de teste.
notices-test-sent-sms = O provedor de SMS aceitou a mensagem de teste.
notices-test-sent-telegram = O Telegram aceitou a mensagem de teste.
telegram-start = Olá! Para receber aqui os avisos da biblioteca, compartilhe seu contato pelo botão abaixo. Envie /stop a qualquer momento para pará-los.
telegram-button = Compartilhar meu contato
telegram-linked = Pronto: os avisos da biblioteca para este número agora chegam a este chat. Envie /stop para pará-los.
telegram-no-patron = A biblioteca não tem leitor com este celular. Peça à biblioteca que o cadastre e compartilhe seu contato de novo.
telegram-not-own = Compartilhe o seu próprio contato, pelo botão abaixo da caixa de mensagem.
telegram-stopped = Pronto: os avisos da biblioteca não chegam mais a este chat.
notices-test-not-taken = Nenhum canal aceitou a mensagem de teste. Confira o gateway e o número.
notices-test-unreachable = Um canal não respondeu ou está ocupado. Tente de novo mais tarde.
notices-test-bad-number = O celular não é válido: digite com o DDD.
notices-error-text-short-lines = O texto para o celular é uma linha só.
notices-error-text-empty = Um aviso precisa de assunto e de texto.
notices-error-text-long = O assunto tem no máximo 200 caracteres e o texto no máximo 8.000.
notices-error-text-subject = O assunto é uma linha só.
notices-error-text-placeholder = { $placeholder } não é um marcador deste aviso.
pull-title = Reservas a separar
pull-first = Feitas de
pull-last = até
pull-branch = Estantes de
pull-every-branch = Todas as bibliotecas
pull-show = Mostrar
pull-hint = Exemplares nas estantes que atendem a uma reserva na fila. Leve cada um ao balcão de devolução, que o separa para a reserva. Imprima esta página pelo navegador.
pull-swapped = O primeiro dia vem depois do último. Inverta as datas para ver a lista.
pull-empty = Nenhum exemplar nas estantes atende a uma reserva feita nesses dias.
pull-to-pull = a separar
pull-pulled = Separado
pull-call-number = Número de chamada
pull-barcode = Código de barras
pull-place = Onde
pull-copy = Cópia
pull-no-barcode = sem código
pull-summary-every = Reservas feitas de { $first } até { $last }, nas estantes de todas as bibliotecas.
pull-summary-branch = Reservas feitas de { $first } até { $last }, nas estantes de { $branch }.
pull-totals = { $titles ->
    [one] { $titles } título
   *[other] { $titles } títulos
}, { $items ->
    [one] { $items } exemplar a separar
   *[other] { $items } exemplares a separar
}
pull-counts = { $patrons ->
    [one] { $patrons } leitor esperando
   *[other] { $patrons } leitores esperando
}, { $available ->
    [one] { $available } na estante
   *[other] { $available } na estante
}
pull-hold-line = primeira reserva feita em { $date }, retirada em { $pickup }
pull-only-item = somente o exemplar { $barcode }
print-notices-title = Avisos impressos
print-notices-empty = Nenhum aviso impresso esperando.
print-notices-hint = Imprima esta página pelo navegador (um aviso por página) e depois marque os avisos como enviados. Só os avisos mostrados aqui são marcados.
print-notices-mark = Marcar estes avisos como enviados
print-notices-marked = { $count ->
    [one] { $count } aviso marcado como enviado.
   *[other] { $count } avisos marcados como enviados.
}
rule-kind-article_request_fee = Taxa de pedido de artigo
rule-kind-article_requests = Pedidos de artigo
rule-kind-auto_renew = Renovação automática
rule-kind-bookings_lead_period = Antecedência do agendamento (dias)
rule-kind-bookings_trail_period = Intervalo depois do agendamento (dias)
rule-kind-cap_fine_to_replacement_price = Multa limitada ao preço de reposição
rule-kind-chargeperiod = Intervalo de cobrança da multa
rule-kind-chargeperiod_charge_at = Quando cobrar
rule-kind-daysmode = Cálculo do vencimento (calendário)
rule-kind-decreaseloanholds = Prazo menor com muitas reservas (dias)
rule-kind-expire_reserves_charge = Taxa de reserva expirada
rule-kind-fill_other_biblio_holds_policy = Atender reservas de outros registros
rule-kind-fine = Valor da multa
rule-kind-finedays = Suspensão em dias
rule-kind-firstremind = Carência da multa
rule-kind-hardduedate = Data-limite de devolução
rule-kind-hardduedatecompare = Comparação com a data-limite
rule-kind-hold_fee = Taxa de reserva
rule-kind-hold_fulfillment_policy = Unidade de retirada da reserva
rule-kind-holdallowed = Política de reserva
rule-kind-holds_per_day = Reservas por dia
rule-kind-holds_per_record = Reservas por registro
rule-kind-holds_pickup_period = Prazo para retirar a reserva (dias)
rule-kind-issuelength = Prazo do empréstimo
rule-kind-lengthunit = Unidade do prazo
rule-kind-lost_item_processing_fee = Taxa de processamento de exemplar perdido
rule-kind-lostreturn = Reembolso de exemplar perdido na devolução
rule-kind-max_holds = Total de reservas permitidas
rule-kind-maxissueqty = Empréstimos simultâneos
rule-kind-maxonsiteissueqty = Empréstimos locais simultâneos
rule-kind-maxsuspensiondays = Suspensão máxima (dias)
rule-kind-no_auto_renewal_after = Sem renovação automática depois de
rule-kind-no_auto_renewal_after_hard_limit = Sem renovação automática depois de (data-limite)
rule-kind-noautorenewalbefore = Sem renovação automática antes de
rule-kind-norenewalbefore = Sem renovação antes de
rule-kind-note = Observação
rule-kind-on_shelf_recalls = Chamadas de volta de exemplar na estante
rule-kind-onshelfholds = Reserva de exemplar na estante
rule-kind-opacitemholds = Reserva de exemplar específico pelo OPAC
rule-kind-open_article_requests_limit = Pedidos de artigo em aberto
rule-kind-overduefinescap = Teto das multas de atraso (valor)
rule-kind-patron_maxissueqty = Total de empréstimos simultâneos
rule-kind-patron_maxonsiteissueqty = Total de empréstimos locais simultâneos
rule-kind-processingreturn = Reembolso da taxa de processamento na devolução
rule-kind-recall_due_date_interval = Novo prazo depois de uma chamada de volta (dias)
rule-kind-recall_overdue_fine = Multa de atraso em chamada de volta
rule-kind-recall_shelf_time = Prazo para retirar a chamada de volta (dias)
rule-kind-recalls_allowed = Chamadas de volta permitidas (total)
rule-kind-recalls_per_record = Chamadas de volta por registro
rule-kind-renewalperiod = Prazo da renovação
rule-kind-renewalsallowed = Renovações permitidas
rule-kind-rentaldiscount = Desconto no aluguel (%)
rule-kind-reservesallowed = Reservas permitidas (total)
rule-kind-returnbranch = Destino na devolução
rule-kind-suspension_chargeperiod = Intervalo de cobrança da suspensão
rule-kind-unseen_renewals_allowed = Renovações sem o exemplar em mãos
rule-kind-waiting_hold_cancellation = Cancelar reservas aguardando retirada
calendar-error-title = Dê ao fechamento um título de até 50 caracteres.
calendar-error-dates = Essas datas não formam um intervalo: o último dia vem antes do primeiro, o dia não existe ou o intervalo passa de um ano.

checkout-error-unknown-barcode = Nenhum exemplar tem este código de barras.
checkout-error-unknown-patron = Este leitor não existe.
checkout-error-impossible = Este exemplar não pode ser emprestado a este leitor.
checkout-error-needs-confirmation = Este empréstimo precisa da sua confirmação.
checkout-error-on-loan = Este exemplar está emprestado. Devolva-o primeiro.
checkout-error-no-due-date = Não há data de devolução: o calendário não tem dia aberto.
checkin-error-withdrawn = Este exemplar foi retirado do acervo e não pode ser devolvido.
renew-error-not-on-loan = Este exemplar não está emprestado.
renew-error-on-site = Empréstimo para uso local não é renovado.
renew-error-too-many = Este empréstimo não tem mais renovações.
renew-error-overdue = Um empréstimo atrasado impede a renovação.
renew-error-too-soon = Ainda é cedo para renovar este empréstimo.
renew-error-too-much-owing = O leitor deve mais do que o limite para renovar.
renew-error-on-hold = Alguém está esperando este item; ele não pode ser renovado.
renew-error-restricted = Leitor com restrição renova no balcão.

## Calendário (docs/specs/circulacao/calendario.md)
calendar-title = Calendário
calendar-intro = Dias em que a unidade fecha: toda semana, todo ano ou em datas marcadas. Uma data aberta por exceção vale mais que os fechamentos semanais e anuais. Vencimentos e multas pulam os dias fechados.
calendar-no-branch = Crie antes uma unidade.
calendar-month = Mês
calendar-previous = Mês anterior
calendar-next = Mês seguinte
calendar-closed = fechado
calendar-exception = aberto por exceção
calendar-add = Acrescentar fechamento
calendar-first = De
calendar-last = até
calendar-open-exception = Aberto por exceção
calendar-entry-title = Título
calendar-entry-description = Descrição
calendar-add-dates = Acrescentar datas
calendar-weekday = Dia da semana
calendar-add-weekly = Fechar toda semana
calendar-day = Dia
calendar-add-annual = Fechar todo ano
calendar-weekly = Fechado toda semana
calendar-annual = Fechado todo ano
calendar-dated = Datas deste mês em diante
calendar-none = Nenhum.
calendar-remove = Tirar
calendar-copy = Copiar para outra unidade
calendar-copy-hint = A outra unidade recebe os fechamentos semanais e anuais e as datas depois de hoje que ainda não tem. O que ela já tem fica como está.
calendar-copy-to = Unidade
calendar-weekday-0 = Domingo
calendar-weekday-1 = Segunda-feira
calendar-weekday-2 = Terça-feira
calendar-weekday-3 = Quarta-feira
calendar-weekday-4 = Quinta-feira
calendar-weekday-5 = Sexta-feira
calendar-weekday-6 = Sábado
calendar-month-1 = janeiro
calendar-month-2 = fevereiro
calendar-month-3 = março
calendar-month-4 = abril
calendar-month-5 = maio
calendar-month-6 = junho
calendar-month-7 = julho
calendar-month-8 = agosto
calendar-month-9 = setembro
calendar-month-10 = outubro
calendar-month-11 = novembro
calendar-month-12 = dezembro
calendar-month-title = { $month } de { $year }
loans-title = { $count ->
    [0] Empréstimos
    [one] Um empréstimo
   *[other] { $count } empréstimos
}
loans-none = Nenhum empréstimo.
loans-due = Dev. { $date }
loans-overdue = atrasado
loans-renewals = { $count ->
    [one] renovado uma vez
   *[other] renovado { $count } vezes
}
loans-renew = Renovar
loans-return = Devolver
slip-title = Recibo de empréstimo
slip-quick-title = Recibo rápido
patron-cards-print = Imprimir as carteirinhas destes leitores (PDF)
patron-card-print = Imprimir carteirinha (PDF)
patron-cards-cardnumber = Nº
patron-cards-expires = Validade
slip-out = Emprestados
slip-overdue = Em atraso
slip-today = Emprestados ou renovados hoje
slip-none = Nenhum.
slip-back = Voltar à ficha
slip-print-hint = Imprima esta página pelo navegador.
checkout-title = Emprestar
checkout-barcode = Código de barras do exemplar
checkout-lend = Emprestar
checkout-on-site = No local, devolve hoje
loan-on-site = No local: devolve hoje, sem renovação
checkout-confirm = Confirmar e emprestar
circulation-desk = Balcão em
checkout-done = Emprestado até { $date }: { $barcode }.
checkout-alert-lost = O exemplar estava perdido; agora foi encontrado.
checkout-alert-returned = Outro leitor tinha este exemplar; ele foi devolvido antes.
checkout-impossible-suspended = O leitor está suspenso até { $date }.
checkout-impossible-suspended-lifted = O leitor está suspenso até a equipe retirar a suspensão.
checkout-impossible-expired = O cadastro do leitor venceu.
checkout-impossible-debt = O leitor deve { $amount }, mais que o limite.
checkout-impossible-guarantees-debt = Os dependentes do leitor devem { $amount }, mais que o limite.
checkout-impossible-family-debt = A família do leitor deve { $amount }, mais que o limite.
checkout-impossible-too-many = O limite de empréstimos foi atingido: { $count } de { $max }.
checkout-impossible-not-for-loan = O exemplar não é emprestável.
checkout-impossible-withdrawn = O exemplar foi retirado do acervo.
checkout-impossible-restricted = O exemplar é restrito.
checkout-confirm-renew = O leitor já está com este exemplar.
checkout-confirm-issued-to-another = Outro leitor está com este exemplar; ele será devolvido antes.
checkout-confirm-cannot-borrow = As regras não deixam este leitor emprestar este tipo de exemplar.
checkout-confirm-debt = O leitor deve { $amount }.
checkout-confirm-guarantees-debt = Os dependentes do leitor devem { $amount }.
checkout-confirm-family-debt = A família do leitor deve { $amount }.
checkout-confirm-too-many = O limite de empréstimos foi atingido: { $count } de { $max }.
checkout-confirm-not-for-loan = O exemplar não é emprestável.
checkout-confirm-lost = O exemplar está perdido.
checkout-confirm-held-waiting = O exemplar aguarda a retirada de uma reserva de outro leitor.
checkout-confirm-held-in-transit = O exemplar está em trânsito para uma reserva de outro leitor.
checkout-confirm-held = O exemplar atende a uma reserva de outro leitor.
patron-suspended = Suspenso até { $date }.
patron-suspended-lifted = Suspenso até a equipe retirar a suspensão.
patron-restricted-overdues = Suspenso por atraso até a equipe retirar a suspensão.
restriction-lift = Retirar
restriction-lifted = Suspensão retirada.
restriction-error-none = O leitor não tem essa suspensão.
patron-owes = Deve { $amount }.
money-decimal-separator = ,
renew-done = Renovado até { $date }.
checkin-title = Devolução
checkin-hint = Bipe cada exemplar; o balcão fica o mesmo até você trocar.
checkin-done = Devolvido: { $barcode }.
checkin-not-on-loan = { $barcode } não estava emprestado.
checkin-local-use = Registrado como uso local.
checkin-overdue = Estava atrasado.
checkin-suspended = O leitor está suspenso até { $date }.
checkin-fined = Multa por atraso: { $amount }.
transfer-title = Transferências
transfer-show = Mostrar
transfer-to = Enviar para
transfer-send = Enviar
transfer-send-anyway = Enviar mesmo assim
transfer-sent = { $barcode } está a caminho de { $branch }.
transfer-returned-first = O empréstimo foi encerrado antes.
transfer-hold-found = Uma reserva para retirar em { $branch } aguarda este exemplar; ele não foi enviado.
transfer-hold-waiting = Uma reserva aqui aguarda este exemplar; ele não foi enviado.
transfer-cancelled = A transferência foi cancelada; o exemplar fica onde estava.
transfer-incoming = A caminho daqui
transfer-incoming-none = Nada a caminho daqui.
transfer-sent-on = Enviado em
transfer-from = De
transfer-item = Exemplar
transfer-reason = Motivo
transfer-late = atrasada
transfer-cancel = Cancelar
transfer-reason-manual = Envio manual
transfer-reason-return-to-home = Volta à biblioteca de origem
transfer-reason-return-to-holding = Volta para onde estava
transfer-reason-reserve = Para uma reserva
transfer-error-barcode = Nenhum exemplar tem este código de barras.
transfer-error-branch = Essa biblioteca não existe.
transfer-error-same-branch = O exemplar já está nessa biblioteca.
transfer-error-withdrawn = O exemplar está retirado, então o empréstimo não pode ser encerrado.
transfer-error-none = Essa transferência não está mais aberta.
transfer-error-not-allowed = Um limite de transferência impede que exemplares desta política circulem entre essas bibliotecas.
transfer-limits-title = Limites de transferência
transfer-limits-hint = Para cada política de circulação, desmarque as bibliotecas entre as quais os exemplares não podem circular. Sem limites, os exemplares vão a qualquer lugar.
transfer-limits-policy = Política de circulação
transfer-limits-from-to = De / para
transfer-limits-saved = Limites de transferência salvos.
transfer-limits-link = Limites de transferência
checkin-error-transfer-limit = Um limite de transferência impede que este exemplar volte a partir desta biblioteca; devolva-o onde ele deve ficar.
account-title = Conta
account-choose = Marcar para pagar primeiro
account-day = Dia
account-description = O quê
account-amount = Valor
account-outstanding = Falta
account-overdue = Multa por atraso
account-lost = Exemplar perdido
account-processing = Taxa de processamento de perda
account-payment = Pagamento
account-writeoff = Abono
account-account = Taxa de inscrição
account-account-renew = Taxa de renovação da inscrição
account-article-request = Taxa de pedido de artigo
account-manual = Taxa manual
account-new-card = Taxa de nova carteirinha
account-payout = Pagamento ao leitor
account-rent = Taxa de aluguel
account-rent-daily = Taxa diária de aluguel
account-rent-daily-renew = Taxa diária de aluguel na renovação
account-rent-renew = Taxa de aluguel na renovação
account-reserve = Taxa de reserva
account-reserve-expired = Reserva esperando além do prazo
account-void = Crédito anulado
account-cancellation = Cancelamento
account-credit = Crédito
account-discount = Desconto
account-forgiven = Perdão
account-lost-found = Reembolso de exemplar perdido encontrado
account-overpayment = Reembolso de pagamento a mais
account-processing-found = Reembolso da taxa de processamento
account-purchase = Compra
account-compensation = Quitado por compensação
account-refund = Reembolso
account-replacement = Quitado por reposição
account-amount-to-pay = Valor
account-pay = Pagar
account-write-off = Abonar
account-replace = Quitar por reposição
account-compensate = Quitar por compensação
account-hint = As linhas marcadas são pagas primeiro; sem marcar, as mais antigas.
account-paid = Pagamento de { $amount } registrado. O leitor deve { $owed }.
account-written-off = Abono de { $amount } registrado. O leitor deve { $owed }.
account-replaced = Quitado { $amount } por reposição. O leitor deve { $owed }.
account-compensated = Quitado { $amount } por compensação. O leitor deve { $owed }.
account-error-amount = Digite o valor com até duas casas decimais, como 2,50.
account-error-not-positive = O valor precisa ser maior que zero.
account-error-over-due = O valor é maior que o devido nas linhas marcadas.
account-error-unknown-line = Uma das linhas marcadas não deve mais nada; recarregue a ficha.
account-voided = { $what } (estornado)
account-void-action = Estornar
account-void-note = Motivo do estorno
account-void-done = Estorno de { $amount } registrado. O leitor deve { $owed }.
account-error-already-void = Esse crédito já foi estornado; recarregue a ficha.
account-error-note-too-long = O motivo pode ter até 1.000 caracteres.
account-error-not-voidable = Só um crédito deste leitor pode ser estornado; recarregue a ficha.
account-receipt-action = Recibo
receipt-title = Recibo: { $what }
receipt-received = Recebemos de { $name }
receipt-for = { $what } para { $name }
receipt-number = Recibo nº
receipt-cardnumber = Cartão:
receipt-paid = Débitos quitados
receipt-available = Saldo a usar
receipt-total = Total
receipt-owed = Ainda deve
receipt-void = Estornado
checkin-found = Estava perdido; agora foi encontrado.
checkin-kept-lost = Continua perdido e emprestado.
checkin-send = Envie para { $branch }.
checkin-needs = Ele é de { $branch }: envie para lá.
checkin-arrived = A transferência de { $branch } chegou.
checkin-wrong-branch = Está em trânsito para { $branch }: envie para lá.
circulation-busy = O sistema está ocupado. Tente de novo.
pill-cardnumber = Carteirinha
pill-to-patron = Abrir o leitor que está com ele
pill-unknown-patron = Nenhum leitor tem esta carteirinha.
holds-title = { $count ->
    [0] Reservas
    [one] 1 reserva
   *[other] { $count } reservas
}
holds-position = { $position }º na fila
holds-pickup = retirar em { $branch }
holds-cancel = Cancelar
holds-cancel-reason = Motivo do cancelamento
holds-cancel-no-reason = Sem motivo
holds-reasons-link = Motivos de cancelamento
hold-reasons-title = Motivos de cancelamento de reserva
hold-reasons-hint = O balcão pode escolher um destes ao cancelar uma reserva; o histórico da reserva guarda o nome que ele tinha naquele momento.
hold-reasons-name = Nome
hold-reasons-new = Novo motivo
hold-reasons-add = Adicionar
hold-reasons-remove = Remover
hold-reasons-saved = Salvo.
hold-reason-error-name = O motivo precisa de um nome de 1 a 100 caracteres.
hold-reason-error-taken = Já existe um motivo com esse nome.
hold-reason-error-unknown = Esse motivo não existe mais; recarregue a página.
hold-history-title = Reservas encerradas
hold-history-link = Reservas encerradas
hold-history-back = Voltar ao leitor
hold-history-hint = Reservas que este leitor retirou ou que foram canceladas, guardadas enquanto o leitor mantém o histórico de leitura. Uma reserva cancelada guarda o motivo com o nome que ele tinha naquele momento.
hold-history-none = Nenhuma reserva encerrada guardada para este leitor.
hold-history-more = Mostrando as { $shown } mais recentes de { $total } reservas encerradas.
hold-history-record = Registro
hold-history-placed = Feita em
hold-history-ended = Encerrada em
hold-history-ending = Resultado
hold-history-reason = Motivo
hold-history-filled = Retirada
hold-history-cancelled = Cancelada
holds-suspended = Suspensa, { $position }º na fila
holds-suspended-until = Suspensa até { $date }, { $position }º na fila
holds-suspend = Suspender
holds-suspend-until = Até (opcional)
holds-resume = Retomar
hold-suspension-changed = Reserva atualizada.
hold-error-suspend-set-aside = O exemplar já está separado para esta reserva, então ela não pode ser suspensa.
holds-place-title = Reservar
holds-level-record = Qualquer exemplar do registro
holds-level-item = Este exemplar
holds-pickup-label = Retirar em
holds-place = Reservar
hold-placed = Reserva feita, { $position }º na fila.
hold-cancelled = Reserva cancelada.
checkin-hold-reserved = Atende a uma reserva com retirada em { $branch }.
checkin-hold-in-transit = Foi enviado para uma reserva com retirada em { $branch }.
checkin-hold-waiting = Já aguarda aqui a retirada da reserva.
checkin-hold-set-aside = Separar para a reserva
hold-set-aside-waiting = Coloque na estante de reservas; aguarda retirada até { $date }.
hold-set-aside-transit = Envie para { $branch }, para a reserva.
hold-error-wrong-item = Este exemplar não atende a esta reserva.
holds-waiting = Aguarda retirada até { $date }
holds-in-transit = Em trânsito para a retirada
hold-error-unknown-branch = Unidade de retirada inexistente.
hold-error-unknown-hold = Este leitor não tem essa reserva.
hold-error-pickup = O exemplar não pode ser retirado nesta unidade.
hold-error-restricted = O leitor está suspenso e não pode reservar.
hold-error-debt = O leitor deve mais que o limite para reservar.
hold-error-hold-limit = O leitor já tem o máximo de reservas.
hold-error-item-already = O leitor já reservou este exemplar.
hold-error-not-allowed = As regras de circulação não permitem reservas aqui.
hold-error-record-limit = O leitor já tem o máximo de reservas neste registro.
hold-error-day-limit = O leitor já fez o máximo de reservas de hoje.
hold-error-too-many = O leitor já tem o máximo de reservas que as regras permitem.
hold-error-not-reservable = Este exemplar não pode ser reservado.
hold-error-other-branch = Só leitores da unidade do exemplar podem reservá-lo.
hold-error-transfer-limit = O exemplar não pode ir para essa biblioteca de retirada.
hold-error-set-aside = O exemplar já está separado para o leitor; agora só o balcão pode cancelar.
item-status-on-loan = Emprestado, devolução em { $date }
item-status-in-transit = Em trânsito
item-status-on-hold = Reservado para um leitor

## Avisos de atraso por e-mail (docs/specs/circulacao/avisos.md)

notice-overdue-subject-1 = Exemplares em atraso na { $library }
notice-overdue-subject-2 = Segundo aviso: exemplares em atraso na { $library }
notice-overdue-subject-3 = Último aviso: exemplares em atraso na { $library }
notice-overdue-body =
    Olá, { $name }.

    Pelos nossos registros, estes exemplares emprestados na { $library } estão em atraso:

    { $items }

    Por favor, devolva ou renove assim que possível.

    { $library }
notice-overdue-item = - { $title } ({ $barcode }), venceu em { $date }
notice-hold-subject = Sua reserva aguarda retirada na { $library }
notice-hold-body =
    Olá, { $name }.

    O exemplar que você reservou aguarda retirada na { $library }:

    { $items }

    Você pode retirá-lo até { $date }.

    { $library }
notice-hold-item = - { $title } ({ $barcode })
notice-advance-subject = Empréstimos a vencer na { $library }
notice-advance-body =
    Olá, { $name }.

    Estes exemplares emprestados pela { $library } vencem em breve:

    { $items }

    Devolva ou renove até a data de vencimento.

    { $library }
notice-due-subject = Empréstimos que vencem hoje na { $library }
notice-due-body =
    Olá, { $name }.

    Estes exemplares emprestados pela { $library } vencem hoje:

    { $items }

    Devolva ou renove hoje.

    { $library }
notice-due-item = - { $title } ({ $barcode }), vence em { $date }
notice-renewal-subject = Renovação automática na { $library }
notice-renewal-body =
    Olá, { $name }.

    A { $library } tentou renovar estes empréstimos para você:

    { $items }

    { $library }
notice-checkout-subject = Exemplares emprestados na { $library }
notice-checkout-body =
    Olá, { $name }.

    Você levou emprestados estes exemplares da { $library }:

    { $items }

    Obrigado pela visita.

    { $library }
notice-checkin-subject = Exemplares devolvidos na { $library }
notice-checkin-body =
    Olá, { $name }.

    Estes exemplares foram devolvidos na { $library }:

    { $items }

    Obrigado.

    { $library }
notice-renewal-renewed = - { $title } ({ $barcode }), renovado até { $date }
notice-renewal-last = - { $title } ({ $barcode }), renovado até { $date }. Esta foi a última renovação automática.
notice-renewal-refused = - { $title } ({ $barcode }), vence em { $date }, não renovado: { $reason }
notice-renewal-on-site = é um empréstimo para uso local.
notice-renewal-too-late = passou do prazo permitido para a renovação automática.
notice-renewal-too-soon = ainda é cedo para renová-lo.
notice-renewal-too-many = você atingiu o número máximo de renovações.
notice-renewal-overdue = você tem empréstimos em atraso.
notice-renewal-owing = você deve mais do que a biblioteca permite.
notice-renewal-on-hold = outro leitor tem uma reserva para ele.
notice-mobile-overdue = { $library }: exemplares em atraso: { $items }.
notice-mobile-hold = { $library }: sua reserva { $items } aguarda retirada até { $date }.
notice-mobile-advance = { $library }: vence em breve: { $items }.
notice-mobile-due = { $library }: vence hoje: { $items }.
notice-mobile-renewal = { $library }: renovação automática: { $items }.
notice-mobile-checkout = { $library }: você levou { $items }. Obrigado pela visita!
notice-mobile-checkin = { $library }: você devolveu { $items }. Obrigado!
notice-mobile-item-due = { $title } (vence em { $date })
notice-mobile-not-renewed = { $title } (não renovado)
due-notices-title = Avisos sobre empréstimos
due-notices-hint = E-mails sobre empréstimos e reservas: empréstimos perto de vencer ou que vencem hoje, o resultado das renovações automáticas, a reserva que aguarda retirada e cada empréstimo e devolução. "Um e-mail para todos" manda um só e-mail do dia, em vez de um por empréstimo ou reserva.
due-notices-advance = E-mail antes do vencimento
due-notices-days = Dias antes
due-notices-digest = Um e-mail para todos os empréstimos do dia
due-notices-due = E-mail no dia do vencimento
due-notices-renewal = E-mail com o resultado das renovações automáticas
due-notices-renewal-digest = Um e-mail para todos os empréstimos do dia
due-notices-hold = E-mail quando uma reserva estiver disponível
due-notices-hold-digest = Um e-mail para todas as reservas disponíveis no dia
due-notices-checkout = E-mail a cada empréstimo e renovação no balcão
due-notices-checkin = E-mail a cada devolução
due-notices-mobile = Mensagem no celular
auto-renew-patron = Renovar automaticamente os empréstimos deste leitor
auto-renew-own = Renovar meus empréstimos automaticamente
auto-renew-hint = Os empréstimos que as regras da biblioteca permitem são renovados uma vez por dia, quando poderiam ser renovados no balcão.
loans-auto-renew = Renovação automática
loans-auto-renew-refused = Renovação automática: não renovado, { $reason }
due-notices-no-email = Este leitor não tem e-mail, então estes avisos não saem.
due-notices-no-email-own = Você não tem e-mail cadastrado na biblioteca, então estes avisos não saem. Peça no balcão para incluir um.
due-notices-saved = Avisos salvos.
due-notices-error-days = O aviso antes do vencimento sai de 1 a 30 dias antes.
due-notices-error-digest = As mensagens de empréstimo e devolução não têm resumo.
board-new-title = Novo recado
board-edit-title = Editar recado
board-text = Texto do recado
board-text-placeholder = Escreva um comunicado para o mural…
board-kind = Tipo
board-kind-staff = Equipe
board-kind-institutional = Institucional
board-kind-personal = Pessoal
board-kind-urgent = Urgente
board-public = Mostrar também no catálogo online (OPAC)
board-public-admin = Só administradores publicam recados no OPAC.
board-save = Salvar recado
board-cancel = Cancelar
board-remove = Remover recado
board-edit = Editar
board-opac-badge = OPAC
board-error-empty = O recado não pode ficar vazio.
board-error-long = O recado passa de 1.400 caracteres.
board-error-full = O mural já guarda 50 recados. Remova um antigo antes.
board-error-stale = Outra pessoa mudou este recado enquanto você editava. Seu texto está abaixo; salve de novo para substituir o dela.
home-pending-overdue = { $count ->
    [one] 1 empréstimo em atraso
   *[other] { $count } empréstimos em atraso
}
home-pending-holds = { $count ->
    [one] 1 reserva na estante
   *[other] { $count } reservas na estante
}
home-pending-notices = { $count ->
    [one] 1 aviso para imprimir
   *[other] { $count } avisos para imprimir
}
opac-hello = Olá, { $name }!
opac-signed-in-hint = Você entrou na sua conta de leitor.
opac-my-account = Minha conta
opac-sign-out = Sair
opac-login-invalid = Número do cartão ou senha incorretos.
opac-login-locked = Muitas tentativas; tente de novo mais tarde.
opac-login-unavailable = A entrada está indisponível agora; tente de novo em instantes.
opac-password-forgot = Esqueceu a senha?
opac-password-ask-hint = Digite o número da sua carteirinha ou o seu e-mail. Se forem de uma conta com e-mail, enviamos um link para escolher uma nova senha.
opac-password-who = Carteirinha ou e-mail
opac-password-ask = Enviar o link
opac-password-sent = Se esta carteirinha ou este e-mail forem de uma conta com e-mail, um link para escolher uma nova senha está a caminho. Ele funciona uma vez, durante 2 dias.
opac-password-back = Voltar para a entrada
opac-password-choose = Escolha uma nova senha
patron-password-hint-own = Pelo menos 8 caracteres, e não o número da carteirinha nem o CPF.
opac-password-repeat = Repita a senha
opac-password-save = Salvar a senha
opac-password-mismatch = As duas senhas não são iguais.
opac-password-gone = Este link não funciona mais. Peça um novo.
opac-password-ask-again = Pedir um novo link
opac-password-done = Sua senha foi trocada. Você já pode entrar com ela.
opac-registration-open = Criar uma conta
opac-registration-title = Criar uma conta
opac-registration-hint = Preencha seus dados e escolha uma senha. A biblioteca confirma o cadastro na sua próxima visita.
opac-registration-submit = Criar conta
opac-registration-done = Sua conta está pronta. O número do seu cartão é { $card }: entre com ele e a sua senha.
opac-registration-duplicate = Talvez já exista uma conta com estes dados; procure a biblioteca.
opac-registration-no-cardnumber = A biblioteca não consegue dar um número de cartão agora; procure a biblioteca.
opac-registration-sent = Um link para criar a sua conta foi enviado para { $email }. Abra-o em até 2 dias; ele funciona uma vez.
opac-registration-confirm-hint = Seu endereço de e-mail está confirmado. Crie a conta para receber o número do seu cartão.
opac-registration-gone = Este link não funciona mais; preencha o formulário de novo.
opac-registration-again = Preencher o formulário de novo
opac-registration-mail-failed = A biblioteca não conseguiu enviar o e-mail agora; tente mais tarde.
opac-registration-mail-subject = Confirme a sua conta na biblioteca
opac-registration-mail-body = Alguém pediu uma conta na biblioteca com este endereço de e-mail. Para criá-la, abra este link em até 2 dias:

    { $link }

    Se não foi você, ignore esta mensagem: nenhuma conta é criada.
opac-password-mail-subject = Escolha uma nova senha para o catálogo da biblioteca
opac-password-mail-body = Alguém pediu para trocar a senha da sua conta na biblioteca. Para escolher uma nova, abra este link em até 2 dias:

    { $link }

    O link funciona uma vez. Se não foi você quem pediu, ignore esta mensagem: sua senha continua a mesma.
opac-account-branch = Biblioteca
opac-account-category = Categoria
opac-account-expires = Inscrição válida até
opac-hold-place = Reservar
opac-save-record = Salvar registro
opac-hold-hint = O primeiro exemplar que ficar livre é separado para você na biblioteca escolhida; avisamos quando estiver à sua espera.
opac-hold-confirm = Confirmar reserva
opac-hold-back = Voltar ao registro
opac-hold-waiting = À sua espera até { $date }
opac-holds-none = Você não tem reservas.
opac-hold-placed = Reserva feita. Você será avisado quando o exemplar estiver à sua espera.
opac-hold-cancelled = Reserva cancelada.
opac-hold-suspended = Reserva suspensa. Ela continua no seu lugar na fila.
opac-hold-resumed = Reserva retomada.
opac-hold-suspend-set-aside = Este exemplar já está separado para você, então a reserva não pode ser suspensa.
opac-hold-set-aside = Este exemplar já está separado para você; para cancelar, fale com o balcão da biblioteca.
opac-hold-unavailable = Este registro não pode ser reservado pela internet.
opac-hold-pickup = O exemplar não pode ser retirado nessa biblioteca; escolha outra.
opac-hold-unknown = Esta reserva não foi encontrada na sua conta.
opac-hold-restricted = Enquanto houver uma suspensão, as reservas são feitas no balcão da biblioteca.
opac-hold-debt = Você deve mais que o limite para reservar; pague no balcão da biblioteca.
opac-hold-already = Você já tem uma reserva deste registro.
opac-hold-too-many = Você já tem o máximo de reservas permitido.
opac-hold-not-allowed = As regras da biblioteca não permitem reservar este registro.
opac-history-title = Histórico de leitura
opac-history-kept = A biblioteca guarda o registro dos exemplares que você devolve, como você autorizou.
opac-history-not-kept = A biblioteca não guarda o registro dos exemplares que você devolve.
opac-history-start = Guardar meu histórico de leitura
opac-history-stop = Parar de guardar meu histórico
opac-history-started = A partir de agora, os exemplares que você devolver ficam no seu histórico de leitura.
opac-history-stopped = A partir de agora, os exemplares que você devolver não são guardados.
opac-renewals-left = { $count ->
    [0] Nenhuma renovação restante
    [one] Uma renovação restante
   *[other] { $count } renovações restantes
}
opac-renewed = “{ $title }” renovado; a devolução agora é em { $date }.
opac-renewed-plain = O empréstimo foi renovado.
opac-renew-at-desk = Enquanto houver restrição, a renovação é feita no balcão da biblioteca.
opac-renew-no-loan = Este empréstimo não está na sua conta.
opac-renew-on-site = Empréstimo para uso local não é renovado.
opac-renew-too-many = Este empréstimo não tem mais renovações.
opac-renew-overdue = Empréstimos em atraso bloqueiam a renovação; devolva-os.
opac-renew-owing = Você deve mais do que o limite para renovar; pague no balcão da biblioteca.
opac-renew-on-hold = Outra pessoa está esperando este item, então ele não pode ser renovado.
opac-renew-too-soon = Ainda é cedo para renovar este empréstimo.
opac-renew-no-due-date = A biblioteca não tem dia aberto para a nova devolução; pergunte no balcão.
opac-renew-restricted = Enquanto houver restrição, a renovação é feita no balcão da biblioteca.
opac-owes = Você deve { $amount }.
opac-suspended = Seus empréstimos estão suspensos até { $date }.
opac-suspended-lifted = Seus empréstimos estão suspensos; fale com a biblioteca.
opac-restricted-overdues = Seus empréstimos estão bloqueados por itens em atraso; devolva-os e fale com a biblioteca.
opac-loans-none = Você não tem empréstimos.
opac-fines-title = Multas e pagamentos
opac-fines-none = Nada a pagar.
opac-fines-hint = As multas são pagas no balcão da biblioteca.
patron-password-title = Senha do OPAC
patron-password-none = Este leitor não tem senha e não entra no OPAC.
patron-password-set = Este leitor entra no OPAC com o número do cartão e uma senha.
patron-password-new = Nova senha
patron-password-hint = Pelo menos 8 caracteres, diferente do número do cartão e do CPF. Informe ao leitor pessoalmente; ela não aparece de novo.
patron-password-save = Definir senha
patron-password-remove = Tirar o acesso ao OPAC
patron-password-saved = A senha do OPAC foi salva.
patron-password-removed = O leitor não entra mais no OPAC.
patron-password-short = A senha precisa de pelo menos 8 caracteres.
patron-password-long = A senha pode ter no máximo 128 caracteres.
patron-password-guessable = A senha não pode ser o número do cartão nem o CPF.

import-origin = Origem dos identificadores (instalação de origem)
import-local-notes = Visibilidade das notas locais
import-notes-default = Preservar a visibilidade existente (novas notas para a equipe)
import-notes-staff = Apenas equipe
import-notes-public = Publicar no catálogo
import-notes-invalid = Selecione uma visibilidade válida.

repository-title = Depósito digital
repository-record = Ficha bibliográfica
repository-no-files = Nenhum arquivo está disponível para download no momento.
repository-search-title = Repositório institucional
repository-search-label = Buscar depósitos e coleções digitais
repository-all-collections = Buscar em todas as coleções
repository-search-empty = Nenhum depósito público nesta página.

desk-title = Repositório institucional
desk-instance = Número da instância
desk-draft = Rascunho
desk-published = Publicado
desk-withdrawn = Retirado
desk-public-page = Ver no catálogo público
desk-withdraw = Retirar depósito
desk-publish = Publicar depósito
desk-files = Arquivos
desk-staff = Restrito à equipe
desk-public = Público
desk-current = Versão vigente
desk-no-current = Sem versão vigente
desk-new-version = Arquivo para a nova versão
desk-upload = Enviar versão
desk-version = Número da versão
desk-download = Baixar versão
desk-retire = Retirar versão
desk-together = Retirar também o depósito se o arquivo principal público vigente for retirado
desk-file-name = Título do arquivo
desk-role = Papel
desk-primary = Principal
desk-supplement = Suplementar
desk-administrative = Administrativo
desk-label = Etiqueta
desk-access = Acesso
desk-add-file = Adicionar arquivo lógico
desk-collections = Coleções
desk-find-collection = Filtrar coleções disponíveis pelo nome
desk-collection = Coleção disponível
desk-join = Associar coleção
desk-collection-name = Nome da nova coleção
desk-create-collection = Criar coleção
desk-create-draft = Criar rascunho para esta instância
desk-file-policy = O depósito pode ter um arquivo principal. Escolha acesso público para esse arquivo se pretende publicar. Arquivos administrativos exigem acesso restrito à equipe.
desk-error-invalid_request = Confira os campos do formulário e tente novamente.
desk-error-invalid_multipart = O envio ficou incompleto ou excedeu o tamanho permitido. Selecione o arquivo e tente novamente.
desk-error-upload_timeout = O tempo de espera por dados do envio se esgotou.
desk-error-invalid_csrf = Abra o formulário novamente e envie com a sessão atual.
desk-error-login_required = Entre na interface da equipe para abrir o repositório.
desk-error-permission_denied = Esta operação exige permissão de catalogação.
desk-error-instance_not_found = Nenhuma instância do catálogo tem esse número.
desk-error-instance_has_deposit = Esta instância já tem um depósito.
desk-error-deposit_already_exists = Já existe um depósito. Abra-o pelo número da instância.
desk-error-not_visible = O depósito, arquivo, coleção ou versão solicitado está indisponível.
desk-error-withdrawn = O depósito foi retirado.
desk-error-invalid_state = A ação está indisponível para o arquivo ou depósito selecionado. Para publicar, confira se a instância está visível e o arquivo principal público tem uma versão vigente.
desk-error-version_conflict = A versão vigente mudou. Reabra o depósito e confira a versão antes de enviar novamente.
desk-error-operation_conflict = Este formulário já foi usado para outro envio. Reabra o depósito para iniciar um novo envio.
desk-error-too_large = O arquivo excede o limite de envio de 1 GiB.
desk-error-upload_busy = Outro envio está em andamento. Tente novamente quando ele terminar.
desk-error-insufficient_space = O espaço livre da instituição é insuficiente para este envio.
desk-error-checksum_mismatch = A soma de verificação do arquivo diverge da esperada.
desk-error-object_unavailable = O arquivo armazenado está ausente ou falhou na conferência de integridade.
desk-error-unavailable = O repositório está temporariamente indisponível. Tente novamente em instantes.
desk-error-commit_unknown = Não foi possível confirmar o resultado do envio. Repita o mesmo formulário com o mesmo arquivo.
desk-hidden = Esta instância está oculta no catálogo público.
## Estação de captura (docs/specs/catalogo/estacao-de-captura.md)
draft-open = Buscar nas fontes
draft-heading = Fontes de rascunho
draft-isbn = ISBN
draft-title = Título
draft-author = Autor
draft-any = Qualquer campo
draft-search = Buscar
draft-back = ← Voltar
draft-waiting = Buscando…
draft-failed = A busca não chegou ao servidor.
draft-found = { $total ->
    [one] 1 achado
   *[other] { $total } achados
}
draft-nothing = Nada achado.
draft-no-response = Sem resposta.
draft-refused = Recusa:
draft-unreadable = Registros ilegíveis:
draft-next = Próxima página
draft-approve = ✓ Aprovar
draft-from = Rascunho de
authority-class-unknown = Escolha uma classe.
authority-see-from = Variantes:
authority-from = De
link-column-identifier = Identificador
link-error-identifier = O identificador passa de 256 caracteres.
link-error-identifier-place = Local de publicação não guarda identificador.
draft-duplicate = A base já tem o ISBN
draft-duplicate-open = Abrir a grade
draft-expired = O rascunho expirou; busque nas fontes de novo.
draft-query-empty = Preencha pelo menos um campo.
draft-query-long = Cada campo aceita no máximo 256 caracteres.

## Inventário (docs/specs/catalogo/inventario.md)
tool-inventory = Inventário
selection-spine-labels = Etiquetas de lombada (PDF)
inventory-title = Inventário
inventory-intro = Leia os códigos de barras da estante. Cada exemplar lido fica visto no dia e deixa de estar perdido; o relatório lista o que está errado. Exemplar emprestado só é apontado: devolva-o no balcão.
inventory-area = Parte do acervo
inventory-branch = Unidade
inventory-holding = A unidade onde o exemplar está agora (senão, a dona)
inventory-sublocation = Localização
inventory-collection = Coleção
inventory-from = Números de chamada de
inventory-to = até
inventory-any = Qualquer
inventory-expected = Esperados na estante
inventory-not-seen-since = Não vistos desde
inventory-skip-on-loan = Sem os emprestados
inventory-skip-waiting = Sem os separados para reserva
inventory-reading = Leitura
inventory-seen-on = Visto em
inventory-barcodes = Códigos de barras
inventory-barcodes-hint = Um por linha, ou separados por espaço, vírgula ou ponto e vírgula; o leitor que termina cada código com Enter já escreve assim. No máximo 20.000.
inventory-compare = Listar também os esperados que não foram lidos
inventory-out-of-order = Conferir também a ordem dos lidos na estante
inventory-run = Ler e mostrar o relatório
inventory-run-csv = Ler e baixar o relatório (CSV)
inventory-report = Relatório
inventory-summary = { $read } lidos, { $marked } marcados como vistos, { $expected } esperados na estante.
inventory-left-out = Ficaram de fora: { $repeated } repetidos, { $too_long } longos demais, { $unprintable } com caracteres que não se imprimem.
inventory-no-problems = Nada de errado.
inventory-barcode = Código de barras
inventory-item-title = Título
inventory-call-number = Número de chamada
inventory-problems = Problemas
inventory-problem-unknown-barcode = nenhum exemplar tem este código
inventory-problem-withdrawn = baixado
inventory-problem-checked-out = emprestado
inventory-problem-wrong-place = fora do lugar
inventory-problem-was-lost = estava perdido, achado
inventory-problem-out-of-order = fora de ordem
inventory-problem-not-scanned = não lido
inventory-problem-no-barcode = sem código de barras
inventory-error-no-barcodes = Leia ao menos um código, ou peça a lista dos esperados.
inventory-error-too-many = Uma leitura tem no máximo 20.000 códigos.
inventory-error-date = O dia da leitura não é uma data.

reports-title = Relatórios
reports-intro = Contagens lidas do acervo e da circulação, cada uma também em arquivo CSV.
reports-circulation = Circulação por unidade e categoria
reports-circulation-hint = Empréstimos feitos e devolvidos entre dois dias, os dois incluídos, por unidade e categoria de leitor.
reports-collection = Acervo por classe e conteúdo
reports-collection-hint = Exemplares não baixados, pela classe principal da CDD do número de chamada e pelo tipo de conteúdo.
reports-patrons = Leitores ativos
reports-patrons-hint = Leitores por unidade de origem e categoria, e os que pegaram empréstimo no dia dado ou depois dele.
reports-from = De
reports-to = Até
reports-since = Com empréstimo desde
reports-show = Mostrar
reports-csv = Baixar em CSV
reports-bad-day = Digite os dias como datas.
reports-bad-period = O período termina antes de começar.
reports-unknown = Esse relatório não existe.
reports-daily-returns = Devoluções do dia nas unidades atribuídas
reports-return-date = Data de devolução
reports-returns-empty = Nenhuma devolução nesta página para o dia selecionado e as unidades atribuídas.
reports-receiving-branch = Unidade de devolução
reports-return-time = Devolvido em
reports-open-loans = Empréstimos em aberto nas unidades atribuídas
reports-open-loans-empty = Nenhum empréstimo em aberto nesta página para as unidades atribuídas.
reports-due-before = Vencimento anterior a
reports-show-overdue = Mostrar empréstimos em atraso
reports-all-open = Mostrar todos os empréstimos em aberto
reports-days-overdue = Dias de atraso
reports-due-date = Data de vencimento
reports-branch = Unidade
reports-category = Categoria
reports-checkouts = Empréstimos
reports-returns = Devoluções
reports-local-uses = Usos locais
reports-class = Classe
reports-content = Conteúdo
reports-items = Exemplares
reports-patron-count = Leitores
reports-active = Ativos
reports-total = Total
reports-no-category = Sem categoria
reports-no-class = Sem classe
reports-no-content = Não descrito

## Situações do exemplar no balcão (docs/specs/circulacao/lost-items.md)
item-status-title = Situação do exemplar
item-status-find = Buscar
item-status-hint = Marque um exemplar como perdido, danificado ou retirado. Marcar como perdido um exemplar emprestado cobra o leitor e encerra o empréstimo.
item-status-call-number = Número de chamada
item-status-where = Em
item-status-loan = Empréstimo
item-status-none = Nenhuma
item-status-since = desde { $date }
item-status-not-found = Nenhum exemplar tem o código { $barcode }.
item-status-saved = Salvo.
item-status-charged = O leitor foi cobrado em { $amount }.
item-status-loan-ended = O empréstimo foi encerrado.
item-status-transfer-cancelled = A transferência dele foi cancelada.
item-status-error-unknown = Exemplar inexistente.
item-status-error-stale = Alguém mudou esta situação enquanto isso; confira e tente de novo.
item-status-error-number = Escolha uma situação da lista.
item-status-error-label = Um nome tem de 1 a 80 caracteres.
item-status-error-taken = Outro número desta situação já tem este nome.
status-names-title = Nomes das situações
status-names-hint = Dê nome aos números que a biblioteca usa em cada situação. Um número sem nome aparece com o nome genérico.
status-names-number = Número
status-names-label = Nome
status-names-remove = Tirar o nome
checkin-lost-refunded = A cobrança da reposição foi devolvida: { $amount }.
checkin-processing-refunded = A taxa de processamento foi devolvida: { $amount }.
checkin-lost-fine-restored = A multa interrompida pela perda volta a valer.
checkin-lost-fine-charged = A multa até hoje foi cobrada: { $amount }.

import-postgres-file = Dump textual do PostgreSQL
import-postgres-inventory = Inventariar tabelas PostgreSQL
import-pg-table = Tabela de origem
import-pg-columns = Colunas do COPY
import-pg-rows = Linhas
import-pg-nulls = Campos nulos
import-pg-empty = Campos vazios

import-source-set = Conjunto de fontes
import-source-files = Arquivos da mesma instalação de origem
import-source-stage = Preparar conjunto de fontes
import-source-position = Membro
import-source-hint = Formato detectado (provisório)
import-source-bytes = Bytes
import-source-duplicate = Conteúdo igual ao membro
import-source-verify = Conferir integridade das fontes
import-source-verified = Integridade de todas as fontes conferida.
import-source-koha-backup = Backup completo do Koha
import-source-parent = SHA-256 do contêiner original
import-rel-method = Origem do mapeamento
import-rel-explicit = Receita explícita
import-rel-plan = Receita JSON (v2). Use o SHA-256 de cada fonte no inventário ou null para um papel ausente.
import-rel-from = Primeira linha filha a exibir
import-rel-review = Conferir relações
import-rel-datasets = Conjuntos de origem
import-rel-role = Papel do conjunto
import-rel-absent = Conjunto de origem ausente
import-rel-parents = Pais distintos vinculados
import-rel-max = Máximo de filhos por pai
import-rel-evidence = Receita, digests, decisões por linha e posições em bytes
import-rel-many = Vários para um
import-rel-one = Um para um
import-rel-resolved = Resolvida
import-rel-missing = Componente ausente
import-rel-null = Componente nulo
import-rel-empty = Componente vazio
import-rel-invalid = Componente inválido
import-rel-conflict = Identidade contraditória
import-rel-duplicate = Identidade filha duplicada
import-rel-orphan = Referência órfã
import-rel-ambiguous = Pai ambíguo
import-rel-cardinality = Conflito de cardinalidade
import-rel-page = Linhas de origem desta página (linha @ posição em bytes)
import-rel-child = Filho
import-rel-outcome = Decisão
import-rel-target = Candidatos a pai
import-rel-lineage = Ancestrais

import-inspect = Inspecionar fonte
import-inspect-reader = Leitor estrutural
import-inspect-xml = Relatório MARCXML
import-inspect-measure = Tabela ou medida
import-inspect-records = Descrições bibliográficas
import-inspect-proposals = Propostas de exemplar externo
import-inspect-internal = Exemplares internos (952)
import-inspect-first = Primeiras 50 posições na fonte
import-inspect-offset = Primeira tupla (byte)
import-inspect-columns = Colunas ou largura da tupla
import-inspect-pending = Expressões pendentes
import-inspect-proposed = Exemplar externo proposto
import-inspect-conflict = Identificadores divergentes
import-inspect-duplicate = Código de barras repetido
import-inspect-review = Revisar campos externos
import-inspect-embedded = Exemplares internos presentes
import-inspect-line = Linha
import-inspect-prefix = Prefixo (byte)
import-inspect-xml-start = XML (byte)
import-inspect-suffix = Bloco externo (byte)
import-inspect-end = Fim exclusivo (byte)
import-authority-records = Autoridades MARC21
import-authority-unqualified = Registros sem chave qualificada
import-authority-conflicts = Registros com chave repetida
import-authority-variants = Formas variantes
import-authority-resolved = Relações resolvidas no arquivo
import-authority-pending = Relações pendentes
import-authority-unprojected = Campos com informação sem projeção
import-patron-plan = Mapeamento de leitores (JSON)
import-patron-review = Revisar cadastros de leitores
tool-patron-sheet = Importar leitores de planilha do Koha
patron-sheet-title = Importar leitores de planilha do Koha
patron-sheet-intro = Um CSV cuja primeira linha traz os nomes das colunas de leitores do Koha (cardnumber, surname, firstname, branchcode, categorycode, patron_attributes, guarantor_id…). Faça primeiro a prévia: nada é gravado até você enviar o arquivo de novo com Importar.
patron-sheet-file = Arquivo CSV
patron-sheet-matchpoint = Encontrar leitores por (cardnumber, ou o código de um campo adicional único)
patron-sheet-overwrite = Sobrescrever os leitores encontrados
patron-sheet-overwrite-passwords = Sobrescrever também as senhas do OPAC
patron-sheet-preserve-fields = Substituir só os campos adicionais que o arquivo traz
patron-sheet-preserve = Colunas que o leitor encontrado mantém (separadas por vírgula)
patron-sheet-expiry = Validade
patron-sheet-expiry-kept = Do arquivo; sem ela, da categoria
patron-sheet-expiry-enrolment = Da categoria, contada da inscrição
patron-sheet-expiry-today = Da categoria, contada de hoje
patron-sheet-expiry-existing = Da categoria, contada da validade atual
patron-sheet-defaults = Valores padrão, um COLUNA=VALOR por linha
patron-sheet-do-preview = Prévia
patron-sheet-do-import = Importar
patron-sheet-preview = Prévia: nada foi gravado
patron-sheet-written = Importado
patron-sheet-imported = Leitores novos
patron-sheet-overwritten = Leitores sobrescritos
patron-sheet-already = Já na biblioteca
patron-sheet-invalid = Linhas recusadas
patron-sheet-restrictions = Suspensões incluídas
patron-sheet-lines = Linhas por número
patron-sheet-line = Linha
patron-sheet-why = O que houve
patron-sheet-column = Coluna
patron-sheet-not-kept = Colunas que o Elzevir não guarda (linhas com valor)
patron-sheet-again = Para importar, escolha o arquivo de novo e use Importar.
patron-sheet-unreadable = Não foi possível ler o arquivo: não é um CSV em UTF-8, passa de 8 MiB ou de 10.000 leitores, ou um valor padrão cita uma coluna que não é lida.
import-patron-done = Importação de leitores confirmada
import-patron-create = Cadastros novos
import-patron-unchanged = Cadastros existentes com os mesmos dados
import-patron-confirm = Confirmar cadastros
import-authority-plan = Mapeamento das autoridades (JSON)
import-authority-review = Revisar autoridades
import-authority-done = Autoridades confirmadas
import-authority-create = Novas autoridades
import-authority-unchanged = Autoridades inalteradas
import-authority-confirm = Confirmar autoridades
import-authority-linked = Ocorrências bibliográficas vinculadas

studio-title = Estúdio de relatórios
studio-scope = Consulte as primeiras 1.000 linhas da fonte selecionada em ordem de chave em toda a instituição. A prévia exibe até 100 linhas. Contagens e filtros se aplicam à amostra.
studio-all-methods = Todos os editores
studio-method = Editor
studio-blocks = Blocos
studio-sql = SQL analítico
studio-value = Parâmetro inteiro (:value)
studio-preview = Executar prévia
studio-noscript = Ative o JavaScript para editar os blocos. O relatório inicial pode ser executado neste formulário.
studio-columns = Colunas em ordem de exibição
studio-filter = Expressão de filtro
studio-find-operator = Buscar operador
studio-no-operators = Nenhum operador encontrado.
studio-sockets = Escolha um operador e aplique-o a um encaixe de condição. Também é possível arrastá-lo até o encaixe. E, OU e NÃO envolvem a condição atual.
studio-equal = Igual ao parâmetro
studio-not-equal = Diferente do parâmetro
studio-less = Menor que o parâmetro
studio-less-or-equal = Menor ou igual ao parâmetro
studio-greater-or-equal = Maior ou igual ao parâmetro
studio-greater = Maior que o parâmetro
studio-and = Ambas (E)
studio-or = Qualquer uma (OU)
studio-not = Negar (NÃO)
studio-undo = Desfazer
studio-redo = Refazer
studio-language = Use um SELECT de inventory_v1, inventory_v2, works_v1, instances_v1 ou contributions_v1. Combine campos inteiros, :value, comparações, condições booleanas, CASE, COUNT, SUM, MIN, MAX, AVG, GROUP BY, HAVING e ORDER BY. Use os nomes de campo sem aspas. SQL e blocos têm rascunhos independentes.
studio-dictionary = Dicionário de dados
studio-template-contributions = Contribuições por obra
studio-contribution-grain = Uma linha por contribuição, em ordem de work_id e contribution_position. Um agente pode contribuir mais de uma vez para a mesma obra.
studio-contribution-position = Posição da contribuição na obra
studio-agent-id = ID do agente bibliográfico
studio-role-id = ID da função no vocabulário controlado (NULL se a função não tiver código)
studio-primary-flag = Contribuição principal (1 para sim, 0 para não)
studio-other-contributions = Outras contribuições
studio-primary-contributions = Contribuições principais
studio-primary-chart = Contribuições correspondentes por indicação de principal
studio-template-works = Obras sem exemplares
studio-template-instances = Instâncias sem exemplares
studio-has-items = Tem pelo menos um exemplar (1 para sim, 0 para não), incluindo os baixados.
studio-work-grain = Uma linha por obra, inclusive obras sem instâncias. Se o Hub estiver ausente, seu ID será NULL.
studio-instance-grain = Uma linha por instância, inclusive instâncias sem exemplares. O Hub pertence à obra da instância.
studio-count-entities = Contar todas as linhas correspondentes
studio-matching-entities = Linhas correspondentes:
studio-holdings-chart = Linhas correspondentes por presença de exemplares
studio-without-items = Sem exemplares
studio-with-items = Com exemplares
studio-template-bibliographic = Relações bibliográficas dos exemplares
studio-work = ID da obra
studio-hub = ID do Hub (opcional)
studio-bibliographic-grain = Uma linha por exemplar. Cada instância pertence a uma obra. Se a obra não tiver Hub, o valor de hub_id será NULL.
studio-grain = Uma linha por exemplar, inclusive baixados. Os cinco campos são inteiros obrigatórios e indicam o estado atual.
studio-item = ID do exemplar
studio-instance = ID da instância bibliográfica
studio-home = ID da unidade proprietária
studio-holding = ID da unidade atual
studio-withdrawn = Baixado (0 = não, 1 = sim)
studio-export = Baixar prévia
studio-rerun = Cada download executa novamente o rascunho atual. Inclui até 100 linhas de resultado da amostra atual.
studio-copy-sql = Copiar SQL
studio-sql-copied = SQL copiado.
studio-sql-selected = SQL selecionado. Use o comando Copiar do seu dispositivo.
studio-generated = SQL gerado a partir destes blocos
studio-sampled = Linhas da fonte na amostra
studio-returned = Linhas de resultado exibidas
studio-partial-source = O acervo contém outras linhas fora desta amostra.
studio-partial-result = Há mais linhas de resultado além desta prévia.
studio-invalid-blocks = A definição de blocos é inválida ou excede os limites do editor.
studio-invalid-query = A consulta não foi executada. Confira o dicionário da fonte, o SQL aceito, o parâmetro inteiro e os limites da prévia.
studio-up = Mover para cima
studio-down = Mover para baixo
studio-remove = Remover
studio-apply = Aplicar operador
studio-socket = Condição
studio-field = Campo inteiro
studio-empty = Sem filtro
studio-name = Nome do relatório
studio-save = Salvar como privado
studio-revision = Revisão
studio-new = Novo relatório / Meus relatórios
studio-mine = Meus relatórios
studio-save-refused = Não foi possível salvar. Confira o título, o SQL e os limites da definição. Se outra revisão foi salva, reabra o relatório antes de editar.
studio-to-sql = Substituir rascunho SQL por estes blocos
studio-to-blocks = Substituir rascunho de blocos por este SQL
studio-convert-statement = Para converter este rascunho, use uma única instrução SELECT escrita em ASCII.
studio-convert-limit = O rascunho excede o limite de tamanho do editor de blocos. Encurte o SQL ou simplifique o filtro.
studio-convert-columns = Selecione os campos da fonte pelo nome, sem repetir nenhum campo.
studio-convert-aggregation = Use o editor SQL para funções de agregação e para as cláusulas GROUP BY e HAVING.
studio-convert-source = Use FROM com uma única fonte publicada sem aliases ou junções.
studio-convert-filter = Os filtros em blocos comparam campos usando =, <>, !=, <, <=, > ou >=. Use parênteses para agrupar condições com AND, OR ou NOT.
studio-convert-parameter = Use o parâmetro :value em letras minúsculas à direita de cada comparação.
studio-sql-position = Linha { $line }, coluna { $column }
studio-convert-order = Para converter este rascunho, use ORDER BY com a chave da fonte em ordem crescente. Para contribuições, use work_id, contribution_position.
studio-convert-extra = O rascunho contém uma cláusula ou instrução adicional. Os blocos aceitam uma única consulta que termine em ORDER BY com a chave completa da fonte em ordem crescente.
reports-chart = Gráfico
reports-chart-scope = Maiores grupos do relatório completo, em ordem de contagem. O total é excluído.
reports-chart-omitted = Outros grupos na tabela:
studio-search = Buscar relatórios
studio-recent = Salvos recentemente
studio-sort = Ordenar por
studio-prev = Página anterior
studio-page-size = Relatórios por página
studio-next = Próxima página
studio-no-match = Nenhum relatório salvo corresponde à busca.
studio-withdrawal-chart = Exemplares correspondentes por situação de baixa
studio-retained-items = Não baixados
studio-withdrawn-items = Baixados
studio-count = Contar todos os exemplares correspondentes
studio-matching-items = Exemplares correspondentes:
studio-count-refused = Não foi possível concluir a contagem. Verifique os blocos e tente novamente.
studio-browse = Percorrer acervo completo
studio-browse-hint = Cada página consulta até 1.000 linhas da fonte e exibe até 100 correspondências em ordem de chave. Continue mesmo se uma página não tiver correspondências. Alterações no acervo entre páginas podem afetar o resultado.
studio-browse-end = Fim do acervo.
studio-csv-options = Opções de CSV
studio-csv-semicolon = Usar ponto e vírgula como separador
studio-csv-bom = Incluir marca de ordem de bytes UTF-8 (BOM)
studio-full-export = Baixar todas as correspondências
studio-full-export-hint = Cada download lista as correspondências em ordem de chave e usa o estado do acervo no início da leitura. A preparação é limitada a 60 segundos e 32 MiB.
studio-full-export-refused = A exportação excedeu seus limites ou a definição de blocos é inválida.
studio-edit-revision = Editar a partir desta revisão
studio-edit-source = Editando a partir da revisão
studio-edit-append = Salve para adicionar uma nova revisão a este relatório.
studio-history = Histórico de revisões
studio-open-current = Abrir relatório atual
studio-saved-at = Data de gravação (UTC)
studio-actions = Ações
studio-copy = Fazer uma cópia
studio-copy-source = Cópia de
studio-copy-name = Escolha um novo nome e salve para adicionar o relatório à sua biblioteca.
studio-definition-download = Baixar definição
studio-import-definition = Importar definição
studio-definition-file = Definição de relatório (JSON, até 32 KiB)
studio-templates = Modelos de relatório
studio-template-holding = Exemplares por unidade atual
studio-no-template-branches = Esta instituição ainda não tem unidades cadastradas.
studio-template-owning = Exemplares por unidade de origem
studio-template-withdrawn = Exemplares baixados
studio-open-draft = Abrir como rascunho
studio-import-invalid = Escolha uma definição de relatório válida na versão 1, de até 32 KiB.

opac-results-count = { $count ->
    [one] 1 resultado
   *[other] { $count } resultados
}
opac-availability-available = { $available } de { $items } disponíveis
opac-availability-none = Nenhum exemplar disponível
opac-availability-no-items = Nenhum exemplar
opac-record-contributors = Autores
opac-record-material = Tipo
opac-record-publication = Publicação
opac-record-classification = Classificação
opac-record-subjects = Assuntos
opac-record-identifiers = Identificadores
opac-record-languages = Idiomas
opac-record-summary = Resumo
opac-record-audience = Público
opac-record-genres = Gênero e forma
opac-record-other-titles = Outros títulos
opac-record-contents = Conteúdo
opac-record-notes = Notas
opac-record-items = Exemplares
opac-record-no-items = Este registro não tem exemplares.
opac-record-item-branch = Biblioteca
opac-record-item-location = Estante
opac-record-item-call-number = Número de chamada
opac-record-item-status = Situação
opac-not-found-title = Registro não encontrado
opac-not-found-back = Voltar ao catálogo
item-status-available = Disponível
item-status-not-for-loan = Não circula
item-status-damaged = Danificado
item-status-lost = Perdido
item-status-withdrawn = Retirado
item-status-restricted = Restrito
content-text = Texto
content-notated-music = Música notada
content-audio = Áudio
content-moving-image = Imagem em movimento
content-still-image = Imagem fixa
content-serial = Publicação seriada
content-tactile = Tátil
content-cartography = Cartografia
content-object = Objeto
content-multimedia = Multimídia
content-mixed = Material misto
content-dataset = Conjunto de dados
carrier-print = Impresso
carrier-online = On-line
carrier-disc = Disco
staff-catalog-title = Acervo
staff-catalog-search-label = Buscar no catálogo
staff-catalog-search-placeholder = Título, autor, assunto, ISBN, número de chamada, código de barras
staff-catalog-search-button = Buscar
staff-catalog-next = Mais registros
staff-catalog-empty = Nada para mostrar.
facet-strip-label = Filtrar a listagem
facet-families = { $count ->
    [one] Uma família
   *[other] { $count } famílias
}
facet-remove = Remover este filtro
facet-clear = Limpar filtros
list-label = Listas de obras
list-all = Acervo completo
list-recent = Meus recentes
list-imported-today = Importados hoje
list-empty = Não há registros nesta lista.
saved-list-menu = Listas salvas
saved-list-none = Ainda não há listas salvas.
saved-list-choose = Lista salva
saved-list-new = Nova lista…
saved-list-name = Nome da nova lista
saved-list-add = Adicionar à lista
saved-list-remove = Remover desta lista
saved-list-delete = Excluir lista
saved-list-delete-confirm = Clique novamente para excluir
saved-list-error-name = Dê à lista um nome de até 100 caracteres.
saved-list-error-taken = Já existe outra lista com esse nome.
saved-list-error-full = Uma lista comporta até 5.000 famílias.
saved-list-error-unknown = Esta lista não existe mais.
selection-select = Selecionar esta família
selection-label = Famílias selecionadas
selection-count = Selecionadas:
selection-full = O limite é de 500 famílias.
selection-export-marc21 = Exportar MARC21
selection-export-marcxml = Exportar MARCXML
selection-export-unimarc = Exportar UNIMARC
selection-clear = Limpar seleção
batch-items-open = Alterar exemplares
batch-items-title = Alterar os exemplares das famílias selecionadas
batch-items-hint = Todos os exemplares de todos os registros das famílias selecionadas são alterados de uma vez, ou nenhum deles é alterado.
batch-items-keep = Não alterar
batch-items-none = Nenhuma
batch-items-cancel = Cancelar
batch-items-apply = Aplicar
batch-items-failed = Os exemplares não foram alterados:
facet-branch = Unidade
facet-content = Conteúdo
facet-carrier = Suporte
facet-genre = Gênero
facet-audience = Público
facet-language = Idioma
facet-subject = Assunto
facet-year = Ano
staff-catalog-count = { $count ->
    [one] Um registro encontrado
   *[other] { $count } registros encontrados
}
staff-catalog-more-items = { $count ->
    [one] +1 exemplar — ver todos
   *[other] +{ $count } exemplares — ver todos
}
shelf-signal-available = Disponível
shelf-signal-on-loan = Emprestado
shelf-signal-not-for-loan = Não circula
shelf-signal-out-of-circulation = Extraviado ou danificado
shelf-signal-on-hold = Reservado
shelf-signal-in-transit = Em trânsito
shelf-signal-withdrawn = Descartado
staff-items-total = { $count ->
    [one] 1 exemplar
   *[other] { $count } exemplares
}
staff-items-summary = Exemplares por situação
record-toolbar = Ações do registro
record-collapse = Fechar o registro
record-soon = Em breve
record-ai = Catalogar com IA
record-import = Importar
record-export = Exportar
record-card = Ficha / Referências
record-list = Lista
record-item = Exemplar
record-edit = Editar
record-edit-label = Editar este bloco
staff-compact-other-title = Outro título
staff-compact-form = Forma
staff-compact-audience = Público
staff-compact-coverage = Cobertura
staff-compact-series = Série
staff-compact-imprint = Imprenta
staff-compact-extent = Físico
staff-compact-carrier = Suporte
staff-compact-more-items = { $count ->
    [one] mais 1 exemplar
   *[other] mais { $count } exemplares
}
staff-compact-more-instances = { $count ->
    [one] mais 1 instância
   *[other] mais { $count } instâncias
}
shelf-count-available = { $count ->
    [one] 1 disponível
   *[other] { $count } disponíveis
}
shelf-count-on-loan = { $count ->
    [one] 1 emprestado
   *[other] { $count } emprestados
}
shelf-count-on-hold = { $count ->
    [one] 1 reservado
   *[other] { $count } reservados
}
shelf-count-in-transit = { $count } em trânsito
shelf-count-not-for-loan = { $count ->
    [one] 1 não circula
   *[other] { $count } não circulam
}
shelf-count-out-of-circulation = { $count ->
    [one] 1 extraviado ou danificado
   *[other] { $count } extraviados ou danificados
}
shelf-count-withdrawn = { $count ->
    [one] 1 descartado
   *[other] { $count } descartados
}
staff-cord-work = obra
staff-cord-edition = edição
staff-cord-items = exemplares
staff-column-hub = Hub
staff-catalog-columns = Colunas exibidas
staff-row-shape = { $works ->
    [one] Uma obra
   *[other] { $works } obras
}, { $instances ->
    [one] uma instância
   *[other] { $instances } instâncias
}
staff-catalog-focus-label = Família em foco
staff-export = Exportar
staff-column-authorities = Autoridades
staff-column-work = Obra
staff-column-instance = Instância
staff-column-items = Exemplares
staff-badge-hub = Hub
staff-badge-agent = Agente
staff-badge-subject = Assunto
staff-field-authorized-name = Nome autorizado
authority-reach = Salvar altera { $works ->
    [one] uma Obra
   *[other] { $works } Obras
} e { $instances ->
    [one] um registro
   *[other] { $instances } registros
}.
authority-identifiers = Também identificado em
link-authority = Autoridade
link-authority-label = Vincular uma autoridade existente ou nova à Obra em foco
link-heading = Vincular uma autoridade
link-authority-field = Autoridade e seu papel
link-column-class = Classe
link-column-role = Papel na Obra
link-column-relator = Código de função
link-submit = Vincular
link-role-contribution = colaborador
link-role-subject = assunto
link-role-place = local de publicação
link-instance = Instância do local de publicação
link-error-not-an-agent = Apenas uma pessoa, família, organização ou evento pode ser colaborador.
link-error-not-a-place = Apenas um lugar pode ser local de publicação.
link-error-no-instance = A Obra não tem Instância à qual atribuir um local de publicação.
link-error-already-linked = A Obra já tem esta autoridade vinculada neste papel.
staff-cord-written-by = escrito por
staff-cord-contributor = contribuição
staff-cord-about = sobre
staff-badge-work = Obra
staff-badge-instance = Instância
staff-field-uniform-title = Título uniforme
staff-field-work-title = Título da Obra
staff-field-agents = Agentes
staff-field-classification = Classificação
staff-field-subjects = Assuntos
staff-field-title = Título
staff-field-imprint = Dados de publicação
staff-field-isbn = ISBN
staff-field-material = Material
staff-fields-work = Obra
staff-fields-instance = Instância
staff-fields-items = Exemplares
staff-fields-preferred-title = Título preferido
staff-summary-other-titles = Outros títulos
staff-summary-origin-date = Data de origem
staff-summary-content = Conteúdo
staff-summary-genre = Gênero ou forma
staff-summary-geographic = Cobertura geográfica
staff-summary-temporal = Cobertura temporal
staff-summary-responsibility = Indicação de responsabilidade
staff-summary-provision = Publicação
staff-summary-copyright = Data de copyright
staff-summary-media = Mídia
staff-summary-illustrative = Conteúdo ilustrativo
staff-summary-color = Cor
staff-summary-acquisition = Condições de aquisição
staff-summary-series = Indicação de série
staff-summary-notes = Notas
staff-summary-contents = Sumário
staff-fields-material = Conteúdo
staff-fields-carrier = Suporte
staff-fields-work-classes = Classes da Obra
staff-fields-instance-classes = Classes da Instância
staff-fields-classification = Classificação
staff-fields-languages = Idiomas
staff-fields-contributions = Contribuições
staff-fields-primary = entrada principal
staff-fields-subjects = Assuntos
staff-fields-summary = Resumo
staff-fields-audience = Público-alvo
staff-fields-relations = Obras relacionadas
staff-fields-title = Título
staff-fields-edition = Edição
staff-fields-place = Local de publicação
staff-fields-publisher = Editora
staff-fields-date = Data de publicação
staff-fields-extent = Extensão
staff-fields-series = Indicação de série
staff-fields-opac-hidden = Oculto no OPAC
staff-fields-opac-hidden-yes = Sim
staff-fields-identifiers = Identificadores
staff-fields-note-general = Nota geral
staff-fields-note-contents = Conteúdo
staff-fields-note-local = Nota local
staff-fields-item-status = Situação
staff-fields-barcode = Código de barras
staff-fields-inventory-number = Número de tombo
staff-fields-call-number = Número de chamada
staff-fields-branch = Unidade
staff-fields-location = Localização
staff-fields-collection = Coleção
staff-fields-policy = Política de circulação
staff-fields-copy = Exemplar
staff-fields-acquired = Aquisição
staff-agent-person = pessoa
staff-agent-organization = organização
staff-agent-meeting = evento
staff-agent-family = família
staff-subject-topic = tópico
staff-subject-place = lugar
staff-subject-person = pessoa
staff-subject-organization = organização
staff-subject-meeting = evento
staff-subject-family = família
staff-subject-title = título
staff-subject-genre-form = gênero/forma
staff-subject-temporal = período
staff-identifier-isbn = ISBN
staff-identifier-issn = ISSN
staff-identifier-lccn = LCCN
staff-identifier-ean = EAN
staff-identifier-system-control-number = número de controle
staff-identifier-doi = DOI
staff-identifier-ismn = ISMN
staff-relation-translation-of = tradução de
staff-relation-adaptation-of = adaptação de
staff-relation-part-of = parte de
staff-relation-supplement-to = suplemento de
staff-relation-continuation-of = continuação de
staff-relation-work = Obra { $id }
edit-error-title-empty = O título não pode ficar vazio.
edit-error-heading-empty = O nome autorizado não pode ficar vazio.
edit-error-heading-taken = Outro agente já tem esse nome. Para unir os dois, faça uma mesclagem.
edit-error-subject-taken = Outro assunto do mesmo tipo e tesauro já tem esse cabeçalho. Para unir os dois, faça uma mesclagem.
edit-error-subdivisions = Mantenha o mesmo número de subdivisões do assunto (partes após --). Altere-as no formulário da Obra.
edit-error-language-code = Use códigos de idioma de três letras, como por ou eng.
edit-error-isbn = Este ISBN é inválido. Confira os dígitos.
edit-isbn-converted = Convertido do ISBN-10 { $isbn10 }.
edit-isbn-ten = ISBN-10: { $isbn10 }
edit-error-issn = Este ISSN é inválido. Confira os dígitos.
edit-error-class = Selecione na lista as classes desta entidade.
edit-done = Concluir
history-heading = Histórico
history-empty = Ainda não há alterações registradas.
history-unknown-time = anterior ao histórico
history-system = importação ou linha de comando
history-created = Criado
history-imported = Importado de um arquivo
history-edited = Alterado: { $parts }
history-edited-whole = Descrição substituída
history-items = { $count ->
    [one] Um Exemplar salvo
   *[other] { $count } Exemplares salvos
}
history-batch-items = Exemplares alterados em lote
history-item-moved = Exemplar movido para outro registro
history-other = Outra alteração
edit-done-hint = Ctrl+Enter
edit-saved = Salvo
edit-add-row = Acrescentar
edit-remove-row = Remover
edit-discard-question = Descartar suas alterações?
edit-discard = Descartar
edit-keep = Continuar editando
edit-stale = Outra pessoa alterou este registro. Recarregue a página para ver as alterações antes de editar.
edit-failed = Não foi possível salvar a alteração. Tente novamente.
edit-field-notes = Notas
edit-column-name = Nome
edit-column-kind = Tipo
edit-column-role = Papel
edit-column-number = Número
edit-column-scheme = Esquema
edit-column-heading = Cabeçalho
edit-column-thesaurus = Tesauro
edit-column-value = Valor
edit-column-qualifier = Qualificador
edit-column-text = Texto
edit-column-language = Idioma
edit-column-concept = Termo
edit-column-class = Classe
edit-column-label = Nome
edit-column-iri = IRI
edit-column-details = Declarações próprias, uma por linha (propriedade: valor)
edit-column-work = Número da Obra
edit-column-kept = Valor armazenado
edit-section-title = Título
edit-section-content = Conteúdo
edit-section-contributions = Contribuições
edit-section-subjects = Assuntos
edit-section-classification = Classificação
edit-section-responsibility = Responsabilidade
edit-section-edition = Edição
edit-section-provision = Publicação, produção e distribuição
edit-section-physical-description = Descrição física
edit-section-media-and-carrier = Mídia e suporte
edit-section-identifiers = Identificadores
edit-section-series = Série
edit-section-electronic-locator = Localização eletrônica
edit-section-location = Localização
edit-section-relations = Relações
edit-section-notes = Notas
edit-section-admin-metadata = Metadados administrativos
edit-error-relation-itself = Uma Obra não pode se relacionar consigo mesma.
edit-error-statement = Não foi possível armazenar estes valores. Confira cada linha.
edit-new-entity = novo
edit-inherited = do registro anterior
items-error-required = Esta coluna não pode ficar vazia.
items-grid-title = Exemplares
items-edit = Editar exemplares
items-add-count = Linhas
items-add-inventory = Primeiro número de tombo
items-add-step = Incremento
items-add-rows = Adicionar linhas
items-save = Salvar
items-describe = Descrição completa do exemplar
items-close = Fechar
items-refused = Algumas células foram recusadas. Veja as células marcadas.
items-column-status = Situação
items-column-barcode = Código de barras
items-column-inventory = Número de tombo
items-column-call-number = Número de chamada
items-suggested-call-number = Número de chamada sugerido:
items-suggested-entry = entrada da tabela
items-column-home-branch = Unidade
items-column-holding-branch = Unidade atual
items-column-location = Localização
items-column-collection = Coleção
items-column-policy = Política de circulação
items-column-copy = Exemplar
items-column-price = Preço
items-keys-hint = As setas movem o foco, Enter edita e desce, F2 edita, Ctrl+D copia a célula acima e Esc cancela. Ler um código de barras na última linha adiciona uma linha.
items-error-price = Digite o preço como 12,50 ou 12.50.
items-error-branch = Nenhuma unidade tem esse ID.
items-error-not-in-branch = Essa localização ou coleção não existe na unidade de origem.
items-error-policy = Nenhuma política de circulação tem esse ID.
items-error-barcode-taken = Outro exemplar já tem esse código de barras.
items-error-unknown-item = Este exemplar não pertence a esta edição.
new-family = Nova família
new-family-hint = N
new-instance = Instância
new-instance-label = Nova Instância desta Obra
new-family-heading = Nova família
new-instance-heading = Nova Instância
new-work = Obra
new-work-label = Nova Obra ao lado da Obra em foco
new-work-heading = Nova Obra
new-work-relation = Como a nova Obra se relaciona com
new-work-expression = Outra expressão da mesma obra
new-work-expression-hint = Texto revisto ou outra versão. As duas Obras ficam num Hub, criado agora se ainda não existir.
new-work-translation = Tradução
new-work-translation-hint = Outra expressão no mesmo Hub, que também aponta esta Obra como original.
new-work-derivative = Adaptação
new-work-derivative-hint = Outra obra baseada nesta. Sem Hub: a nova Obra é uma família própria.
new-work-part-of = Parte desta Obra
new-work-part-of-hint = Outra obra contida nesta. Sem Hub.
new-work-supplement = Suplemento
new-work-supplement-hint = Outra obra que complementa esta. Sem Hub.
new-work-continues = Continuação
new-work-continues-hint = Outra obra que continua esta. Sem Hub.
new-work-relation-unknown = Escolha como a nova Obra se relaciona com esta.
new-work-inherited = da Obra de origem
new-instance-copy = Como esta
new-instance-copy-label = Nova Instância como esta, sem seus identificadores e Exemplares
new-instance-copy-heading = Nova Instância como esta
new-work-part = Obra
new-instance-part = Instância
new-create = Criar
new-cancel = Cancelar
registries-title = Unidades e políticas
registries-intro = As unidades, suas localizações e coleções, e as políticas de circulação são listas próprias da biblioteca. Os exemplares fazem referência a elas. Um nome pode mudar a qualquer momento.
registries-branches = Unidades
registries-sublocations = Localizações
registries-collections = Coleções
registries-policies = Políticas de circulação
registries-policies-hint = Prazos de empréstimo, renovações e multas fazem parte da circulação.
registries-new-branch = Nova unidade
registries-address = Endereço
registries-phone = Telefone
registries-email = E-mail
registries-url = Página web
registries-error-name = Informe um nome de até 256 caracteres. Os campos de contato aceitam até 512 caracteres.
registries-error-taken = Outra linha desta lista já tem esse nome.
registries-error-in-use = Este cadastro está em uso. Mova primeiro o que faz referência a ele.
registries-error-unknown = Essa linha não existe mais.
import-mixed-review = Revisar dependências da fonte
import-mixed-plan = Mapeamento COPY misto (JSON)
import-mixed-catalog = Catálogo
import-movement-plan = Mapeamento da circulação (JSON)
import-movement-review = Revisar empréstimos e devoluções
import-movement-confirm = Confirmar empréstimos e devoluções
import-movement-done = Importação da circulação concluída
import-movement-open = Empréstimos ativos a incluir
import-movement-identified = Devoluções com identificação do leitor
import-movement-anonymous = Devoluções com histórico anônimo
import-movement-existing = Movimentações já importadas
import-mixed-descriptions = Descrições
import-mixed-items = Exemplares
import-mixed-patrons = Leitores
import-mixed-authorities = Autoridades
import-mixed-contributions = Contribuições
import-mixed-movements = Transações de circulação
import-mixed-role = Conjunto de dados
import-mixed-ready = Chaves resolvidas na fonte
import-mixed-outside = Linhas da fonte fora da seleção
import-mixed-open = Empréstimos ativos com chaves resolvidas
import-mixed-returned = Empréstimos devolvidos com chaves resolvidas
import-selected-help = Selecione ao menos uma classe. Informe o mapeamento de leitores ou de autoridades para incluí-los, ou escolha uma fonte bibliográfica.
import-combined-review = Revisar registros selecionados
import-combined-confirm = Confirmar registros selecionados
import-combined-done = Registros selecionados importados
import-joint-copy = Tabela COPY do PostgreSQL e coluna MARCXML opcionais (JSON)
import-joint-member = Fonte bibliográfica opcional
import-joint-create = Registros bibliográficos a criar
import-joint-existing = Registros importados anteriormente
import-joint-items = Exemplares a criar
import-joint-pending = Cabeçalhos bibliográficos com identificadores pendentes
tool-staff-profiles = Perfis da equipe
staff-profiles-title = Perfis da equipe
staff-profiles-hint = Um perfil é um conjunto de permissões com nome. Editar um perfil muda na hora todas as contas que o seguem.
staff-profiles-name = Nome
staff-profiles-permissions = Permissões
staff-profiles-new = Novo perfil
staff-profiles-create = Criar perfil
staff-profiles-accounts = Contas da equipe
staff-profiles-login = Login
staff-profiles-profile = Perfil
staff-profiles-own = Permissões próprias
staff-profiles-give = Dar perfil
staff-profiles-followers = Contas que o seguem: { $count }
staff-profiles-none = Nenhuma
staff-profiles-saved = Perfil salvo.
staff-profiles-removed = Perfil removido.
staff-profiles-given = Perfil atribuído.
staff-profiles-invalid-name = O nome de um perfil tem de 1 a 80 caracteres.
staff-profile-name-taken = Já existe um perfil chamado “{ $name }”.
staff-profile-too-many = A biblioteca já tem 100 perfis.
staff-profile-in-use = Contas ainda seguem este perfil: { $count }. Dê outro perfil a elas antes.
staff-profile-gone = Esse perfil ou essa conta não existe mais.
staff-profile-last-administrator = Nenhuma conta ficaria com a permissão de perfis e contas da equipe e acesso à interface da equipe.
staff-permission-staff_interface = Interface da equipe
staff-permission-administration = Administração
staff-permission-cataloguing = Catalogação
staff-permission-circulation = Circulação
staff-permission-patrons = Leitores
staff-permission-report_studio = Estúdio de relatórios
staff-permission-report_sql = SQL nos relatórios
staff-permission-report_export = Exportar relatórios
staff-permission-holds = Reservas para leitores
staff-permission-fines = Multas e pagamentos
staff-permission-staff_accounts = Perfis e contas da equipe
staff-login-disabled = Esta conta está desativada. Fale com quem cuida das contas da equipe.
staff-account-password = Senha
staff-account-set-password = Trocar senha
staff-account-state = Situação
staff-account-active = Ativa
staff-account-inactive = Desativada
staff-account-disable = Desativar
staff-account-enable = Ativar
staff-account-new = Nova conta da equipe
staff-account-create = Criar conta
staff-account-opened = Conta criada.
staff-account-password-set = Senha trocada. As sessões abertas da conta foram encerradas.
staff-account-disabled = Conta desativada. As sessões abertas dela foram encerradas.
staff-account-enabled = Conta ativada.
staff-account-invalid-login = Um login tem de 1 a 64 letras, algarismos, pontos, sublinhados ou hífens, sem espaços nem acentos.
staff-account-invalid-password = Uma senha tem pelo menos 8 caracteres.
staff-account-login-taken = Outra conta já usa o login “{ $name }”.

## Fiadores
guarantors-title = Fiadores
guarantors-hint = O fiador responde por este leitor. Digite a carteirinha de cada fiador que é leitor; um fiador de fora da biblioteca vai pelo nome.
guarantors-patrons = Fiadores que são leitores
guarantors-outside = Fiador de fora da biblioteca
guarantors-change = Alterar fiadores
guarantor-relationship = Parentesco
guarantor-outside-name = Nome do fiador de fora da biblioteca
guarantor-of = Fiador
guarantee-of = Responde por
guarantor-outside = (não é leitor)
guarantor-missing = A categoria deste leitor exige fiador, e ele não tem nenhum.
guarantee-rule = Fiadores
guarantee-rule-never = Nenhum
guarantee-rule-allowed = Permitido
guarantee-rule-required = Obrigatório
guarantee-may-guarantee = Podem ser fiadores
guarantee-limit-guarantees = Limite de dívida dos dependentes
guarantee-limit-family = Limite de dívida da família
guarantor-view-title = O que os fiadores veem
guarantor-view-staff-hint = Os fiadores que são leitores veem isto na própria conta do OPAC.
guarantor-view-checkouts = Empréstimos atuais
guarantor-view-fines = Multas e taxas
guarantor-view-own-hint = Seus fiadores que são leitores podem ver isto na conta deles.
guarantor-view-checkouts-own = Deixar meus fiadores verem meus empréstimos atuais
guarantor-view-fines-own = Deixar meus fiadores verem minhas multas e taxas
guarantor-view-saved = Sua escolha foi salva.
opac-relative-title = Dependente: { $name }
opac-relative-owes = Deve { $amount }.
opac-relative-loans-none = Nenhum empréstimo.
relationships-title = Parentescos dos fiadores
relationships-hint = Um por linha, como mãe, pai ou responsável legal. Sem nenhum, o fiador fica sem parentesco.
guarantor-error-not-allowed = A categoria deste leitor não tem fiadores.
guarantor-error-required = A categoria deste leitor exige fiador: mantenha pelo menos um.
guarantor-error-itself = O leitor não pode ser fiador de si mesmo.
guarantor-error-unknown = Nenhum leitor tem essa carteirinha.
guarantor-error-repeated = Um fiador aparece duas vezes, ou há mais de um fiador de fora da biblioteca.
guarantor-error-is-guarantee = Esse leitor tem fiadores próprios, então não pode ser fiador.
guarantor-error-is-minor = A categoria desse leitor não pode ser fiadora.
guarantor-error-patron-is-guarantor = Este leitor é fiador de alguém, então não pode ter fiadores.
guarantor-error-relationship = Escolha um parentesco da lista da biblioteca, com até 100 caracteres cada, sem repetir.
guarantor-error-invalid = No máximo 5 fiadores, e o nome do fiador de fora da biblioteca com 1 a 256 caracteres.

## Mover um exemplar para outro registro
move-item-label = Mover este exemplar para outro registro
move-item-title = Mover exemplar
move-from = De
move-to = Para
move-to-none = Busque abaixo para onde ele vai, ou solte o exemplar sobre um registro.
move-destination = Busque o registro por título, autor, ISBN ou código de barras
move-find = Buscar
move-not-found = Nada encontrado. Tente outras palavras do título ou do autor.
move-already-there = O exemplar já pertence a este registro.
move-holds = { $count ->
    [0] Nenhuma reserva cita este exemplar.
    [one] 1 reserva cita este exemplar e vai junto com ele.
   *[other] { $count } reservas citam este exemplar e vão junto com ele.
}
move-record = registro { $id }
move-confirm = Mover
move-cancel = Cancelar
move-stale = Outra pessoa alterou este exemplar. Recarregue a página e tente de novo.
move-failed = Não foi possível mover o exemplar. Tente de novo.

## Mover uma instância para outra obra (docs/specs/catalog/moving.md, §4 e §5)
move-instance-label = Mover esta instância para outra obra
move-instance-button = Mover para…
move-instance-title = Mover instância
move-work-none = Busque abaixo para onde ela vai, ou solte a instância sobre uma obra.
move-work-destination = Busque a obra por título, autor, ISBN ou código de barras
move-work-not-found = Nada encontrado. Tente outras palavras do título ou do autor.
move-instance-already-there = A instância já pertence a esta obra.
move-work-number = obra { $id }
move-instance-items = { $count ->
    [0] Ela não tem exemplares.
    [one] Seu exemplar vai junto com ela.
   *[other] Seus { $count } exemplares vão junto com ela.
}
move-emptied-question = Deseja remover a obra?
move-emptied-why = Esta é a última instância da obra. Remover apaga a obra, nunca suas autoridades.
move-emptied-yes = Sim
move-emptied-no = Não, manter a obra sem instâncias
move-work-related = Outra obra se relaciona com esta, então ela fica.
move-instance-stale = Outra pessoa alterou esta instância. Recarregue a página e tente de novo.
move-instance-failed = Não foi possível mover a instância. Tente de novo.
history-instance-moved = Instância movida para outra obra
staff-work-empty = Nenhuma instância ainda. Solte uma instância aqui ou adicione uma.
move-placeholder = Título ou autor
move-choices = Encontrados
move-choose = Escolha um dos encontrados abaixo.

## Desvincular uma autoridade de obras (docs/specs/catalog/authorities.md, itens 17 a 27)
unlink-button = Desvincular…
unlink-label = Desvincular esta autoridade de obras desta família
unlink-title = Desvincular autoridade
unlink-works = Desvincular de quais obras?
unlink-none = Nenhuma obra desta família cita mais esta autoridade. Recarregue a página.
unlink-as-subject = assunto
unlink-as-contributor = contribuidor
unlink-main-entry = entrada principal
unlink-records = { $count ->
    [one] 1 registro
   *[other] { $count } registros
}
unlink-main-warning = A obra fica sem entrada principal: o título passa a ser a entrada principal no MARC, e os números de chamada já gravados nos exemplares não mudam. Uma nova entrada principal se escolhe no formulário da obra.
unlink-stays = A autoridade continua no catálogo e nas outras obras que a citam.
unlink-confirm = Desvincular
unlink-stale = Outra pessoa alterou uma destas obras. Recarregue a página e tente de novo.
unlink-failed = Não foi possível desvincular a autoridade. Tente de novo.
unlink-error-not-linked = Uma obra não cita mais esta autoridade. Recarregue a página.
unlink-error-nothing = Escolha uma obra.

## Hub que vira série (docs/specs/catalog/series.md)
series-warning = Títulos diferentes no mesmo idioma: podem ser volumes de uma série.
series-button = É uma série…
series-button-label = Transformar este Hub em uma série cujos volumes são as suas obras
series-title = Transformar em série
series-explain = Cada obra sai do Hub e vira um volume da série, com o próprio título. O Hub é apagado; obras, instâncias, exemplares e autoridades continuam.
series-field-title = Título da série
series-volumes = Volumes
series-field-number = Número na série
series-confirm = Transformar em série
series-stale = O Hub ou uma de suas obras mudou desde que esta janela abriu. Feche e abra de novo.
series-failed = Não foi possível salvar a série. Tente de novo.
series-error-title = Digite o título da série.
series-error-title-long = O título da série é longo demais (no máximo 2.000 caracteres).
series-error-number = Um número na série é longo demais (no máximo 64 caracteres).

## Possíveis duplicatas ao criar (docs/specs/catalog/record-creation.md, itens 29 a 36)
duplicates-title = Isto talvez já esteja no catálogo
duplicates-why-isbn = mesmo ISBN
duplicates-why-title = mesmo título e autor
duplicates-open = Abrir
duplicates-use-work = Adicionar como instância desta obra
duplicates-hint = Abra um registro para comparar, ou crie este mesmo assim.
duplicates-create-anyway = Criar mesmo assim
isbn-existing = Já está no catálogo:
authority-local = local
authority-works = { $count ->
    [one] em 1 obra
   *[other] em { $count } obras
}
authority-create = Criar “{ $name }” como { $kind }
