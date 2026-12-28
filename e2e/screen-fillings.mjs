// SPDX-License-Identifier: GPL-3.0-or-later
// What a person would write in the forms that ask for more than any text: a card that exists, a
// barcode that is free, a file that can be read (docs/specs/interface/screen-conformance.md,
// item 13a). Used by `screen-conformance.mjs`, with the fictional library of `screen-library.sql`.

/** A file chosen in a field. */
const file = (name, text, type = "text/plain") => ({ file: name, text, type });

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
  "/equipe/periodicos/padroes/nova": { name: "Fictional numbering", press: "intent=save" },
  "/equipe/periodicos/padroes/{id}": { name: "Fictional numbering again", press: "intent=save" },
  "/equipe/aquisicao/doacoes/nova": { branch: "1" },
  "/equipe/aquisicao/doadores/novo": { name: "Fictional giver" },
  "/equipe/aquisicao/fornecedores/novo": { name: "Fictional seller" },
  "/equipe/aquisicao/fornecedores/{id}/grupos/novo": { name: "Fictional basket group", "cestas=2": true },
  "/equipe/aquisicao/cestas/{id}/documentos": { file: file("order.txt", "Fictional document") },
  "/equipe/aquisicao/notas-fiscais/{id}/documentos": { file: file("invoice.txt", "Fictional document") },
  "/equipe/aquisicao/modelos-de-planilha/novo": { name: "Fictional columns" },
  "/equipe/aquisicao/linhas/{id}": { fund: "2", note: "Fictional note", then: {} },
  "/equipe/aquisicao/notas-fiscais/{id}/receber/{line}": { exemplares: "1", item_branch: "1", item_policy: "1" },
  "/equipe/aquisicao/sugestoes/nova": { title: "Fictional wish" },
  "/equipe/admin/regras": { "v.issuelength": "15" },
  "/equipe/admin/qualidade": { "regra=obra:content": true, press: "acao=salvar" },
  "/equipe/admin/perfil-da-biblioteca": { arquivo: file("profile.json", '{"elzevir_profile": 1, "choices": {}, "rules": {"renewalsallowed": "7"}}', "application/json"), then: { reason: "Fictional reason", "marcar=renewalsallowed": true } },
  "/equipe/admin/autoatendimento/novo": { nome: "Fictional terminal at the door" },
  "/equipe/admin/autoatendimento/importar": { texto: '<login id="fictional" password="Fictional-2030-word" />', then: {} },
  "/equipe/admin/autoatendimento/separacao/nova": { caixa: "9", politica: "1" },
  "/equipe/admin/servidores/novo": { nome: "Fictional server", host: "127.0.0.1", bases: "fictional", porta: "210" },
  "/equipe/navegacao": {},
  "/equipe/admin/servidores/importar": { arquivo: file("servers.json", '{"servers": [{"name": "Fictional list", "kind": "z3950", "host": "127.0.0.1", "database": "books"}]}', "application/json"), then: {} },
  "/equipe/aquisicao/orcamentos/{id}": { code: "F-NEW", name: "Fictional part", allocated: "0.01" },
  "/equipe/relatorios/estudio/montar": { name: "Fictional blocks" },
  "/equipe/acervo/exemplares/lote": { "kind=barcodes": true, list: "000135", then: { call_number: "F 135" } },
  "/equipe/relatorios/estudio/sql": { name: "Fictional question", press: "format=save" },
  "/equipe/relatorios/estudio/{id}/historico": { login: "writer-1" },
  "/equipe/etiquetas/desenhos/{id}": { description: "Fictional" },
  "/equipe/importar/autoridades": { origin: "Fictional source", file: file("authorities.csv", "heading\nFictional\n", "text/csv") },
  "/equipe/importar/leitores": { origin: "Another fictional source", file: file("patrons.csv", "card,name\nF-2,Fictional Person\n", "text/csv") },
};
