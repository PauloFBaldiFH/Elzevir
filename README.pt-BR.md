<p align="right"><a href="README.md" lang="en">English</a> · <strong>Português (Brasil)</strong></p>

Elzevir

**O Elzevir é um sistema de bibliotecas de código aberto baseado em BIBFRAME 2.0.** Em um computador com Windows ou Linux, você pode catalogar o acervo, registrar empréstimos e publicar um catálogo pesquisável. A equipe e os leitores usam o navegador. O executável em Rust já inclui o banco de dados SQLite e o mecanismo de busca Tantivy.

[Site](https://elzevir.app/pt-br/) · [Versões](https://github.com/PauloFBaldiFH/Elzevir/releases) · [Guia de operação](docs/operations.md) · [Privacidade](PRIVACY.pt-BR.md) · [GPL-3.0 ou posterior](LICENSE)

> [!IMPORTANT]
> **Versão alfa.** Experimente a demonstração ou use uma cópia do catálogo para avaliar o sistema antes de considerar o uso em produção.

## Instalação

Escolha o comando para o seu sistema. Os instaladores conferem a soma SHA-256 do pacote e adicionam `elzevir` ao PATH. Eles usam a versão estável mais recente ou uma prévia se ainda não houver versão estável.

### Linux · Bash

```bash
curl -fsSL https://elzevir.app/install.sh | bash
```

### Windows · PowerShell

```powershell
irm https://raw.githubusercontent.com/PauloFBaldiFH/Elzevir/main/install.ps1 -OutFile "$env:TEMP\elzevir-install.ps1"
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:TEMP\elzevir-install.ps1"
```

<details>
<summary>Instalação manual no Windows x64</summary>

Se o antivírus bloquear o script, mantenha a proteção ativa. Baixe `elzevir-windows-x86_64.zip` e `SHA256SUMS` da [mesma versão](https://github.com/PauloFBaldiFH/Elzevir/releases). Na pasta de downloads, execute

```powershell
Get-FileHash elzevir-windows-x86_64.zip -Algorithm SHA256
```

Somente se o resultado coincidir com o valor do arquivo em `SHA256SUMS`, extraia o ZIP e execute `.\elzevir.exe start` na pasta extraída.

</details>

## Como abrir o primeiro catálogo

Abra um novo terminal após a instalação. Para conhecer o painel de administração com dados simulados, execute

```sh
elzevir panel --demo --lang pt-BR
```

Para criar sua biblioteca, saia da demonstração e execute

```sh
elzevir start --lang pt-BR
```

1. Abra **Configurações → Configurar biblioteca**. Confira a pasta de dados, dê um nome à biblioteca, escolha um perfil e crie a conta de administrador.
2. Selecione **Serviço → Iniciar**.
3. No navegador, abra o endereço do catálogo indicado no painel. O endereço padrão no mesmo computador é `http://127.0.0.1:7390/`.

O servidor continua funcionando quando você fecha o painel. Execute `elzevir` para voltar ao painel no idioma do sistema.

## Recursos disponíveis

Um romance pode ter várias edições, cada uma com vários exemplares. O Elzevir liga a **obra** (o romance) a cada **instância** (uma edição) e aos respectivos **itens** (exemplares). Assim, a equipe pode corrigir o título uma vez e acompanhar o empréstimo de cada exemplar.

| Tarefa | Recursos |
| --- | --- |
| Catalogação | Registros de autoridade, edição em lote, catalogação por cópia via Z39.50 e SRU e exportação em MARC 21, MARCXML, UNIMARC e RDF. |
| Circulação | Empréstimos, devoluções, renovações automáticas, reservas, multas, transferências entre unidades e avisos por e-mail, SMS, WhatsApp ou Telegram. |
| [Catálogo público](docs/specs/opac/search-and-record.md) | Busca, detalhes das obras, autocadastro, recuperação de senha e revisão de alterações cadastrais pela equipe. |
| Importação | Confira os dados de arquivos MARC 21, MARCXML, MRK, CSV, TSV, XLSX e ODS antes de confirmar a importação. |
| [Migração do Koha](docs/specs/migration/koha-cutover.md) | Transfira o acervo, os leitores, os empréstimos, as reservas e as configurações a partir de uma cópia do banco de dados. |
| Integrações | SIP2 para autoatendimento, OAI-PMH para coleta de metadados e [API REST](docs/specs/opac/api.md) com OpenAPI. |

## Administração da instalação pessoal

Verifique se o servidor está pronto. Acrescente `--json` para usar o resultado em scripts.

```sh
elzevir status
```

Pare o servidor em segundo plano.

```sh
elzevir stop
```

Com o servidor parado, atualize a instalação pessoal. O Elzevir verifica o pacote e faz um backup antes de substituir o executável. Se você instalou pelo WinGet, use o próprio WinGet para atualizar.

```sh
elzevir update
```

<details>
<summary>Configuração, automação e diagnóstico</summary>

A pasta de dados padrão contém o arquivo `server.toml`. Use `--data-dir` para escolher outra pasta ou `--config` para indicar o arquivo de configuração.

- **Linux:** `$XDG_DATA_HOME/elzevir` ou `~/.local/share/elzevir`
- **Windows:** `%LOCALAPPDATA%\Elzevir\data`

Para uma biblioteca nova, `elzevir init` permite fazer a configuração inicial pelo terminal. Para automatizar, use `--name` com `ELZEVIR_STAFF_PASSWORD` ou forneça a senha de uma fonte segura pela entrada padrão com `--password-stdin`. Os perfis opcionais são `public`, `school` e `university`. Toda biblioteca nova começa com uma regra de empréstimo, mostrada no fim, que a equipe muda em Administração > Regras de circulação.

Execute `elzevir serve` em primeiro plano e `elzevir panel` em outro terminal. O servidor exibe um [endereço local de diagnóstico](docs/specs/operations/local-health.md) separado do catálogo. Ele retorna HTTP 200 quando o SQLite e o indexador estão prontos ou 503 caso contrário. Consulte os [códigos de estado](docs/specs/operations/local-status.md) e os [logs diários em JSON](docs/specs/operations/operational-logs.md) para investigar problemas.

</details>

## Compilação a partir do código-fonte

Na raiz do repositório, use o Rust pelo [rustup](https://rustup.rs/) com a [versão definida pelo projeto](rust-toolchain.toml). O comando gera o executável em `target/debug/`.

```sh
cargo build --locked -p elzevir
```

Execute os testes de integração que verificam o funcionamento do servidor.

```sh
cargo test --locked -p elzevir --test health
```
