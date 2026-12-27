# Text of the phone app. The web interface has its own translations.
app-title = Elzevir no celular
ready = Pronto.

tab-connection = Conexão
tab-web = Biblioteca
tab-cover = Capa
tab-inventory = Inventário

connection-title = Conexão com o servidor
connection-address = Endereço do servidor
connection-key = Chave de acesso
connection-key-note = A chave não fica guardada no celular. Digite de novo quando abrir o app.
connection-branch = Número da unidade (opcional)
connection-save = Salvar e testar
connection-plain = Este endereço não tem criptografia (http). Use só na rede da própria biblioteca.
connection-testing = Testando a conexão…
connection-done = Conectado em { $ms } ms.
connection-partial = Conectado em { $ms } ms. Este servidor ainda não oferece ao app: { $missing }.
feature-lookup = achar o exemplar pelo código de barras
feature-cover = enviar a capa
feature-inventory = enviar o inventário

web-title = Abrir o Elzevir
web-note = Para voltar, toque no botão no pé da página.
web-catalog = Abrir o catálogo público
web-staff = Abrir a área da equipe
web-opening = Abrindo…
web-back = ← Voltar ao app

cover-title = Capa pelo código de barras
cover-code = Código de barras do exemplar
cover-find = Buscar o exemplar
cover-finding = Buscando o exemplar…
cover-found = Encontrado: { $title }
cover-item = Código de barras { $barcode } · { $status }
cover-photo = Fotografar a capa
cover-preview = Capa a enviar
cover-send = Enviar a capa
cover-sending = Enviando a capa…
cover-sent = Capa enviada.
cover-photo-failed = Não foi possível ler a foto. Tire outra.

inventory-title = Inventário em lote
inventory-shelf = Estante (opcional)
inventory-code = Código de barras do exemplar
inventory-add = Pôr na lista
inventory-send = Enviar a lista ({ $count })
inventory-sending = Enviando a lista. Você pode continuar lendo.
inventory-sent = Lista enviada: { $accepted } registrados, { $duplicates } que o servidor já tinha.
inventory-added = { $barcode } na lista. Total: { $count }.
inventory-repeated = { $barcode } já está na lista.
inventory-removed = { $barcode } saiu da lista.
inventory-remove = Retirar
inventory-remove-one = Retirar { $barcode } da lista
inventory-empty = Nenhuma leitura esperando.

camera-read = Ler com a câmera
camera-stop = Parar a câmera
camera-aim = Aponte a câmera para o código de barras.
camera-failed = Não foi possível abrir a câmera. Feche outros apps que a usam e tente de novo.
camera-denied = A câmera não está liberada. Libere para este app nos ajustes do celular.

error-invalid-address = O endereço do servidor não é válido. Ele é parecido com http://192.168.0.10:7398.
error-unreachable = O servidor não respondeu. Confira o endereço e o Wi-Fi.
error-too-slow = O servidor demorou demais para responder. Tente de novo.
error-not-elzevir = Não há um servidor do Elzevir neste endereço.
error-not-offered = Este servidor do Elzevir ainda não oferece isso ao app.
error-not-found = Nada foi encontrado com este código.
error-access-refused = O servidor recusou a chave de acesso. Confira em Conexão.
error-server = O servidor respondeu com o erro { $status }.
error-unexpected-answer = O servidor deu uma resposta que o app não entende.
error-empty-barcode = Digite ou leia um código de barras.
error-unreadable-image = Não foi possível abrir a foto. Tire outra.
error-image-too-large = A foto é grande demais. Tire com uma resolução menor.
error-queue-damaged = A lista do inventário estragou e não pôde ser lida. O arquivo foi guardado como { $file }, e uma lista nova começou.
error-storage = O celular não conseguiu gravar o arquivo: { $reason }
error-already-sending = A lista já está sendo enviada.
error-unconfirmed = O servidor confirmou { $confirmed } de { $sent } leituras.
error-other = Algo falhou: { $reason }
error-kept = { $reason } A lista continua no celular.
