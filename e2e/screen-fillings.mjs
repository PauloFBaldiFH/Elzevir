// SPDX-License-Identifier: GPL-3.0-or-later
// What a person would write in the forms that ask for more than any text: a card that exists, a
// barcode that is free, a file that can be read (docs/specs/interface/screen-conformance.md,
// item 13a). Used by `screen-conformance.mjs`, with the fictional library of `screen-library.sql`.

/** A file chosen in a field. */
const file = (name, text, type = "text/plain") => ({ file: name, text, type });

/** The smallest picture. */
const picture = { file: "picture.png", type: "image/png", base64: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==" };

/** A report in blocks, as the editor writes it. */
const REPORT = '{"version":2,"entity":"instance","show":{"rows":{"columns":[{"field":"title"}]}}}';

/**
 * By route, the fields of its form. A form is filled this way when it has them all: these, then
 * the ones it requires, and nothing else. `true` ticks a box, and picks the option of that
 * value when written `field=value`; `press` is the button; `then` is the form of the page that
 * answers, as after a preview.
 */
export const FILLINGS = {
  "/equipe/circulacao/devolucao": { barcode: "000001" },
  "/equipe/circulacao/registro-minimo": { codigo: "NEW-0001", titulo: "Fictional book at the desk" },
  "/equipe/circulacao/renovacao": { barcode: "000142" },
  "/equipe/circulacao/aguardando": { codigo: "000141" },
  "/equipe/circulacao/cursos/devolver": { codigo: "000131" },
  "/equipe/circulacao/cursos/ofertas/{offering}": { codigo: "000132", localizacao: "1" },
  "/equipe/circulacao/cursos/registro/{instance}": { periodo: "2" },
  "/equipe/circulacao/filas/{instance}": { "reserva=302:2": true, posicao: "1", motivo: "Fictional reason" },
  "/equipe/circulacao/emprestimo-entre-bibliotecas/nova": { cartao: "900303", titulo: "Fictional title" },
  "/equipe/acervo/autoridades/nova": { classe: "person", nome: "Fictional, New" },
  "/equipe/leitores/novo": { cardnumber: "NEW-CARD-1", surname: "Fictional newcomer" },
  "/equipe/leitores/{id}/fiadores": { "card.0": "900305" },
  "/equipe/leitores/{id}/conta/debito": { amount: "1.50", reason: "Fictional charge" },
  "/equipe/leitores/{id}/conta/credito": { amount: "1.50", reason: "Fictional credit" },
  "/equipe/leitores/quitacoes/turma": { cards: "900371", "kind=on_date": true, then: {} },
  "/equipe/leitores/quitacoes/turma/{id}": { cards: "900372", "kind=on_date": true, then: {} },
  "/equipe/leitores/planilha": { file: file("patrons.csv", "cardnumber,surname,branchcode,categorycode\nNEW-CARD-2,Fictional,Central,Reader of the library\n", "text/csv"), press: "confirm=1" },
  "/equipe/leitores/lotes/novo": { "way=cards": true, cards: "900306", "what=expires": true, expires: "2098-12-31", then: {} },
  "/equipe/circulacao/transferencias": { barcode: "000133" },
  "/equipe/admin/grupos-de-unidades": { nome: "Fictional group of branches", "unidade=2": true },
  "/equipe/periodicos/receber": { codigo: "9772049363002", then: {} },
  "/equipe/periodicos/assinaturas/lotes/nova": { "mudar=fornecedor": true, fornecedor: "2", "assinatura=20:1": true, then: {} },
  "/equipe/periodicos/assinaturas/{id}/editar": { call_number: "F 1", press: "intent=save" },
  "/equipe/periodicos/assinaturas/{id}/renovar": { press: "intent=renew" },
  "/equipe/periodicos/padroes/nova": { name: "Fictional numbering", press: "=" },
  "/equipe/periodicos/padroes/{id}": { name: "Fictional numbering again", press: "=" },
  "/equipe/aquisicao/doacoes/nova": { branch: "1" },
  "/equipe/aquisicao/doadores/novo": { name: "Fictional giver" },
  "/equipe/aquisicao/fornecedores/novo": { name: "Fictional seller" },
  "/equipe/aquisicao/fornecedores/{id}/grupos/novo": { name: "Fictional basket group", "cestas=2": true },
  "/equipe/acervo-online/acordos/{agreement}/documentos": { file: file("licence.txt", "Fictional document") },
  "/equipe/aquisicao/cestas/{id}/documentos": { file: file("order.txt", "Fictional document") },
  "/equipe/aquisicao/notas-fiscais/{id}/documentos": { file: file("invoice.txt", "Fictional document") },
  "/equipe/aquisicao/modelos-de-planilha/novo": { name: "Fictional columns" },
  "/equipe/aquisicao/linhas/{id}": { fund: "2", note: "Fictional note" },
  "/equipe/aquisicao/notas-fiscais/{id}/receber/{line}": { exemplares: "1", preco: "1.00", item_branch: "1", item_policy: "1" },
  "/equipe/aquisicao/sugestoes/nova": { title: "Fictional wish" },
  "/equipe/admin/regras": { "v.issuelength": "15" },
  "/equipe/admin/qualidade": { "regra=obra:content": true, press: "acao=salvar" },
  "/equipe/admin/modelos-de-cadastro": { nome: "Fictional template", press: "acao=novo" },
  "/equipe/admin/modelos-de-cadastro/listas": { nome: "Fictional list", valores: "Fictional value" },
  "/equipe/admin/modelos-de-cadastro/listas/{id}": { nome: "Fictional list again", press: "acao=salvar" },
  "/equipe/admin/modelos-de-cadastro/{id}": { nome: "Fictional template again", press: "acao=salvar" },
  "/equipe/leitores/modelo": { secao: "Fictional section", press: "acao=salvar" },
  "/equipe/admin/perfil-da-biblioteca": { arquivo: file("profile.json", '{"elzevir_profile": 1, "choices": {}, "rules": {"renewalsallowed": "7"}}', "application/json"), then: { reason: "Fictional reason", "marcar=renewalsallowed": true } },
  "/equipe/admin/autoatendimento/novo": { nome: "Fictional terminal at the door" },
  "/equipe/admin/artigos/novo": { nome: "Fictional pencil" },
  "/equipe/admin/artigos/{article}": { nome: "Fictional bag again", press: "acao=salvar" },
  "/equipe/circulacao/vendas": { quantos: "1", press: "acao=vender" },
  "/equipe/circulacao/vendas/{sale}": { "linha=900": true, valor: "1.00", motivo: "Fictional reason" },
  "/equipe/admin/rodizios/novo": { nome: "Fictional second rotation" },
  "/equipe/admin/rodizios/{rotation}": { nome: "Fictional rotation again", press: "acao=salvar" },
  "/equipe/circulacao/rodizio": { "exemplar=129": true },
  "/equipe/circulacao/copias/nova": { titulo: "Fictional chapter" },
  "/equipe/circulacao/copias/{request}/alterar": { titulo: "Fictional article again" },
  "/equipe/admin/estacoes/nova": { nome: "Fictional station at the door" },
  "/equipe/admin/estacoes/{id}": { nome: "Fictional station again", press: "acao=salvar" },
  "/equipe/admin/autoatendimento/importar": { texto: '<login id="writer-4" password="Fictional-2030-word" institution="Central" />', then: { "incluir-0=sim": true, "filial-0": "1", press: "acao=incluir" } },
  "/equipe/admin/autoatendimento/separacao/nova": { caixa: "9", politica: "1" },
  "/equipe/admin/servidores/novo": { nome: "Fictional server", host: "127.0.0.1", bases: "fictional", porta: "210" },
  "/equipe/admin/login-da-instituicao/novo": { nome: "Fictional login", endereco: "https://login.example.org", cliente: "library" },
  "/equipe/navegacao": {},
  "/equipe/admin/servidores/importar": { arquivo: file("servers.json", '{"servers": [{"name": "Fictional list", "kind": "z3950", "host": "127.0.0.1", "database": "books"}]}', "application/json"), then: {} },
  "/equipe/aquisicao/orcamentos/{id}": { code: "F-NEW", name: "Fictional part", allocated: "0.01" },
  "/equipe/relatorios/estudio": { file: file("report.json", `{"version":1,"name":"Fictional report of a file","definition":{"blocks":${REPORT}}}`, "application/json"), then: {} },
  "/equipe/etiquetas/imagens/nova": { name: "Fictional picture", file: picture, press: "action=save" },
  "/equipe/acervo/instancia/{id}/capas": { image: picture },
  "/equipe/circulacao/offline": { biblioteca: "1", arquivo: file("desk.csv", "Date and time,Operation,Card number,Barcode or amount\n2026-12-20 09:30,Return,,000136\n", "text/csv"), then: {} },
  "/equipe/acervo/exemplares/lote": { "kind=barcodes": true, list: "000135", then: { call_number: "F 135" } },
  "/equipe/relatorios/estudio/sql": { name: "Fictional question", press: "format=save" },
  "/equipe/relatorios/estudio/{id}/historico": { login: "writer-1" },
  "/equipe/etiquetas/desenhos/{id}": { description: "Fictional" },
  "/equipe/acervo/importar": { format: "auto", file: file("records.xml", '<collection xmlns="http://www.loc.gov/MARC21/slim"><record><leader>00000nam a2200000 a 4500</leader><controlfield tag="001">f1</controlfield><datafield tag="245" ind1="0" ind2="0"><subfield code="a">Fictional import</subfield></datafield></record></collection>', "application/xml") },
  "/equipe/acervo/importar/repositorios/novo": { nome: "Fictional journals", endereco: "https://journals.invalid/oai", formato: "oai_dc" },
  "/equipe/repositorio/recebidos/{work}": { palavras: "Correct the year", press: "acao=corrigir" },
  "/equipe/circulacao/emprestimo-entre-bibliotecas/{request}/pedir-por-email": { "parceira=1": true },
  "/equipe/aquisicao/modelos-de-planilha/{id}": { "position-line": "1" },
  "/equipe/admin/autoatendimento/separacao/{id}": { caixa: "8", politica: "1" },
  "/equipe/admin/lixeira": { "guarda=dias": true, dias: "90" },
  "/equipe/importar/autoridades": { origin: "Fictional source", file: file("authorities.csv", "heading\nFictional\n", "text/csv") },
  "/equipe/importar/leitores": { origin: "Another fictional source", file: file("patrons.csv", "card,name\nF-2,Fictional Person\n", "text/csv") },
};
