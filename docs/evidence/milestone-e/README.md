# Marco E · Endereços e publicação na internet

O painel da base `be79b410`, integrada pelo PR #304, já permitia cadastrar um endereço, autorizar a Cloudflare e testar acessos. Em “Gerenciar”, o operador encontrava os comandos de cadastro, recuperação, conector e domínio próprio na mesma lista de atalhos. O Marco E dá entradas próprias a essas decisões e conserva a execução pelo auxiliar do host. [Estudo comparativo, oportunidade 08](../../operations-panel-roadmap.md) · [Contrato da central](../../specs/operations/access-addresses.md) · [Protocolo de cadastro e recuperação](../../specs/operations/broker.md)

## Comparação visual

As imagens da base e da entrega foram capturadas do Elzevir em execução, em uma instituição temporária. A coluna central reproduz as referências do autor.

| Tarefa | Base do Marco D | Referência | Marco E |
| --- | --- | --- | --- |
| Encontrar o catálogo e o acesso da equipe | ![Aba anterior de endereços](before-addresses.png) | ![Proposta 10, endereços e conectividade](10-cloudflare-addresses.png) | ![Endereços observados e estado da publicação em 160×45](addresses-160x45.png) |
| Gerenciar o endereço gratuito | ![Gestão anterior com atalhos](before-management.png) | ![Proposta 11, gestão e recuperação](11-cloudflare-manage-subdomain.png) | ![Cadastro e recuperação por mouse em 80×24](free-subdomain-80x24.png) |
| Solicitar um nome | [Entrada anterior pelo atalho g](before-management.png) | ![Proposta 12, solicitação de nome](12-cloudflare-get-free-subdomain.png) | ![Formulário de solicitação com nome sujeito a aprovação](request-free-subdomain-80x24.png) |

| Outras tarefas | Capturas da execução |
| --- | --- |
| Usar uma janela compacta | [Visão geral em 80×24](addresses-80x24.png) |
| Preparar a publicação com domínio da instituição | [Percurso de domínio próprio](domain-160x45.png) · [Autorização da conta](authorize-cloudflare.png) · [Revisão dos dois nomes e da exposição do login](review-domain-80x24.png) |
| Verificar o que respondeu | [HTTP do catálogo e da equipe](tests-160x45.png) · [Eventos projetados pelo conector](connector-events.png) |
| Reconhecer a falha de uma consulta ao serviço de endereços | [Recibo do auxiliar na instituição sem cadastro](lookup-without-registration.png) |

## O que foi verificado

- O roteiro iniciou uma instituição de ensaio em porta loopback dinâmica. Clique, Tab e Enter alcançaram os dois percursos. Redimensionar entre pressionar e soltar o botão do mouse cancelou o clique. Foram exercitadas janelas de 80×24, 100×30, 120×30, 160×45, 180×50 e 200×60.
- O operador abriu o cadastro, os ajustes do broker, a recuperação, a autorização Cloudflare e a configuração de nomes. O ensaio cancelou os formulários e conferiu o TOML, a ausência de recibos e a ausência de uma identidade ou configuração pública nova. A publicação exige dois nomes distintos. Os testes cobrem nomes iguais com variação de maiúsculas e ponto final.
- O teste local consultou o catálogo e a página de login da equipe do servidor em execução. O painel exibiu os dois resultados HTTP e a hora da observação. A interface permite ver os resultados, abrir os eventos e percorrer os detalhes sem disparar uma nova sonda.
- Ao confirmar **Consultar cadastro** na instalação temporária sem identidade salva, o auxiliar produziu um único recibo de falha. O painel mostrou o desfecho e a configuração foi preservada. A execução ocorreu em Linux, com usuário comum. Esse resultado não mede a disponibilidade do broker externo.
- A suíte exercita o contrato do broker com respostas de ensaio para aprovação, expiração, recusa, recuperação, rotação e retirada do vínculo. Os testes do adaptador Cloudflare cobrem falha na criação de DNS e separação de hosts. Os testes do painel verificam os links de aprovação de cada percurso, a ausência da URL de OAuth do rclone, o mascaramento da senha da equipe e o QR exclusivo do catálogo.

## Escopo da evidência de conectividade

O teste público geral envia requisições HTTPS para catálogo e equipe. Há também uma sonda exclusiva da equipe. O contrato atual registra horário e resposta HTTP obtida a partir do host. Um 401 ou 403 demonstra restrição de acesso naquela requisição. Uma resposta 2xx ou 3xx informa o resultado da sonda e não comprova um login de equipe. O nome atribuído, a configuração do túnel, o estado do conector e a observação HTTPS aparecem com suas respectivas origens.

**Proposta para revisão.** Se o diagnóstico precisar apontar exatamente qual etapa falhou, ampliar o recibo com resultados classificados de DNS, conexão e TLS. Essa mudança exige revisar o contrato da sonda, os limites de tempo e a compatibilidade com observações antigas. O Marco E usa os resultados que o host já fornece.

## Reprodução

O roteiro requer Linux, Python com pyte e Pillow, e as fontes DejaVu. Para repetir a coluna anterior, use o executável da base com `--binary /caminho/elzevir --baseline`. Para a entrega, execute na raiz do repositório.

```sh
cargo build --locked -p elzevir --bin elzevir
python3 tools/panel/capture_addresses.py --output /tmp/elzevir-capturas-e
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask ci
cargo nextest run --workspace --locked --run-ignored all --no-fail-fast --test-threads 4
cargo deny check
```

## Resultado da rodada

A central chegou à main pelo PR #306, com o commit `d3522fe1`. A revisão `f34dab8e` ajusta o alcance mostrado nos testes HTTPS e o significado de 401/403. Nessa árvore, os 1.389 testes da suíte completa passaram, incluindo os opcionais, com zero pulados. Formatação, Clippy, xtask e cargo-deny passaram. Os roteiros de terminal dos Marcos A a E também passaram. No roteiro C, uma execução concorrente procurou o botão de edição durante a pintura da tela. A repetição completou a edição da agenda e confirmou a política por IPC. [PR #306](https://github.com/PauloFBaldiFH/Elzevir/pull/306)

## Homologação pendente

O cadastro em um broker público, a autorização real da conta Cloudflare, a publicação DNS e o acesso ao catálogo a partir de uma rede externa dependem de um domínio e de uma conta de ensaio autorizados. A avaliação por funcionários da biblioteca e os percursos em desktop gráfico, Windows nativo, WSL e cliente SSH remoto continuam na matriz de homologação. Após a revisão visual e funcional deste marco, o roteiro segue para primeiro acesso e demais áreas no Marco F.
