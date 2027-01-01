<p align="right"><a href="PRIVACY.md" lang="en">English</a> · <strong>Português (Brasil)</strong></p>

# Política de privacidade do Elzevir

Versão de 25/12/2026. Ela descreve o Elzevir publicado neste repositório.

O Elzevir é um sistema de bibliotecas que cada biblioteca instala no próprio computador ou servidor. Esta política separa duas coisas:

- **O que o autor do Elzevir recebe:** nada sobre você, sua biblioteca ou os leitores dela. O Elzevir não tem estatísticas de uso, propaganda, envio automático de erros nem conta com o autor.
- **O que a biblioteca guarda sobre os leitores:** fica na instalação daquela biblioteca, sob o controle dela. Quem responde por esses dados é a biblioteca, não o autor.

As conexões que o Elzevir faz com a internet estão listadas abaixo, inclusive as que já vêm ligadas na instalação.

## Quem é quem

- **O autor** é a pessoa que publica o Elzevir, na conta [PauloFBaldiFH](https://github.com/PauloFBaldiFH) do GitHub. O autor não tem acesso a nenhuma instalação nem aos dados dela.
- **A biblioteca** é quem instala e usa o Elzevir. Ela decide quais dados de leitores guardar, por que e por quanto tempo. Pela Lei Geral de Proteção de Dados (LGPD, Lei 13.709/2018), a biblioteca é a controladora desses dados.
- **O leitor** é a pessoa que usa a biblioteca.

Se você é leitor e quer ver, corrigir ou apagar seus dados, fale com a sua biblioteca. O autor não pode fazer isso por você, porque não tem os seus dados.

## O que o Elzevir guarda na biblioteca

Tudo o que está abaixo fica na pasta de dados da instalação, no computador em que a biblioteca usa o Elzevir.

| Dados | O que contêm |
| --- | --- |
| Cadastro do leitor | Nome, número do cartão, CPF, data de nascimento, e-mail, telefone, celular, endereço, responsável, observação da equipe e os campos adicionais que a biblioteca criar. A maioria é opcional. |
| Uso da biblioteca | Empréstimos e reservas atuais, multas e pagamentos, suspensões, declarações de que o leitor nada devia, sugestões de compra, listas, alertas e listas de circulação de periódicos. |
| Histórico de leitura | Empréstimos devolvidos e reservas encerradas ligados ao leitor, **somente se o leitor escolheu manter o histórico**. Caso contrário, ficam sem o nome dele. Se a biblioteca ligar essa opção, o balcão é avisado de que esse leitor já levou o título que está pegando, sem datas nem outros títulos. |
| Doadores | De quem doou livros à biblioteca: nome e, se a biblioteca preencher, endereço, e-mail, telefone e observações. O doador que é leitor fica como uma ligação com o cadastro de leitor, sem cópia de nada. |
| Documentos das compras | Os arquivos que a equipe anexa a um pedido ou a uma nota fiscal, como a própria nota ou um contrato. Eles podem citar pessoas do fornecedor, com números de documentos e assinaturas. O Elzevir não lê o que há dentro, e só a equipe de aquisições os abre. |
| Mensagens | A língua em que o leitor pediu os avisos, se pediu, os avisos enviados a ele, o endereço de cada um e, se o leitor fez a ligação, a conversa dele no Telegram. |
| Equipe | O login de cada pessoa da equipe, as permissões e as alterações que ela fez. |
| Registro de alterações | Quem mudou o quê e quando. Inclui cada vez que a equipe abriu o cadastro de um leitor, e os empréstimos e reservas dele enquanto estão em aberto. Quando um empréstimo ou reserva termina, suas linhas perdem o nome do leitor no dia seguinte, **a menos que ele tenha escolhido manter o histórico de leitura**. Também guarda o endereço de rede das tentativas de entrada da equipe que falharam. |
| Buscas sem resultado | As palavras que o público procurou no catálogo e não achou, o dia e quantas vezes. **Nada diz quem procurou**, de onde nem a que horas. Palavras que parecem documento, telefone ou e-mail não são guardadas, e a equipe não vê as que foram procuradas uma única vez. |
| Senhas | Apenas uma forma embaralhada (hash Argon2id), que não revela a senha. |

Os registros técnicos diários têm eventos e contagens, nunca nomes, buscas ou endereços de páginas, e são mantidos em no máximo sete arquivos.

A biblioteca usa esses dados para emprestar, controlar reservas e multas, enviar avisos e manter o catálogo. O Elzevir não os usa para propaganda nem para traçar perfis, e não os vende.

**Cookies.** O Elzevir usa apenas os cookies necessários para entrar na conta e proteger os formulários. O navegador também lembra escolhas de exibição, como o tema claro ou escuro e, por um ano, o idioma escolhido no catálogo online; o servidor não guarda essa escolha. Não há cookies de rastreamento.

## O que sai do computador da biblioteca

"Escolha da biblioteca" quer dizer que a conexão só acontece depois que a biblioteca a configura ou que alguém da biblioteca a pede.

### Ligado desde a instalação

| Conexão | O que é enviado | Quem recebe | Como desligar |
| --- | --- | --- | --- |
| **Verificação de atualizações**, ao abrir o painel, e 30 segundos depois de abrir a janela do programa e então uma vez por dia | Um pedido da lista de versões. Nenhum dado da biblioteca. | GitHub, que vê o endereço de rede do computador | Ainda não há uma opção para isso. Se a rede bloquear `api.github.com`, o Elzevir continua funcionando e só deixa de anunciar atualizações. |
| **Busca de capas**, feita pelo servidor dez minutos depois de iniciar e então a cada hora | O ISBN dos registros do catálogo sem capa. Para registros sem ISBN: título, autor, editora e ano. Se a biblioteca escreveu um endereço de contato para essas buscas, ele também vai. Nunca algo sobre um leitor. | Open Library e Internet Archive, Google Books, Amazon | No `elzevir.toml` da biblioteca, na seção `[covers]`, escreva `sources = []` e reinicie o Elzevir |
| **Imagens de capa do Google Books e da Amazon**, carregadas pelo navegador de quem consulta o catálogo | O navegador pede a imagem diretamente, então a empresa vê o endereço de rede da pessoa e qual capa foi pedida. Ela não recebe o nome da pessoa, a busca nem a página. | Google e Amazon | Na mesma seção, escreva `sources = ["open_library", "internet_archive"]`, cujas capas o servidor da biblioteca guarda e entrega ele mesmo |

### Escolha da biblioteca

| Conexão | O que é enviado | Quem recebe |
| --- | --- | --- |
| Avisos por e-mail, recuperação de senha e autocadastro | Nome e e-mail do leitor, títulos e datas de devolução, ou o link para escolher uma senha | O servidor de e-mail que a biblioteca escolheu |
| Cópia dos avisos por e-mail para a própria biblioteca. **Vem desligada.** | O mesmo aviso, com nome e e-mail do leitor, títulos e datas de devolução | A caixa de e-mail que a biblioteca escolheu, pelo servidor de e-mail dela |
| Avisos por WhatsApp e SMS | Celular do leitor e o texto do aviso | O serviço que a biblioteca escolheu |
| Avisos por Telegram | A conversa do leitor no Telegram e o texto do aviso, só depois que o leitor compartilha o próprio contato com o robô da biblioteca | Telegram |
| Pedidos e reclamações a fornecedores | Os dados do pedido ou da reclamação, enviados pela equipe | O fornecedor, pelo servidor de e-mail da biblioteca |
| Cópia de registros de outros catálogos (Z39.50 e SRU) | O ISBN, título, autor ou outras palavras que a equipe buscar, e, num catálogo que os peça, o login e a senha que ele deu à biblioteca | Os catálogos que a biblioteca cadastrou |
| "Ler o registro que está num endereço", na busca em outros catálogos | O endereço que a equipe colou, e os da obra e das instâncias desse registro | O site do endereço |
| "Procurar um registro básico", oferecido quando nenhum catálogo tem o livro | O ISBN | Para um ISBN do Brasil, a Câmara Brasileira do Livro, por meio da BrasilAPI. Quando ela não tem nada, e para qualquer outro ISBN, a Open Library e depois o Crossref |
| "Ler a lista mais recente" de servidores públicos, que a equipe aperta na tela de servidores | Um pedido de download. Nenhum dado da biblioteca | GitHub |
| "Descobrir servidores", que a equipe começa na tela de servidores | Palavras de teste, como "atlas" e "history". Nada sobre a biblioteca nem sobre os leitores | O diretório Z-BRARY e os catálogos que ele publica |
| "Procurar capas", na página de capas de um registro | O título e o autor do registro. O navegador da pessoa da equipe também carrega as imagens oferecidas. | Open Library e Internet Archive |
| Perguntas ao assistente de IA. **Vem desligado.** | O que a pessoa da equipe escreve e as fichas, os nomes dos autores e de outros colaboradores delas, os assuntos do acervo e os textos de ajuda encontrados para a pergunta, com os valores das regras da biblioteca que essa pessoa pode ver. Sobre um exemplar, a situação, a data de devolução e quantas reservas esperam pelo título, nunca quem está com ele nem quem espera. Sobre o trabalho do balcão, só quantas tarefas esperam. Sobre os arquivos digitais de uma ficha, quantos são e o que falta para publicá-los, nunca os arquivos nem os nomes deles. Sobre um relatório, os nomes dos relatórios que essa pessoa pode abrir, como a equipe os escreveu, e do que cada um mostra e pergunta, com listas curtas de escolha, como a das unidades, nunca uma linha de um relatório. Para um relatório novo, também os nomes do que um relatório pode ter. Também a ficha aberta, ou o nome da tela aberta, que a pessoa pode tirar. O Elzevir não acrescenta dados de leitores, e a tela pede que a equipe não os escreva. Só quando a equipe envia uma pergunta. **Uma escolha à parte, que também vem desligada,** permite que a equipe do balcão pergunte sobre um leitor que ela escolhe na tela. Nesse caso, só vão números e datas dessa pessoa: quantos empréstimos, atrasos, reservas e cobranças em aberto, quantos motivos impedem um empréstimo, quantos empréstimos uma renovação renovaria, e as datas de devolução e do cadastro. O nome, os documentos, o contato, os títulos, os valores e os motivos nunca vão. | O serviço de IA que a biblioteca contratou. Quando a biblioteca permite, uma pessoa da equipe pode usar uma chave própria, e as perguntas dela vão então para o serviço de IA que ela contratou |
| Leitura de fotos de um livro com IA. **Vem desligada.** | Fotos das páginas ou das capas do livro, sem os dados ocultos do arquivo (como lugar e hora). Opcionalmente, o ISBN do livro e os nomes dos campos que faltam. Só quando a equipe aperta o botão. | O serviço de IA que a biblioteca contratou |
| Backups na nuvem ou por WebDAV | O backup completo, **inclusive os dados dos leitores** | O serviço de armazenamento que a biblioteca escolheu |
| Backups em um Google Drive, com autorização do dono. **Desligado de fábrica.** | O backup completo, **incluindo os dados dos leitores**, enviado direto do computador da biblioteca. O Elzevir também pergunta ao Google o e-mail da conta, para mostrar qual está em uso, e guarda a permissão no computador da biblioteca. O Elzevir só vê os arquivos que ele mesmo criou lá. O autor do Elzevir não recebe nada. | O Google, sob os termos da conta de quem autorizou |
| Publicação da biblioteca na internet com o HTTPS do próprio Elzevir | O nome da biblioteca na internet, como `biblioteca.exemplo.org`. Ele entra em registros públicos de certificados e fica lá. Nenhum dado de leitores e nenhum e-mail. A conexão começa quando a biblioteca publica e se repete para renovar o certificado. | Let's Encrypt, ou outra autoridade de certificados que a biblioteca escolheu, que vê o endereço de rede do servidor |
| Publicação da biblioteca por um túnel próprio na Cloudflare | Toda visita ao endereço público: páginas, buscas, nomes de entrada e senhas, e o endereço de rede do visitante. A Cloudflare abre a criptografia das visitas para entregá-las. Só acontece se a biblioteca escolheu esse caminho, com a conta dela, e o painel avisa antes da confirmação. O Elzevir também baixa do GitHub o programa da Cloudflare e visita o próprio endereço da biblioteca a cada meia hora para conferi-lo. | Cloudflare, pelo contrato da conta da biblioteca |
| Instalação de uma atualização ou da ferramenta opcional rclone | Um pedido de download | GitHub |
| Leitura de nomes de um Koha já existente | O login do Koha informado pela biblioteca | O Koha da própria biblioteca |

Cada uma dessas empresas trata o que recebe conforme a própria política de privacidade.

A janela do programa no Windows usa o Microsoft Edge WebView2, um componente do Windows. Se ele faltar, o instalador o baixa da Microsoft, e vale para ele a declaração de privacidade da Microsoft.

### O que outras pessoas podem ler da biblioteca

Se a biblioteca publicar o catálogo na internet, qualquer pessoa pode ler o catálogo público pelas páginas, pela API e pelos protocolos OAI-PMH, SRU e Z39.50. Eles levam registros e exemplares, não dados de leitores. O leitor só vê os próprios dados depois de entrar na conta. Se a biblioteca ligar terminais de autoatendimento (SIP2), esses terminais recebem o nome e a situação do leitor que os usa.

## Como os dados são protegidos

- Uma instalação pessoal nova só responde no próprio computador, até que a biblioteca a abra para a rede.
- Cada pessoa da equipe vê apenas o que suas permissões deixam, e a abertura do cadastro de um leitor fica registrada.
- O navegador é instruído a não guardar páginas com dados de leitores.
- As conexões com os serviços de atualização, de capas e de IA usam criptografia (HTTPS) e conferem a identidade do outro lado.

Parte da proteção depende da biblioteca:

- **O Elzevir não criptografa o banco de dados nem os backups.** Quem conseguir copiar esses arquivos consegue lê-los. Use a criptografia do disco (como o BitLocker, no Windows) e guarde os backups em lugar privado.
- O Elzevir responde em HTTP simples. Para abri-lo fora da rede de confiança da biblioteca, coloque-o atrás de um servidor ou túnel que ofereça HTTPS.
- O SIP2 não é criptografado, então mantenha os terminais de autoatendimento em uma rede de confiança.
- É a biblioteca que escolhe se o servidor de e-mail e os serviços de WhatsApp e SMS usam criptografia, e ela deve preferir os que usam.

## Por quanto tempo

- **Empréstimos:** na devolução, o nome do leitor é retirado do empréstimo, a menos que ele mantenha o histórico de leitura. O registro de alterações perde o nome no dia seguinte, quando o servidor da biblioteca estiver ligado. Uma multa ou um aviso sobre o empréstimo ainda diz qual era o item.
- **Histórico de leitura:** até o leitor apagá-lo, ou pelo número de dias que a biblioteca definir (`reading_history_days`). Os dois valem também para o registro de alterações: na hora, quando é o leitor que apaga.
- **Cadastro do leitor:** até a biblioteca anonimizá-lo. Ela pode programar isso para alguns dias depois do vencimento do cadastro (`anonymize_expired_days`). Os dois prazos vêm desligados na instalação, então a biblioteca precisa defini-los.
- **Doadores:** até a biblioteca apagar o nome e o contato, o que também pode ser programado para alguns dias depois do registro do doador (`donor_days`, desligado na instalação). A biblioteca guarda só o número que o doador tinha.
- **Documentos das compras:** até a equipe apagá-los. Depois disso ninguém os abre no Elzevir, e o arquivo sai do disco quando a biblioteca roda a manutenção do repositório.
- **Multas e pagamentos:** ficam como registro financeiro da biblioteca, sem o nome depois da anonimização.
- **Buscas sem resultado:** 180 dias.
- **Registro de alterações:** fica junto do banco de dados, sem prazo. A equipe com permissão de circulação pode ver as linhas de um leitor no Histórico do cadastro, e cada consulta fica registrada. Os empréstimos e as reservas saem dali como descrito acima. Anonimizar o leitor retira do registro os dados pessoais dele e fecha esse Histórico.
- **Dados apagados:** saem também do arquivo do banco de dados, então os backups feitos depois não os contêm. Numa biblioteca que vem de uma versão mais antiga, o que já tinha sido apagado sai do arquivo na primeira vez que o Elzevir abre, ou no primeiro momento sem movimento, se o banco tiver mais de 512 MB. A **Saúde do sistema** mostra enquanto isso não acontece.
- **Backups:** um backup feito antes de os dados serem apagados ainda os contém, até que o próprio backup seja excluído.

Desinstalar o programa pode deixar a pasta de dados no computador. Para apagar tudo, exclua a pasta de dados e os backups.

## O que o leitor pode fazer

No catálogo on-line, depois de entrar, **Minha conta → Privacidade** mostra o que a biblioteca guarda, por quanto tempo e quantas vezes a equipe abriu o cadastro. Ali o leitor pode:

- baixar uma cópia dos seus dados (ela diz quantas vezes a equipe abriu o cadastro, mas não traz as outras linhas do registro de alterações);
- apagar o histórico de empréstimos devolvidos e reservas encerradas, também no registro de alterações;
- escolher se quer manter um histórico de leitura.

Na conta, o leitor também escolhe quais avisos recebe e, se a biblioteca permitir, pede a correção dos seus dados. Para o restante, inclusive apagar o cadastro, ele fala com a biblioteca. A equipe pode exportar e anonimizar os dados de um leitor. Quem tem empréstimo ou reserva em aberto precisa resolver isso antes.

## Crianças e dados sensíveis

Bibliotecas atendem crianças, e o Elzevir pode guardar o cadastro de uma criança e do responsável por ela. Cabe à biblioteca ter a autorização que a lei exige. O Elzevir não pede dados de saúde, religião ou outros dados sensíveis, e a biblioteca não deve escrevê-los em observações ou campos adicionais.

## Site, downloads e contato

O site [elzevir.app](https://elzevir.app/pt-br/) não tem formulários, propaganda nem scripts que rastreiem o uso. O GitHub o hospeda, assim como os downloads, e a Cloudflare o entrega. Os dois veem o endereço de rede de quem visita, conforme as próprias políticas.

Dúvidas sobre esta política: [abra uma issue no GitHub](https://github.com/PauloFBaldiFH/Elzevir/issues). As issues são públicas, então nunca inclua dados de leitores, senhas ou backups. O que você escrever ali é a única informação que o autor recebe de você.

## Mudanças

Esta política muda quando o Elzevir passa a guardar ou enviar algo diferente. O [histórico deste arquivo](https://github.com/PauloFBaldiFH/Elzevir/commits/main/PRIVACY.pt-BR.md) mostra todas as versões.

Este documento descreve o programa. Ele não substitui o aviso de privacidade que cada biblioteca deve aos próprios leitores.
