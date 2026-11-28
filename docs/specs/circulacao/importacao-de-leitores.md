# Importação de leitores por origem

A importação independente prepara um cadastro de leitor com unidade, categoria
e data de matrícula aprovadas pelo operador. A receita versionada vincula a
seleção ao SHA-256 do membro e mapeia cada posição de coluna, inclusive as
omitidas explicitamente. O valor da chave externa conserva zeros iniciais.
Uma conta de operador, uma senha, um hash ou a autorização para reter
histórico não são destinos do mapeamento. Uma linha inválida impede confirmar
o conjunto. A prévia informa posição e motivo sem devolver dados pessoais.

O writer deve conferir a permissão de cadastro, as regras de matrícula,
as referências, unicidade e campos obrigatórios na mesma transação que
cria os leitores. A confirmação usa a revisão aprovada. Uma chave pertence
à origem e à agência de origem da classe leitor. A repetição de uma linha
já aplicada não cria novo cadastro. Uma carteirinha ocupada, uma identidade
divergente ou um cadastro alterado exige revisão. O log de auditoria guarda
somente totais e o ator. A anonimização remove os vínculos privados de origem.

## Receita de colunas

`import stage-set --data-dir DIR --operator 2 --origin minha-biblioteca arquivo.tsv`
devolve o lote e o digest do membro. O operador escolhe os identificadores
de unidade e categoria já existentes e define a data de matrícula.
O exemplo usa cabeçalho e quatro colunas. Nomes de colunas e extensão de
arquivo podem variar.

```json
{
  "version": 1,
  "source_sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "agency": "cadastro-local",
  "delimiter": "tab",
  "encoding": "utf8",
  "branch": 1,
  "category": 2,
  "enrolled": "2026-01-01",
  "columns": ["external_id", "cardnumber", "surname", "omit"]
}
```

Substituir o digest pelo devolvido no inventário. Os separadores são
`comma`, `semicolon` e `tab`. A codificação é `utf8` ou `latin1`.
Além das três colunas obrigatórias, há `first_name`, `cpf`, `date_of_birth`,
`email`, `phone`, `address`, `expires` e `staff_note`. O aceite de `omit`
é explícito por posição. O histórico de leitura começa desativado. O envio
aceita até 4.096 leitores e 8 MiB de fonte por confirmação.

Na CLI, `elzevir import register --data-dir DIR --operator 2 LOTE REV --plan receita.json`
mostra quantos cadastros serão criados ou reconhecidos. O mesmo comando com
`--confirm STAMP` confirma a prévia. No Staff, o formulário de revisão do
conjunto recebe o mesmo JSON e oferece a confirmação após conferir o catálogo.
